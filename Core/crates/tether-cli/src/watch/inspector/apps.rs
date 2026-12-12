//! The Apps tab: the apps installed on the device, as the Mac's Apps tab lists them (name,
//! version, bundle identifier, a mark while running) in the Mac's groups, with a filter, and the
//! Mac's actions on them where this Tether has the tool:
//!
//! | Action | Key in the menu | Tool |
//! |---|---|---|
//! | Launch | `l`, or Return on the row | `launch_app` |
//! | Terminate | `t` | `terminate_app` |
//! | Download… | `w` | `download_app_data` (to the Downloads folder of the Mac running Tether) |
//! | Uninstall… | `u` | `uninstall_app` |
//! | Install… | `i`, or a paste | `install_app` |
//!
//! Tether itself asks before Download, Uninstall and Install, as it does for any caller. The
//! list is read with `list_apps` when the tab opens, after each action and on Control-R.
//!
//! Install takes a path typed or pasted into the last row. A file dragged onto a terminal arrives
//! as a paste, quoted or with its spaces escaped, or as a `file://` URL, depending on the
//! terminal; [`install_path`] reads each of these.

use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::super::input::Key;
use super::super::panel::fit_text;
use super::calls::first_line;
use super::{Answer, Ask, Context, Cursor, Effects, Field, Tab, Ui, dim, json_of, selected};

const LIST: u32 = 1;
const LAUNCH: u32 = 2;
const TERMINATE: u32 = 3;
const UNINSTALL: u32 = 4;
const INSTALL: u32 = 5;
const DOWNLOAD: u32 = 6;
/// Install chosen in the menu: the path is asked for next.
const INSTALL_ASK: u32 = 7;

/// One installed app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub bundle_id: String,
    pub version: Option<String>,
    pub system: bool,
    pub developer: bool,
    pub removable: bool,
    pub running: bool,
}

/// The apps in a `list_apps` result in JSON; `None` when it is not one.
pub fn parse(result: &Value) -> Option<Vec<App>> {
    let apps = json_of(result)?.get("apps")?.as_array()?.clone();
    let flag = |app: &Value, key: &str| app.get(key).and_then(Value::as_bool) == Some(true);
    Some(
        apps.iter()
            .filter_map(|app| {
                let bundle_id = app.get("bundleId")?.as_str()?.to_owned();
                Some(App {
                    name: app
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|name| !name.is_empty())
                        .unwrap_or(&bundle_id)
                        .to_owned(),
                    version: app
                        .get("version")
                        .and_then(Value::as_str)
                        .filter(|version| !version.is_empty())
                        .map(str::to_owned),
                    system: flag(app, "system"),
                    developer: flag(app, "developer"),
                    removable: flag(app, "removable"),
                    running: flag(app, "running"),
                    bundle_id,
                })
            })
            .collect(),
    )
}

/// The Mac's groups, for an Apple device and for Android.
const APPLE_GROUPS: [&str; 4] = ["All", "Developer", "Removable", "Apple"];
const ANDROID_GROUPS: [&str; 4] = ["All", "Installed", "Removable", "System"];

fn in_group(app: &App, group: usize, android: bool) -> bool {
    match group {
        1 if android => !app.system,
        1 => app.developer,
        2 => app.removable,
        3 => app.system,
        _ => true,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Load {
    /// Not asked for yet.
    Idle,
    Loading,
    Ready,
    Failed(String),
}

pub struct Apps {
    apps: Vec<App>,
    load: Load,
    group: usize,
    filter: Field,
    cursor: Cursor,
    /// The app the action menu was opened on.
    menu_for: Option<App>,
    /// What is being done, and since when.
    busy: Option<(String, Instant)>,
    /// How many apps the last draw showed.
    page: usize,
}

impl Default for Apps {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            load: Load::Idle,
            group: 0,
            filter: Field::default(),
            cursor: Cursor::default(),
            menu_for: None,
            busy: None,
            page: 1,
        }
    }
}

