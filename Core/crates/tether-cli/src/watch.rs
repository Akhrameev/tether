//! `tether watch`: a device's live screen in a terminal that shows images with the Kitty
//! graphics protocol, drawn inside the device, with a toolbar above it. The mouse taps, swipes
//! and scrolls on the screen and the keyboard can type into it ([`interact`]); those calls go
//! over a connection of their own ([`control`]). With `--view-only` nothing is sent.
//!
//! It asks the `watch_frame` tool for one frame after another over one connection, so it works
//! the same against the app, the standalone daemon and a remote address. Each call names the frame
//! already on screen, so a still screen comes back as a short "unchanged" line, and asks for no
//! more pixels than the box the image is drawn in. A Tether older than `watch_frame` gets
//! `screenshot` calls instead, and frames are compared here. One call is in flight at a time, on a
//! thread of its own, so a slow one never delays quitting.

mod control;
mod frame;
mod gesture;
mod input;
mod interact;
mod kitty;
mod spool;
mod toolbar;
mod tty;

use std::io::{self, IsTerminal, Write};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{Map, Value, json};

use crate::render;
use crate::session::{Failure, Options, Session, exit, has_property};
use frame::{Area, Bezel, Device, Layout};
use interact::{Flow, Interaction, Picture, Tail};
use kitty::{Answer, Cells, Medium, Payload, Spot, Window};
use spool::Spool;

pub const DEFAULT_FPS: u32 = 10;
pub const MAXIMUM_FPS: u32 = 30;

/// The tool for each frame, and the one a Tether without it is asked instead.
const FRAME_TOOL: &str = "watch_frame";
const SCREENSHOT_TOOL: &str = "screenshot";
/// The image and placement every frame is drawn as ("teth"), unlikely to be another program's.
const IMAGE: u32 = 0x7465_7468;
/// The device's body drawn around the screen, above it.
const BEZEL: u32 = IMAGE + 1;
const BEZEL_Z: i32 = 1;
const PLACEMENT: u32 = 1;
/// The longest one wait for a frame, so that a lost wake-up only delays it.
const LONGEST_WAIT: Duration = Duration::from_millis(200);

/// The alternate screen, without a cursor or line wrapping, empty.
const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[2J";
/// What [`ENTER`] changed, put back.
const LEAVE: &[u8] = b"\x1b[0m\x1b[?7h\x1b[?25h\x1b[?1049l";

/// What `tether watch` was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The most frames asked for each second.
    pub fps: u32,
    /// Every device pixel instead of one per point.
    pub native: bool,
    /// Do not ask the terminal whether it shows images.
    pub force: bool,
    /// Show the screen only: no toolbar, no mouse, no keys but the ones that quit.
    pub view_only: bool,
}

/// Why the view ended.
#[derive(Debug)]
enum End {
    /// The person or a signal asked; the exit status.
    Stopped(i32),
    /// The tool's result, which is an error.
    Tool(Value),
    Failed(Failure),
}

/// What ended a wait.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    /// Quit with this exit status.
    Stop(i32),
    Resized,
    /// A frame or a notice may have arrived, or the time is up.
    Woke,
    /// The person typed, pasted or used the mouse: the bytes the terminal sent.
    Input(Vec<u8>),
}

/// The terminal the view is drawn on.
trait Screen {
    fn window(&mut self) -> Window;
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn wait(&mut self, timeout: Duration) -> Event;
    /// Throws away what was typed and not read yet.
    fn discard_input(&mut self);
}

/// One frame as it arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Frame {
    Image(Vec<u8>),
    /// The same as the last image.
    Unchanged,
}

/// What a frame says about the screen besides its pixels, when the Tether that sent it says it.
#[derive(Debug, Clone, Default, PartialEq)]
struct Meta {
    /// The screen's size in points, as the image shows it.
    points: Option<(f64, f64)>,
    device: Device,
}

/// One frame and what came with it.
#[derive(Debug, Clone, PartialEq)]
struct Got {
    frame: Frame,
    meta: Meta,
}

impl From<Frame> for Got {
    fn from(frame: Frame) -> Self {
        Self {
            frame,
            meta: Meta::default(),
        }
    }
}

/// Where the frames come from, one at a time.
trait Frames {
    /// Starts fetching a frame no larger than `longest_edge` pixels on its longest side, if
    /// given. Only called when none is being fetched.
    fn request(&mut self, longest_edge: Option<u32>);
    /// The frame, if it has arrived.
    fn take(&mut self) -> Option<Result<Got, End>>;
}

/// The rows the device is drawn in: all but the status line, and the toolbar when there is one.
fn area(window: Window, toolbar: bool) -> Area {
    let top = u16::from(toolbar);
    Area {
        row: 1 + top,
        rows: window.rows.saturating_sub(1 + top),
    }
}

/// The size limit asked for, worked out again only when the window or the way the image faces
/// changes, so that rounding never makes it, and with it the frame, change from one to the next.
#[derive(Default)]
struct Limit {
    toolbar: bool,
    key: Option<(Window, Option<bool>)>,
    value: Option<u32>,
}

impl Limit {
    fn get(&mut self, window: Window, image: Option<(u32, u32)>, meta: &Meta) -> Option<u32> {
        let key = (window, image.map(|(width, height)| width > height));
        if self.key != Some(key) {
            self.key = Some(key);
            self.value = match image {
                // The box the screen is drawn in, inside its body.
                Some(image) => {
                    let area = area(window, self.toolbar);
                    frame::layout(window, area, image, meta.points, &meta.device, true)
                        .and_then(|layout| kitty::cells_edge(window, layout.screen))
                }
                None => kitty::longest_edge(window, None),
            };
        }
        self.value
    }
}

/// How images reach the terminal.
enum Transmission {
    /// Through its input, as base64.
    Direct,
    /// As files it reads, which it said at the start it can.
    Files(Spool, Medium),
}

impl Transmission {
    /// What draws `png` over `cells`. A file that cannot be written ends the use of files: this
    /// frame and the rest go through the terminal's input.
    fn frame(&mut self, png: &[u8], cells: Cells) -> Vec<u8> {
        if let Self::Files(spool, medium) = self {
            match spool.write(png) {
                Ok(path) => {
                    let payload = Payload::File(spool::bytes(&path), *medium);
                    return kitty::frame(payload, IMAGE, PLACEMENT, cells);
                }
                Err(_) => *self = Self::Direct,
            }
        }
        kitty::frame(Payload::Direct(png), IMAGE, PLACEMENT, cells)
    }
}

/// The screen while the view is on it: leaves it as it was when dropped, however the view ends,
/// with the modes in `.1` turned off first.
struct Shown<'a>(&'a mut dyn Screen, &'static [u8]);

/// What [`Shown`] writes when the view ends: every image freed, then the screen put back.
fn restore() -> Vec<u8> {
    let mut bytes = kitty::delete_image(IMAGE);
    bytes.extend_from_slice(&kitty::delete_image(BEZEL));
    bytes.extend_from_slice(LEAVE);
    bytes
}

impl Drop for Shown<'_> {
    fn drop(&mut self) {
        let mut bytes = self.1.to_vec();
        bytes.extend_from_slice(&restore());
        // The terminal may be gone; there is nobody to tell.
        let _ = self.0.write(&bytes);
    }
}

