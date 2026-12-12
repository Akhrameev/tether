//! `tether watch`: a device's live screen in a terminal that shows images with the Kitty
//! graphics protocol. View only; nothing is sent to the device.
//!
//! It asks the `screenshot` tool for one PNG after another over one connection, so it works the
//! same against the app, the standalone daemon and a remote address. One call is in flight at a
//! time, on a thread of its own, so a slow one never delays quitting.

mod kitty;
mod tty;

use std::io::{self, IsTerminal, Write};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{Map, Value, json};

use crate::render;
use crate::session::{Failure, Options, Session, exit, has_property};
use kitty::{Answer, Cells, Window};

pub const DEFAULT_FPS: u32 = 10;
pub const MAXIMUM_FPS: u32 = 30;

const TOOL: &str = "screenshot";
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

/// Where the frames come from, one at a time.
trait Frames {
    /// Starts fetching a frame. Only called when none is being fetched.
    fn request(&mut self);
    /// The frame's PNG, if it has arrived.
    fn take(&mut self) -> Option<Result<Vec<u8>, End>>;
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
    fn image(&mut self, screen: &mut dyn Screen) -> io::Result<()> {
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
            Some(cells) => screen.write(&kitty::frame(&self.png, IMAGE, PLACEMENT, cells)),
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

/// Shows frames until the person quits or a frame cannot be had. A frame equal to the one on
/// screen is not sent again, and the next is asked for no sooner than `interval` after the last.
fn view(
    screen: &mut dyn Screen,
    frames: &mut dyn Frames,
    interval: Duration,
    device: Option<&str>,
) -> End {
    let shown = Shown(screen);
    let screen = &mut *shown.0;
    match draw_frames(screen, frames, interval, device) {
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
    interval: Duration,
    device: Option<&str>,
) -> io::Result<End> {
    screen.write(ENTER)?;
    let mut drawn = Drawn::default();
    let mut rate = Rate::default();
    let mut next = Instant::now();
    let mut fetching = false;
    loop {
        let now = Instant::now();
        if !fetching && now >= next {
            frames.request();
            fetching = true;
            next = now + interval;
        }
        let timeout = if fetching {
            LONGEST_WAIT
        } else {
            next.saturating_duration_since(now)
        };
        match screen.wait(timeout) {
            Event::Stop(code) => return Ok(End::Stopped(code)),
            Event::Resized => {
                screen.write(&kitty::remove_placement(IMAGE))?;
                screen.write(b"\x1b[2J")?;
                drawn.cells = None;
                drawn.status.clear();
                drawn.image(screen)?;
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
            Ok(png) => png,
            Err(end) => return Ok(end),
        };
        rate.count(Instant::now());
        if png != drawn.png {
            let Some(size) = kitty::png_size(&png) else {
                return Ok(End::Failed(Failure::new(
                    exit::FAILED,
                    "Tether sent a screenshot that is not a PNG.",
                )));
            };
            drawn.png = png;
            drawn.size = Some(size);
            drawn.image(screen)?;
        }
        drawn.status(screen, device, rate.value)?;
    }
}

/// The PNG in the `screenshot` tool's result.
fn png_of(result: Value) -> Result<Vec<u8>, End> {
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(End::Tool(result));
    }
    result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|block| block.get("type").and_then(Value::as_str) == Some("image"))
        .and_then(|block| block.get("data").and_then(Value::as_str))
        .and_then(|data| base64::engine::general_purpose::STANDARD.decode(data).ok())
        .ok_or_else(|| {
            End::Failed(Failure::new(
                exit::FAILED,
                "Tether sent a screenshot without an image.",
            ))
        })
}

/// Frames from Tether, each fetched by a thread that owns the connection.
struct Fetched {
    ask: Sender<()>,
    got: Receiver<Result<Vec<u8>, End>>,
}

impl Fetched {
    /// `wake` is written to when a frame arrives.
    fn start(
        mut session: Session,
        arguments: Map<String, Value>,
        mut wake: impl Write + Send + 'static,
    ) -> Self {
        let (ask, asked) = channel::<()>();
        let (give, got) = channel();
        // Not joined: it ends when `ask` is dropped, or with the process in the middle of a call.
        std::thread::spawn(move || {
            for () in asked {
                let frame = session
                    .call(TOOL, arguments.clone())
                    .map_err(End::Failed)
                    .and_then(png_of);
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
    fn request(&mut self) {
        // A thread that is gone is reported by `take`.
        let _ = self.ask.send(());
    }

    fn take(&mut self) -> Option<Result<Vec<u8>, End>> {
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

/// Whether this terminal shows images; the exit status when it does not.
fn check_terminal() -> Result<(), i32> {
    let mut terminal = tty::Terminal::open().map_err(|error| {
        eprintln!("tether: watch needs a terminal: {error}.");
        exit::FAILED
    })?;
    let answer = terminal.detect();
    // A terminal that does not know the query may have printed some of it: clear the line.
    if !matches!(answer, Ok(Answer::Supported)) {
        let _ = terminal.write(b"\r\x1b[K");
    }
    // Out of raw mode before anything is printed.
    drop(terminal);
    let why = match answer? {
        Answer::Supported => return Ok(()),
        Answer::Unsupported => "this terminal does not show Kitty graphics",
        Answer::Unanswered => "this terminal did not answer the Kitty graphics query",
    };
    eprintln!("tether: {why}; watch needs the Kitty graphics protocol (--force skips this check).");
    Err(exit::FAILED)
}

/// Runs `tether watch` and returns the exit status.
pub fn run(request: &Request, mut options: Options, device: Option<&str>) -> i32 {
    if !io::stdout().is_terminal() {
        eprintln!("tether: watch needs a terminal: standard output is not one.");
        return exit::FAILED;
    }
    if !request.force
        && let Err(code) = check_terminal()
    {
        return code;
    }
    // The protocol trace would be printed over the picture.
    options.verbose &= !io::stderr().is_terminal();
    let session = match Session::open(&options) {
        Ok(session) => session,
        Err(failure) => return crate::fail(&failure),
    };
    let tool = match session.require(TOOL) {
        Ok(tool) => tool,
        Err(failure) => return crate::fail(&failure),
    };
    let mut arguments = Map::new();
    arguments.insert("format".into(), json!("png"));
    if request.native {
        arguments.insert("resolution".into(), json!("native"));
    }
    if let Some(device) = device
        && has_property(tool, "device")
    {
        arguments.insert("device".into(), json!(device));
    }

    let end = tty::Terminal::open()
        .and_then(|mut terminal| {
            let mut frames = Fetched::start(session, arguments, terminal.waker()?);
            let interval = Duration::from_secs(1) / request.fps.clamp(1, MAXIMUM_FPS);
            Ok(view(&mut terminal, &mut frames, interval, device))
        })
        .unwrap_or_else(|error| {
            End::Failed(Failure::new(
                exit::FAILED,
                format!("watch needs a terminal: {error}."),
            ))
        });
    // The terminal is as it was; only an error is left to say.
    match end {
        End::Stopped(code) => code,
        End::Failed(failure) => crate::fail(&failure),
        End::Tool(result) => render::show(
            &result,
            &render::Output {
                tool: TOOL,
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
        frames: VecDeque<Result<Vec<u8>, End>>,
        asked: usize,
    }

    impl FakeFrames {
        fn new(frames: Vec<Result<Vec<u8>, End>>) -> Self {
            Self {
                frames: frames.into(),
                asked: 0,
            }
        }
    }

    impl Frames for FakeFrames {
        fn request(&mut self) {
            self.asked += 1;
        }
        fn take(&mut self) -> Option<Result<Vec<u8>, End>> {
            Some(
                self.frames
                    .pop_front()
                    .unwrap_or(Err(End::Stopped(exit::OK))),
            )
        }
    }

    fn watch(screen: &mut FakeScreen, frames: Vec<Result<Vec<u8>, End>>) -> (End, usize) {
        let mut frames = FakeFrames::new(frames);
        let end = view(screen, &mut frames, Duration::ZERO, Some("Test iPhone"));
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
            fn request(&mut self) {
                panic!("on purpose");
            }
            fn take(&mut self) -> Option<Result<Vec<u8>, End>> {
                None
            }
        }
        let mut screen = FakeScreen::new(&[]);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            view(&mut screen, &mut Panics, Duration::ZERO, None);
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
        view(&mut screen, &mut frames, Duration::from_secs(3600), None);
        // One frame asked for; then the wait is what is left of the hour.
        assert_eq!(frames.asked, 1);
        assert!(screen.1[1] > Duration::from_secs(3500), "{:?}", screen.1);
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
}