impl Apps {
    fn visible(&self, android: bool) -> Vec<&App> {
        self.apps
            .iter()
            .filter(|app| in_group(app, self.group, android))
            .filter(|app| self.filter.matches(&app.name) || self.filter.matches(&app.bundle_id))
            .collect()
    }

    fn current(&self, android: bool) -> Option<App> {
        self.visible(android)
            .get(self.cursor.selected)
            .map(|app| (*app).clone())
    }

    fn reload(&mut self, effects: &mut Effects) {
        let mut arguments = Map::new();
        arguments.insert("include_system".into(), json!(true));
        arguments.insert("format".into(), json!("json"));
        effects.call(Ask::read(LIST, "list_apps", arguments));
        if self.load != Load::Ready {
            self.load = Load::Loading;
        }
    }

    /// Asks for `tool` on `app`, saying `doing` while it runs.
    fn act(
        &mut self,
        tag: u32,
        tool: &'static str,
        app: &App,
        doing: &str,
        context: &Context,
        effects: &mut Effects,
    ) {
        if !context.has(tool) {
            effects.say(format!("This Tether does not offer {tool}."));
            return;
        }
        let mut arguments = Map::new();
        arguments.insert("bundle_id".into(), json!(app.bundle_id));
        effects.call(Ask::act(tag, tool, arguments));
        self.busy = Some((format!("{doing} {}", app.name), context.now));
    }

    fn menu(&mut self, context: &Context, effects: &mut Effects) {
        let Some(app) = self.current(context.is_android()) else {
            if context.has("install_app") {
                self.ask_path(String::new(), context, effects);
            }
            return;
        };
        let mut choices = Vec::new();
        let mut offer = |key, label: &str, tool, id| {
            if context.has(tool) {
                choices.push((key, label.to_owned(), id));
            }
        };
        offer('l', "Launch", "launch_app", LAUNCH);
        offer('t', "Terminate", "terminate_app", TERMINATE);
        if !app.system {
            offer('w', "Download…", "download_app_data", DOWNLOAD);
        }
        if app.removable || !app.system {
            offer('u', "Uninstall…", "uninstall_app", UNINSTALL);
        }
        offer('i', "Install…", "install_app", INSTALL_ASK);
        if choices.is_empty() {
            effects.say(format!("Nothing to do to {} from here.", app.name));
            return;
        }
        effects.ui = Some(Ui::Menu {
            title: app.name.clone(),
            choices,
        });
        self.menu_for = Some(app);
    }

    fn ask_path(&mut self, text: String, context: &Context, effects: &mut Effects) {
        if !context.has("install_app") {
            effects.say("This Tether does not offer install_app.");
            return;
        }
        let kinds = if context.is_android() {
            ".apk"
        } else {
            ".app or .ipa"
        };
        effects.ui = Some(Ui::Prompt {
            label: format!("Install the {kinds} at"),
            text,
            id: INSTALL,
        });
    }

    fn install(&mut self, text: &str, context: &Context, effects: &mut Effects) {
        let home = std::env::var("HOME").ok();
        match install_path(text, context.is_android(), home.as_deref()) {
            Ok(path) => {
                let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                let mut arguments = Map::new();
                arguments.insert("path".into(), json!(path));
                effects.call(Ask::act(INSTALL, "install_app", arguments));
                self.busy = Some((format!("Installing {name}"), context.now));
            }
            Err(why) => effects.say(why),
        }
    }
}

