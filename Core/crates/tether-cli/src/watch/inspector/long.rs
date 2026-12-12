//! The one call that runs for minutes, `build_and_run`, on a connection of its own, so that it
//! holds up no other call: each build opens one, and Stop hangs it up, at which Tether cancels
//! the build. Over `--url` there is no connection to hang up, and a build runs to its end.
//!
//! Every other call goes on to the connection the tabs share ([`super::Fetcher`]).

use std::io::{self, Write};
use std::net::Shutdown;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::session::{Failure, Options, Session};
use crate::terminal::Asker;

use super::super::control::ViewAsker;
use super::calls::{self, Answer, Ask, Back, Caller, Reply, TabCalls};

/// The tool that runs on a connection of its own.
pub const LONG: &str = "build_and_run";
/// How long a build may take before the view gives up on it.
const LONGEST: Duration = Duration::from_secs(4 * 60 * 60);
/// What a stopped build answers.
pub const STOPPED: &str = "Stopped.";

/// Closes a build's connection from another thread.
pub type HangUp = Box<dyn FnOnce() + Send>;
/// Opens a connection for one build, with what hangs it up where something can.
type Connected = Result<(Box<dyn Caller>, Option<HangUp>), Failure>;

/// The build under way, between the view and its thread.
#[derive(Default)]
struct Job {
    connected: bool,
    stopped: bool,
    done: bool,
    hang_up: Option<HangUp>,
}

fn lock(job: &Mutex<Job>) -> MutexGuard<'_, Job> {
    job.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A writer the build threads share: the view's waker.
struct Waker(Arc<Mutex<dyn Write + Send>>);

impl Clone for Waker {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Write for Waker {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self.0.lock() {
            Ok(mut to) => to.write(bytes),
            Err(_) => Err(io::Error::other("the view is gone")),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The tabs' connection, and beside it one for each build.
pub struct Lanes {
    ordinary: Box<dyn TabCalls>,
    connect: Arc<dyn Fn(Box<dyn Asker>) -> Connected + Send + Sync>,
    tell: Sender<Back>,
    backs: Receiver<Back>,
    wake: Waker,
    wake_to_ask: Waker,
    job: Option<Arc<Mutex<Job>>>,
}

impl Lanes {
    /// `connect` opens a build's connection; `wake` and `wake_to_ask` are written to for each
    /// answer and question.
    pub fn new(
        ordinary: Box<dyn TabCalls>,
        connect: impl Fn(Box<dyn Asker>) -> Connected + Send + Sync + 'static,
        wake: impl Write + Send + 'static,
        wake_to_ask: impl Write + Send + 'static,
    ) -> Self {
        let (tell, backs) = channel();
        Self {
            ordinary,
            connect: Arc::new(connect),
            tell,
            backs,
            wake: Waker(Arc::new(Mutex::new(wake))),
            wake_to_ask: Waker(Arc::new(Mutex::new(wake_to_ask))),
            job: None,
        }
    }

    /// A connection to Tether for a build, waiting as long as a build takes.
    pub fn session(options: Options) -> impl Fn(Box<dyn Asker>) -> Connected + Send + Sync {
        move |asker| {
            let mut session = Session::open_asking(&options, asker)?;
            session.timeout = LONGEST;
            let hang_up = session.hang_up_handle().map(|stream| {
                Box::new(move || {
                    let _ = stream.shutdown(Shutdown::Both);
                }) as HangUp
            });
            Ok((Box::new(session) as Box<dyn Caller>, hang_up))
        }
    }

    /// Starts `ask` on a thread and a connection of its own; `false` while one still runs.
    fn start(&mut self, ask: Ask) -> bool {
        if self.job.as_ref().is_some_and(|job| !lock(job).done) {
            return false;
        }
        let job: Arc<Mutex<Job>> = Arc::default();
        self.job = Some(job.clone());
        let connect = self.connect.clone();
        let tell = self.tell.clone();
        let mut wake = self.wake.clone();
        let asker: Box<dyn Asker> = Box::new(ViewAsker {
            notices: self.tell.clone(),
            wake: self.wake_to_ask.clone(),
            wrap: Back::BuildQuestion,
        });
        // Not joined: it ends with its call, or with the process.
        std::thread::spawn(move || {
            let mut sent = Instant::now();
            let answer = match connect(asker) {
                Err(failure) => Answer::Failed(format!("Could not connect: {}", failure.message)),
                Ok((mut caller, hang_up)) => {
                    let stopped = {
                        let mut job = lock(&job);
                        job.connected = true;
                        job.hang_up = hang_up;
                        job.stopped
                    };
                    sent = Instant::now();
                    if stopped {
                        Answer::Failed(STOPPED.into())
                    } else {
                        calls::run_whole(&mut *caller, &ask, sent)
                    }
                }
            };
            let answer = {
                let mut job = lock(&job);
                job.done = true;
                job.hang_up = None;
                match answer {
                    // It finished before the hang-up reached it.
                    Answer::Done(result) => Answer::Done(result),
                    _ if job.stopped => Answer::Failed(STOPPED.into()),
                    answer => answer,
                }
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
            if tell.send(Back::Reply(reply)).is_ok() {
                let _ = wake.write(&[0]);
            }
        });
        true
    }
}

impl TabCalls for Lanes {
    fn send(&mut self, ask: Ask) -> bool {
        if ask.tool == LONG {
            self.start(ask)
        } else {
            self.ordinary.send(ask)
        }
    }

    fn take(&mut self) -> Option<Back> {
        self.ordinary.take().or_else(|| self.backs.try_recv().ok())
    }

