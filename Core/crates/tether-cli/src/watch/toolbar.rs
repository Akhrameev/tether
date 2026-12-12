//! The row of buttons above the device in `tether watch`: the device's name, the button that
//! shows the devices, then the actions of the Mac app's mirror toolbar and its "…" menu in the same
//! order, each with a key of its own. While the device records, its button is a red clock.
//! Only the buttons this device and this Tether can do are shown. A narrow terminal gets shorter
//! labels first, then loses buttons from the end, which still work by their keys; the status row
//! then says that `?` lists them.

use super::frame::{Device, Family};

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Android's Back.
    Back,
    Home,
    /// The app switcher (Android's Recents).
    Switcher,
    Screenshot,
    /// A quarter turn counter-clockwise; [`Action::RotateRight`] has only a key.
    Rotate,
    RotateRight,
    /// A foldable closed to its cover screen, or opened.
    Fold,
    Unfold,
    Lock,
    VolumeUp,
    VolumeDown,
    /// Starts a screen recording; [`Action::StopRecord`] is the same button while it records.
    Record,
    StopRecord,
    /// Siri, or Android's Assistant.
    Siri,
    /// An Android emulator's fingerprint sensor.
    Fingerprint,
    /// Shows or hides the sidebar of devices.
    Devices,
    /// Shows or hides the inspector.
    Inspector,
    /// Keys typed go to the device until it is turned off again.
    Keyboard,
    /// Lists every key in the status row.
    Keys,
}

/// A button: what it does, its key, and its label at full length and short.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Button {
    pub action: Action,
    pub key: char,
    pub label: &'static str,
    short: &'static str,
}

const fn button(action: Action, key: char, label: &'static str, short: &'static str) -> Button {
    Button {
        action,
        key,
        label,
        short,
    }
}

/// What the Record button shows while the device records, laid out at this width and replaced
/// by the time when drawn.
pub const CLOCK: &str = "REC 00:00";

/// The Record button's text after `seconds` of recording: "REC 01:05", "REC 1:02:03".
pub fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("REC {hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("REC {minutes:02}:{seconds:02}")
    }
}

/// The buttons for `device`, whose screen is `family`'s, in the Mac toolbar's order, after the one
/// for the devices. `has` says whether this Tether offers a tool; `recording` turns
/// Record into its clock; `inspector` adds the button that shows the inspector, last before `?`
/// as on the Mac. A device the frames say nothing about (an older Tether) gets what any simulator
/// has.
pub fn buttons(
    device: &Device,
    family: Family,
    has: &dyn Fn(&str) -> bool,
    recording: bool,
    inspector: bool,
) -> Vec<Button> {
    let android = device.is_android();
    let watch = device.is_watch();
    let press = has("press_button");
    let mut out = Vec::new();
    if has("list_devices") {
        out.push(button(Action::Devices, 'd', "Devices", "Devs"));
    }
    let mut add = |offered: bool, button: Button| {
        if offered {
            out.push(button);
        }
    };
    add(
        android && has("go_back"),
        button(Action::Back, 'b', "Back", "Back"),
    );
    add(press, button(Action::Home, 'h', "Home", "Home"));
    if android {
        add(press, button(Action::Switcher, 'a', "Recents", "Apps"));
    }
    add(
        has("save_screenshot"),
        button(Action::Screenshot, 's', "Screenshot", "Shot"),
    );
    add(
        has("start_recording") && has("stop_recording"),
        if recording {
            button(Action::StopRecord, 'r', CLOCK, CLOCK)
        } else {
            button(Action::Record, 'r', "Record", "Rec")
        },
    );
    // Real devices are turned by hand.
    add(
        !watch && device.may_turn() && has("rotate"),
        button(Action::Rotate, 'o', "Rotate", "Turn"),
    );
    if family.is_foldable() && has("set_device_setting") {
        out.push(if family.is_open() {
            button(Action::Fold, 'f', "Fold", "Fold")
        } else {
            button(Action::Unfold, 'f', "Unfold", "Open")
        });
    }
    let mut add = |offered: bool, button: Button| {
        if offered {
            out.push(button);
        }
    };
    if !android && !watch {
        add(press, button(Action::Switcher, 'a', "App Switcher", "Apps"));
    }
    add(
        press,
        button(
            Action::Lock,
            'l',
            if android { "Power" } else { "Lock" },
            "Lock",
        ),
    );
    add(
        press && !watch,
        button(Action::VolumeUp, '+', "Volume Up", "Vol+"),
    );
    add(
        press && !watch,
        button(Action::VolumeDown, '-', "Volume Down", "Vol−"),
    );
    add(
        press && !watch,
        if android {
            button(Action::Siri, 'i', "Assistant", "Asst")
        } else {
            button(Action::Siri, 'i', "Siri", "Siri")
        },
    );
    add(
        android && device.kind.as_deref() == Some("emulator") && has("system_action"),
        button(Action::Fingerprint, 't', "Fingerprint", "Touch"),
    );
    add(
        !watch && has("type_text") && has("press_key"),
        button(Action::Keyboard, 'k', "Keyboard", "Keys"),
    );
    if inspector {
        out.push(button(Action::Inspector, 'I', "Inspector", "Insp"));
    }
    out.push(button(Action::Keys, '?', "?", "?"));
    out
}