impl Tab for Apps {
    fn title(&self) -> &'static str {
        "Apps"
    }

    fn short(&self) -> &'static str {
        "Apps"
    }

    fn unavailable(&self, context: &Context) -> Option<String> {
        if !context.has("list_apps") {
            return Some("This Tether does not list apps (list_apps).".into());
        }
        context.is_off().then(|| {
            format!(
                "{} is not running: start it to see its apps.",
                context.name()
            )
        })
    }

    fn reset(&mut self) {
        *self = Self::default();
    }

    fn due(&mut self, _: &Context, effects: &mut Effects) {
        if self.load == Load::Idle {
            self.reload(effects);
        }
    }

    fn deadline(&self) -> Option<Instant> {
        // The clock of an action running.
        self.busy.as_ref().map(|(_, since)| {
            let elapsed = since.elapsed();
            *since + Duration::from_secs(elapsed.as_secs() + 1)
        })
    }

    fn answer(&mut self, tag: u32, answer: Answer, _: &Context, effects: &mut Effects) {
        if tag == LIST {
            match answer {
                Answer::Done(result) => match parse(&result) {
                    Some(apps) => {
                        self.apps = apps;
                        self.load = Load::Ready;
                    }
                    None => self.load = Load::Failed("Tether's app list could not be read.".into()),
                },
                Answer::Failed(text) => self.load = Load::Failed(text),
                Answer::Declined => self.load = Load::Failed("Declined.".into()),
                Answer::Missing(tool) => {
                    self.load = Load::Failed(format!("This Tether does not offer {tool}."))
                }
            }
            return;
        }
        let doing = self.busy.take().map(|(doing, _)| doing).unwrap_or_default();
        match answer {
            Answer::Done(result) => {
                effects.say(first_line(&result).unwrap_or_else(|| format!("{doing}: done.")));
            }
            Answer::Declined => effects.say(format!("{doing}: declined.")),
            Answer::Failed(text) => effects.say(text),
            Answer::Missing(tool) => effects.say(format!("This Tether does not offer {tool}.")),
        }
        self.reload(effects);
    }

    fn key(&mut self, key: Key, context: &Context, effects: &mut Effects) -> bool {
        let android = context.is_android();
        if self.filter.editing {
            if self.filter.key(key) {
                self.cursor = Cursor::default();
            }
            return true;
        }
        let count = self.visible(android).len();
        if self.cursor.key(key, count, self.page) {
            return true;
        }
        match key {
            Key::Char('/') => self.filter.editing = true,
            Key::Escape if !self.filter.text.is_empty() => {
                self.filter = Field::default();
                self.cursor = Cursor::default();
            }
            Key::Char('g') => {
                self.group = (self.group + 1) % APPLE_GROUPS.len();
                self.cursor = Cursor::default();
            }
            Key::Enter => {
                if let Some(app) = self.current(android) {
                    self.act(LAUNCH, "launch_app", &app, "Launching", context, effects);
                }
            }
            Key::Char(' ' | 'm') => self.menu(context, effects),
            Key::Char('i') => self.ask_path(String::new(), context, effects),
            Key::Control('r') => self.reload(effects),
            _ => return false,
        }
        true
    }

    fn paste(&mut self, text: &str, context: &Context, effects: &mut Effects) -> bool {
        if self.filter.editing {
            self.filter.paste(text);
            self.cursor = Cursor::default();
        } else {
            self.ask_path(text.trim().to_owned(), context, effects);
        }
        true
    }

    fn click(&mut self, line: usize, context: &Context, effects: &mut Effects) {
        let header = 1 + usize::from(self.filter.line("", 1).is_some());
        if line == 0 {
            self.group = (self.group + 1) % APPLE_GROUPS.len();
            self.cursor = Cursor::default();
            return;
        }
        let Some(row) = line.checked_sub(header) else {
            return;
        };
        let index = self.cursor.top + row / 2;
        if index < self.visible(context.is_android()).len() {
            if self.cursor.selected == index {
                self.menu(context, effects);
            }
            self.cursor.selected = index;
        }
    }

    fn scroll(&mut self, by: isize) {
        self.cursor.move_by(by, self.apps.len());
    }

    fn chosen(&mut self, id: u32, text: Option<String>, context: &Context, effects: &mut Effects) {
        if id == INSTALL {
            if let Some(text) = text {
                self.install(&text, context, effects);
            }
            return;
        }
        if id == INSTALL_ASK {
            self.ask_path(String::new(), context, effects);
            return;
        }
        let Some(app) = self.menu_for.take() else {
            return;
        };
        match id {
            LAUNCH => self.act(LAUNCH, "launch_app", &app, "Launching", context, effects),
            TERMINATE => self.act(
                TERMINATE,
                "terminate_app",
                &app,
                "Terminating",
                context,
                effects,
            ),
            UNINSTALL => self.act(
                UNINSTALL,
                "uninstall_app",
                &app,
                "Uninstalling",
                context,
                effects,
            ),
            DOWNLOAD => self.act(
                DOWNLOAD,
                "download_app_data",
                &app,
                "Downloading the data of",
                context,
                effects,
            ),
            _ => {}
        }
    }

    fn draw(&mut self, width: usize, rows: usize, focused: bool, context: &Context) -> Vec<String> {
        let android = context.is_android();
        let groups = if android {
            ANDROID_GROUPS
        } else {
            APPLE_GROUPS
        };
        let mut lines = Vec::new();
        // The groups, the chosen one marked, and how many apps it has.
        let visible = self.visible(android).len();
        let mut bar = String::new();
        let mut plain = 0;
        for (index, group) in groups.iter().enumerate() {
            let text = format!(" {group} ");
            plain += text.chars().count();
            if index == self.group {
                bar.push_str(&format!("\x1b[7m{text}\x1b[0m"));
            } else {
                bar.push_str(&format!("\x1b[2m{text}\x1b[0m"));
            }
        }
        let count = format!("{visible} ");
        if plain + count.chars().count() < width {
            let gap = width - plain - count.chars().count();
            lines.push(format!("{bar}{}\x1b[2m{count}\x1b[0m", " ".repeat(gap)));
        } else if plain <= width {
            lines.push(format!("{bar}{}", " ".repeat(width - plain)));
        } else {
            lines.push(fit_text(&format!(" {} ", groups[self.group]), width));
        }
        if let Some(line) = self.filter.line("Filter", width) {
            lines.push(line);
        }
        let footer = self
            .busy
            .as_ref()
            .map(|(doing, since)| {
                format!(
                    "\x1b[1m{}\x1b[0m",
                    fit_text(
                        &format!(
                            " {doing}… {} s",
                            context.now.saturating_duration_since(*since).as_secs()
                        ),
                        width
                    )
                )
            })
            .or_else(|| match (&self.load, self.apps.is_empty()) {
                (Load::Failed(text), false) => Some(dim(&format!(" {text}"), width)),
                (Load::Loading, false) => Some(dim(" Reading the list again…", width)),
                _ => None,
            });
        let room = rows.saturating_sub(lines.len() + usize::from(footer.is_some()));
        let empty = match &self.load {
            Load::Idle | Load::Loading if self.apps.is_empty() => {
                Some(" Reading the apps…".to_owned())
            }
            Load::Failed(text) if self.apps.is_empty() => Some(format!(" {text}")),
            _ if visible == 0 && self.apps.is_empty() => Some(" No apps.".to_owned()),
            _ if visible == 0 => Some(" No apps match.".to_owned()),
            _ => None,
        };
        if let Some(empty) = empty {
            lines.push(dim(&empty, width));
        } else {
            self.page = (room / 2).max(1);
            let range = self.cursor.window(visible, self.page);
            let apps = self.visible(android);
            for index in range {
                let app = apps[index];
                let mark = if app.running {
                    "\x1b[32m●\x1b[0m"
                } else {
                    " "
                };
                // The name, then the version against the right edge: " ● Name   1.0 ".
                let version = fit_text(
                    app.version.as_deref().unwrap_or_default(),
                    app.version
                        .as_deref()
                        .map_or(0, |version| version.chars().count())
                        .min(width / 3),
                );
                let name_room = width.saturating_sub(5 + version.chars().count());
                let name = fit_text(&app.name, name_room);
                let id = fit_text(&format!("   {}", app.bundle_id), width);
                if index == self.cursor.selected {
                    let running = if app.running { "●" } else { " " };
                    let first = format!(" {running} {name} {version} ");
                    lines.push(selected(&first, width, focused));
                    lines.push(selected(&id, width, focused));
                } else {
                    lines.push(format!(" {mark} {name} \x1b[2m{version}\x1b[0m "));
                    lines.push(format!("\x1b[2m{id}\x1b[0m"));
                }
            }
        }
        lines.truncate(rows.saturating_sub(usize::from(footer.is_some())));
        if let Some(footer) = footer {
            while lines.len() + 1 < rows {
                lines.push(" ".repeat(width));
            }
            lines.push(footer);
        }
        lines
    }

    fn hint(&self, context: &Context) -> String {
        if self.filter.editing {
            return "type to filter · Return keeps it · Esc clears it".into();
        }
        let groups = if context.is_android() {
            ANDROID_GROUPS
        } else {
            APPLE_GROUPS
        };
        format!(
            "Return launches · Space acts · / filters · g {} · i installs · ^R reloads",
            groups[(self.group + 1) % groups.len()]
        )
    }

    fn editing(&self) -> bool {
        self.filter.editing
    }
}

