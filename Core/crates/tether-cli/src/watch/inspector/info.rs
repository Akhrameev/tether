//! The Info tab: what the Mac's Info tab says about the device (its model, system, connection,
//! identifier and state), and how the mirror in this terminal is running. It makes no calls of
//! its own: the device list the sidebar keeps and what comes with each frame say it all. Control-R
//! asks for the device list again.
//!
//! The identifier can be copied with `c`, which hands it to the terminal's clipboard (OSC 52):
//! the terminal, not this process, decides whether to put it on the Mac's clipboard, and many ask
//! first or are set to refuse.

use super::super::input::Key;
use super::{Answer, Context, Effects, Tab, dim, heading, labelled, middle};

/// The width of the label column.
const LABEL: usize = 12;

#[derive(Default)]
pub struct Info {
    scroll: usize,
}

/// The device's identifier, under the Mac's name for it.
fn identifier<'a>(context: &'a Context) -> Option<(&'static str, &'a str)> {
    let row = context.row?;
    let label = match (row.platform.as_str(), row.kind.as_str()) {
        ("android", "emulator") => "AVD Name",
        ("android", _) => "ADB Serial",
        _ => "UDID",
    };
    Some((label, row.id.as_str()))
}

/// What the Mac calls the way the device is reached.
fn connection(context: &Context) -> Option<&'static str> {
    let kind = context
        .row
        .map(|row| row.kind.as_str())
        .or(context.meta.device.kind.as_deref())?;
    Some(match kind {
        "simulator" => "Simulator",
        "emulator" => "Emulator",
        // USB or Wi-Fi: the list does not say which.
        "physical" => "Real device",
        _ => return None,
    })
}

/// "iOS 26.1", or the OS alone.
fn system(context: &Context) -> Option<String> {
    let platform = context.platform()?;
    let platform = if platform == "android" {
        "Android"
    } else {
        platform
    };
    let os = context.row.map(|row| row.os.as_str()).unwrap_or_default();
    Some(if os.is_empty() || os.starts_with(platform) {
        if os.is_empty() {
            platform.to_owned()
        } else {
            os.to_owned()
        }
    } else {
        format!("{platform} {os}")
    })
}

fn state(context: &Context) -> Option<String> {
    let row = context.row?;
    let state = match row.state.as_str() {
        "booted" => "Booted",
        "booting" => "Booting",
        "shutdown" => "Shut down",
        "shuttingDown" => "Shutting down",
        "unavailable" => "Unavailable",
        other => other,
    };
    Some(match &row.reason {
        Some(reason) => format!("{state}: {reason}"),
        None => state.to_owned(),
    })
}

impl Info {
    /// The label and value of every line, a `None` label for a section's title and an empty
    /// one for a gap.
    fn rows(context: &Context) -> Vec<(Option<&'static str>, String)> {
        let mut rows = vec![(None, "Device".to_owned())];
        let mut add = |label: &'static str, value: Option<String>| {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                rows.push((Some(label), value));
            }
        };
        add("Name", Some(context.name()));
        add("Model", context.meta.device.model.clone());
        add("System", system(context));
        if let Some((width, height)) = context.meta.points {
            let unit = if context.is_android() { "dp" } else { "pt" };
            add("Screen", Some(format!("{width:.0} × {height:.0} {unit}")));
        }
        add("Connection", connection(context).map(str::to_owned));
        if let Some((label, id)) = identifier(context) {
            add(label, Some(id.to_owned()));
        }
        add("State", state(context));
        rows.push((Some(""), String::new()));
        rows.push((None, "Mirror".to_owned()));
        let mirror = context.mirror;
        let mut add = |label: &'static str, value: String| rows.push((Some(label), value));
        let asked = if mirror.native {
            "every device pixel".to_owned()
        } else {
            match mirror.edge {
                Some(edge) => format!("at most {edge} px on the long side"),
                None => "one pixel per point".to_owned(),
            }
        };
        add("Asked for", asked);
        add(
            "Image",
            mirror
                .image
                .map(|(width, height)| format!("{width} × {height} px"))
                .unwrap_or_else(|| "none yet".into()),
        );
        let rate = match (mirror.running, mirror.rate) {
            (false, _) => "stopped".to_owned(),
            (true, Some(rate)) => format!("{rate:.1} fps (at most {})", mirror.fps),
            (true, None) => format!("measuring (at most {} fps)", mirror.fps),
        };
        add("Rate", rate);
        add(
            "Transport",
            if mirror.files {
                "files the terminal reads".to_owned()
            } else {
                "direct, through the terminal's input".to_owned()
            },
        );
        rows
    }
}