    fn drop_reads(&mut self) {
        self.ordinary.drop_reads();
    }

    fn cancel(&mut self) -> bool {
        let Some(job) = &self.job else { return true };
        let mut job = lock(job);
        if job.done {
            return true;
        }
        match job.hang_up.take() {
            Some(hang_up) => {
                job.stopped = true;
                hang_up();
                true
            }
            // Not connected yet: the call is never made.
            None if !job.connected => {
                job.stopped = true;
                true
            }
            None => job.stopped,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::super::calls::Fetcher;
    use super::super::calls::tests::text;
    use super::*;

    /// A caller whose build waits until it is let go or hung up.
    struct Fake {
        tool: Value,
        gate: Option<Receiver<bool>>,
    }

    impl Caller for Fake {
        fn offers(&self, _: &str) -> Option<&Value> {
            Some(&self.tool)
        }

        fn call(&mut self, tool: &str, _: Map<String, Value>) -> Result<Value, Failure> {
            match &self.gate {
                Some(gate) => match gate.recv() {
                    Ok(true) => Ok(text("Built Notes.", false)),
                    _ => Err(Failure::new(
                        3,
                        "Tether closed the connection (did it quit?).",
                    )),
                },
                None => Ok(text(tool, false)),
            }
        }
    }

    fn wait(lanes: &mut Lanes) -> Reply {
        for _ in 0..500 {
            if let Some(Back::Reply(reply)) = lanes.take() {
                return reply;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no reply");
    }

    /// Lanes over a tabs' connection that answers at once, and builds that wait on the gates
    /// handed out: `true` lets one finish, and hanging one up fails it.
    fn lanes(can_hang_up: bool) -> (Lanes, Receiver<Sender<bool>>) {
        let ordinary = Fetcher::start(
            |_| {
                Ok(Fake {
                    tool: json!({}),
                    gate: None,
                })
            },
            io::sink(),
            io::sink(),
        );
        let (hand_out, gates) = channel();
        let hand_out = Mutex::new(hand_out);
        let connect = move |_: Box<dyn Asker>| {
            let (open, gate) = channel();
            let hang = open.clone();
            let _ = hand_out.lock().map(|to| to.send(open));
            let hang_up = can_hang_up.then(|| {
                Box::new(move || {
                    let _ = hang.send(false);
                }) as HangUp
            });
            let caller = Fake {
                tool: json!({}),
                gate: Some(gate),
            };
            Ok((Box::new(caller) as Box<dyn Caller>, hang_up))
        };
        let lanes = Lanes::new(Box::new(ordinary), connect, io::sink(), io::sink());
        (lanes, gates)
    }

    #[test]
    fn a_running_build_holds_up_no_other_call_and_only_one_runs() {
        let (mut lanes, gates) = lanes(true);
        assert!(lanes.send(Ask::act(2, LONG, Map::new())));
        let gate = gates.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!lanes.send(Ask::act(2, LONG, Map::new())), "one at a time");
        assert!(lanes.send(Ask::read(1, "list_apps", Map::new())));
        let reply = wait(&mut lanes);
        assert_eq!(reply.tool, "list_apps", "answered while the build waits");
        gate.send(true).unwrap();
        let reply = wait(&mut lanes);
        assert_eq!(reply.tool, LONG);
        assert!(matches!(reply.answer, Answer::Done(_)));
        assert!(
            lanes.send(Ask::act(2, LONG, Map::new())),
            "and then another"
        );
    }

    #[test]
    fn a_failed_build_keeps_the_lines_that_say_why() {
        const TEXT: &str = "Build and run failed while building. The build failed with 1 error:\n\
            e: Notes.kt:12:5 Unresolved reference\nFull build log: /Users/someone/build.log";

        struct Broken(Value);

        impl Caller for Broken {
            fn offers(&self, _: &str) -> Option<&Value> {
                Some(&self.0)
            }

            fn call(&mut self, _: &str, _: Map<String, Value>) -> Result<Value, Failure> {
                Ok(text(TEXT, true))
            }
        }

        let ask = Ask::act(2, LONG, Map::new());
        let answer = calls::run_whole(&mut Broken(json!({})), &ask, Instant::now());
        assert_eq!(answer, Answer::Failed(TEXT.into()));
        let failure = super::super::build::parse_failure(TEXT);
        assert_eq!(failure.details, ["e: Notes.kt:12:5 Unresolved reference"]);
        assert_eq!(failure.log.as_deref(), Some("/Users/someone/build.log"));
    }

    #[test]
    fn stopping_a_build_hangs_up_and_says_stopped() {
        let (mut lanes, gates) = lanes(true);
        assert!(lanes.cancel(), "nothing runs");
        lanes.send(Ask::act(2, LONG, Map::new()));
        let _gate = gates.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(lanes.cancel());
        let reply = wait(&mut lanes);
        assert_eq!(reply.answer, Answer::Failed(STOPPED.into()));
    }

    #[test]
    fn a_connection_that_cannot_hang_up_says_so_once_connected() {
        let (mut lanes, gates) = lanes(false);
        lanes.send(Ask::act(2, LONG, Map::new()));
        let gate = gates.recv_timeout(Duration::from_secs(5)).unwrap();
        // Until the thread has the connection, stopping can still keep the call from being made.
        while !lanes.job.as_ref().is_some_and(|job| lock(job).connected) {
            std::thread::yield_now();
        }
        assert!(!lanes.cancel());
        gate.send(true).unwrap();
        assert!(matches!(wait(&mut lanes).answer, Answer::Done(_)));
    }
}