/// The path of the app to install in what was typed or pasted: a path, quoted or with its
/// spaces escaped as a terminal writes a dragged file, or a `file://` URL; `~` stands for
/// `home`. It must be absolute and name an `.app` or `.ipa` for an Apple device, or an `.apk` for
/// Android. Several dragged at once are refused: one app is installed at a time.
pub fn install_path(text: &str, android: bool, home: Option<&str>) -> Result<String, String> {
    let kinds = if android {
        "an .apk"
    } else {
        "an .app or .ipa"
    };
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("Type or paste the path of {kinds}."));
    }
    let words = words(text);
    let is_app = |word: &str| has_extension(&decoded(word), android);
    let path = if words.len() > 1 {
        if words.iter().filter(|word| is_app(word)).count() > 1 {
            return Err("Several apps were given: install one at a time.".into());
        }
        // Spaces typed without a backslash: one path with spaces in it.
        decoded(&words.join(" "))
    } else {
        decoded(words.first().map(String::as_str).unwrap_or_default())
    };
    let path = match (path.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
            format!("{}{rest}", home.trim_end_matches('/'))
        }
        _ => path,
    };
    let trimmed = path.trim_end_matches('/');
    let path = if trimmed.is_empty() {
        path.as_str()
    } else {
        trimmed
    };
    if !path.starts_with('/') {
        return Err(format!("Give the whole path, from /: {path}"));
    }
    if !has_extension(path, android) {
        let name = path.rsplit('/').next().unwrap_or(path);
        return Err(format!("Not {kinds}: {name}"));
    }
    Ok(path.to_owned())
}

