//! `watch_frame`, the frames of a live view: the "unchanged" answer, the size limit, and the one
//! activity entry a run of frames makes, against the scripted host.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};
use tether_core::host::{ActivityOutcome, AgentActivity, AgentClient};
use tether_core::model::*;
use tether_core::testing::{FakeEvent, sample_devices};
use tether_core::tools::watch::{IDLE, WatchRuns};
use tether_core::tools::{Content, ToolFailure, ToolOutput, ToolSession};

/// The JSON line of a frame, and whether the image came with it.
fn frame(output: &ToolOutput) -> (Value, bool) {
    let line = output.joined_text();
    let image = output
        .content
        .iter()
        .any(|content| matches!(content, Content::Image { .. }));
    (serde_json::from_str(&line).expect("a JSON line"), image)
}

async fn watch(h: &Harness, arguments: Value) -> (Value, bool) {
    frame(&h.call("watch_frame", arguments).await.unwrap())
}

/// Every state each activity was published in, by id, in the order they started.
fn published(h: &Harness) -> Vec<(String, Vec<AgentActivity>)> {
    let mut runs: Vec<(String, Vec<AgentActivity>)> = Vec::new();
    for activity in h.feed.activities.lock().unwrap().iter() {
        match runs.iter_mut().find(|(id, _)| *id == activity.id) {
            Some((_, states)) => states.push(activity.clone()),
            None => runs.push((activity.id.clone(), vec![activity.clone()])),
        }
    }
    runs
}

/// The sample devices with a second booted iPhone.
fn with_second_phone(h: &Harness) {
    let mut devices = sample_devices("fake");
    let mut second = devices[0].clone();
    second.id = "FAKE-IPHONE-2".into();
    second.name = "Second iPhone".into();
    devices.push(second);
    h.backend.set_devices(devices);
}

#[tokio::test]
async fn a_frame_the_caller_has_comes_back_as_unchanged_without_the_image() {
    let h = Harness::new(vec![]);
    let (first, image) = watch(&h, json!({})).await;
    assert!(image);
    assert_eq!(first["unchanged"], json!(false));
    let token = first["frame"].as_str().unwrap().to_owned();
    assert_eq!(
        (first["width"].as_u64(), first["height"].as_u64()),
        (Some(402), Some(874))
    );

    let (same, image) = watch(&h, json!({"have": token})).await;
    assert!(!image);
    assert_eq!(same["unchanged"], json!(true));
    assert_eq!(same["frame"], json!(token));
    assert_eq!(same["width"], first["width"]);

    // The screen changes: the image comes again, under a new token.
    h.phone()
        .set_screen_image(b"\x89PNG another screen".to_vec());
    let (changed, image) = watch(&h, json!({"have": token})).await;
    assert!(image);
    assert_eq!(changed["unchanged"], json!(false));
    assert_ne!(changed["frame"], json!(token));

    // A token from nowhere is just a frame the caller does not have.
    let (_, image) = watch(&h, json!({"have": "not-a-token"})).await;
    assert!(image);
}

#[tokio::test]
async fn the_line_gives_the_screen_in_points_and_what_device_it_is() {
    let h = Harness::new(vec![]);
    // Scaled down to a third of its points, the screen is still 402 by 874 points.
    let (limited, _) = watch(&h, json!({"max_long_edge": 291})).await;
    assert_eq!(limited["height"].as_u64(), Some(291));
    assert_eq!(
        (
            limited["point_width"].as_f64(),
            limited["point_height"].as_f64()
        ),
        (Some(402.0), Some(874.0))
    );
    assert_eq!(limited["platform"], json!("iOS"));
    assert_eq!(limited["kind"], json!("simulator"));
    assert_eq!(limited["model"], json!("iPhone 17"));
    // An unchanged frame says the same, without the image.
    let token = limited["frame"].as_str().unwrap();
    let (same, image) = watch(&h, json!({"max_long_edge": 291, "have": token})).await;
    assert!(!image);
    assert_eq!(same["point_width"], limited["point_width"]);
    assert_eq!(same["model"], limited["model"]);
}

