//! The inspector's tool calls, over a connection of their own: the third one `tether watch`
//! opens, after the frames' and the controls'. A tab's call can be slow (a log read on a busy
//! device, the app list of a real iPhone), and on this connection it waits behind other tab calls
//! only, never in front of a tap, which goes over the controls' connection, nor in front of a
//! frame. The calls are ordinary tool calls: Tether logs them and asks about them as it asks
//! about any other.
//!
//! Calls run one at a time, in order. A read waiting in the queue is replaced by a newer one of
//! the same tab and kind, so a tab that asks again while Tether is busy does not pile reads up,
//! and reads made for a device that is no longer watched are dropped before they are sent.
//! Actions (launch, uninstall) are never dropped: they name their device and still go to it.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use serde_json::{Map, Value, json};
use tether_core::terminal::{Question, Reply as Answered};

use crate::render::{DECLINED_PREFIX, NOBODY_HERE_PREFIX};
use crate::session::{Failure, Session, has_property};
use crate::terminal::Asker;

use super::super::control::ViewAsker;

/// The most calls waiting behind the one that runs.
const MOST_WAITING: usize = 32;
/// The most seconds `read_logs` reaches back.
const LONGEST_WINDOW: u64 = 86_400;

/// One call a tab asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// The tab that asked, by its place in the inspector; set by the inspector.
    pub tab: usize,
    /// What the tab calls this kind of call, to tell its answers apart.
    pub tag: u32,
    /// Which device the inspector was following when it was asked; set by the inspector.
    pub epoch: u64,
    pub tool: &'static str,
    pub arguments: Map<String, Value>,
    /// The device to name, when the tool takes one; set by the inspector.
    pub device: Option<String>,
    /// Only reads what is there: may be merged with a newer one or dropped with its device.
    pub read: bool,
    /// For a tool that reads a time window: `last_seconds` is set when the call is sent, to reach
    /// back to this moment, and this many seconds further.
    pub since: Option<(Instant, u64)>,
}

impl Ask {
    /// A call that only reads.
    pub fn read(tag: u32, tool: &'static str, arguments: Map<String, Value>) -> Self {
        Self {
            tab: 0,
            tag,
            epoch: 0,
            tool,
            arguments,
            device: None,
            read: true,
            since: None,
        }
    }

    /// A call that changes something on the device.
    pub fn act(tag: u32, tool: &'static str, arguments: Map<String, Value>) -> Self {
        Self {
            read: false,
            ..Self::read(tag, tool, arguments)
        }
    }

    fn same_read(&self, other: &Ask) -> bool {
        self.read
            && other.read
            && self.tab == other.tab
            && self.tag == other.tag
            && self.epoch == other.epoch
    }
}

/// How a call ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The tool's result, which is not an error.
    Done(Value),
    /// What went wrong, in a line.
    Failed(String),
    /// The person declined it.
    Declined,
    /// This Tether does not offer the tool.
    Missing(&'static str),
}

/// A call's answer, for the tab that asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub tab: usize,
    pub tag: u32,
    pub epoch: u64,
    pub read: bool,
    pub tool: &'static str,
    /// When the call was sent.
    pub sent: Instant,
    pub answer: Answer,
}

/// What the calls' thread tells the view.
#[derive(Debug)]
pub enum Back {
    Reply(Reply),
    /// Tether asks the person about a call; the answer goes back on the sender.
    Question(Question, Sender<Option<Answered>>),
    /// The same about a build, which has a connection of its own to ask on.
    BuildQuestion(Question, Sender<Option<Answered>>),
}

/// Where the inspector's calls go.
pub trait TabCalls {
    /// Queues `ask`; `false` when too many wait.
    fn send(&mut self, ask: Ask) -> bool;
    /// What the thread has to say, if anything.
    fn take(&mut self) -> Option<Back>;
    /// Drops the reads still waiting: their device is no longer watched.
    fn drop_reads(&mut self);
    /// Stops the call that runs for minutes; `false` when this connection cannot.
    fn cancel(&mut self) -> bool {
        true
    }
}

/// What makes the calls: a connection, or a fake in tests.
pub trait Caller {
    /// The tool's description, when this Tether offers it.
    fn offers(&self, tool: &str) -> Option<&Value>;
    fn call(&mut self, tool: &str, arguments: Map<String, Value>) -> Result<Value, Failure>;
}

impl Caller for Session {
    fn offers(&self, tool: &str) -> Option<&Value> {
        self.tool(tool)
    }

    fn call(&mut self, tool: &str, arguments: Map<String, Value>) -> Result<Value, Failure> {
        self.call_quietly(tool, arguments)
    }
}