/// The one path in what was typed or pasted: quoted, escaped, a `file://` URL, or as it is with
/// spaces in it. Empty when nothing was.
pub fn typed_path(text: &str) -> String {
    decoded(&words(text.trim()).join(" "))
}

fn has_extension(path: &str, android: bool) -> bool {
    let path = path.trim_end_matches('/').to_lowercase();
    if android {
        path.ends_with(".apk")
    } else {
        path.ends_with(".app") || path.ends_with(".ipa")
    }
}

/// `text` split at the spaces that are neither escaped nor quoted, with the quotes and escapes
/// taken out.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (c, quote) {
            ('\\', None | Some('"')) => {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
                started = true;
            }
            ('\'' | '"', None) => {
                quote = Some(c);
                started = true;
            }
            (c, Some(open)) if c == open => quote = None,
            (c, None) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (c, _) => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// A path, or the path of a `file://` URL with its `%` escapes decoded.
fn decoded(word: &str) -> String {
    let Some(rest) = word.strip_prefix("file://") else {
        return word.to_owned();
    };
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%'
            && let Some(byte) = bytes
                .get(at + 1..at + 3)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            at += 3;
            continue;
        }
        out.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::super::calls::tests::text;
    use super::super::tests::context;
    use super::super::{Mirror, strip};
    use super::*;
    use crate::watch::Meta;
    use crate::watch::sidebar::Row;

    const HOME: Option<&str> = Some("/Users/someone");

    #[test]
    fn a_path_is_read_as_typed_quoted_escaped_or_as_a_url() {
        let read = |text: &str| install_path(text, false, HOME);
        let want = Ok("/Users/someone/Build/My App.app".to_owned());
        assert_eq!(read("/Users/someone/Build/My\\ App.app"), want);
        assert_eq!(read("'/Users/someone/Build/My App.app'"), want);
        assert_eq!(read("\"/Users/someone/Build/My App.app\"\n"), want);
        assert_eq!(read("  /Users/someone/Build/My App.app/ "), want);
        assert_eq!(read("file:///Users/someone/Build/My%20App.app/"), want);
        assert_eq!(
            read("file://localhost/Users/someone/Build/My%20App.app"),
            want
        );
        assert_eq!(read("~/Build/My\\ App.app"), want);
        assert_eq!(
            read("/Users/someone/Notes.IPA"),
            Ok("/Users/someone/Notes.IPA".into())
        );
        assert_eq!(
            install_path("/Users/someone/app-debug.apk", true, HOME),
            Ok("/Users/someone/app-debug.apk".into())
        );
    }

    #[test]
    fn a_path_that_cannot_be_installed_says_why() {
        let read = |text: &str| install_path(text, false, HOME);
        assert_eq!(
            read("  "),
            Err("Type or paste the path of an .app or .ipa.".into())
        );
        assert_eq!(
            read("Build/Notes.app"),
            Err("Give the whole path, from /: Build/Notes.app".into())
        );
        assert_eq!(
            read("/Users/someone/notes.zip"),
            Err("Not an .app or .ipa: notes.zip".into())
        );
        assert_eq!(
            install_path("/Users/someone/Notes.app", true, HOME),
            Err("Not an .apk: Notes.app".into())
        );
        assert_eq!(
            read("/Users/someone/A.app /Users/someone/B\\ C.app"),
            Err("Several apps were given: install one at a time.".into())
        );
        // Without a home, ~ stays and is refused.
        assert!(install_path("~/A.app", false, None).is_err());
    }

    fn list() -> Value {
        text(
            &json!({"apps": [
                {"name": "Notes", "bundleId": "com.example.notes", "version": "2.1", "system": false,
                 "developer": true, "removable": true, "running": true, "pid": 4242},
                {"name": "Maps", "bundleId": "com.example.maps", "version": "1.0", "system": false,
                 "developer": false, "removable": true, "running": false},
                {"name": "Settings", "bundleId": "com.example.settings", "system": true,
                 "developer": false, "removable": false, "running": false}
            ]})
            .to_string(),
            false,
        )
    }

    fn row() -> Row {
        Row {
            id: "00000000-0000-0000-0000-00000000A001".into(),
            name: "Test iPhone".into(),
            kind: "simulator".into(),
            platform: "iOS".into(),
            os: "26.1".into(),
            state: "booted".into(),
            reason: None,
        }
    }

    fn all_tools() -> Vec<String> {
        [
            "list_apps",
            "launch_app",
            "terminate_app",
            "uninstall_app",
            "install_app",
            "download_app_data",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    fn plain(lines: &[String]) -> Vec<String> {
        lines
            .iter()
            .map(|line| strip(line).trim_end().to_owned())
            .collect()
    }

    #[test]
    fn the_list_loads_once_when_shown_and_filters_by_group_and_text() {
        let (meta, mirror, tools, row) = (Meta::default(), Mirror::default(), all_tools(), row());
        let context = context(Some(&row), &meta, &mirror, &tools);
        let mut apps = Apps::default();
        let mut effects = Effects::default();
        apps.due(&context, &mut effects);
        apps.due(&context, &mut effects);
        assert_eq!(effects.calls.len(), 1);
        assert_eq!(effects.calls[0].tool, "list_apps");
        assert_eq!(effects.calls[0].arguments["include_system"], json!(true));
        assert_eq!(
            plain(&apps.draw(40, 10, true, &context))[1],
            " Reading the apps…"
        );
        apps.answer(LIST, Answer::Done(list()), &context, &mut effects);
        let lines = plain(&apps.draw(40, 10, true, &context));
        assert_eq!(
            lines,
            [
                " All  Developer  Removable  Apple     3",
                " ● Notes                            2.1",
                "   com.example.notes",
                "   Maps                             1.0",
                "   com.example.maps",
                "   Settings",
                "   com.example.settings",
            ]
        );
        for line in apps.draw(40, 10, true, &context) {
            assert_eq!(strip(&line).chars().count(), 40, "{line:?}");
        }
        // The groups: Developer, then Removable, then Apple.
        apps.key(Key::Char('g'), &context, &mut effects);
        assert_eq!(apps.visible(false).len(), 1);
        apps.key(Key::Char('g'), &context, &mut effects);
        assert_eq!(apps.visible(false).len(), 2);
        apps.key(Key::Char('g'), &context, &mut effects);
        assert_eq!(apps.visible(false)[0].name, "Settings");
        apps.key(Key::Char('g'), &context, &mut effects);
        // The filter, on the name or the identifier.
        assert!(apps.key(Key::Char('/'), &context, &mut effects));
        assert!(apps.editing());
        for character in "MAPS".chars() {
            apps.key(Key::Char(character), &context, &mut effects);
        }
        apps.key(Key::Enter, &context, &mut effects);
        let lines = plain(&apps.draw(40, 10, true, &context));
        assert_eq!(lines[1], " Filter: MAPS");
        assert_eq!(lines[2], "   Maps                             1.0");
        apps.key(Key::Escape, &context, &mut effects);
        assert_eq!(apps.visible(false).len(), 3);
        // Nothing matches.
        apps.paste("zzz", &context, &mut effects);
        assert!(matches!(effects.ui, Some(Ui::Prompt { .. })));
        apps.filter = Field {
            text: "zzz".into(),
            editing: false,
        };
        assert_eq!(
            plain(&apps.draw(40, 10, true, &context))[2],
            " No apps match."
        );
    }

    #[test]
    fn actions_name_their_tool_and_the_list_is_read_again_after_each() {
        let (meta, mirror, tools, row) = (Meta::default(), Mirror::default(), all_tools(), row());
        let context = context(Some(&row), &meta, &mirror, &tools);
        let mut apps = Apps::default();
        let mut effects = Effects::default();
        apps.answer(LIST, Answer::Done(list()), &context, &mut effects);
        // Return launches the selected app.
        apps.key(Key::Enter, &context, &mut effects);
        let launch = effects.calls.pop().unwrap();
        assert_eq!((launch.tool, launch.read), ("launch_app", false));
        assert_eq!(launch.arguments["bundle_id"], json!("com.example.notes"));
        let busy = plain(&apps.draw(40, 10, true, &context));
        assert_eq!(busy.last().unwrap(), " Launching Notes… 0 s");
        assert!(apps.deadline().is_some());
        apps.answer(
            LAUNCH,
            Answer::Done(text("Launched com.example.notes.", false)),
            &context,
            &mut effects,
        );
        assert_eq!(effects.say.as_deref(), Some("Launched com.example.notes."));
        assert_eq!(effects.calls.pop().unwrap().tool, "list_apps");
        assert!(apps.deadline().is_none());
        // The menu on Maps: every action, with its key.
        apps.key(Key::Down, &context, &mut effects);
        apps.key(Key::Char(' '), &context, &mut effects);
        let Some(Ui::Menu { title, choices }) = effects.ui.take() else {
            panic!("no menu");
        };
        assert_eq!(title, "Maps");
        let keys: Vec<(char, &str)> = choices.iter().map(|(k, l, _)| (*k, l.as_str())).collect();
        assert_eq!(
            keys,
            [
                ('l', "Launch"),
                ('t', "Terminate"),
                ('w', "Download…"),
                ('u', "Uninstall…"),
                ('i', "Install…")
            ]
        );
        // Uninstall, which Tether asks about and the person declines.
        apps.chosen(UNINSTALL, None, &context, &mut effects);
        let uninstall = effects.calls.pop().unwrap();
        assert_eq!(uninstall.tool, "uninstall_app");
        assert_eq!(uninstall.arguments["bundle_id"], json!("com.example.maps"));
        apps.answer(UNINSTALL, Answer::Declined, &context, &mut effects);
        assert_eq!(effects.say.as_deref(), Some("Uninstalling Maps: declined."));
        // A system app has no Download or Uninstall.
        apps.key(Key::Char('G'), &context, &mut effects);
        apps.key(Key::Char('m'), &context, &mut effects);
        let Some(Ui::Menu { choices, .. }) = effects.ui.take() else {
            panic!("no menu");
        };
        assert!(choices.iter().all(|(key, _, _)| *key != 'u' && *key != 'w'));
        // A pasted path opens the install prompt with it; Return installs it.
        effects = Effects::default();
        apps.paste(" '/Users/someone/My App.app'\n", &context, &mut effects);
        let Some(Ui::Prompt {
            text: typed, id, ..
        }) = effects.ui.take()
        else {
            panic!("no prompt");
        };
        apps.chosen(id, Some(typed), &context, &mut effects);
        let install = effects.calls.pop().unwrap();
        assert_eq!(install.tool, "install_app");
        assert_eq!(
            install.arguments["path"],
            json!("/Users/someone/My App.app")
        );
        // A path that cannot be installed is said, not sent.
        apps.chosen(INSTALL, Some("notes.zip".into()), &context, &mut effects);
        assert!(effects.calls.is_empty());
        assert_eq!(
            effects.say.as_deref(),
            Some("Give the whole path, from /: notes.zip")
        );
    }

    #[test]
    fn missing_tools_and_a_failed_list_are_said_in_one_line() {
        let (meta, mirror, row) = (Meta::default(), Mirror::default(), row());
        let none = Vec::new();
        let apps = Apps::default();
        assert_eq!(
            apps.unavailable(&context(Some(&row), &meta, &mirror, &none)),
            Some("This Tether does not list apps (list_apps).".into())
        );
        let mut off = row.clone();
        off.state = "shutdown".into();
        let tools = vec!["list_apps".to_owned()];
        assert_eq!(
            apps.unavailable(&context(Some(&off), &meta, &mirror, &tools)),
            Some("Test iPhone is not running: start it to see its apps.".into())
        );
        let context = context(Some(&row), &meta, &mirror, &tools);
        let mut apps = Apps::default();
        let mut effects = Effects::default();
        apps.answer(
            LIST,
            Answer::Failed("Not supported on Test Watch.".into()),
            &context,
            &mut effects,
        );
        assert_eq!(
            plain(&apps.draw(40, 5, false, &context))[1],
            " Not supported on Test Watch."
        );
        // Only list_apps: the menu has nothing, and Return says the tool is missing.
        apps.answer(LIST, Answer::Done(list()), &context, &mut effects);
        apps.key(Key::Char(' '), &context, &mut effects);
        assert_eq!(
            effects.say.as_deref(),
            Some("Nothing to do to Notes from here.")
        );
        apps.key(Key::Enter, &context, &mut effects);
        assert_eq!(
            effects.say.as_deref(),
            Some("This Tether does not offer launch_app.")
        );
        assert!(effects.calls.is_empty());
    }
}