/// What is on the screen, so that only changes are written.
#[derive(Default)]
struct Drawn {
    /// A toolbar takes the first row.
    toolbar: bool,
    png: Vec<u8>,
    size: Option<(u32, u32)>,
    meta: Meta,
    cells: Option<Cells>,
    /// The body on screen, sent once for each layout.
    bezel: Option<Bezel>,
    status: String,
}

impl Drawn {
    fn layout(&self, window: Window) -> Option<Layout> {
        let size = self.size?;
        frame::layout(
            window,
            area(window, self.toolbar),
            size,
            self.meta.points,
            &self.meta.device,
            true,
        )
    }

    fn image(
        &mut self,
        screen: &mut dyn Screen,
        transmission: &mut Transmission,
    ) -> io::Result<()> {
        if self.size.is_none() {
            return Ok(());
        }
        let layout = self.layout(screen.window());
        let cells = layout.as_ref().map(|layout| layout.screen);
        // A smaller box would leave the edges of the old one behind.
        if self.cells.is_some() && self.cells != cells {
            screen.write(&kitty::remove_placement(IMAGE))?;
        }
        self.cells = cells;
        if let Some(cells) = cells {
            screen.write(&transmission.frame(&self.png, cells))?;
        }
        self.body(screen, layout.and_then(|layout| layout.bezel))
    }

    /// Draws the body around the screen when it is not the one already there.
    fn body(&mut self, screen: &mut dyn Screen, bezel: Option<Bezel>) -> io::Result<()> {
        if self.bezel == bezel {
            return Ok(());
        }
        if self.bezel.is_some() {
            screen.write(&kitty::remove_placement(BEZEL))?;
        }
        if let Some(bezel) = &bezel {
            let pixels = frame::compress(&frame::draw(bezel));
            let spot = Spot {
                column: bezel.column,
                row: bezel.row,
                x: bezel.x,
                y: bezel.y,
            };
            screen.write(&kitty::rgba(
                &pixels,
                (bezel.width, bezel.height),
                BEZEL,
                PLACEMENT,
                spot,
                BEZEL_Z,
            ))?;
        }
        self.bezel = bezel;
        Ok(())
    }

    /// What is on screen, for the input.
    fn picture(&self) -> Picture<'_> {
        Picture {
            cells: self.cells,
            bezel: self.bezel.as_ref(),
            meta: &self.meta,
            size: self.size,
        }
    }

    /// The dim line on the last row, ending with `tail`; a question takes the whole row, in
    /// reverse video.
    fn status(
        &mut self,
        screen: &mut dyn Screen,
        device: Option<&str>,
        rate: Option<f64>,
        tail: Tail,
    ) -> io::Result<()> {
        let window = screen.window();
        let size = self.size.map(|(width, height)| format!("{width}×{height}"));
        let rate = rate.map(|rate| format!("{rate:.1} fps"));
        let (parts, style) = match &tail {
            Tail::Text(tail) => (
                vec![
                    device,
                    size.as_deref(),
                    rate.as_deref(),
                    Some(tail.as_str()),
                ],
                "2",
            ),
            Tail::Question(question) => (vec![Some(question.as_str())], "7"),
        };
        let line: String = parts
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
            .chars()
            .filter(|c| !c.is_control())
            .take(usize::from(window.columns.saturating_sub(1)))
            .collect();
        let line = format!("\x1b[{};1H\x1b[2K\x1b[{style}m{line}\x1b[0m", window.rows);
        if line == self.status {
            return Ok(());
        }
        screen.write(line.as_bytes())?;
        self.status = line;
        Ok(())
    }
}

/// Frames received each second, measured over a second at a time from the first one.
#[derive(Default)]
struct Rate {
    since: Option<Instant>,
    frames: u32,
    value: Option<f64>,
}

impl Rate {
    fn count(&mut self, now: Instant) {
        let Some(since) = self.since else {
            self.since = Some(now);
            return;
        };
        self.frames += 1;
        let elapsed = now.duration_since(since);
        if elapsed >= Duration::from_secs(1) {
            self.value = Some(f64::from(self.frames) / elapsed.as_secs_f64());
            self.since = Some(now);
            self.frames = 0;
        }
    }
}

/// When to ask for the next frame: on a fixed beat of `interval` from the first, so that waking
/// a little late, which a wait always does, is not added to every frame and the rate stays the
/// one asked for. A frame that took longer than the beat is followed by the next one at once, and
/// the beat starts again from there rather than catching up with a burst.
struct Schedule {
    next: Instant,
    interval: Duration,
}

impl Schedule {
    fn new(start: Instant, interval: Duration) -> Self {
        Self {
            next: start,
            interval,
        }
    }

    /// Whether a frame is due at `now`; when it is, the beat moves on to the next one.
    fn due(&mut self, now: Instant) -> bool {
        if now < self.next {
            return false;
        }
        self.next += self.interval;
        if self.next <= now {
            self.next = now + self.interval;
        }
        true
    }

    /// How long until the next frame is due.
    fn left(&self, now: Instant) -> Duration {
        self.next.saturating_duration_since(now)
    }
}

/// Shows frames until the person quits or a frame cannot be had. A frame equal to the one on
/// screen is not sent again, and the next is asked for no sooner than `interval` after the last.
/// With an `interaction`, a toolbar takes the first row and the mouse and keys act on the device;
/// without one, only the keys that quit do anything.
fn view(
    screen: &mut dyn Screen,
    frames: &mut dyn Frames,
    transmission: &mut Transmission,
    interval: Duration,
    device: Option<&str>,
    interaction: Option<&mut Interaction>,
) -> End {
    let off = if interaction.is_some() {
        input::CONTROL_OFF
    } else {
        b""
    };
    let shown = Shown(screen, off);
    let screen = &mut *shown.0;
    match draw_frames(screen, frames, transmission, interval, device, interaction) {
        Ok(end) => end,
        Err(error) => End::Failed(Failure::new(
            exit::FAILED,
            format!("could not write to the terminal: {error}"),
        )),
    }
}