/// The action for a key typed while the keyboard is not captured, among `buttons` (shown or
/// not): each button's key, `O` for a turn to the right, `=` for Volume Up.
pub fn action_for(buttons: &[Button], key: char) -> Option<Action> {
    let key = match key {
        '=' => '+',
        other => other,
    };
    if key == 'O' {
        return buttons
            .iter()
            .any(|button| button.action == Action::Rotate)
            .then_some(Action::RotateRight);
    }
    buttons
        .iter()
        .find(|button| button.key == key)
        .map(|button| button.action)
}

/// Every key, for `?`: the buttons', then zooming, then the sidebar's when it is there.
pub fn help(buttons: &[Button]) -> String {
    let mut parts: Vec<String> = buttons
        .iter()
        .filter(|button| button.action != Action::Keys)
        .map(|button| match button.action {
            Action::Rotate => "o/O Rotate".to_owned(),
            Action::VolumeUp => "+ Volume Up".to_owned(),
            Action::StopRecord => "r Stop Recording".to_owned(),
            _ => format!("{} {}", button.key, button.label),
        })
        .collect();
    if buttons
        .iter()
        .any(|button| button.action == Action::Keyboard)
    {
        parts.push("Control-] stops typing".to_owned());
    }
    parts.push("z/Z Zoom In/Out · 0 Fit · arrows or Option-drag pan".to_owned());
    parts.push("Control-wheel pinches".to_owned());
    if buttons
        .iter()
        .any(|button| button.action == Action::Devices)
    {
        parts.push(
            "Tab switches panel · in Devices: ↑↓ j k, / filters, Return watches, Space acts"
                .to_owned(),
        );
    }
    parts.push("q Quit".to_owned());
    parts.join(" · ")
}

/// A button as laid out: where it is on the row, counted in columns from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Placed {
    action: Action,
    text: String,
    /// The key shown after the label, dim, when there is room.
    key: Option<char>,
    from: u16,
    to: u16,
}

/// The toolbar laid out for a width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    name: String,
    placed: Vec<Placed>,
    /// Some buttons did not fit.
    pub overflow: bool,
}

/// The most of the device's name shown.
const LONGEST_NAME: usize = 24;

impl Bar {
    /// Lays out `name` and `buttons` in `columns`: with keys, then without, then with short
    /// labels and a shorter name, then without the name and with buttons left out from the end
    /// (keeping `?`).
    pub fn lay_out(name: &str, buttons: &[Button], columns: u16) -> Self {
        let width = usize::from(columns);
        let name: String = name.chars().filter(|c| !c.is_control()).collect();
        let cut = |most: usize| -> String {
            if name.chars().count() <= most {
                name.clone()
            } else {
                let mut cut: String = name.chars().take(most.saturating_sub(1)).collect();
                cut.push('…');
                cut
            }
        };
        let attempts: [(usize, bool, bool); 3] = [
            (LONGEST_NAME, true, false),
            (LONGEST_NAME, false, false),
            (12, false, true),
        ];
        for (most, keys, short) in attempts {
            let bar = Self::place(cut(most), buttons, keys, short);
            if bar.width() <= width {
                return bar;
            }
        }
        // Short labels, no name, and as many buttons as fit.
        let (last, rest) = buttons
            .split_last()
            .map_or((None, buttons), |(last, rest)| (Some(*last), rest));
        let mut kept: Vec<Button> = rest.to_vec();
        loop {
            let mut tried = kept.clone();
            tried.extend(last);
            let mut bar = Self::place(String::new(), &tried, false, true);
            bar.overflow = kept.len() < rest.len();
            if bar.width() <= width || kept.is_empty() {
                return bar;
            }
            kept.pop();
        }
    }

