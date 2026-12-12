//! `tether watch`: a device's live screen in a terminal that shows images with the Kitty
//! graphics protocol. View only; nothing is sent to the device.
//!
//! It asks the `watch_frame` tool for one frame after another over one connection, so it works
//! the same against the app, the standalone daemon and a remote address. Each call names the frame
//! already on screen, so a still screen comes back as a short "unchanged" line, and asks for no
//! more pixels than the box the image is drawn in. A Tether older than `watch_frame` gets
//! `screenshot` calls instead, and frames are compared here. One call is in flight at a time, on a
//! thread of its own, so a slow one never delays quitting.

mod kitty;
mod spool;
mod tty;

use std::io::{self, IsTerminal, Write};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{Map, Value, json};

use crate::render;
use crate::session::{Failure, Options, Session, exit, has_property};
use kitty::{Answer, Cells, Medium, Payload, Window};
use spool::Spool;

pub const DEFAULT_FPS: u32 = 10;
pub const MAXIMUM_FPS: u32 = 30;

/// The tool for each frame, and the one a Tether without it is asked instead.
const FRAME_TOOL: &str = "watch_frame";
const SCREENSHOT_TOOL: &str = "screenshot";
/// The image and placement every frame is drawn as ("teth"), unlikely to be another program's.
const IMAGE: u32 = 0x7465_7468;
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    /// Quit with this exit status.
    Stop(i32),
    Resized,
    /// A frame may have arrived, or the time is up.
    Woke,
}

/// The terminal the view is drawn on.
trait Screen {
    fn window(&mut self) -> Window;
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn wait(&mut self, timeout: Duration) -> Event;
}

/// One frame as it arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Frame {
    Image(Vec<u8>),
    /// The same as the last image.
    Unchanged,
}

/// Where the frames come from, one at a time.
trait Frames {
    /// Starts fetching a frame no larger than `longest_edge` pixels on its longest side, if
    /// given. Only called when none is being fetched.
    fn request(&mut self, longest_edge: Option<u32>);
    /// The frame, if it has arrived.
    fn take(&mut self) -> Option<Result<Frame, End>>;
}

/// The size limit asked for, worked out again only when the window or the way the image faces
/// changes, so that rounding never makes it, and with it the frame, change from one to the next.
#[derive(Default)]
struct Limit {
    key: Option<(Window, Option<bool>)>,
    value: Option<u32>,
}

impl Limit {
    fn get(&mut self, window: Window, image: Option<(u32, u32)>) -> Option<u32> {
        let key = (window, image.map(|(width, height)| width > height));
        if self.key != Some(key) {
            self.key = Some(key);
            self.value = kitty::longest_edge(window, image);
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

/// The screen while the view is on it: leaves it as it was when dropped, however the view ends.
struct Shown<'a>(&'a mut dyn Screen);

impl Drop for Shown<'_> {
    fn drop(&mut self) {
        let mut bytes = kitty::delete_image(IMAGE);
        bytes.extend_from_slice(LEAVE);
        // The terminal may be gone; there is nobody to tell.
        let _ = self.0.write(&bytes);
    }
}

/// What is on the screen, so that only changes are written.
#[derive(Default)]
struct Drawn {
    png: Vec<u8>,
    size: Option<(u32, u32)>,
    cells: Option<Cells>,
    status: String,
}

impl Drawn {
    fn image(
        &mut self,
        screen: &mut dyn Screen,
        transmission: &mut Transmission,
    ) -> io::Result<()> {
        let Some(size) = self.size else {
            return Ok(());
        };
        let cells = kitty::fit(screen.window(), size);
        // A smaller box would leave the edges of the old one behind.
        if self.cells.is_some() && self.cells != cells {
            screen.write(&kitty::remove_placement(IMAGE))?;
        }
        self.cells = cells;
        match cells {
            Some(cells) => screen.write(&transmission.frame(&self.png, cells)),
            None => Ok(()),
        }
    }