#[derive(Debug, Default)]
struct Queue {
    asks: VecDeque<Ask>,
    closed: bool,
}

impl Queue {
    fn push(&mut self, ask: Ask) -> bool {
        if let Some(waiting) = self.asks.iter_mut().find(|waiting| waiting.same_read(&ask)) {
            *waiting = ask;
            return true;
        }
        if self.asks.len() >= MOST_WAITING {
            return false;
        }
        self.asks.push_back(ask);
        true
    }

    fn drop_reads(&mut self) {
        self.asks.retain(|ask| !ask.read);
    }
}

type Shared = Arc<(Mutex<Queue>, Condvar)>;

/// The inspector's calls, made by a thread that owns the connection.
pub struct Fetcher {
    shared: Shared,
    backs: Receiver<Back>,
}

impl Fetcher {
    /// Starts the thread. `connect` opens the connection, with the asker to give it, when the
    /// first call is made. `wake` and `wake_to_ask` are written to for each answer and question.
    pub fn start<C: Caller + 'static>(
        connect: impl FnOnce(Box<dyn Asker>) -> Result<C, Failure> + Send + 'static,
        wake: impl Write + Send + 'static,
        wake_to_ask: impl Write + Send + 'static,
    ) -> Self {
        let shared: Shared = Arc::default();
        let (tell, backs) = channel();
        let asker: Box<dyn Asker> = Box::new(ViewAsker {
            notices: tell.clone(),
            wake: wake_to_ask,
            wrap: Back::Question,
        });
        let queue = shared.clone();
        // Not joined: it ends when the view closes the queue, or with the process mid-call.
        std::thread::spawn(move || {
            let mut connect = Some((connect, asker));
            let mut caller: Result<Option<C>, String> = Ok(None);
            let mut wake = wake;
            while let Some(ask) = next(&queue) {
                if let (Ok(None), Some((connect, asker))) = (&caller, connect.take()) {
                    caller = connect(asker).map(Some).map_err(|failure| failure.message);
                }
                let sent = Instant::now();
                let answer = match &mut caller {
                    Ok(Some(caller)) => run(caller, &ask, sent),
                    Ok(None) => Answer::Failed("Not connected.".into()),
                    Err(message) => Answer::Failed(format!("Could not connect: {message}")),
                };
                let reply = Reply {
                    tab: ask.tab,
                    tag: ask.tag,
                    epoch: ask.epoch,
                    read: ask.read,
                    tool: ask.tool,
                    sent,
                    answer,
                };
                if tell.send(Back::Reply(reply)).is_err() {
                    break;
                }
                let _ = wake.write(&[0]);
            }
        });
        Self { shared, backs }
    }
}

/// The next call, waiting for one; `None` once the view is gone.
fn next(shared: &Shared) -> Option<Ask> {
    let (queue, ready) = &**shared;
    let mut queue = queue.lock().ok()?;
    loop {
        if queue.closed {
            return None;
        }
        if let Some(ask) = queue.asks.pop_front() {
            return Some(ask);
        }
        queue = ready.wait(queue).ok()?;
    }
}

/// The arguments `ask` is sent with at `now`: its own, the device when the tool takes one, and
/// the time window when it reads one.
pub fn arguments(ask: &Ask, tool: &Value, now: Instant) -> Map<String, Value> {
    let mut arguments = ask.arguments.clone();
    if let Some(device) = &ask.device
        && has_property(tool, "device")
        && !arguments.contains_key("device")
    {
        arguments.insert("device".into(), json!(device));
    }
    if let Some((since, more)) = ask.since {
        let elapsed = now.saturating_duration_since(since);
        let seconds = elapsed.as_secs() + u64::from(elapsed.subsec_nanos() > 0) + more;
        arguments.insert(
            "last_seconds".into(),
            json!(seconds.clamp(1, LONGEST_WINDOW)),
        );
    }
    arguments
}

pub(super) fn run(caller: &mut dyn Caller, ask: &Ask, now: Instant) -> Answer {
    let Some(tool) = caller.offers(ask.tool) else {
        return Answer::Missing(ask.tool);
    };
    let arguments = arguments(ask, tool, now);
    answer(caller.call(ask.tool, arguments))
}