fn draw_frames(
    screen: &mut dyn Screen,
    frames: &mut dyn Frames,
    transmission: &mut Transmission,
    interval: Duration,
    device: Option<&str>,
    mut interaction: Option<&mut Interaction>,
) -> io::Result<End> {
    screen.write(ENTER)?;
    let toolbar = interaction.is_some();
    if let Some(interaction) = interaction.as_deref() {
        screen.write(&interaction.modes())?;
    }
    let mut drawn = Drawn {
        toolbar,
        ..Drawn::default()
    };
    let mut rate = Rate::default();
    let mut limit = Limit {
        toolbar,
        ..Limit::default()
    };
    let mut schedule = Schedule::new(Instant::now(), interval);
    let mut fetching = false;
    let name = device.unwrap_or_default().to_owned();
    // The toolbar names the device as it was asked for, or by its model.
    let bar_name = |drawn: &Drawn| {
        if name.is_empty() {
            drawn.meta.device.model.clone().unwrap_or_default()
        } else {
            name.clone()
        }
    };
    let mut cleared = true;
    loop {
        let now = Instant::now();
        if !fetching && schedule.due(now) {
            frames.request(limit.get(screen.window(), drawn.size, &drawn.meta));
            fetching = true;
        }
        let timeout = if fetching {
            LONGEST_WAIT
        } else {
            schedule.left(now)
        };
        match screen.wait(timeout) {
            Event::Stop(code) => return Ok(End::Stopped(code)),
            Event::Resized => {
                screen.write(&kitty::remove_placement(IMAGE))?;
                screen.write(&kitty::remove_placement(BEZEL))?;
                screen.write(b"\x1b[2J")?;
                drawn.cells = None;
                drawn.bezel = None;
                drawn.status.clear();
                drawn.image(screen, transmission)?;
                cleared = true;
            }
            Event::Woke => {}
            Event::Input(bytes) => {
                let flow = match interaction.as_deref_mut() {
                    Some(interaction) => {
                        let window = screen.window();
                        interaction.input(&bytes, window, &drawn.picture(), Instant::now())
                    }
                    None if tty::quits(&bytes) => Flow::Quit,
                    None => Flow::Go,
                };
                if flow == Flow::Quit {
                    return Ok(End::Stopped(exit::OK));
                }
            }
        }
        if fetching && let Some(frame) = frames.take() {
            fetching = false;
            let got = match frame {
                Ok(got) => got,
                Err(end) => return Ok(end),
            };
            let png = match got.frame {
                Frame::Image(png) => Some(png),
                Frame::Unchanged => None,
            };
            rate.count(Instant::now());
            // A body that changes (the device was turned or folded) is drawn with the next image.
            drawn.meta = got.meta;
            if let Some(png) = png.filter(|png| *png != drawn.png) {
                let Some(size) = kitty::png_size(&png) else {
                    return Ok(End::Failed(Failure::new(
                        exit::FAILED,
                        "Tether sent a screenshot that is not a PNG.",
                    )));
                };
                drawn.png = png;
                drawn.size = Some(size);
                drawn.image(screen, transmission)?;
            }
        }
        let tail = match interaction.as_deref_mut() {
            Some(interaction) => {
                interaction.notices(screen, Instant::now());
                let name = bar_name(&drawn);
                interaction.draw_bar(screen, &drawn.picture(), &name, cleared)?;
                interaction.tail(Instant::now())
            }
            None => Tail::Text("q to quit".into()),
        };
        cleared = false;
        if drawn.size.is_some() || interaction.is_some() {
            drawn.status(screen, device, rate.value, tail)?;
        }
    }
}

/// The content blocks of a tool's result, or how the view ends when it is an error.
fn blocks(result: &Value) -> Result<&[Value], End> {
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(End::Tool(result.clone()));
    }
    Ok(result
        .get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice))
}

/// The decoded data of the first block of `kind`.
fn block_data(blocks: &[Value], kind: &str) -> Option<Vec<u8>> {
    blocks
        .iter()
        .find(|block| block.get("type").and_then(Value::as_str) == Some(kind))
        .and_then(|block| block.get("data").and_then(Value::as_str))
        .and_then(|data| base64::engine::general_purpose::STANDARD.decode(data).ok())
}

fn without_image() -> End {
    End::Failed(Failure::new(
        exit::FAILED,
        "Tether sent a screenshot without an image.",
    ))
}

/// The texts of the result's text blocks.
fn texts(blocks: &[Value]) -> impl Iterator<Item = &str> {
    blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
}

/// The PNG in the `screenshot` tool's result.
fn png_of(result: Value) -> Result<Vec<u8>, End> {
    block_data(blocks(&result)?, "image").ok_or_else(without_image)
}

/// The screen's size in points from the `screenshot` tool's text: "Screen is 402×874 points…".
fn screenshot_points(result: &Value) -> Option<(f64, f64)> {
    let blocks = result.get("content").and_then(Value::as_array)?;
    texts(blocks).find_map(|text| {
        let size = text.split("Screen is ").nth(1)?.split(" points").next()?;
        let (width, height) = size.split_once('×')?;
        Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
    })
}

/// What a `watch_frame` line says about the screen and the device; empty from a Tether whose
/// lines give only the frame.
fn meta_of(line: &Value) -> Meta {
    let number = |key: &str| line.get(key).and_then(Value::as_f64).filter(|n| *n > 0.0);
    let text = |key: &str| line.get(key).and_then(Value::as_str).map(str::to_owned);
    Meta {
        points: number("point_width").zip(number("point_height")),
        device: Device {
            platform: text("platform"),
            kind: text("kind"),
            model: text("model"),
        },
    }
}

/// The frame in a `watch_frame` result, and its token for the next call. An unchanged frame keeps
/// the token it was asked with.
fn frame_of(result: Value) -> Result<(Got, Option<String>), End> {
    let blocks = blocks(&result)?;
    let line: Option<Value> = texts(blocks).find_map(|text| serde_json::from_str(text).ok());
    let meta = line.as_ref().map(meta_of).unwrap_or_default();
    let token = line
        .as_ref()
        .and_then(|line| line.get("frame"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let unchanged = line
        .as_ref()
        .and_then(|line| line.get("unchanged"))
        .and_then(Value::as_bool)
        == Some(true);
    if unchanged {
        return Ok((
            Got {
                frame: Frame::Unchanged,
                meta,
            },
            token,
        ));
    }
    let png = block_data(blocks, "image").ok_or_else(without_image)?;
    Ok((
        Got {
            frame: Frame::Image(png),
            meta,
        },
        token,
    ))
}

/// How the frames are asked for.
enum Source {
    /// `watch_frame`, with these arguments besides the size limit and the frame already had.
    WatchFrame(Map<String, Value>),
    /// `screenshot`, for a Tether without `watch_frame`: always the whole image.
    Screenshot(Map<String, Value>),
}

impl Source {
    fn tool(&self) -> &'static str {
        match self {
            Self::WatchFrame(_) => FRAME_TOOL,
            Self::Screenshot(_) => SCREENSHOT_TOOL,
        }
    }

    /// Takes one frame. `have` is the token of the last image, kept up to date.
    fn fetch(
        &self,
        session: &mut Session,
        longest_edge: Option<u32>,
        have: &mut Option<String>,
    ) -> Result<Got, End> {
        match self {
            Self::WatchFrame(arguments) => {
                let mut arguments = arguments.clone();
                if let Some(edge) = longest_edge {
                    arguments.insert("max_long_edge".into(), json!(edge));
                }
                if let Some(token) = have.as_ref() {
                    arguments.insert("have".into(), json!(token));
                }
                let result = session.call(FRAME_TOOL, arguments).map_err(End::Failed)?;
                let (got, token) = frame_of(result)?;
                if matches!(got.frame, Frame::Image(_)) || token.is_none() {
                    *have = token;
                }
                Ok(got)
            }
            Self::Screenshot(arguments) => {
                let result = session
                    .call(SCREENSHOT_TOOL, arguments.clone())
                    .map_err(End::Failed)?;
                let points = screenshot_points(&result);
                Ok(Got {
                    frame: Frame::Image(png_of(result)?),
                    meta: Meta {
                        points,
                        device: Device::default(),
                    },
                })
            }
        }
    }
}

/// Frames from Tether, each fetched by a thread that owns the connection.
struct Fetched {
    ask: Sender<Option<u32>>,
    got: Receiver<Result<Got, End>>,
}

impl Fetched {
    /// `wake` is written to when a frame arrives.
    fn start(mut session: Session, source: Source, mut wake: impl Write + Send + 'static) -> Self {
        let (ask, asked) = channel::<Option<u32>>();
        let (give, got) = channel();
        // Not joined: it ends when `ask` is dropped, or with the process in the middle of a call.
        std::thread::spawn(move || {
            let mut have = None;
            for longest_edge in asked {
                let frame = source.fetch(&mut session, longest_edge, &mut have);
                if give.send(frame).is_err() {
                    break;
                }
                // A full pipe already wakes the reader.
                let _ = wake.write(&[0]);
            }
        });
        Self { ask, got }
    }
}

impl Frames for Fetched {
    fn request(&mut self, longest_edge: Option<u32>) {
        // A thread that is gone is reported by `take`.
        let _ = self.ask.send(longest_edge);
    }

    fn take(&mut self) -> Option<Result<Got, End>> {
        match self.got.try_recv() {
            Ok(frame) => Some(frame),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(End::Failed(Failure::new(
                exit::FAILED,
                "stopped receiving frames.",
            )))),
        }
    }
}