#[tokio::test]
async fn the_size_limit_reaches_the_screenshot() {
    let h = Harness::new(vec![]);
    let (limited, _) = watch(&h, json!({"max_long_edge": 437})).await;
    assert_eq!(
        (limited["width"].as_u64(), limited["height"].as_u64()),
        (Some(201), Some(437))
    );
    let (native, _) = watch(&h, json!({"resolution": "native", "max_long_edge": 1000})).await;
    assert_eq!(native["height"].as_u64(), Some(1000));
    let (unlimited, _) = watch(&h, json!({"resolution": "native"})).await;
    assert_eq!(unlimited["height"].as_u64(), Some(2622));

    let requests: Vec<ScreenshotRequest> = h
        .phone()
        .events()
        .into_iter()
        .filter_map(|event| match event {
            FakeEvent::Screenshot(request) => Some(request),
            _ => None,
        })
        .collect();
    assert_eq!(
        requests
            .iter()
            .map(|r| (r.resolution, r.max_long_edge, r.format))
            .collect::<Vec<_>>(),
        [
            (ImageResolution::Points, Some(437), ImageFormat::Png),
            (ImageResolution::Native, Some(1000), ImageFormat::Png),
            (ImageResolution::Native, None, ImageFormat::Png),
        ]
    );

    for bad in [json!({"max_long_edge": 2}), json!({"max_long_edge": 1.5})] {
        assert!(matches!(
            h.call("watch_frame", bad).await,
            Err(ToolFailure::Invalid(_))
        ));
    }
}