/// As [`run`], but a failure keeps all of its text, not only the line that fits the status row: a
/// build's says which lines failed and where its log is.
pub(super) fn run_whole(caller: &mut dyn Caller, ask: &Ask, now: Instant) -> Answer {
    let Some(tool) = caller.offers(ask.tool) else {
        return Answer::Missing(ask.tool);
    };
    let arguments = arguments(ask, tool, now);
    let result = caller.call(ask.tool, arguments);
    let whole = result.as_ref().ok().map(all_text);
    match (answer(result), whole) {
        (Answer::Failed(first), Some(whole)) if whole.starts_with(&first) => Answer::Failed(whole),
        (answer, _) => answer,
    }
}

/// What a tool's result comes to.
pub fn answer(result: Result<Value, Failure>) -> Answer {
    let result = match result {
        Ok(result) => result,
        Err(failure) => return Answer::Failed(failure.message),
    };
    if result.get("isError").and_then(Value::as_bool) != Some(true) {
        return Answer::Done(result);
    }
    let text = first_line(&result).unwrap_or_else(|| "It failed.".into());
    if text.starts_with(DECLINED_PREFIX) {
        Answer::Declined
    } else if text.starts_with(NOBODY_HERE_PREFIX) {
        Answer::Failed("Nobody was here to approve it.".into())
    } else {
        Answer::Failed(text)
    }
}