/// Whether this terminal shows images, and how they reach it: as files in `spool` when it can
/// read them there, else through its input; with `pixels`, whether it reports the mouse in
/// pixels too. The exit status when it shows no images.
fn check_terminal(spool: Option<Spool>, pixels: bool) -> Result<(Transmission, bool), i32> {
    let mut terminal = tty::Terminal::open().map_err(|error| {
        eprintln!("tether: watch needs a terminal: {error}.");
        exit::FAILED
    })?;
    // One file for each way of reading files; the terminal deletes the temporary one it reads.
    let pixel = &kitty::PROBE_PIXEL;
    let probes = spool.as_ref().and_then(|spool| {
        let temporary = spool.write_named("probe-temporary", pixel).ok()?;
        let file = spool.write_named("probe-file", pixel).ok()?;
        Some((temporary, file))
    });
    let detected = terminal.detect(
        probes.as_ref().map(|(temporary, file)| kitty::Probes {
            temporary: spool::bytes(temporary),
            file: spool::bytes(file),
        }),
        pixels,
    );
    let answer = detected.map(|(answer, _)| answer);
    let pixels = matches!(detected, Ok((_, true)));
    if let Some((temporary, file)) = &probes {
        let _ = std::fs::remove_file(temporary);
        let _ = std::fs::remove_file(file);
    }
    // A terminal that does not know the query may have printed some of it: clear the line.
    if !matches!(answer, Ok(Answer::Supported(_))) {
        let _ = terminal.write(b"\r\x1b[K");
    }
    // Out of raw mode before anything is printed.
    drop(terminal);
    let why = match answer? {
        Answer::Supported(medium) => {
            let transmission = match (spool, medium, probes) {
                (Some(spool), Some(medium), Some(_)) => Transmission::Files(spool, medium),
                _ => Transmission::Direct,
            };
            return Ok((transmission, pixels));
        }
        Answer::Unsupported => "this terminal does not show Kitty graphics",
        Answer::Unanswered => "this terminal did not answer the Kitty graphics query",
    };
    eprintln!("tether: {why}; watch needs the Kitty graphics protocol (--force skips this check).");
    Err(exit::FAILED)
}

/// `watch_frame` when this Tether offers it, else `screenshot`, with the arguments every call
/// takes; `None` when it offers neither. `tools` is what `tools/list` returned.
fn source(tools: &[Value], request: &Request, device: Option<&str>) -> Option<Source> {
    let named = |name: &str| {
        tools
            .iter()
            .find(|tool| tool.get("name").and_then(Value::as_str) == Some(name))
    };
    let (tool, frames) = match named(FRAME_TOOL) {
        Some(tool) => (tool, true),
        None => (named(SCREENSHOT_TOOL)?, false),
    };
    let mut arguments = Map::new();
    if !frames {
        arguments.insert("format".into(), json!("png"));
    }
    if request.native {
        arguments.insert("resolution".into(), json!("native"));
    }
    if let Some(device) = device
        && has_property(tool, "device")
    {
        arguments.insert("device".into(), json!(device));
    }
    Some(if frames {
        Source::WatchFrame(arguments)
    } else {
        Source::Screenshot(arguments)
    })
}