    /// The dim line on the last row.
    fn status(
        &mut self,
        screen: &mut dyn Screen,
        device: Option<&str>,
        rate: Option<f64>,
    ) -> io::Result<()> {
        let window = screen.window();
        let size = self.size.map(|(width, height)| format!("{width}×{height}"));
        let rate = rate.map(|rate| format!("{rate:.1} fps"));
        let parts = [device, size.as_deref(), rate.as_deref(), Some("q to quit")];
        let line: String = parts
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
            .chars()
            .filter(|c| !c.is_control())
            .take(usize::from(window.columns.saturating_sub(1)))
            .collect();
        let line = format!("\x1b[{};1H\x1b[2K\x1b[2m{line}\x1b[0m", window.rows);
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
fn view(
    screen: &mut dyn Screen,
    frames: &mut dyn Frames,
    transmission: &mut Transmission,
    interval: Duration,
    device: Option<&str>,
) -> End {
    let shown = Shown(screen);
    let screen = &mut *shown.0;
    match draw_frames(screen, frames, transmission, interval, device) {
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
) -> io::Result<End> {
    screen.write(ENTER)?;
    let mut drawn = Drawn::default();
    let mut rate = Rate::default();
    let mut limit = Limit::default();
    let mut schedule = Schedule::new(Instant::now(), interval);
    let mut fetching = false;
    loop {
        let now = Instant::now();
        if !fetching && schedule.due(now) {
            frames.request(limit.get(screen.window(), drawn.size));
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
                screen.write(b"\x1b[2J")?;
                drawn.cells = None;
                drawn.status.clear();
                drawn.image(screen, transmission)?;
                drawn.status(screen, device, rate.value)?;
            }
            Event::Woke => {}
        }
        if !fetching {
            continue;
        }
        let Some(frame) = frames.take() else {
            continue;
        };
        fetching = false;
        let png = match frame {
            Ok(Frame::Image(png)) => Some(png),
            Ok(Frame::Unchanged) => None,
            Err(end) => return Ok(end),
        };
        rate.count(Instant::now());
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
        drawn.status(screen, device, rate.value)?;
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

/// The PNG in the `screenshot` tool's result.
fn png_of(result: Value) -> Result<Vec<u8>, End> {
    block_data(blocks(&result)?, "image").ok_or_else(without_image)
}

/// The frame in a `watch_frame` result, and its token for the next call. An unchanged frame keeps
/// the token it was asked with.
fn frame_of(result: Value) -> Result<(Frame, Option<String>), End> {
    let blocks = blocks(&result)?;
    let line: Option<Value> = blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .find_map(|text| serde_json::from_str(text).ok());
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
        return Ok((Frame::Unchanged, token));
    }
    let png = block_data(blocks, "image").ok_or_else(without_image)?;
    Ok((Frame::Image(png), token))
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
    ) -> Result<Frame, End> {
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
                let (frame, token) = frame_of(result)?;
                if matches!(frame, Frame::Image(_)) || token.is_none() {
                    *have = token;
                }
                Ok(frame)
            }
            Self::Screenshot(arguments) => session
                .call(SCREENSHOT_TOOL, arguments.clone())
                .map_err(End::Failed)
                .and_then(png_of)
                .map(Frame::Image),
        }
    }
}

/// Frames from Tether, each fetched by a thread that owns the connection.
struct Fetched {
    ask: Sender<Option<u32>>,
    got: Receiver<Result<Frame, End>>,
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

