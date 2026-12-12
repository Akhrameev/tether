//! `watch_frame`: one frame of a live view of the screen, for a viewer that shows a device's
//! screen to a person frame after frame (`tether watch`).
//!
//! It is `screenshot` made for being asked many times a second:
//!
//! - Each frame has a token. Given the token of the frame the caller already has (`have`), an
//!   unchanged screen is answered with a short line and no image.
//! - `max_long_edge` scales the image down where it is made, to no more than the viewer shows.
//! - A run of calls from one connection on one device is one entry in the activity list,
//!   "Watching the screen", published when the first frame is asked for and finished [`IDLE`]
//!   after the last one ends, or when the connection closes, with how long it lasted. The rule
//!   belongs to the tool, not to an argument: every call of this tool joins its run, and nothing
//!   else does. So a viewer cannot take a frame without the run being on the list, and a
//!   `screenshot` made in between is listed on its own as always.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, SystemTime};

use serde_json::json;
use tokio::time::Instant;

use super::args::Args;
use super::{Content, ToolFailure, ToolOutput};
use crate::device::DeviceSession;
use crate::host::{ActivityOutcome, AgentActivity, AgentClient, ServerObserver};
use crate::model::{ImageFormat, ImageResolution, ScreenshotRequest};

/// The smallest and largest `max_long_edge` taken, in pixels.
pub const MIN_LONG_EDGE: i64 = 16;
pub const MAX_LONG_EDGE: i64 = 16_384;

/// How long after its last frame a run ends. Longer than the slowest viewer waits between
/// frames (`tether watch --fps 1` asks every second), so one run is not cut in two.
pub const IDLE: Duration = Duration::from_secs(5);

/// What the activity list says while a run lasts.
pub const RUNNING_SUMMARY: &str = "Watching the screen";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchFrameCall {
    pub resolution: ImageResolution,
    pub max_long_edge: Option<u32>,
    /// The token of the frame the caller already has.
    pub have: Option<String>,
}

impl WatchFrameCall {
    pub fn parse(args: &Args) -> Result<Self, ToolFailure> {
        Ok(Self {
            resolution: if args.choice("resolution", &["points", "native"])? == Some("native") {
                ImageResolution::Native
            } else {
                ImageResolution::Points
            },
            max_long_edge: args
                .int("max_long_edge", MIN_LONG_EDGE, MAX_LONG_EDGE)?
                .map(|edge| edge as u32),
            have: args.non_empty("have")?,
        })
    }
}

/// The token of an encoded frame: the same pixels encode to the same bytes, and so to the same
/// token, for as long as the server runs.
pub fn token(data: &[u8]) -> String {
    let mut hasher = DefaultHasher::new();
    hasher.write_usize(data.len());
    hasher.write(data);
    format!("{:016x}", hasher.finish())
}

/// Takes the frame: a JSON line, with the PNG before it unless the caller already has this frame.
/// The line gives the frame's token (`frame`), whether the caller has it (`unchanged`), the
/// image's size in pixels (`width`, `height`), the screen's size in points as the image shows it
/// (`point_width`, `point_height`: what a viewer maps a click to before it taps), and the device's
/// `platform`, `kind` and `model`, from which a viewer draws the device around the screen.
pub async fn run(
    session: &dyn DeviceSession,
    call: &WatchFrameCall,
) -> Result<ToolOutput, ToolFailure> {
    let request =
        ScreenshotRequest::new(ImageFormat::Png, call.resolution).limited(call.max_long_edge);
    let shot = session.screenshot(request).await?;
    let frame = token(&shot.data);
    let unchanged = call.have.as_deref() == Some(frame.as_str());
    let device = session.device();
    let line = json!({
        "frame": frame,
        "unchanged": unchanged,
        "width": shot.image_width,
        "height": shot.image_height,
        "point_width": shot.point_size.width,
        "point_height": shot.point_size.height,
        "platform": device.platform.as_str(),
        "kind": device.kind.as_str(),
        "model": device.model_name,
    })
    .to_string();
    let mut content = Vec::with_capacity(2);
    if !unchanged {
        content.push(Content::Image {
            data: shot.data,
            mime_type: ImageFormat::Png.mime_type(),
        });
    }
    content.push(Content::Text(line));
    Ok(ToolOutput {
        content,
        summary: None,
        is_error: false,
    })
}

/// "4 seconds", "2 minutes", "1 hour 5 minutes".
pub fn describe_length(length: Duration) -> String {
    let plural = |count: u64, unit: &str| {
        if count == 1 {
            format!("1 {unit}")
        } else {
            format!("{count} {unit}s")
        }
    };
    let seconds = length.as_secs();
    match seconds {
        0 => "less than a second".into(),
        1..60 => plural(seconds, "second"),
        60..3600 => plural(seconds / 60, "minute"),
        _ if (seconds % 3600) / 60 == 0 => plural(seconds / 3600, "hour"),
        _ => format!(
            "{} {}",
            plural(seconds / 3600, "hour"),
            plural((seconds % 3600) / 60, "minute")
        ),
    }
}

/// The runs of `watch_frame` calls one connection is making, one per device. Dropping it ends
/// them all.
pub struct WatchRuns {
    shared: Arc<Shared>,
}

struct Shared {
    observer: Arc<dyn ServerObserver>,
    runs: Mutex<HashMap<String, Run>>,
}

struct Run {
    activity: AgentActivity,
    frames: u64,
    /// Calls that have started and not ended; a run never ends under one.
    in_flight: u32,
    started: Instant,
    /// When the last call ended, or the run started.
    last: Instant,
}