/// Every text of a result, one after another.
pub fn all_text(result: &Value) -> String {
    result
        .get("content")
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// The first line of a result's text.
pub fn first_line(result: &Value) -> Option<String> {
    all_text(result).lines().next().map(str::to_owned)
}

impl TabCalls for Fetcher {
    fn send(&mut self, ask: Ask) -> bool {
        let (queue, ready) = &*self.shared;
        let Ok(mut queue) = queue.lock() else {
            return false;
        };
        let sent = queue.push(ask);
        ready.notify_one();
        sent
    }

    fn take(&mut self) -> Option<Back> {
        self.backs.try_recv().ok()
    }

    fn drop_reads(&mut self) {
        if let Ok(mut queue) = self.shared.0.lock() {
            queue.drop_reads();
        }
    }
}

impl Drop for Fetcher {
    fn drop(&mut self) {
        let (queue, ready) = &*self.shared;
        if let Ok(mut queue) = queue.lock() {
            queue.closed = true;
            queue.asks.clear();
        }
        ready.notify_one();
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::time::Duration;

    pub fn text(text: &str, error: bool) -> Value {
        json!({"isError": error, "content": [{"type": "text", "text": text}]})
    }

    fn ask(tab: usize, tag: u32, epoch: u64, read: bool) -> Ask {
        let mut ask = if read {
            Ask::read(tag, "list_apps", Map::new())
        } else {
            Ask::act(tag, "launch_app", Map::new())
        };
        ask.tab = tab;
        ask.epoch = epoch;
        ask
    }

    #[test]
    fn a_waiting_read_is_replaced_by_a_newer_one_and_reads_go_with_their_device() {
        let mut queue = Queue::default();
        let mut first = ask(1, 0, 0, true);
        first.arguments.insert("n".into(), json!(1));
        assert!(queue.push(first));
        assert!(queue.push(ask(1, 7, 0, false)));
        let mut again = ask(1, 0, 0, true);
        again.arguments.insert("n".into(), json!(2));
        assert!(queue.push(again));
        // Another tab, or another kind of read: a call of its own.
        assert!(queue.push(ask(2, 0, 0, true)));
        assert!(queue.push(ask(1, 1, 0, true)));
        assert_eq!(queue.asks.len(), 4);
        assert_eq!(queue.asks[0].arguments["n"], json!(2));
        // Another device: the reads go, the action stays.
        queue.drop_reads();
        assert_eq!(queue.asks.len(), 1);
        assert!(!queue.asks[0].read);
        // Actions never merge, and the queue stops growing.
        for _ in 1..MOST_WAITING {
            assert!(queue.push(ask(1, 7, 0, false)));
        }
        assert!(!queue.push(ask(1, 7, 0, false)));
    }

    #[test]
    fn the_device_and_the_time_window_are_set_when_the_call_is_sent() {
        let tool = json!({"name": "read_logs", "inputSchema": {"properties": {"device": {}}}});
        let start = Instant::now();
        let mut ask = Ask::read(0, "read_logs", Map::new());
        ask.device = Some("Test iPhone".into());
        ask.since = Some((start, 3));
        // Sent 10.2 s after the last read began: 11 s back, and 3 more.
        let arguments = arguments(&ask, &tool, start + Duration::from_millis(10_200));
        assert_eq!(arguments["device"], json!("Test iPhone"));
        assert_eq!(arguments["last_seconds"], json!(14));
        // At once: the overlap alone, never 0.
        assert_eq!(arguments_at(&ask, &tool, start)["last_seconds"], json!(3));
        ask.since = Some((start, 0));
        assert_eq!(arguments_at(&ask, &tool, start)["last_seconds"], json!(1));
        // A tool without a device argument is not given one.
        let bare = json!({"name": "list_apps", "inputSchema": {"properties": {}}});
        assert!(!arguments_at(&ask, &bare, start).contains_key("device"));
    }

    fn arguments_at(ask: &Ask, tool: &Value, now: Instant) -> Map<String, Value> {
        arguments(ask, tool, now)
    }

    #[test]
    fn results_become_answers() {
        assert_eq!(
            answer(Ok(text("Launched.", false))),
            Answer::Done(text("Launched.", false))
        );
        assert_eq!(
            answer(Ok(text(&format!("{DECLINED_PREFIX}uninstall."), true))),
            Answer::Declined
        );
        assert_eq!(
            answer(Ok(text(&format!("{NOBODY_HERE_PREFIX}approve it."), true))),
            Answer::Failed("Nobody was here to approve it.".into())
        );
        assert_eq!(
            answer(Ok(text("Not supported on Test Watch.\nMore.", true))),
            Answer::Failed("Not supported on Test Watch.".into())
        );
        assert_eq!(
            answer(Err(Failure::new(1, "Tether closed the connection."))),
            Answer::Failed("Tether closed the connection.".into())
        );
    }

    /// The calls a [`Script`] was asked to make, with their arguments.
    type Made = Arc<Mutex<Vec<(String, Map<String, Value>)>>>;

    /// Answers from a script, slowly when asked, and remembers what it was asked.
    struct Script {
        tools: Vec<Value>,
        calls: Made,
        delay: Duration,
    }

    impl Caller for Script {
        fn offers(&self, tool: &str) -> Option<&Value> {
            self.tools
                .iter()
                .find(|t| t.get("name").and_then(Value::as_str) == Some(tool))
        }
        fn call(&mut self, tool: &str, arguments: Map<String, Value>) -> Result<Value, Failure> {
            std::thread::sleep(self.delay);
            self.calls
                .lock()
                .unwrap()
                .push((tool.to_owned(), arguments));
            Ok(text(&format!("{tool} done"), false))
        }
    }

    fn wait_for(fetcher: &mut Fetcher, count: usize) -> Vec<Reply> {
        let mut replies = Vec::new();
        let until = Instant::now() + Duration::from_secs(5);
        while replies.len() < count && Instant::now() < until {
            match fetcher.take() {
                Some(Back::Reply(reply)) => replies.push(reply),
                Some(Back::Question(..) | Back::BuildQuestion(..)) => panic!("no questions here"),
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        replies
    }

    #[test]
    fn calls_run_in_order_and_a_missing_tool_is_said_not_sent() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let script = Script {
            tools: vec![json!({"name": "list_apps"}), json!({"name": "launch_app"})],
            calls: calls.clone(),
            delay: Duration::from_millis(20),
        };
        let mut fetcher = Fetcher::start(move |_| Ok(script), std::io::sink(), std::io::sink());
        assert!(fetcher.send(ask(1, 0, 0, true)));
        let mut logs = Ask::read(2, "read_logs", Map::new());
        logs.tab = 2;
        assert!(fetcher.send(logs));
        assert!(fetcher.send(ask(1, 7, 0, false)));
        let replies = wait_for(&mut fetcher, 3);
        assert_eq!(replies.len(), 3);
        assert_eq!(
            replies.iter().map(|reply| reply.tool).collect::<Vec<_>>(),
            ["list_apps", "read_logs", "launch_app"]
        );
        assert_eq!(replies[1].answer, Answer::Missing("read_logs"));
        assert!(matches!(replies[2].answer, Answer::Done(_)));
        let made: Vec<String> = calls.lock().unwrap().iter().map(|c| c.0.clone()).collect();
        assert_eq!(made, ["list_apps", "launch_app"]);
    }

    #[test]
    fn a_connection_that_fails_answers_every_call_with_why() {
        let mut fetcher = Fetcher::start(
            |_| Err::<Script, _>(Failure::new(3, "Tether is not running.")),
            std::io::sink(),
            std::io::sink(),
        );
        fetcher.send(ask(0, 0, 0, true));
        fetcher.send(ask(0, 1, 0, true));
        let replies = wait_for(&mut fetcher, 2);
        assert_eq!(replies.len(), 2);
        for reply in replies {
            assert_eq!(
                reply.answer,
                Answer::Failed("Could not connect: Tether is not running.".into())
            );
        }
    }
}