/// The names of the tools in a `tools/list` result.
fn tool_names(tools: &[Value]) -> Vec<String> {
    tools
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

/// Runs `tether watch` and returns the exit status.
pub fn run(request: &Request, mut options: Options, device: Option<&str>) -> i32 {
    if !io::stdout().is_terminal() {
        eprintln!("tether: watch needs a terminal: standard output is not one.");
        return exit::FAILED;
    }
    // Files only for a terminal that says it reads them, so never with --force; the mouse in
    // pixels only for one that says it reports them.
    let (mut transmission, pixels) = if request.force {
        (Transmission::Direct, false)
    } else {
        spool::remove_on_panic();
        match check_terminal(Spool::create().ok(), !request.view_only) {
            Ok(checked) => checked,
            Err(code) => return code,
        }
    };
    // The protocol trace would be printed over the picture.
    options.verbose &= !io::stderr().is_terminal();
    let session = match Session::open(&options) {
        Ok(session) => session,
        Err(failure) => return crate::fail(&failure),
    };
    let Some(source) = source(&session.tools, request, device) else {
        let failure = session
            .require(SCREENSHOT_TOOL)
            .expect_err("source finds screenshot when it is offered");
        return crate::fail(&failure);
    };
    let tool = source.tool();
    let tools = session.tools.clone();
    // The calls' own connection never starts the app: it opens after the first one worked.
    let mut control_options = options.clone();
    control_options.no_launch = true;

    let end = tty::Terminal::open()
        .and_then(|mut terminal| {
            let mut frames = Fetched::start(session, source, terminal.waker()?);
            let interval = Duration::from_secs(1) / request.fps.clamp(1, MAXIMUM_FPS);
            if request.view_only {
                return Ok(view(
                    &mut terminal,
                    &mut frames,
                    &mut transmission,
                    interval,
                    device,
                    None,
                ));
            }
            let mut controls = control::Sent::start(
                move |asker| Session::open_asking(&control_options, asker),
                tools.clone(),
                device.map(str::to_owned),
                terminal.waker()?,
                terminal.waker()?,
            );
            let mut interaction = Interaction::new(&mut controls, tool_names(&tools), pixels);
            Ok(view(
                &mut terminal,
                &mut frames,
                &mut transmission,
                interval,
                device,
                Some(&mut interaction),
            ))
        })
        .unwrap_or_else(|error| {
            End::Failed(Failure::new(
                exit::FAILED,
                format!("watch needs a terminal: {error}."),
            ))
        });
    // The terminal is as it was, and the frame files are gone; only an error is left to say.
    drop(transmission);
    match end {
        End::Stopped(code) => code,
        End::Failed(failure) => crate::fail(&failure),
        End::Tool(result) => render::show(
            &result,
            &render::Output {
                tool,
                json: false,
                save_to: None,
                path_only: false,
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::kitty::tests::png;
    use super::*;
    use std::collections::VecDeque;

    /// A terminal that records what it was sent and quits when the frames run out.
    struct FakeScreen {
        written: Vec<u8>,
        events: VecDeque<Event>,
        window: Window,
        /// Fails the write that would put an image on the screen.
        broken: bool,
        /// How many times typed input was thrown away.
        discarded: usize,
    }

    impl FakeScreen {
        fn new(events: &[Event]) -> Self {
            Self {
                written: Vec::new(),
                events: events.iter().cloned().collect(),
                window: Window {
                    rows: 50,
                    columns: 200,
                    width: 2000,
                    height: 1000,
                },
                broken: false,
                discarded: 0,
            }
        }

        fn text(&self) -> String {
            String::from_utf8(self.written.clone()).unwrap()
        }

        fn images(&self) -> usize {
            self.text().matches("\x1b_Ga=T,f=100,").count()
        }

        /// The image is freed and the screen put back, at the very end.
        fn assert_restored(&self) {
            assert!(self.written.ends_with(&restore()), "{:?}", self.text());
        }
    }

    impl Screen for FakeScreen {
        fn window(&mut self) -> Window {
            self.window
        }
        fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            if self.broken && bytes.starts_with(b"\x1b[?2026h") {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.written.extend_from_slice(bytes);
            Ok(())
        }
        fn wait(&mut self, _: Duration) -> Event {
            self.events.pop_front().unwrap_or(Event::Woke)
        }
        fn discard_input(&mut self) {
            self.discarded += 1;
        }
    }

    /// Frames from a script, each there as soon as it is asked for; then the person quits.
    struct FakeFrames {
        frames: VecDeque<Result<Got, End>>,
        asked: usize,
        /// The size limit of each request.
        limits: Vec<Option<u32>>,
    }

    impl FakeFrames {
        fn new(frames: Vec<Result<Vec<u8>, End>>) -> Self {
            Self::of(frames.into_iter().map(|f| f.map(Frame::Image)).collect())
        }

        fn of(frames: Vec<Result<Frame, End>>) -> Self {
            Self::got(frames.into_iter().map(|f| f.map(Got::from)).collect())
        }

        fn got(frames: Vec<Result<Got, End>>) -> Self {
            Self {
                frames: frames.into(),
                asked: 0,
                limits: Vec::new(),
            }
        }
    }

    impl Frames for FakeFrames {
        fn request(&mut self, longest_edge: Option<u32>) {
            self.asked += 1;
            self.limits.push(longest_edge);
        }
        fn take(&mut self) -> Option<Result<Got, End>> {
            Some(
                self.frames
                    .pop_front()
                    .unwrap_or(Err(End::Stopped(exit::OK))),
            )
        }
    }

    fn watch(screen: &mut FakeScreen, frames: Vec<Result<Vec<u8>, End>>) -> (End, usize) {
        let mut frames = FakeFrames::new(frames);
        let end = view(
            screen,
            &mut frames,
            &mut Transmission::Direct,
            Duration::ZERO,
            Some("Test iPhone"),
            None,
        );
        (end, frames.asked)
    }

    #[test]
    fn a_still_screen_is_sent_once() {
        let still = png(402, 874, 100);
        let moved = png(402, 874, 101);
        let mut screen = FakeScreen::new(&[]);
        let (end, asked) = watch(
            &mut screen,
            vec![
                Ok(still.clone()),
                Ok(still.clone()),
                Ok(still.clone()),
                Ok(moved),
                Ok(still),
            ],
        );
        assert!(matches!(end, End::Stopped(exit::OK)));
        assert_eq!(asked, 6);
        assert_eq!(screen.images(), 3);
        assert!(screen.written.starts_with(ENTER));
        // The same box every time, so nothing is removed between frames.
        assert!(!screen.text().contains("a=d,d=i"));
        assert!(screen.text().contains("Test iPhone · 402×874 · q to quit"));
        screen.assert_restored();
    }

    #[test]
    fn a_rotated_screen_takes_the_old_box_away_first() {
        let mut screen = FakeScreen::new(&[]);
        watch(
            &mut screen,
            vec![Ok(png(402, 874, 0)), Ok(png(874, 402, 0))],
        );
        let text = screen.text();
        let removed = text.find("a=d,d=i").expect("the old placement removed");
        assert!(removed > text.find("a=T,").unwrap());
        assert!(removed < text.rfind("a=T,").unwrap());
    }

    #[test]
    fn a_resize_draws_the_frame_again_at_the_new_size() {
        let mut screen = FakeScreen::new(&[Event::Woke, Event::Resized]);
        let still = png(402, 874, 0);
        watch(&mut screen, vec![Ok(still.clone()), Ok(still)]);
        // The first frame, then the same again after the resize; the second poll adds nothing.
        assert_eq!(screen.images(), 2);
        let text = screen.text();
        let resized = text.find("a=d,d=i").unwrap();
        assert!(resized < text.rfind("a=T,").unwrap());
        screen.assert_restored();
    }

    #[test]
    fn a_stop_ends_the_view_with_its_status() {
        let mut screen = FakeScreen::new(&[Event::Stop(143)]);
        let (end, asked) = watch(&mut screen, vec![Ok(png(402, 874, 0))]);
        assert!(matches!(end, End::Stopped(143)));
        assert_eq!(asked, 1);
        assert_eq!(screen.images(), 0);
        screen.assert_restored();
    }

    #[test]
    fn the_terminal_is_restored_after_an_error() {
        let gone =
            json!({"isError": true, "content": [{"type": "text", "text": "No such device."}]});
        let mut screen = FakeScreen::new(&[]);
        let (end, _) = watch(
            &mut screen,
            vec![Ok(png(402, 874, 0)), png_of(gone.clone())],
        );
        assert!(matches!(end, End::Tool(result) if result == gone));
        screen.assert_restored();

        let mut screen = FakeScreen::new(&[]);
        let (end, _) = watch(&mut screen, vec![Ok(b"not a picture".to_vec())]);
        assert!(matches!(end, End::Failed(failure) if failure.code == exit::FAILED));
        screen.assert_restored();

        let mut screen = FakeScreen::new(&[]);
        screen.broken = true;
        let (end, _) = watch(&mut screen, vec![Ok(png(402, 874, 0))]);
        assert!(matches!(end, End::Failed(_)));
        screen.assert_restored();
    }

    #[test]
    fn a_panic_restores_the_terminal() {
        struct Panics;
        impl Frames for Panics {
            fn request(&mut self, _: Option<u32>) {
                panic!("on purpose");
            }
            fn take(&mut self) -> Option<Result<Got, End>> {
                None
            }
        }
        let mut screen = FakeScreen::new(&[]);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            view(
                &mut screen,
                &mut Panics,
                &mut Transmission::Direct,
                Duration::ZERO,
                None,
                None,
            );
        }));
        assert!(caught.is_err());
        screen.assert_restored();
    }

    #[test]
    fn the_next_frame_waits_for_the_interval() {
        /// Waits as a real terminal would, and quits on the third wait.
        struct Sleeps(FakeScreen, Vec<Duration>);
        impl Screen for Sleeps {
            fn window(&mut self) -> Window {
                self.0.window()
            }
            fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
                self.0.write(bytes)
            }
            fn discard_input(&mut self) {}
            fn wait(&mut self, timeout: Duration) -> Event {
                self.1.push(timeout);
                if self.1.len() < 3 {
                    Event::Woke
                } else {
                    Event::Stop(0)
                }
            }
        }
        let mut screen = Sleeps(FakeScreen::new(&[]), Vec::new());
        let mut frames = FakeFrames::new(vec![Ok(png(402, 874, 0))]);
        view(
            &mut screen,
            &mut frames,
            &mut Transmission::Direct,
            Duration::from_secs(3600),
            None,
            None,
        );
        // One frame asked for; then the wait is what is left of the hour.
        assert_eq!(frames.asked, 1);
        assert!(screen.1[1] > Duration::from_secs(3500), "{:?}", screen.1);
    }

    #[test]
    fn frames_keep_to_the_beat_when_waits_wake_late() {
        let start = Instant::now();
        let interval = Duration::from_millis(100);
        let mut schedule = Schedule::new(start, interval);
        let at = |milliseconds: u64| start + Duration::from_millis(milliseconds);
        assert!(schedule.due(at(0)));
        assert!(!schedule.due(at(99)));
        // Each wait wakes 4 ms late: the next frame is still due 100 ms after the last was due,
        // not 104 ms after it was asked for.
        assert!(schedule.due(at(104)));
        assert_eq!(schedule.left(at(104)), Duration::from_millis(96));
        assert!(schedule.due(at(204)));
        assert!(schedule.due(at(304)));
        assert_eq!(schedule.left(at(304)), Duration::from_millis(96));
        // A frame that took half a second is followed at once, then the beat starts from there:
        // no burst of the frames that were missed.
        assert!(schedule.due(at(900)));
        assert!(!schedule.due(at(901)));
        assert_eq!(schedule.left(at(900)), interval);
    }

    #[test]
    fn the_rate_is_measured_over_a_second() {
        let start = Instant::now();
        let mut rate = Rate::default();
        for tenth in 0..10 {
            rate.count(start + Duration::from_millis(tenth * 100));
        }
        assert_eq!(rate.value, None);
        rate.count(start + Duration::from_secs(1));
        assert_eq!(rate.value, Some(10.0));
    }

    #[test]
    fn the_png_comes_out_of_the_result() {
        let result = json!({"content": [
            {"type": "image", "mimeType": "image/png", "data": "aGVsbG8="},
            {"type": "text", "text": "Screen is 402×874 points."},
        ]});
        assert!(matches!(png_of(result), Ok(png) if png == b"hello"));
        let empty = json!({"content": [{"type": "text", "text": "?"}]});
        assert!(matches!(png_of(empty), Err(End::Failed(_))));
    }

    #[test]
    fn an_unchanged_frame_draws_nothing_and_still_counts() {
        let mut screen = FakeScreen::new(&[]);
        let mut frames = FakeFrames::of(vec![
            Ok(Frame::Image(png(402, 874, 100))),
            Ok(Frame::Unchanged),
            Ok(Frame::Unchanged),
            Ok(Frame::Image(png(402, 874, 101))),
            Ok(Frame::Unchanged),
        ]);
        let end = view(
            &mut screen,
            &mut frames,
            &mut Transmission::Direct,
            Duration::ZERO,
            Some("Test iPhone"),
            None,
        );
        assert!(matches!(end, End::Stopped(exit::OK)));
        assert_eq!(frames.asked, 6);
        assert_eq!(screen.images(), 2);
        assert!(screen.text().contains("Test iPhone · 402×874 · q to quit"));
        screen.assert_restored();
    }

    /// What the frames in `written` were sent as: the decoded payload of each `a=T`, with
    /// whether it was a file's path.
    fn sent(written: &str) -> Vec<(bool, Vec<u8>)> {
        written
            .split("\x1b_Ga=T,f=100,")
            .skip(1)
            .map(|rest| {
                let (keys, rest) = rest.split_once(';').unwrap();
                let payload = &rest[..rest.find("\x1b\\").unwrap()];
                let data = base64::engine::general_purpose::STANDARD
                    .decode(payload)
                    .unwrap();
                (keys.contains("t=t,"), data)
            })
            .collect()
    }

    #[test]
    fn frames_go_as_files_when_the_terminal_reads_them() {
        let spool = Spool::create().unwrap();
        let folder = spool.folder().to_path_buf();
        let mut transmission = Transmission::Files(spool, Medium::Temporary);
        let mut screen = FakeScreen::new(&[]);
        let first = png(402, 874, 100);
        let second = png(402, 874, 101);
        let mut frames = FakeFrames::new(vec![Ok(first.clone()), Ok(second.clone())]);
        view(
            &mut screen,
            &mut frames,
            &mut transmission,
            Duration::ZERO,
            None,
            None,
        );
        let sent = sent(&screen.text());
        assert_eq!(sent.len(), 2);
        // Each frame names a file of its own in the spool, holding that frame.
        for ((file, path), png) in sent.iter().zip([&first, &second]) {
            assert!(file);
            let path = std::path::Path::new(
                <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(path),
            );
            assert!(path.starts_with(&folder), "{path:?}");
            assert_eq!(&std::fs::read(path).unwrap(), png);
        }
        screen.assert_restored();
        drop(transmission);
        assert!(!folder.exists());
    }

    #[test]
    fn frames_go_through_the_input_when_a_file_cannot_be_written() {
        let spool = Spool::create().unwrap();
        // The folder is gone, so no frame can be written to it.
        std::fs::remove_dir_all(spool.folder()).unwrap();
        let mut transmission = Transmission::Files(spool, Medium::File);
        let mut screen = FakeScreen::new(&[]);
        let first = png(402, 874, 100);
        let second = png(402, 874, 101);
        let mut frames = FakeFrames::new(vec![Ok(first.clone()), Ok(second.clone())]);
        view(
            &mut screen,
            &mut frames,
            &mut transmission,
            Duration::ZERO,
            None,
            None,
        );
        assert_eq!(sent(&screen.text()), [(false, first), (false, second)]);
        assert!(matches!(transmission, Transmission::Direct));
    }

    #[test]
    fn frames_are_asked_for_no_larger_than_their_box() {
        // Cells of 10 by 20 pixels: before the first frame the room (2000 wide), then the 940
        // pixels a phone's height fills inside its body, and no more questions about it while
        // nothing changes.
        let mut screen = FakeScreen::new(&[]);
        let mut frames = FakeFrames::new(vec![
            Ok(png(1206, 2622, 0)),
            Ok(png(450, 980, 0)),
            Ok(png(450, 980, 0)),
            // Turned: the box now takes nearly the terminal's whole width, less the body's sides.
            Ok(png(980, 450, 0)),
        ]);
        view(
            &mut screen,
            &mut frames,
            &mut Transmission::Direct,
            Duration::ZERO,
            None,
            None,
        );
        assert_eq!(
            frames.limits,
            [Some(2000), Some(940), Some(940), Some(940), Some(1920)]
        );

        // A terminal that does not give its size in pixels is asked nothing new.
        let mut screen = FakeScreen::new(&[]);
        screen.window.width = 0;
        screen.window.height = 0;
        let mut frames = FakeFrames::new(vec![Ok(png(402, 874, 0))]);
        view(
            &mut screen,
            &mut frames,
            &mut Transmission::Direct,
            Duration::ZERO,
            None,
            None,
        );
        assert_eq!(frames.limits, [None, None]);
    }

    #[test]
    fn a_resized_window_asks_for_its_new_box() {
        let mut limit = Limit::default();
        let wide = Window {
            rows: 50,
            columns: 200,
            width: 2000,
            height: 1000,
        };
        let meta = Meta::default();
        // 47 of the 49 rows above the status line: the body takes the rest.
        assert_eq!(limit.get(wide, Some((402, 874)), &meta), Some(940));
        let taller = Window {
            rows: 100,
            height: 2000,
            ..wide
        };
        assert_eq!(limit.get(taller, Some((402, 874)), &meta), Some(1900));
        // The same shape at another size does not move it, so frames keep their size.
        assert_eq!(limit.get(taller, Some((909, 1980)), &meta), Some(1900));
    }

    #[test]
    fn an_older_tether_is_asked_for_screenshots() {
        let request = Request {
            fps: 10,
            native: true,
            force: false,
            view_only: false,
        };
        let with_device = json!({"inputSchema": {"properties": {"device": {}}}});
        let tool = |name: &str| {
            let mut tool = with_device.clone();
            tool["name"] = json!(name);
            tool
        };
        let new = [tool("screenshot"), tool("watch_frame")];
        let Some(Source::WatchFrame(arguments)) = source(&new, &request, Some("Test iPhone"))
        else {
            panic!("watch_frame not chosen");
        };
        assert_eq!(
            Value::Object(arguments),
            json!({"resolution": "native", "device": "Test iPhone"})
        );

        let old = [tool("screenshot")];
        let Some(Source::Screenshot(arguments)) = source(&old, &request, None) else {
            panic!("screenshot not chosen");
        };
        assert_eq!(
            Value::Object(arguments),
            json!({"format": "png", "resolution": "native"})
        );
        assert!(source(&[], &request, None).is_none());
    }

    #[test]
    fn the_watch_frame_result_gives_the_frame_and_its_token() {
        let image = json!({"content": [
            {"type": "image", "mimeType": "image/png", "data": "aGVsbG8="},
            {"type": "text", "text": r#"{"frame":"00000000000000a1","unchanged":false,"width":402,"height":874}"#},
        ]});
        let (got, token) = frame_of(image).unwrap();
        assert_eq!(got.frame, Frame::Image(b"hello".to_vec()));
        assert_eq!(got.meta, Meta::default());
        assert_eq!(token.as_deref(), Some("00000000000000a1"));

        let unchanged = json!({"content": [
            {"type": "text", "text": r#"{"frame":"00000000000000a1","unchanged":true,"width":402,"height":874}"#},
        ]});
        let (got, token) = frame_of(unchanged).unwrap();
        assert_eq!(got.frame, Frame::Unchanged);
        assert_eq!(token.as_deref(), Some("00000000000000a1"));

        // Neither an image nor "unchanged": not a frame.
        let empty = json!({"content": [{"type": "text", "text": "{}"}]});
        assert!(matches!(frame_of(empty), Err(End::Failed(_))));
        let error =
            json!({"isError": true, "content": [{"type": "text", "text": "No such device."}]});
        assert!(matches!(frame_of(error), Err(End::Tool(_))));
    }

    use control::{Call, Controls, Notice};
    use gesture::Gesture;
    use tether_core::terminal::{Question, Reply};

    /// Calls as they were sent, and notices handed out one per `take`; a `None` ends a round.
    #[derive(Default)]
    struct FakeControls {
        sent: Vec<Call>,
        notices: VecDeque<Option<Notice>>,
    }

    impl Controls for FakeControls {
        fn send(&mut self, call: Call) -> bool {
            self.sent.push(call);
            true
        }
        fn take(&mut self) -> Option<Notice> {
            self.notices.pop_front().flatten()
        }
    }

    /// `count` copies of one frame.
    fn stills(count: usize) -> Vec<Result<Vec<u8>, End>> {
        (0..count).map(|_| Ok(png(402, 874, 0))).collect()
    }

    const NEW_MODES: [&str; 5] = ["?1000h", "?1002h", "?1003h", "?1016h", "?2004h"];

    fn interactive(
        screen: &mut FakeScreen,
        frames: &mut FakeFrames,
        controls: &mut FakeControls,
    ) -> End {
        let tools = ["tap", "swipe", "press_button", "type_text", "press_key"]
            .map(str::to_owned)
            .to_vec();
        let mut interaction = Interaction::new(controls, tools, true);
        view(
            screen,
            frames,
            &mut Transmission::Direct,
            Duration::ZERO,
            Some("Test iPhone"),
            Some(&mut interaction),
        )
    }

    /// The middle of the screen as the view lays it out, in the pixels the mouse reports, from 1.
    fn screen_middle(screen: &FakeScreen) -> (u32, u32) {
        let window = screen.window;
        let layout = frame::layout(
            window,
            area(window, true),
            (402, 874),
            None,
            &Device::default(),
            true,
        )
        .unwrap();
        let cells = layout.screen;
        let x = (u32::from(cells.column - 1) + u32::from(cells.columns) / 2) * 10;
        let y = (u32::from(cells.row - 1) + u32::from(cells.rows) / 2) * 20;
        (x + 1, y + 1)
    }

    #[test]
    fn view_only_turns_on_no_mouse_or_paste_and_ignores_clicks() {
        let (x, y) = (1000, 500);
        let click = format!("\x1b[<0;{x};{y}M\x1b[<0;{x};{y}mhk").into_bytes();
        let mut screen = FakeScreen::new(&[Event::Woke, Event::Input(click), Event::Woke]);
        let (end, _) = watch(
            &mut screen,
            vec![Ok(png(402, 874, 0)), Ok(png(402, 874, 0))],
        );
        assert!(matches!(end, End::Stopped(exit::OK)));
        let text = screen.text();
        for mode in NEW_MODES.iter().chain(&["?1000l", "?2004l"]) {
            assert!(!text.contains(mode), "{mode}");
        }
        // No toolbar: the screen starts on the first row.
        assert!(!text.contains("\x1b[1;1H\x1b[2K\x1b[1m"));
        screen.assert_restored();
        // q still quits.
        let mut screen = FakeScreen::new(&[Event::Input(b"q".to_vec())]);
        let (end, _) = watch(&mut screen, vec![Ok(png(402, 874, 0))]);
        assert!(matches!(end, End::Stopped(exit::OK)));
    }

    #[test]
    fn control_turns_the_modes_on_and_off_again_however_it_ends() {
        let mut screen = FakeScreen::new(&[]);
        let mut frames = FakeFrames::new(vec![Ok(png(402, 874, 0))]);
        let end = interactive(&mut screen, &mut frames, &mut FakeControls::default());
        assert!(matches!(end, End::Stopped(exit::OK)));
        let modes = [ENTER, input::MOUSE_ON, input::PIXELS_ON, input::PASTE_ON].concat();
        assert!(screen.written.starts_with(&modes), "{:?}", screen.text());
        let restored = [input::CONTROL_OFF, &restore()].concat();
        assert!(screen.written.ends_with(&restored));
        // The toolbar is on the first row, the status row says how to see the keys.
        let text = screen.text();
        assert!(
            text.contains("\x1b[1;1H\x1b[2K\x1b[1mTest iPhone"),
            "{text:?}"
        );
        assert!(text.contains("? for keys · q to quit"));

        // After a tool's error, and after a write that fails.
        let gone =
            json!({"isError": true, "content": [{"type": "text", "text": "No such device."}]});
        let mut screen = FakeScreen::new(&[]);
        let mut frames = FakeFrames::new(vec![Ok(png(402, 874, 0)), png_of(gone)]);
        let end = interactive(&mut screen, &mut frames, &mut FakeControls::default());
        assert!(matches!(end, End::Tool(_)));
        assert!(screen.written.ends_with(&restored));
        let mut screen = FakeScreen::new(&[]);
        screen.broken = true;
        let mut frames = FakeFrames::new(vec![Ok(png(402, 874, 0))]);
        let end = interactive(&mut screen, &mut frames, &mut FakeControls::default());
        assert!(matches!(end, End::Failed(_)));
        assert!(screen.written.ends_with(&restored));
        // Control-C quits, even while typing into the device.
        let mut screen = FakeScreen::new(&[
            Event::Woke,
            Event::Input(b"kab".to_vec()),
            Event::Input(b"\x03".to_vec()),
        ]);
        let mut frames = FakeFrames::new(stills(5));
        let mut controls = FakeControls::default();
        let end = interactive(&mut screen, &mut frames, &mut controls);
        assert!(matches!(end, End::Stopped(exit::OK)));
        assert_eq!(
            controls.sent,
            [Call::Type("a".into()), Call::Type("b".into())]
        );
        assert!(screen.written.ends_with(&restored));
    }

    #[test]
    fn a_tap_during_a_slow_frame_is_sent_without_waiting_for_it() {
        /// The first frame, then one that never comes.
        struct Stalls(Option<Vec<u8>>, usize);
        impl Frames for Stalls {
            fn request(&mut self, _: Option<u32>) {
                self.1 += 1;
            }
            fn take(&mut self) -> Option<Result<Got, End>> {
                self.0.take().map(|png| Ok(Got::from(Frame::Image(png))))
            }
        }
        let mut screen = FakeScreen::new(&[]);
        let (x, y) = screen_middle(&screen);
        let click = format!("\x1b[<0;{x};{y}M\x1b[<0;{x};{y}m").into_bytes();
        screen.events = [
            Event::Woke,
            Event::Input(click),
            Event::Woke,
            Event::Stop(0),
        ]
        .into();
        let mut frames = Stalls(Some(png(402, 874, 0)), 0);
        let mut controls = FakeControls::default();
        let tools = vec!["tap".to_owned()];
        let mut interaction = Interaction::new(&mut controls, tools, true);
        view(
            &mut screen,
            &mut frames,
            &mut Transmission::Direct,
            Duration::ZERO,
            None,
            Some(&mut interaction),
        );
        // The second frame was asked for and never came; the tap went anyway.
        assert_eq!(frames.1, 2);
        assert_eq!(screen.images(), 1);
        let [Call::Gesture(Gesture::Tap(at), facing)] = controls.sent.as_slice() else {
            panic!("{:?}", controls.sent);
        };
        assert!(
            (at.x - 0.5).abs() < 0.05 && (at.y - 0.5).abs() < 0.05,
            "{at:?}"
        );
        assert!(!facing.landscape);
    }

    #[test]
    fn toolbar_keys_and_clicks_act_and_the_bezel_does_nothing() {
        let mut screen = FakeScreen::new(&[]);
        // A click on "Home" in the toolbar (" Home h " from column 13), then on the window's
        // left edge, off the device.
        let home = "\x1b[<0;141;5M\x1b[<0;141;5m";
        let outside = "\x1b[<0;3;500M\x1b[<0;3;500m";
        screen.events = [
            Event::Woke,
            Event::Input(b"h".to_vec()),
            Event::Input(home.as_bytes().to_vec()),
            Event::Input(outside.as_bytes().to_vec()),
            Event::Input(b"x".to_vec()),
        ]
        .into();
        let mut frames = FakeFrames::new(stills(6));
        let mut controls = FakeControls::default();
        interactive(&mut screen, &mut frames, &mut controls);
        assert_eq!(
            controls.sent,
            [
                Call::Act(toolbar::Action::Home),
                Call::Act(toolbar::Action::Home)
            ]
        );
    }

    #[test]
    fn a_question_is_answered_only_by_keys_typed_after_it_appeared() {
        let question = Question::Approve {
            client: "tether-cli".into(),
            tool: "tap".into(),
            title: "Tap on Test iPhone?".into(),
            detail: None,
            erases_data: false,
        };
        let (answer, answered) = std::sync::mpsc::channel();
        let mut controls = FakeControls {
            notices: [
                None,
                Some(Notice::Question(question, answer)),
                None,
                None,
                Some(Notice::Declined("Tap")),
                None,
            ]
            .into(),
            ..FakeControls::default()
        };
        let mut screen = FakeScreen::new(&[
            Event::Woke,
            // Typed before the question: not its answer.
            Event::Input(b"y".to_vec()),
            Event::Woke,
            Event::Input(b"n".to_vec()),
            Event::Woke,
        ]);
        let mut frames = FakeFrames::new(stills(6));
        interactive(&mut screen, &mut frames, &mut controls);
        assert_eq!(answered.try_recv(), Ok(Some(Reply::No)));
        assert_eq!(screen.discarded, 1);
        let text = screen.text();
        assert!(
            text.contains("\x1b[7mTap on Test iPhone? Allow it this once? y/N\x1b[0m"),
            "{text:?}"
        );
        assert!(text.contains("Tap declined."));
        // Nothing reached the device meanwhile.
        assert!(controls.sent.is_empty());
    }

    #[test]
    fn y_allows_and_control_c_quits_without_an_answer() {
        let question = || Question::Approve {
            client: "tether-cli".into(),
            tool: "tap".into(),
            title: "Tap?".into(),
            detail: None,
            erases_data: false,
        };
        for (keys, reply, quits) in [
            (b"y".as_slice(), Ok(Some(Reply::Yes)), false),
            (
                b"\x03",
                Err(std::sync::mpsc::TryRecvError::Disconnected),
                true,
            ),
        ] {
            let (answer, answered) = std::sync::mpsc::channel();
            let mut controls = FakeControls {
                notices: [Some(Notice::Question(question(), answer)), None].into(),
                ..FakeControls::default()
            };
            let mut screen = FakeScreen::new(&[Event::Woke, Event::Input(keys.to_vec())]);
            let mut frames = FakeFrames::new(stills(4));
            let end = interactive(&mut screen, &mut frames, &mut controls);
            assert_eq!(answered.try_recv(), reply);
            assert_eq!(frames.asked < 4, quits, "{:?}", frames.asked);
            assert!(matches!(end, End::Stopped(exit::OK)));
        }
    }
}