    fn place(name: String, buttons: &[Button], keys: bool, short: bool) -> Self {
        let mut at = name.chars().count() as u16;
        let mut placed = Vec::new();
        for button in buttons {
            // A space before each button, then the label padded by a space each side.
            at += 1;
            let text = if short { button.short } else { button.label };
            let key = (keys && button.action != Action::Keys).then_some(button.key);
            let length = text.chars().count() as u16 + 2 + if key.is_some() { 2 } else { 0 };
            placed.push(Placed {
                action: button.action,
                text: text.to_owned(),
                key,
                from: at,
                to: at + length,
            });
            at += length;
        }
        Self {
            name,
            placed,
            overflow: false,
        }
    }

    fn width(&self) -> usize {
        usize::from(self.placed.last().map_or(0, |placed| placed.to)).max(self.name.chars().count())
    }

    /// The button under column `column` (from 0), if any.
    pub fn at(&self, column: u32) -> Option<Action> {
        self.placed
            .iter()
            .find(|placed| (u32::from(placed.from)..u32::from(placed.to)).contains(&column))
            .map(|placed| placed.action)
    }

    /// The row drawn on `row` (from 1): the name in bold, each button on a grey background,
    /// lighter under the pointer, lighter still while pressed, and blue while `active`; the
    /// recording's button in red, showing `clock`.
    pub fn draw(
        &self,
        row: u16,
        hover: Option<Action>,
        pressed: Option<Action>,
        active: &[Action],
        clock: &str,
    ) -> String {
        let mut out = format!("\x1b[{row};1H\x1b[2K\x1b[1m{}\x1b[0m", self.name);
        for placed in &self.placed {
            let colours = if placed.action == Action::StopRecord {
                "48;5;124;38;5;231"
            } else if active.contains(&placed.action) {
                "48;5;25;38;5;231"
            } else if pressed == Some(placed.action) {
                "48;5;246;38;5;16"
            } else if hover == Some(placed.action) {
                "48;5;240;38;5;255"
            } else {
                "48;5;236;38;5;252"
            };
            let text = if placed.action == Action::StopRecord {
                clock
            } else {
                &placed.text
            };
            out.push_str(&format!("\x1b[0m \x1b[{colours}m {text}"));
            if let Some(key) = placed.key {
                out.push_str(&format!(" \x1b[2m{key}\x1b[22m"));
            }
            out.push(' ');
        }
        out.push_str("\x1b[0m");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every(_: &str) -> bool {
        true
    }

    /// Every tool but the ones for the sidebar and recordings, whose buttons have tests of
    /// their own.
    fn before(tool: &str) -> bool {
        !matches!(tool, "list_devices" | "start_recording" | "stop_recording")
    }

    fn device(platform: &str, kind: &str, model: &str) -> Device {
        Device {
            platform: Some(platform.into()),
            kind: Some(kind.into()),
            model: Some(model.into()),
        }
    }

    fn actions(buttons: &[Button]) -> Vec<Action> {
        buttons.iter().map(|button| button.action).collect()
    }

    use Action::*;

    #[test]
    fn each_kind_of_device_gets_the_mac_toolbars_buttons() {
        let iphone = device("iOS", "simulator", "iPhone 17 Pro");
        assert_eq!(
            actions(&buttons(
                &iphone,
                Family::PhoneWithIsland,
                &every,
                false,
                false
            )),
            [
                Devices, Home, Screenshot, Record, Rotate, Switcher, Lock, VolumeUp, VolumeDown,
                Siri, Keyboard, Keys
            ]
        );
        let pixel = device("android", "emulator", "Pixel 9");
        let android = buttons(&pixel, Family::AndroidPhone, &every, false, false);
        assert_eq!(
            actions(&android),
            [
                Devices,
                Back,
                Home,
                Switcher,
                Screenshot,
                Record,
                Rotate,
                Lock,
                VolumeUp,
                VolumeDown,
                Siri,
                Fingerprint,
                Keyboard,
                Keys
            ]
        );
        assert_eq!(android[7].label, "Power");
        assert_eq!(android[10].label, "Assistant");
        // The fingerprint sensor is an emulator's.
        let phone = device("android", "physical", "Pixel 9");
        assert!(
            !actions(&buttons(&phone, Family::AndroidPhone, &every, false, false))
                .contains(&Fingerprint)
        );
        // A real iPhone cannot be turned from here; a watch has no keyboard or volume.
        let real = device("iOS", "physical", "iPhone 15");
        assert!(
            !actions(&buttons(
                &real,
                Family::PhoneWithIsland,
                &every,
                false,
                false
            ))
            .contains(&Rotate)
        );
        let watch = device("watchOS", "simulator", "Apple Watch Series 11 (46mm)");
        assert_eq!(
            actions(&buttons(&watch, Family::Watch, &every, false, false)),
            [Devices, Home, Screenshot, Record, Lock, Keys]
        );
        // A foldable folds when open and opens when folded.
        let fold = device("android", "emulator", "Pixel 9 Pro Fold");
        let open = buttons(&fold, Family::AndroidFoldableInner, &every, false, false);
        assert!(actions(&open).contains(&Fold));
        let closed = buttons(&fold, Family::AndroidFoldableCover, &every, false, false);
        assert!(actions(&closed).contains(&Unfold));
        // An older Tether, which does not say what the device is.
        assert_eq!(
            actions(&buttons(
                &Device::default(),
                Family::Generic,
                &before,
                false,
                false
            )),
            [
                Home, Screenshot, Rotate, Switcher, Lock, VolumeUp, VolumeDown, Siri, Keyboard,
                Keys
            ]
        );
    }

    #[test]
    fn a_recording_turns_its_button_into_a_red_clock() {
        let iphone = device("iOS", "simulator", "iPhone 17 Pro");
        let recording = buttons(&iphone, Family::PhoneWithIsland, &every, true, false);
        assert!(actions(&recording).contains(&StopRecord));
        assert_eq!(action_for(&recording, 'r'), Some(StopRecord));
        let bar = Bar::lay_out("Test iPhone", &recording, 200);
        let drawn = bar.draw(1, None, None, &[], &clock(65));
        assert!(
            drawn.contains("\x1b[48;5;124;38;5;231m REC 01:05"),
            "{drawn:?}"
        );
        // The clock is as wide as the place laid out for it, under an hour.
        assert_eq!(clock(0), CLOCK);
        assert_eq!(clock(59 * 60 + 59), "REC 59:59");
        assert_eq!(clock(3723), "REC 1:02:03");
    }

    #[test]
    fn a_button_needs_its_tool() {
        let iphone = device("iOS", "simulator", "iPhone 17 Pro");
        let only_screenshots = |tool: &str| tool == "save_screenshot";
        assert_eq!(
            actions(&buttons(
                &iphone,
                Family::PhoneWithIsland,
                &only_screenshots,
                false,
                false
            )),
            [Screenshot, Keys]
        );
        let nothing = |_: &str| false;
        assert_eq!(
            actions(&buttons(
                &iphone,
                Family::PhoneWithIsland,
                &nothing,
                false,
                false
            )),
            [Keys]
        );
    }

    #[test]
    fn keys_reach_every_button_shown_or_not() {
        let iphone = device("iOS", "simulator", "iPhone 17 Pro");
        let all = buttons(&iphone, Family::PhoneWithIsland, &before, false, false);
        assert_eq!(action_for(&all, 'h'), Some(Home));
        assert_eq!(action_for(&all, 'O'), Some(RotateRight));
        assert_eq!(action_for(&all, '='), Some(VolumeUp));
        assert_eq!(action_for(&all, '-'), Some(VolumeDown));
        assert_eq!(action_for(&all, '?'), Some(Keys));
        assert_eq!(action_for(&all, 'b'), None);
        assert_eq!(action_for(&all, 'x'), None);
        let help = help(&all);
        assert!(
            help.starts_with("h Home · s Screenshot · o/O Rotate"),
            "{help}"
        );
        assert!(
            help.ends_with(
                "Control-] stops typing · z/Z Zoom In/Out · 0 Fit · arrows or Option-drag pan · \
                 Control-wheel pinches · q Quit"
            ),
            "{help}"
        );
        // With the sidebar, its keys too.
        let with_devices = buttons(&iphone, Family::PhoneWithIsland, &every, false, false);
        let help = super::help(&with_devices);
        assert!(help.starts_with("d Devices · h Home"), "{help}");
        assert!(help.contains("Tab switches panel"), "{help}");
    }

    /// The row's text without its colours.
    fn plain(bar: &Bar) -> String {
        let drawn = bar.draw(1, None, None, &[], "");
        let mut out = String::new();
        let mut chars = drawn.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn the_inspector_button_comes_last_before_the_keys() {
        let iphone = device("iOS", "simulator", "iPhone 17 Pro");
        let all = buttons(&iphone, Family::PhoneWithIsland, &every, false, true);
        assert_eq!(&actions(&all)[all.len() - 2..], [Inspector, Keys]);
        assert_eq!(action_for(&all, 'I'), Some(Inspector));
        assert!(help(&all).contains("I Inspector"));
    }

    #[test]
    fn narrow_terminals_get_shorter_labels_then_fewer_buttons() {
        let iphone = device("iOS", "simulator", "iPhone 17 Pro");
        let all = buttons(&iphone, Family::PhoneWithIsland, &before, false, false);
        let wide = Bar::lay_out("Test iPhone", &all, 200);
        assert_eq!(
            plain(&wide),
            "Test iPhone  Home h   Screenshot s   Rotate o   App Switcher a   Lock l   \
             Volume Up +   Volume Down -   Siri i   Keyboard k   ? "
        );
        assert!(!wide.overflow);
        let middle = Bar::lay_out("Test iPhone", &all, 110);
        assert!(
            plain(&middle).contains(" Screenshot  "),
            "{}",
            plain(&middle)
        );
        assert!(!plain(&middle).contains(" h "));
        // At 80 columns every button is there with its short label.
        let eighty = Bar::lay_out("Test iPhone", &all, 80);
        assert_eq!(
            plain(&eighty),
            "Test iPhone  Home   Shot   Turn   Apps   Lock   Vol+   Vol−   Siri   Keys   ? "
        );
        // At 60, without the name, and the last button that does not fit goes.
        let sixty = Bar::lay_out("Test iPhone", &all, 60);
        assert_eq!(
            plain(&sixty),
            "  Home   Shot   Turn   Apps   Lock   Vol+   Vol−   Siri   ? "
        );
        assert!(sixty.overflow);
        // An Android device has more: those that do not fit go.
        let pixel = device("android", "emulator", "Pixel 9");
        let android = buttons(&pixel, Family::AndroidPhone, &before, false, false);
        let sixty = Bar::lay_out("Test Pixel", &android, 60);
        assert_eq!(
            plain(&sixty),
            "  Back   Home   Apps   Shot   Turn   Lock   Vol+   Vol−   ? "
        );
        assert!(sixty.overflow);
        // Narrower still: the name goes, then buttons from the end, but never `?`.
        let narrow = Bar::lay_out("Test iPhone", &all, 30);
        assert_eq!(plain(&narrow), "  Home   Shot   Turn   ? ");
        assert!(narrow.overflow);
        for columns in [1, 5, 20, 45, 61, 80, 120] {
            let bar = Bar::lay_out("A Very Long Simulator Name Indeed", &all, columns);
            assert!(
                bar.width() <= usize::from(columns) || bar.placed.len() == 1,
                "{columns}: {}",
                plain(&bar)
            );
        }
    }

    #[test]
    fn the_pointer_finds_the_button_under_it_and_colours_it() {
        let iphone = device("iOS", "simulator", "iPhone 17 Pro");
        let all = buttons(&iphone, Family::PhoneWithIsland, &before, false, false);
        let bar = Bar::lay_out("Test iPhone", &all, 80);
        // "Test iPhone" is columns 0 to 10, then a space, then " Home " from 12.
        assert_eq!(bar.at(10), None);
        assert_eq!(bar.at(11), None);
        assert_eq!(bar.at(12), Some(Home));
        assert_eq!(bar.at(17), Some(Home));
        assert_eq!(bar.at(18), None);
        assert_eq!(bar.at(19), Some(Screenshot));
        assert_eq!(bar.at(500), None);
        let normal = bar.draw(1, None, None, &[], "");
        let hovered = bar.draw(1, Some(Home), None, &[], "");
        let pressed = bar.draw(1, Some(Home), Some(Home), &[], "");
        let active = bar.draw(1, None, None, &[Keyboard], "");
        assert!(hovered.contains("48;5;240") && !normal.contains("48;5;240"));
        assert!(pressed.contains("48;5;246"));
        assert!(active.contains("48;5;25;"));
        assert!(normal.starts_with("\x1b[1;1H\x1b[2K"));
    }
}