impl Tab for Info {
    fn title(&self) -> &'static str {
        "Info"
    }

    fn short(&self) -> &'static str {
        "Info"
    }

    fn unavailable(&self, _: &Context) -> Option<String> {
        None
    }

    fn reset(&mut self) {
        self.scroll = 0;
    }

    fn due(&mut self, _: &Context, _: &mut Effects) {}

    fn answer(&mut self, _: u32, _: Answer, _: &Context, _: &mut Effects) {}

    fn key(&mut self, key: Key, context: &Context, effects: &mut Effects) -> bool {
        match key {
            Key::Char('c') => match identifier(context) {
                Some((label, id)) => {
                    effects.copy = Some((id.to_owned(), label.to_owned()));
                }
                None => effects.say("The device list has not come yet: nothing to copy."),
            },
            Key::Control('r') => {
                effects.devices = true;
                effects.say("Asking for the device list again.");
            }
            Key::Up | Key::Char('k') => self.scroll = self.scroll.saturating_sub(1),
            Key::Down | Key::Char('j') => self.scroll += 1,
            _ => return false,
        }
        true
    }

    fn scroll(&mut self, by: isize) {
        self.scroll = self.scroll.saturating_add_signed(by);
    }

    fn draw(&mut self, width: usize, rows: usize, _: bool, context: &Context) -> Vec<String> {
        let all = Self::rows(context);
        self.scroll = self.scroll.min(all.len().saturating_sub(rows));
        all.into_iter()
            .skip(self.scroll)
            .map(|(label, value)| match label {
                None => heading(&value, width),
                Some("") => " ".repeat(width),
                Some(label) => {
                    let room = width.saturating_sub(LABEL);
                    let value = if label == "UDID" || label == "ADB Serial" {
                        middle(&value, room)
                    } else {
                        value
                    };
                    labelled(label, &value, LABEL, width)
                }
            })
            .chain(std::iter::once(dim(
                " c copies the identifier (OSC 52)",
                width,
            )))
            .take(rows)
            .collect()
    }

    fn hint(&self, _: &Context) -> String {
        "c copy identifier · ^R refresh".into()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::context;
    use super::super::{Mirror, strip};
    use super::*;
    use crate::watch::Meta;
    use crate::watch::frame::Device;
    use crate::watch::sidebar::Row;

    fn row(platform: &str, kind: &str, state: &str) -> Row {
        Row {
            id: "00000000-0000-0000-0000-00000000A001".into(),
            name: "Test iPhone".into(),
            kind: kind.into(),
            platform: platform.into(),
            os: "26.1".into(),
            state: state.into(),
            reason: None,
        }
    }

    fn plain(lines: &[String]) -> Vec<String> {
        lines
            .iter()
            .map(|line| strip(line).trim_end().to_owned())
            .collect()
    }

    #[test]
    fn it_says_what_the_device_is_and_how_the_mirror_runs() {
        let row = row("iOS", "simulator", "booted");
        let meta = Meta {
            points: Some((402.0, 874.0)),
            device: Device {
                platform: Some("iOS".into()),
                kind: Some("simulator".into()),
                model: Some("iPhone 17 Pro".into()),
            },
        };
        let mirror = Mirror {
            fps: 30,
            edge: Some(1600),
            native: false,
            image: Some((736, 1600)),
            rate: Some(29.5),
            files: true,
            running: true,
        };
        let tools = Vec::new();
        let context = context(Some(&row), &meta, &mirror, &tools);
        let mut info = Info::default();
        let lines = plain(&info.draw(44, 30, false, &context));
        assert_eq!(
            lines,
            [
                " Device",
                " Name       Test iPhone",
                " Model      iPhone 17 Pro",
                " System     iOS 26.1",
                " Screen     402 × 874 pt",
                " Connection Simulator",
                " UDID       00000000-0000-0…000-00000000A001",
                " State      Booted",
                "",
                " Mirror",
                " Asked for  at most 1600 px on the long side",
                " Image      736 × 1600 px",
                " Rate       29.5 fps (at most 30)",
                " Transport  files the terminal reads",
                " c copies the identifier (OSC 52)",
            ]
        );
        for line in info.draw(44, 30, false, &context) {
            assert_eq!(strip(&line).chars().count(), 44, "{line:?}");
        }
        // c hands the identifier to the terminal; ^R asks for the list.
        let mut effects = Effects::default();
        assert!(info.key(Key::Char('c'), &context, &mut effects));
        assert_eq!(
            effects.copy,
            Some(("00000000-0000-0000-0000-00000000A001".into(), "UDID".into()))
        );
        assert!(info.key(Key::Control('r'), &context, &mut effects));
        assert!(effects.devices);
        assert!(!info.key(Key::Char('x'), &context, &mut effects));
    }

    #[test]
    fn android_and_real_devices_get_their_names_and_an_unknown_one_what_is_known() {
        let meta = Meta::default();
        let mirror = Mirror::default();
        let tools = Vec::new();
        let emulator = row("android", "emulator", "shutdown");
        let lines = plain(&Info::default().draw(
            60,
            30,
            false,
            &context(Some(&emulator), &meta, &mirror, &tools),
        ));
        assert!(
            lines.contains(&" System     Android 26.1".to_owned()),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|line| line.starts_with(" AVD Name")),
            "{lines:?}"
        );
        assert!(lines.contains(&" State      Shut down".to_owned()));
        assert!(lines.contains(&" Rate       stopped".to_owned()));
        let mut phone = row("android", "physical", "unavailable");
        phone.reason = Some("not authorized".into());
        let lines = plain(&Info::default().draw(
            60,
            30,
            false,
            &context(Some(&phone), &meta, &mirror, &tools),
        ));
        assert!(lines.iter().any(|line| line.starts_with(" ADB Serial")));
        assert!(lines.contains(&" Connection Real device".to_owned()));
        assert!(lines.contains(&" State      Unavailable: not authorized".to_owned()));
        // Before the list comes: the name asked for, and nothing to copy.
        let mut bare = context(None, &meta, &mirror, &tools);
        bare.device = Some("Test iPhone");
        let lines = plain(&Info::default().draw(60, 30, false, &bare));
        assert_eq!(&lines[..2], [" Device", " Name       Test iPhone"]);
        let mut effects = Effects::default();
        Info::default().key(Key::Char('c'), &bare, &mut effects);
        assert!(effects.copy.is_none() && effects.say.is_some());
    }
}