impl Shared {
    fn runs(&self) -> MutexGuard<'_, HashMap<String, Run>> {
        self.runs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Run {
    /// The finished entry: how long the run lasted and how many frames it took.
    fn finished(mut self, outcome: ActivityOutcome) -> AgentActivity {
        let length = self.last.duration_since(self.started);
        let frames = if self.frames == 1 {
            "1 frame".to_owned()
        } else {
            format!("{} frames", self.frames)
        };
        self.activity.summary = format!(
            "Watched the screen for {} · {frames}",
            describe_length(length)
        );
        self.activity.finished_at = Some(self.activity.started_at + length);
        self.activity.outcome = outcome;
        self.activity
    }
}

impl WatchRuns {
    pub fn new(observer: Arc<dyn ServerObserver>) -> Self {
        Self {
            shared: Arc::new(Shared {
                observer,
                runs: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// A frame is about to be taken for `client` on `device_id`: it joins the run on that device,
    /// or starts one, which is published before the frame is taken. End it with
    /// [`Frame::failed`], or drop it when the frame is done (or abandoned).
    pub fn frame(&self, client: &AgentClient, device_id: &str) -> Frame {
        let started = {
            let mut runs = self.shared.runs();
            match runs.get_mut(device_id) {
                Some(run) => {
                    run.in_flight += 1;
                    None
                }
                None => {
                    let now = SystemTime::now();
                    let activity = AgentActivity {
                        id: uuid::Uuid::new_v4().to_string(),
                        client: client.clone(),
                        tool: super::Tool::WatchFrame.name().to_owned(),
                        summary: RUNNING_SUMMARY.to_owned(),
                        device_id: Some(device_id.to_owned()),
                        started_at: now,
                        finished_at: None,
                        outcome: ActivityOutcome::Running,
                    };
                    runs.insert(
                        device_id.to_owned(),
                        Run {
                            activity: activity.clone(),
                            frames: 0,
                            in_flight: 1,
                            started: Instant::now(),
                            last: Instant::now(),
                        },
                    );
                    Some(activity)
                }
            }
        };
        if let Some(activity) = started {
            let id = activity.id.clone();
            self.shared.observer.activity(activity);
            end_when_idle(Arc::downgrade(&self.shared), device_id.to_owned(), id);
        }
        Frame {
            shared: self.shared.clone(),
            device_id: device_id.to_owned(),
            failed: None,
        }
    }

    /// Ends every run now, as when the connection closes.
    pub fn end_all(&self) {
        let ended: Vec<Run> = self.shared.runs().drain().map(|(_, run)| run).collect();
        for run in ended {
            self.shared
                .observer
                .activity(run.finished(ActivityOutcome::Succeeded));
        }
    }
}

impl Drop for WatchRuns {
    fn drop(&mut self) {
        self.end_all();
    }
}

/// Watches the run with `id` on `device_id` and finishes it [`IDLE`] after its last frame. Without
/// a Tokio runtime the run ends only with its connection.
fn end_when_idle(shared: Weak<Shared>, device_id: String, id: String) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    runtime.spawn(async move {
        loop {
            let wait = {
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                let mut runs = shared.runs();
                let Some(run) = runs.get(&device_id).filter(|run| run.activity.id == id) else {
                    return;
                };
                let idle = run.last.elapsed();
                if run.in_flight == 0 && idle >= IDLE {
                    let run = runs.remove(&device_id).expect("just looked up");
                    drop(runs);
                    shared
                        .observer
                        .activity(run.finished(ActivityOutcome::Succeeded));
                    return;
                }
                if run.in_flight == 0 {
                    IDLE - idle
                } else {
                    IDLE
                }
            };
            tokio::time::sleep(wait).await;
        }
    });
}

/// One `watch_frame` call in its run.
pub struct Frame {
    shared: Arc<Shared>,
    device_id: String,
    failed: Option<String>,
}

impl Frame {
    /// The frame could not be taken: the run ends with this failure.
    pub fn failed(mut self, message: String) {
        self.failed = Some(message);
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        let ended = {
            let mut runs = self.shared.runs();
            let Some(run) = runs.get_mut(&self.device_id) else {
                return;
            };
            run.in_flight = run.in_flight.saturating_sub(1);
            run.frames += 1;
            run.last = Instant::now();
            match self.failed.take() {
                Some(message) => runs
                    .remove(&self.device_id)
                    .map(|run| run.finished(ActivityOutcome::Failed(message))),
                None => None,
            }
        };
        if let Some(activity) = ended {
            self.shared.observer.activity(activity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_naturally() {
        assert_eq!(
            describe_length(Duration::from_millis(400)),
            "less than a second"
        );
        assert_eq!(describe_length(Duration::from_secs(1)), "1 second");
        assert_eq!(describe_length(Duration::from_secs(59)), "59 seconds");
        assert_eq!(describe_length(Duration::from_secs(61)), "1 minute");
        assert_eq!(describe_length(Duration::from_secs(150)), "2 minutes");
        assert_eq!(describe_length(Duration::from_secs(3600)), "1 hour");
        assert_eq!(
            describe_length(Duration::from_secs(7500)),
            "2 hours 5 minutes"
        );
    }

    #[test]
    fn tokens_follow_the_bytes() {
        assert_eq!(token(b"one"), token(b"one"));
        assert_ne!(token(b"one"), token(b"two"));
        assert_eq!(token(b"").len(), 16);
    }
}