#[tokio::test(start_paused = true)]
async fn a_run_of_frames_is_one_entry_that_ends_when_they_stop() {
    let h = Harness::new(vec![]);
    for _ in 0..5 {
        watch(&h, json!({})).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let runs = published(&h);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let (_, states) = &runs[0];
    // Published once when it started; nothing for each frame.
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].outcome, ActivityOutcome::Running);
    assert_eq!(states[0].summary, "Watching the screen");
    assert_eq!(states[0].tool, "watch_frame");
    assert_eq!(states[0].device_id.as_deref(), Some("FAKE-IPHONE"));

    tokio::time::sleep(IDLE + Duration::from_secs(1)).await;
    let runs = published(&h);
    assert_eq!(runs.len(), 1);
    let finished = runs[0].1.last().unwrap();
    assert_eq!(finished.outcome, ActivityOutcome::Succeeded);
    assert_eq!(
        finished.summary,
        "Watched the screen for less than a second · 5 frames"
    );
    assert!(finished.finished_at.unwrap() >= finished.started_at);

    // Frames after the end start a new run.
    watch(&h, json!({})).await;
    assert_eq!(published(&h).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_screenshot_in_between_is_listed_on_its_own() {
    let h = Harness::new(vec![]);
    watch(&h, json!({})).await;
    h.call("screenshot", json!({})).await.unwrap();
    watch(&h, json!({})).await;
    let runs = published(&h);
    assert_eq!(runs.len(), 2, "{runs:?}");
    let shot = runs[1].1.last().unwrap();
    assert_eq!(shot.tool, "screenshot");
    assert_eq!(shot.summary, "Take screenshot");
    assert_eq!(shot.outcome, ActivityOutcome::Succeeded);
    // The run went on through it.
    assert_eq!(runs[0].1.len(), 1);
    assert_eq!(runs[0].1[0].outcome, ActivityOutcome::Running);
}

#[tokio::test(start_paused = true)]
async fn runs_on_two_devices_or_from_two_clients_stay_apart() {
    let h = Harness::new(vec![]);
    with_second_phone(&h);
    let other = ToolSession::new(h.host.clone(), AgentClient::new("Other Viewer"));
    let arguments = |device: &str| json!({"device": device}).as_object().unwrap().clone();
    for _ in 0..3 {
        h.session
            .call("watch_frame", &arguments("FAKE-IPHONE"))
            .await
            .unwrap();
        h.session
            .call("watch_frame", &arguments("FAKE-IPHONE-2"))
            .await
            .unwrap();
        other
            .call("watch_frame", &arguments("FAKE-IPHONE"))
            .await
            .unwrap();
    }
    let runs = published(&h);
    let started: Vec<(String, Option<String>)> = runs
        .iter()
        .map(|(_, states)| (states[0].client.name.clone(), states[0].device_id.clone()))
        .collect();
    assert_eq!(
        started,
        [
            ("Test Agent".to_owned(), Some("FAKE-IPHONE".to_owned())),
            ("Test Agent".to_owned(), Some("FAKE-IPHONE-2".to_owned())),
            ("Other Viewer".to_owned(), Some("FAKE-IPHONE".to_owned())),
        ]
    );

    // One client going away ends its own run only.
    drop(other);
    let runs = published(&h);
    assert_eq!(
        runs[2].1.last().unwrap().outcome,
        ActivityOutcome::Succeeded
    );
    assert!(runs[2].1.last().unwrap().summary.ends_with("· 3 frames"));
    assert_eq!(runs[0].1.last().unwrap().outcome, ActivityOutcome::Running);
    assert_eq!(runs[1].1.last().unwrap().outcome, ActivityOutcome::Running);

    // Closing the connection ends the rest at once.
    h.session.close().await;
    assert!(
        published(&h)
            .iter()
            .all(|(_, states)| states.last().unwrap().finished_at.is_some())
    );
}

#[tokio::test(start_paused = true)]
async fn a_frame_that_fails_ends_the_run_with_the_failure() {
    let h = Harness::new(vec![]);
    watch(&h, json!({})).await;
    h.phone().fail_screenshots(Some("The display went away."));
    let failure = h.call("watch_frame", json!({})).await.unwrap_err();
    assert_eq!(failure.to_string(), "The display went away.");
    let runs = published(&h);
    assert_eq!(runs.len(), 1);
    let ended = runs[0].1.last().unwrap();
    assert_eq!(
        ended.outcome,
        ActivityOutcome::Failed("The display went away.".into())
    );
    assert!(ended.summary.ends_with("· 2 frames"), "{}", ended.summary);

    // A failing first frame is still listed, as a run of one.
    let failed = h.call("watch_frame", json!({})).await;
    assert!(failed.is_err());
    let runs = published(&h);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].1.first().unwrap().outcome, ActivityOutcome::Running);
    assert!(matches!(
        runs[1].1.last().unwrap().outcome,
        ActivityOutcome::Failed(_)
    ));
}

#[tokio::test(start_paused = true)]
async fn a_run_does_not_end_while_a_slow_frame_is_being_taken() {
    let feed = Arc::new(Feed::default());
    let runs = WatchRuns::new(feed.clone());
    let client = AgentClient::new("Test Agent");
    let slow = runs.frame(&client, "FAKE-IPHONE");
    tokio::time::sleep(IDLE * 3).await;
    assert_eq!(feed.finished()[0].outcome, ActivityOutcome::Running);
    drop(slow);
    tokio::time::sleep(IDLE + Duration::from_secs(1)).await;
    let ended = &feed.finished()[0];
    assert_eq!(ended.outcome, ActivityOutcome::Succeeded);
    assert_eq!(ended.summary, "Watched the screen for 15 seconds · 1 frame");
}

#[tokio::test]
async fn watch_frame_cannot_run_inside_a_batch() {
    let h = Harness::new(vec![]);
    let failure = h
        .call("batch", json!({"steps": [{"tool": "watch_frame"}]}))
        .await
        .unwrap_err();
    assert!(
        failure.to_string().contains("cannot run inside a batch"),
        "{failure}"
    );
}