    fn take(&mut self) -> Option<Result<Frame, End>> {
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
/// read them there, else through its input. The exit status when it shows none.
fn check_terminal(spool: Option<Spool>) -> Result<Transmission, i32> {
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
    let answer = terminal.detect(probes.as_ref().map(|(temporary, file)| kitty::Probes {
        temporary: spool::bytes(temporary),
        file: spool::bytes(file),
    }));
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
            return Ok(match (spool, medium, probes) {
                (Some(spool), Some(medium), Some(_)) => Transmission::Files(spool, medium),
                _ => Transmission::Direct,
            });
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

/// Runs `tether watch` and returns the exit status.
pub fn run(request: &Request, mut options: Options, device: Option<&str>) -> i32 {
    if !io::stdout().is_terminal() {
        eprintln!("tether: watch needs a terminal: standard output is not one.");
        return exit::FAILED;
    }
    // Files only for a terminal that says it reads them, so never with --force.
    let mut transmission = if request.force {
        Transmission::Direct
    } else {
        spool::remove_on_panic();
        match check_terminal(Spool::create().ok()) {
            Ok(transmission) => transmission,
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

    let end = tty::Terminal::open()
        .and_then(|mut terminal| {
            let mut frames = Fetched::start(session, source, terminal.waker()?);
            let interval = Duration::from_secs(1) / request.fps.clamp(1, MAXIMUM_FPS);
            Ok(view(
                &mut terminal,
                &mut frames,
                &mut transmission,
                interval,
                device,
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
    }

    impl FakeScreen {
        fn new(events: &[Event]) -> Self {
            Self {
                written: Vec::new(),
                events: events.iter().copied().collect(),
                window: Window {
                    rows: 50,
                    columns: 200,
                    width: 2000,
                    height: 1000,
                },
                broken: false,
            }
        }

        fn text(&self) -> String {
            String::from_utf8(self.written.clone()).unwrap()
        }

        fn images(&self) -> usize {
            self.text().matches("\x1b_Ga=T,").count()
        }

        /// The image is freed and the screen put back, at the very end.
        fn assert_restored(&self) {
            let mut left = kitty::delete_image(IMAGE);
            left.extend_from_slice(LEAVE);
            assert!(self.written.ends_with(&left), "{:?}", self.text());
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
    }

    /// Frames from a script, each there as soon as it is asked for; then the person quits.
    struct FakeFrames {
        frames: VecDeque<Result<Frame, End>>,
        asked: usize,
        /// The size limit of each request.
        limits: Vec<Option<u32>>,
    }

    impl FakeFrames {
        fn new(frames: Vec<Result<Vec<u8>, End>>) -> Self {
            Self::of(frames.into_iter().map(|f| f.map(Frame::Image)).collect())
        }

        fn of(frames: Vec<Result<Frame, End>>) -> Self {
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
        fn take(&mut self) -> Option<Result<Frame, End>> {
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
            fn take(&mut self) -> Option<Result<Frame, End>> {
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
            .split("\x1b_Ga=T,")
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
        );
        assert_eq!(sent(&screen.text()), [(false, first), (false, second)]);
        assert!(matches!(transmission, Transmission::Direct));
    }

    #[test]
    fn frames_are_asked_for_no_larger_than_their_box() {
        // Cells of 10 by 20 pixels: before the first frame the room (2000 wide), then the 980
        // pixels a phone's height fills, and no more questions about it while nothing changes.
        let mut screen = FakeScreen::new(&[]);
        let mut frames = FakeFrames::new(vec![
            Ok(png(1206, 2622, 0)),
            Ok(png(450, 980, 0)),
            Ok(png(450, 980, 0)),
            // Turned: the box is now the terminal's whole width.
            Ok(png(980, 450, 0)),
        ]);
        view(
            &mut screen,
            &mut frames,
            &mut Transmission::Direct,
            Duration::ZERO,
            None,
        );
        assert_eq!(
            frames.limits,
            [Some(2000), Some(980), Some(980), Some(980), Some(2000)]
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
        assert_eq!(limit.get(wide, Some((402, 874))), Some(980));
        let taller = Window {
            rows: 100,
            height: 2000,
            ..wide
        };
        assert_eq!(limit.get(taller, Some((402, 874))), Some(1980));
        // The same shape at another size does not move it, so frames keep their size.
        assert_eq!(limit.get(taller, Some((909, 1980))), Some(1980));
    }

    #[test]
    fn an_older_tether_is_asked_for_screenshots() {
        let request = Request {
            fps: 10,
            native: true,
            force: false,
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
        let (frame, token) = frame_of(image).unwrap();
        assert_eq!(frame, Frame::Image(b"hello".to_vec()));
        assert_eq!(token.as_deref(), Some("00000000000000a1"));

        let unchanged = json!({"content": [
            {"type": "text", "text": r#"{"frame":"00000000000000a1","unchanged":true,"width":402,"height":874}"#},
        ]});
        let (frame, token) = frame_of(unchanged).unwrap();
        assert_eq!(frame, Frame::Unchanged);
        assert_eq!(token.as_deref(), Some("00000000000000a1"));

        // Neither an image nor "unchanged": not a frame.
        let empty = json!({"content": [{"type": "text", "text": "{}"}]});
        assert!(matches!(frame_of(empty), Err(End::Failed(_))));
        let error =
            json!({"isError": true, "content": [{"type": "text", "text": "No such device."}]});
        assert!(matches!(frame_of(error), Err(End::Tool(_))));
    }
}
