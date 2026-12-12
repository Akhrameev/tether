//! The App Actions tab, with the Mac's sections, labels and order: the app acted on, a push
//! notification to it, its permissions, the status bar and the keychain.
//!
//! | Control | Tool |
//! |---|---|
//! | App | `list_apps` |
//! | Send | `send_push_notification` |
//! | Grant, Revoke, Reset | `set_app_permission` |
//! | The decisions recorded for the app | `list_app_permissions` |
//! | Clean (9:41), Apply | `set_status_bar` |
//! | Reset (status bar) | `clear_status_bar` |
//! | Reset Keychain… | `reset_keychain` |
//!
//! Only what the device can do is listed: everything on an iOS or iPadOS simulator, permissions
//! and the status bar on Android. The app and the service are chosen from a list that opens in the
//! panel; the status bar's values from a menu in the status row, and the left and right arrows
//! step all of these in place. The status bar's fields are what was chosen here, since no tool
//! reads the override back. Tether asks before the keychain is reset, as it does for any caller.

use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::super::input::Key;
use super::super::panel::fit_text;
use super::apps::{self, App};
use super::calls::first_line;
use super::controls::{Act, Control, Form, Item, wrap};
use super::{Answer, Ask, Context, Effects, Tab, Ui, dim, json_of};

const LIST: u32 = 1;
const PERMISSIONS: u32 = 2;
const PUSH: u32 = 3;
const PERMIT: u32 = 4;
const APPLY: u32 = 5;
const CLEAR: u32 = 6;
const KEYCHAIN: u32 = 7;

/// The id of a prompt's answer; a menu's is the place of the value chosen.
const TYPED: u32 = 100;

/// The keys of a menu's choices, in order.
const CHOICE_KEYS: &str = "1234567890ab";

/// The notification sent until its title or body is changed.
const TITLE: &str = "Hello";
const BODY: &str = "This notification was sent from Tether.";
/// The key under which a payload file names the app it is for.
const TARGET_KEY: &str = "Simulator Target Bundle";

/// The services of an Apple device, as the tool and the Mac name them.
const APPLE_SERVICES: [(&str, &str); 21] = [
    ("all", "All Services"),
    ("calendar", "Calendar"),
    ("contacts-limited", "Contacts (Limited)"),
    ("contacts", "Contacts"),
    ("location", "Location (While Using)"),
    ("location-always", "Location (Always)"),
    ("photos-add", "Photos (Add Only)"),
    ("photos", "Photos"),
    ("media-library", "Media Library"),
    ("microphone", "Microphone"),
    ("motion", "Motion & Fitness"),
    ("reminders", "Reminders"),
    ("siri", "Siri"),
    ("camera", "Camera"),
    ("notifications", "Notifications"),
    ("notifications-critical", "Critical Alerts"),
    ("photos-limited", "Photos (Limited)"),
    ("speech", "Speech Recognition"),
    ("face-id", "Face ID"),
    ("user-tracking", "User Tracking"),
    ("home-kit", "HomeKit"),
];
const ANDROID_SERVICES: [(&str, &str); 9] = [
    ("all", "All Permissions"),
    ("location", "Location (While Using)"),
    ("location-always", "Location (Always)"),
    ("contacts", "Contacts"),
    ("calendar", "Calendar"),
    ("photos", "Photos & Videos"),
    ("media-library", "Music & Audio"),
    ("microphone", "Microphone"),
    ("motion", "Physical Activity"),
];

/// The values of the status bar's pickers, with what `set_status_bar` is sent for each; the first
/// of each shows the real one.
const NETWORKS: [(&str, Option<&str>); 12] = [
    ("Real", None),
    ("None", Some("hide")),
    ("Wi-Fi", Some("wifi")),
    ("3G", Some("3g")),
    ("4G", Some("4g")),
    ("LTE", Some("lte")),
    ("LTE-A", Some("lte-a")),
    ("LTE+", Some("lte+")),
    ("5G", Some("5g")),
    ("5G+", Some("5g+")),
    ("5G UWB", Some("5g-uwb")),
    ("5G UC", Some("5g-uc")),
];
const WIFI: [(&str, Option<&str>, Option<u8>); 7] = [
    ("Real", None, None),
    ("3 Bars", Some("active"), Some(3)),
    ("2 Bars", Some("active"), Some(2)),
    ("1 Bar", Some("active"), Some(1)),
    ("0 Bars", Some("active"), Some(0)),
    ("Searching", Some("searching"), None),
    ("Failed", Some("failed"), None),
];
const CELLULAR: [(&str, Option<&str>, Option<u8>); 9] = [
    ("Real", None, None),
    ("4 Bars", Some("active"), Some(4)),
    ("3 Bars", Some("active"), Some(3)),
    ("2 Bars", Some("active"), Some(2)),
    ("1 Bar", Some("active"), Some(1)),
    ("0 Bars", Some("active"), Some(0)),
    ("Searching", Some("searching"), None),
    ("Failed", Some("failed"), None),
    ("No SIM", Some("notSupported"), None),
];
const CARRIERS: [(&str, Option<&str>); 3] = [("Real", None), ("None", None), ("Custom", None)];
const NO_CARRIER: usize = 1;
const CUSTOM_CARRIER: usize = 2;
const BATTERIES: [(&str, Option<&str>); 4] = [
    ("Real", None),
    ("Charging", Some("charging")),
    ("Charged", Some("charged")),
    ("On Battery", Some("discharging")),
];

/// The row a control is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Id {
    App,
    Title,
    Body,
    Payload,
    Send,
    Service,
    Permit(&'static str),
    Clean,
    Time,
    Bar(Bar),
    CarrierName,
    Level,
    ResetBar,
    Apply,
    Keychain,
    /// Rows of the list that opens for App and Service.
    TypeApp,
    Listed(String),
}

/// A picker of the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bar {
    Network,
    Wifi,
    Cellular,
    Carrier,
    Battery,
}

impl Bar {
    fn label(self) -> &'static str {
        match self {
            Self::Network => "Data Network",
            Self::Wifi => "Wi-Fi",
            Self::Cellular => "Cellular",
            Self::Carrier => "Carrier",
            Self::Battery => "Battery",
        }
    }

    fn titles(self) -> Vec<&'static str> {
        match self {
            Self::Network => NETWORKS.iter().map(|value| value.0).collect(),
            Self::Wifi => WIFI.iter().map(|value| value.0).collect(),
            Self::Cellular => CELLULAR.iter().map(|value| value.0).collect(),
            Self::Carrier => CARRIERS.iter().map(|value| value.0).collect(),
            Self::Battery => BATTERIES.iter().map(|value| value.0).collect(),
        }
    }
}

/// What the status bar's controls are set to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct StatusBar {
    time: String,
    /// The place of each picker's value among its values, in [`Bar`]'s order.
    picked: [usize; 5],
    carrier_name: String,
    level: String,
}

impl StatusBar {
    /// The Mac's preset: 9:41, full signal, no carrier name, a full battery.
    fn clean() -> Self {
        Self {
            time: "9:41".into(),
            picked: [2, 1, 1, NO_CARRIER, 2],
            carrier_name: String::new(),
            level: "100".into(),
        }
    }

    fn picked(&self, bar: Bar) -> usize {
        self.picked[bar as usize]
    }

    /// The arguments of `set_status_bar` for what the controls show; empty when all are real.
    fn arguments(&self, android: bool) -> Map<String, Value> {
        let mut out = Map::new();
        let mut set = |key: &str, value: Option<Value>| {
            if let Some(value) = value {
                out.insert(key.into(), value);
            }
        };
        let text = |value: &str| (!value.is_empty()).then(|| json!(value));
        set("time", text(self.time.trim()));
        set(
            "data_network",
            NETWORKS[self.picked(Bar::Network)].1.map(|v| json!(v)),
        );
        let (_, mode, bars) = WIFI[self.picked(Bar::Wifi)];
        set("wifi_mode", mode.map(|v| json!(v)));
        set("wifi_bars", bars.map(|v| json!(v)));
        let (_, mode, bars) = CELLULAR[self.picked(Bar::Cellular)];
        set("cellular_mode", mode.map(|v| json!(v)));
        set("cellular_bars", bars.map(|v| json!(v)));
        if !android {
            match self.picked(Bar::Carrier) {
                NO_CARRIER => set("operator_name", Some(json!(""))),
                CUSTOM_CARRIER => set("operator_name", Some(json!(self.carrier_name))),
                _ => {}
            }
        }
        set(
            "battery_state",
            BATTERIES[self.picked(Bar::Battery)].1.map(|v| json!(v)),
        );
        set(
            "battery_level",
            self.level.parse::<u8>().ok().map(|v| json!(v)),
        );
        out
    }
}

/// One recorded permission decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub bundle_id: String,
    pub service: String,
    pub authorization: String,
}

/// The decisions in a `list_app_permissions` result; `None` when it is not one.
pub fn parse_permissions(result: &Value) -> Option<Vec<Decision>> {
    let entries = json_of(result)?.get("entries")?.as_array()?.clone();
    Some(
        entries
            .iter()
            .filter_map(|entry| {
                Some(Decision {
                    bundle_id: entry["bundle_id"].as_str()?.to_owned(),
                    service: entry["service"].as_str()?.to_owned(),
                    authorization: entry["authorization"].as_str()?.to_owned(),
                })
            })
            .collect(),
    )
}

/// What the device can do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Kinds {
    push: bool,
    permissions: bool,
    status_bar: bool,
    keychain: bool,
}

impl Kinds {
    fn any(self) -> bool {
        self.push || self.permissions || self.status_bar || self.keychain
    }

    /// The Mac's rule: an iOS or iPadOS simulator does all of it, Android the permissions and
    /// the status bar, and other devices none.
    fn of(context: &Context) -> Self {
        if context.is_android() {
            return Self {
                permissions: true,
                status_bar: true,
                ..Self::default()
            };
        }
        let kind = context
            .row
            .map(|row| row.kind.as_str())
            .or(context.meta.device.kind.as_deref());
        let simulator = kind.is_none_or(|kind| kind == "simulator")
            && context.platform().is_some_and(|platform| {
                platform.eq_ignore_ascii_case("ios") || platform.eq_ignore_ascii_case("ipados")
            });
        Self {
            push: simulator,
            permissions: simulator,
            status_bar: simulator,
            keychain: simulator,
        }
    }

    /// Those this Tether has the tool for.
    fn offered(context: &Context) -> Self {
        let can = Self::of(context);
        Self {
            push: can.push && context.has("send_push_notification"),
            permissions: can.permissions && context.has("set_app_permission"),
            status_bar: can.status_bar && context.has("set_status_bar"),
            keychain: can.keychain && context.has("reset_keychain"),
        }
    }
}

/// The list open over the tab's rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choosing {
    App,
    Service,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Load {
    Idle,
    Loading,
    Ready,
    Failed(String),
}

pub struct AppActions {
    apps: Vec<App>,
    listing: Load,
    /// The bundle id of the app acted on.
    target: Option<String>,
    decisions: Vec<Decision>,
    reading: Load,
    title: String,
    body: String,
    /// A payload typed in place of the title and body.
    payload: Option<String>,
    /// The chosen service's name in the tool.
    service: &'static str,
    bar: StatusBar,
    form: Form<Id>,
    list: Form<Id>,
    choosing: Option<Choosing>,
    /// The row a menu or a prompt in the status row is about.
    asking: Option<Id>,
    /// What is being done, and since when.
    busy: Option<(String, Instant)>,
}

impl Default for AppActions {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            listing: Load::Idle,
            target: None,
            decisions: Vec::new(),
            reading: Load::Idle,
            title: TITLE.into(),
            body: BODY.into(),
            payload: None,
            service: "all",
            bar: StatusBar::default(),
            form: Form::default(),
            list: Form::default(),
            choosing: None,
            asking: None,
            busy: None,
        }
    }
}

fn services(android: bool) -> &'static [(&'static str, &'static str)] {
    if android {
        &ANDROID_SERVICES
    } else {
        &APPLE_SERVICES
    }
}

fn service_title(name: &str, android: bool) -> &str {
    services(android)
        .iter()
        .find(|(service, _)| *service == name)
        .map_or(name, |(_, title)| title)
}

/// The app a payload says it is for.
fn payload_target(payload: &str) -> Option<String> {
    let value: Value = serde_json::from_str(payload).ok()?;
    let name = value.get(TARGET_KEY)?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

impl AppActions {
    fn list_apps(&mut self, context: &Context, effects: &mut Effects) {
        let kinds = Kinds::offered(context);
        if !(kinds.push || kinds.permissions) || !context.has("list_apps") {
            return;
        }
        let mut arguments = Map::new();
        arguments.insert("include_system".into(), json!(true));
        arguments.insert("format".into(), json!("json"));
        effects.call(Ask::read(LIST, "list_apps", arguments));
        if self.listing != Load::Ready {
            self.listing = Load::Loading;
        }
    }

    fn read_permissions(&mut self, context: &Context, effects: &mut Effects) {
        if !Kinds::offered(context).permissions || !context.has("list_app_permissions") {
            return;
        }
        let Some(target) = &self.target else {
            return;
        };
        let mut arguments = Map::new();
        arguments.insert("bundle_id".into(), json!(target));
        effects.call(Ask::read(PERMISSIONS, "list_app_permissions", arguments));
        if self.reading != Load::Ready {
            self.reading = Load::Loading;
        }
    }

    fn choose_app(&mut self, bundle_id: String, context: &Context, effects: &mut Effects) {
        if self.target.as_deref() == Some(&bundle_id) {
            return;
        }
        self.target = Some(bundle_id);
        self.decisions.clear();
        self.reading = Load::Idle;
        self.read_permissions(context, effects);
    }

    fn app_name(&self, bundle_id: &str) -> String {
        self.apps
            .iter()
            .find(|app| app.bundle_id == bundle_id)
            .map_or_else(|| bundle_id.to_owned(), |app| app.name.clone())
    }

    /// The rows, or those of the list open over them.
    fn items(&self, context: &Context) -> Vec<Item<Id>> {
        match self.choosing {
            Some(choosing) => self.listed(choosing, context),
            None => self.rows(context),
        }
    }

    fn rows(&self, context: &Context) -> Vec<Item<Id>> {
        let kinds = Kinds::offered(context);
        let android = context.is_android();
        let mut items = Vec::new();
        if kinds.push || kinds.permissions {
            items.push(Item::Heading("Target App".into()));
            let control = match &self.target {
                Some(target) => Control::Picker(Some(self.app_name(target))),
                None if self.listing == Load::Loading => Control::Text(None, "Loading Apps…"),
                None => Control::Text(None, "Choose an App"),
            };
            items.push(Item::row(Id::App, "App", control));
            if let Some(target) = &self.target {
                items.push(Item::Note(target.clone()));
            }
            if let Load::Failed(why) = &self.listing {
                items.push(Item::Note(why.clone()));
            }
        }
        if kinds.push {
            items.push(Item::Heading("Push Notification".into()));
            let text = |value: &str| Control::Text(Some(value.to_owned()), "");
            items.push(Item::row(Id::Title, "Title", text(&self.title)));
            items.push(Item::row(Id::Body, "Body", text(&self.body)));
            items.push(Item::row(
                Id::Payload,
                "Payload",
                Control::Text(self.payload.clone(), "from Title and Body"),
            ));
            if self.payload.is_some() {
                items.push(Item::Note(
                    "Title and Body are not used while a payload is given.".into(),
                ));
            }
            items.push(Item::row(Id::Send, "Send", Control::Button));
        }
        if kinds.permissions {
            self.permission_rows(context, &mut items);
        }
        if kinds.status_bar {
            self.status_rows(context, android, &mut items);
        }
        if kinds.keychain {
            items.push(Item::Heading("Keychain".into()));
            items.push(Item::row(Id::Keychain, "Reset Keychain…", Control::Button));
            items.push(Item::Note(
                "Every app on the device loses the passwords and tokens it saved.".into(),
            ));
        }
        items
    }

    fn permission_rows(&self, context: &Context, items: &mut Vec<Item<Id>>) {
        let android = context.is_android();
        items.push(Item::Heading("Permissions".into()));
        items.push(Item::row(
            Id::Service,
            if android { "Permission" } else { "Service" },
            Control::Picker(Some(service_title(self.service, android).to_owned())),
        ));
        for (action, label) in [("grant", "Grant"), ("revoke", "Revoke"), ("reset", "Reset")] {
            items.push(Item::row(Id::Permit(action), label, Control::Button));
        }
        items.push(Item::Note(
            if android {
                "Revoking a runtime permission may stop the app."
            } else {
                "The device may quit the app when its permissions change."
            }
            .into(),
        ));
        if self.target.is_none() || !context.has("list_app_permissions") {
            return;
        }
        match &self.reading {
            Load::Failed(why) => items.push(Item::Note(why.clone())),
            Load::Ready => {
                let mut recorded = self
                    .decisions
                    .iter()
                    .filter(|decision| Some(&decision.bundle_id) == self.target.as_ref())
                    .peekable();
                if recorded.peek().is_none() {
                    items.push(Item::Note("No recorded permission decisions.".into()));
                }
                items.extend(recorded.map(|decision| {
                    let mut state = decision.authorization.chars();
                    let state: String = state.next().map_or_else(String::new, |first| {
                        first.to_uppercase().chain(state).collect()
                    });
                    Item::Note(format!(
                        "{}: {state}",
                        service_title(&decision.service, android)
                    ))
                }));
            }
            Load::Idle | Load::Loading => {}
        }
    }

    fn status_rows(&self, context: &Context, android: bool, items: &mut Vec<Item<Id>>) {
        let typed = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        let picker = |bar: Bar| {
            let title = bar.titles()[self.bar.picked(bar)];
            Item::row(
                Id::Bar(bar),
                bar.label(),
                Control::Picker(Some(title.to_owned())),
            )
        };
        items.push(Item::Heading("Status Bar".into()));
        items.push(Item::row(Id::Clean, "Clean (9:41)", Control::Button));
        items.push(Item::row(
            Id::Time,
            "Time",
            Control::Text(typed(&self.bar.time), "Real"),
        ));
        items.extend([Bar::Network, Bar::Wifi, Bar::Cellular].map(picker));
        if !android {
            items.push(picker(Bar::Carrier));
            if self.bar.picked(Bar::Carrier) == CUSTOM_CARRIER {
                items.push(Item::row(
                    Id::CarrierName,
                    "Carrier Name",
                    Control::Text(typed(&self.bar.carrier_name), "Carrier"),
                ));
            }
        }
        items.push(picker(Bar::Battery));
        let level = typed(&self.bar.level).map(|level| format!("{level}%"));
        items.push(Item::row(
            Id::Level,
            "Battery Level",
            Control::Text(level, "Real"),
        ));
        if context.has("clear_status_bar") {
            items.push(Item::row(Id::ResetBar, "Reset", Control::Button));
        }
        items.push(Item::row(Id::Apply, "Apply", Control::Button));
        if android {
            items.push(Item::Note("Uses Android System UI Demo Mode.".into()));
        }
    }

    fn listed(&self, choosing: Choosing, context: &Context) -> Vec<Item<Id>> {
        let android = context.is_android();
        match choosing {
            Choosing::App => {
                let mut items = vec![
                    Item::Heading("Choose an App".into()),
                    Item::row(Id::TypeApp, "Type a Bundle ID…", Control::Button),
                ];
                items.extend(self.apps.iter().map(|app| Item::Entry {
                    id: Id::Listed(app.bundle_id.clone()),
                    title: app.name.clone(),
                    detail: app.bundle_id.clone(),
                }));
                items
            }
            Choosing::Service => {
                let title = if android { "Permission" } else { "Service" };
                let mut items = vec![Item::Heading(title.into())];
                items.extend(services(android).iter().map(|(name, title)| {
                    let mark = (*name == self.service).then(|| "✓".to_owned());
                    Item::row(
                        Id::Listed((*name).to_owned()),
                        *title,
                        Control::Text(mark, ""),
                    )
                }));
                items
            }
        }
    }

    fn open_list(&mut self, choosing: Choosing) {
        self.list = Form::default();
        self.choosing = Some(choosing);
    }

    /// Asks Tether to do something, saying `doing` while it runs.
    fn act(
        &mut self,
        tag: u32,
        tool: &'static str,
        arguments: Map<String, Value>,
        doing: String,
        context: &Context,
        effects: &mut Effects,
    ) {
        if !context.has(tool) {
            effects.say(format!("This Tether does not offer {tool}."));
            return;
        }
        effects.call(Ask::act(tag, tool, arguments));
        self.busy = Some((doing, context.now));
    }

    /// The notification to send: the payload typed, or one made of the title and body.
    fn notification(&self) -> Result<Value, String> {
        let Some(text) = &self.payload else {
            return Ok(json!({"aps": {
                "alert": {"title": self.title, "body": self.body},
                "badge": 1,
                "sound": "default",
            }}));
        };
        match serde_json::from_str::<Value>(text) {
            Ok(value) if value.get("aps").is_some_and(Value::is_object) => Ok(value),
            Ok(_) => Err("The payload needs an \"aps\" object.".into()),
            Err(error) => Err(format!("The payload is not JSON: {error}")),
        }
    }

    fn send(&mut self, context: &Context, effects: &mut Effects) {
        let Some(target) = self.target.clone() else {
            effects.say("Choose an app first.");
            return;
        };
        match self.notification() {
            Ok(payload) => {
                let mut arguments = Map::new();
                arguments.insert("bundle_id".into(), json!(target));
                arguments.insert("payload".into(), payload);
                let doing = format!("Sending to {}", self.app_name(&target));
                self.act(
                    PUSH,
                    "send_push_notification",
                    arguments,
                    doing,
                    context,
                    effects,
                );
            }
            Err(why) => effects.say(why),
        }
    }

    fn permit(&mut self, action: &str, context: &Context, effects: &mut Effects) {
        let Some(target) = self.target.clone() else {
            effects.say("Choose an app first.");
            return;
        };
        let mut arguments = Map::new();
        arguments.insert("action".into(), json!(action));
        arguments.insert("service".into(), json!(self.service));
        arguments.insert("bundle_id".into(), json!(target));
        let doing = "Changing the permission".to_owned();
        self.act(
            PERMIT,
            "set_app_permission",
            arguments,
            doing,
            context,
            effects,
        );
    }

    fn apply(&mut self, context: &Context, effects: &mut Effects) {
        let arguments = self.bar.arguments(context.is_android());
        // Everything real is no override at all.
        let (tag, tool) = if arguments.is_empty() {
            (CLEAR, "clear_status_bar")
        } else {
            (APPLY, "set_status_bar")
        };
        let doing = "Changing the status bar".to_owned();
        self.act(tag, tool, arguments, doing, context, effects);
    }

    fn menu(&mut self, bar: Bar, effects: &mut Effects) {
        let choices = bar
            .titles()
            .into_iter()
            .zip(CHOICE_KEYS.chars())
            .enumerate()
            .map(|(index, (title, key))| (key, title.to_owned(), index as u32))
            .collect();
        effects.ui = Some(Ui::Menu {
            title: bar.label().to_owned(),
            choices,
        });
        self.asking = Some(Id::Bar(bar));
    }

    fn prompt(&mut self, id: Id, label: &str, text: String, effects: &mut Effects) {
        effects.ui = Some(Ui::Prompt {
            label: label.to_owned(),
            text,
            id: TYPED,
        });
        self.asking = Some(id);
    }

    /// Return, Space or a click on the row `id`.
    fn activate(&mut self, id: Id, context: &Context, effects: &mut Effects) {
        match id {
            Id::App => self.open_list(Choosing::App),
            Id::Service => self.open_list(Choosing::Service),
            Id::TypeApp => {
                let text = self.target.clone().unwrap_or_default();
                self.prompt(id, "Bundle ID", text, effects);
            }
            Id::Listed(name) => match self.choosing.take() {
                Some(Choosing::App) => self.choose_app(name, context, effects),
                Some(Choosing::Service) => {
                    if let Some((service, _)) = services(context.is_android())
                        .iter()
                        .find(|(service, _)| *service == name)
                    {
                        self.service = service;
                    }
                }
                None => {}
            },
            Id::Title => {
                let text = self.title.clone();
                self.prompt(id, "Title", text, effects);
            }
            Id::Body => {
                let text = self.body.clone();
                self.prompt(id, "Body", text, effects);
            }
            Id::Payload => {
                let text = self.payload.clone().unwrap_or_default();
                self.prompt(id, "Payload JSON (empty for Title and Body)", text, effects);
            }
            Id::Send => self.send(context, effects),
            Id::Permit(action) => self.permit(action, context, effects),
            Id::Clean => {
                self.bar = StatusBar::clean();
                let mut arguments = Map::new();
                arguments.insert("clean".into(), json!(true));
                let doing = "Changing the status bar".to_owned();
                self.act(APPLY, "set_status_bar", arguments, doing, context, effects);
            }
            Id::Time => {
                let text = self.bar.time.clone();
                self.prompt(
                    id,
                    "Time, such as 9:41 (empty for the real one)",
                    text,
                    effects,
                );
            }
            Id::Bar(bar) => self.menu(bar, effects),
            Id::CarrierName => {
                let text = self.bar.carrier_name.clone();
                self.prompt(id, "Carrier Name", text, effects);
            }
            Id::Level => {
                let text = self.bar.level.clone();
                self.prompt(
                    id,
                    "Battery Level, 0 to 100 (empty for the real one)",
                    text,
                    effects,
                );
            }
            Id::ResetBar => {
                let doing = "Resetting the status bar".to_owned();
                self.act(
                    CLEAR,
                    "clear_status_bar",
                    Map::new(),
                    doing,
                    context,
                    effects,
                );
            }
            Id::Apply => self.apply(context, effects),
            Id::Keychain => {
                let doing = "Resetting the keychain".to_owned();
                self.act(
                    KEYCHAIN,
                    "reset_keychain",
                    Map::new(),
                    doing,
                    context,
                    effects,
                );
            }
        }
    }

    /// Left or right on the row `id`.
    fn step(&mut self, id: Id, by: isize, context: &Context, effects: &mut Effects) {
        let next =
            |at: usize, count: usize| at.saturating_add_signed(by).min(count.saturating_sub(1));
        match id {
            Id::App => {
                let at = self
                    .apps
                    .iter()
                    .position(|app| Some(&app.bundle_id) == self.target.as_ref());
                let to = at.map_or(0, |at| next(at, self.apps.len()));
                if let Some(app) = self.apps.get(to) {
                    self.choose_app(app.bundle_id.clone(), context, effects);
                }
            }
            Id::Service => {
                let services = services(context.is_android());
                let at = services
                    .iter()
                    .position(|(service, _)| *service == self.service)
                    .unwrap_or(0);
                self.service = services[next(at, services.len())].0;
            }
            Id::Bar(bar) => {
                let at = self.bar.picked(bar);
                self.bar.picked[bar as usize] = next(at, bar.titles().len());
            }
            _ => {}
        }
    }

    /// What was typed into the prompt about `id`.
    fn typed(&mut self, id: Id, text: &str, context: &Context, effects: &mut Effects) {
        let trimmed = text.trim();
        match id {
            Id::TypeApp if trimmed.contains(char::is_whitespace) => {
                effects.say("A bundle ID has no spaces.");
            }
            Id::TypeApp if !trimmed.is_empty() => {
                self.choosing = None;
                self.choose_app(trimmed.to_owned(), context, effects);
            }
            Id::Title => self.title = text.to_owned(),
            Id::Body => self.body = text.to_owned(),
            Id::Payload => {
                self.payload = Some(trimmed.to_owned()).filter(|text| !text.is_empty());
                if let Err(why) = self.notification() {
                    effects.say(why);
                } else if let Some(target) = self.payload.as_deref().and_then(payload_target) {
                    self.choose_app(target, context, effects);
                }
            }
            Id::Time => self.bar.time = trimmed.to_owned(),
            Id::CarrierName => self.bar.carrier_name = trimmed.to_owned(),
            Id::Level => {
                let level = trimmed.trim_end_matches('%').trim();
                if level.is_empty() || level.parse::<u8>().is_ok_and(|level| level <= 100) {
                    self.bar.level = level.to_owned();
                } else {
                    effects.say("The battery level must be a whole number from 0 to 100.");
                }
            }
            _ => {}
        }
    }

    fn reload(&mut self, context: &Context, effects: &mut Effects) {
        self.list_apps(context, effects);
        self.read_permissions(context, effects);
    }
}

impl Tab for AppActions {
    fn title(&self) -> &'static str {
        "App Actions"
    }

    fn short(&self) -> &'static str {
        "Actions"
    }

    fn unavailable(&self, context: &Context) -> Option<String> {
        if !context.is_android() && context.platform().is_none() {
            return Some("Reading the device…".into());
        }
        if !Kinds::of(context).any() {
            return Some(format!(
                "App Actions are not available on {}: they are for iOS simulators and Android.",
                context.name()
            ));
        }
        if !Kinds::offered(context).any() {
            return Some(
                "This Tether has no app action tools (send_push_notification, set_app_permission, set_status_bar, reset_keychain)."
                    .into(),
            );
        }
        context.is_off().then(|| {
            format!(
                "{} is not running: start it to use App Actions.",
                context.name()
            )
        })
    }

    fn reset(&mut self) {
        *self = Self::default();
    }

    fn due(&mut self, context: &Context, effects: &mut Effects) {
        if self.listing == Load::Idle {
            self.list_apps(context, effects);
        }
    }

    fn deadline(&self) -> Option<Instant> {
        // The clock of an action running.
        self.busy
            .as_ref()
            .map(|(_, since)| *since + Duration::from_secs(since.elapsed().as_secs() + 1))
    }

    fn answer(&mut self, tag: u32, answer: Answer, context: &Context, effects: &mut Effects) {
        let failure = |answer: Answer| match answer {
            Answer::Done(_) => "Tether's answer could not be read.".to_owned(),
            Answer::Failed(text) => text,
            Answer::Declined => "Declined.".into(),
            Answer::Missing(tool) => format!("This Tether does not offer {tool}."),
        };
        match tag {
            LIST => {
                let parsed = match &answer {
                    Answer::Done(result) => apps::parse(result),
                    _ => None,
                };
                let Some(mut apps) = parsed else {
                    self.listing = Load::Failed(failure(answer));
                    return;
                };
                // The Mac's order: the developer's apps first, each group by name.
                apps.sort_by_key(|app| (!app.developer, app.name.to_lowercase()));
                self.apps = apps;
                self.listing = Load::Ready;
                if self.target.is_none() {
                    let developer = || self.apps.iter().filter(|app| app.developer);
                    let first = developer()
                        .find(|app| app.running)
                        .or_else(|| developer().next());
                    if let Some(app) = first {
                        self.choose_app(app.bundle_id.clone(), context, effects);
                    }
                }
            }
            PERMISSIONS => {
                let parsed = match &answer {
                    Answer::Done(result) => parse_permissions(result),
                    _ => None,
                };
                match parsed {
                    Some(decisions) => {
                        self.decisions = decisions;
                        self.reading = Load::Ready;
                    }
                    None => self.reading = Load::Failed(failure(answer)),
                }
            }
            _ => {
                let doing = self.busy.take().map(|(doing, _)| doing).unwrap_or_default();
                match answer {
                    Answer::Done(result) => {
                        if tag == CLEAR {
                            self.bar = StatusBar::default();
                        }
                        effects
                            .say(first_line(&result).unwrap_or_else(|| format!("{doing}: done.")));
                    }
                    Answer::Declined => effects.say(format!("{doing}: declined.")),
                    other => effects.say(failure(other)),
                }
                if tag == PERMIT {
                    self.read_permissions(context, effects);
                }
            }
        }
    }

    fn key(&mut self, key: Key, context: &Context, effects: &mut Effects) -> bool {
        if key == Key::Control('r') {
            self.reload(context, effects);
            return true;
        }
        if self.choosing.is_some() && key == Key::Escape {
            self.choosing = None;
            return true;
        }
        let items = self.items(context);
        let form = if self.choosing.is_some() {
            &mut self.list
        } else {
            &mut self.form
        };
        match form.key(key, &items) {
            Some(Act::Moved) => {}
            Some(Act::Activate(id)) => self.activate(id, context, effects),
            Some(Act::Step(id, by)) => self.step(id, by, context, effects),
            None => return false,
        }
        true
    }

    fn click(&mut self, line: usize, context: &Context, effects: &mut Effects) {
        let form = if self.choosing.is_some() {
            &mut self.list
        } else {
            &mut self.form
        };
        if let Some(id) = form.click(line) {
            self.activate(id, context, effects);
        }
    }

    fn scroll(&mut self, by: isize) {
        if self.choosing.is_some() {
            self.list.scroll(by);
        } else {
            self.form.scroll(by);
        }
    }

    fn chosen(&mut self, id: u32, text: Option<String>, context: &Context, effects: &mut Effects) {
        let Some(row) = self.asking.take() else {
            return;
        };
        if id == TYPED {
            if let Some(text) = text {
                self.typed(row, &text, context, effects);
            }
        } else if let Id::Bar(bar) = row
            && (id as usize) < bar.titles().len()
        {
            self.bar.picked[bar as usize] = id as usize;
        }
    }

    fn draw(&mut self, width: usize, rows: usize, focused: bool, context: &Context) -> Vec<String> {
        let items = self.items(context);
        if items.is_empty() {
            return wrap(
                "No app actions are available on this device.",
                width.saturating_sub(2),
            )
            .into_iter()
            .map(|line| dim(&format!(" {line}"), width))
            .collect();
        }
        let footer = self.busy.as_ref().map(|(doing, since)| {
            let seconds = context.now.saturating_duration_since(*since).as_secs();
            format!(
                "\x1b[1m{}\x1b[0m",
                fit_text(&format!(" {doing}… {seconds} s"), width)
            )
        });
        let form = if self.choosing.is_some() {
            &mut self.list
        } else {
            &mut self.form
        };
        form.draw(&items, footer, width, rows, focused)
    }

    fn hint(&self, _: &Context) -> String {
        if self.choosing.is_some() {
            return "Return chooses · Esc goes back".into();
        }
        let what = match self.form.chosen() {
            Some(Id::App | Id::Service) => "Return lists · ←/→ steps",
            Some(Id::Bar(_)) => "Return chooses · ←/→ steps",
            Some(Id::Send) => "Return sends",
            Some(Id::Permit(_) | Id::Clean | Id::ResetBar | Id::Apply) => "Return does it",
            Some(Id::Keychain) => "Return resets",
            _ => "Return types",
        };
        format!("{what} · ^R reloads")
    }
}

#[cfg(test)]
mod tests {
    use super::super::calls::tests::text;
    use super::super::tests::context;
    use super::super::{Mirror, strip};
    use super::*;
    use crate::watch::Meta;
    use crate::watch::sidebar::Row;

    const TOOLS: [&str; 7] = [
        "list_apps",
        "send_push_notification",
        "set_app_permission",
        "list_app_permissions",
        "set_status_bar",
        "clear_status_bar",
        "reset_keychain",
    ];

    /// A tab, the device it shows and the tools there are.
    struct Fixture {
        tab: AppActions,
        row: Row,
        meta: Meta,
        mirror: Mirror,
        tools: Vec<String>,
    }

    impl Fixture {
        fn new(kind: &str, platform: &str) -> Self {
            Self {
                tab: AppActions::default(),
                row: Row {
                    id: "00000000-0000-0000-0000-00000000A001".into(),
                    name: "Test Device".into(),
                    kind: kind.into(),
                    platform: platform.into(),
                    os: "26.1".into(),
                    state: "booted".into(),
                    reason: None,
                },
                meta: Meta::default(),
                mirror: Mirror::default(),
                tools: TOOLS.map(str::to_owned).to_vec(),
            }
        }

        fn simulator() -> Self {
            Self::new("simulator", "iOS").loaded()
        }

        fn with<T>(&mut self, then: impl FnOnce(&mut AppActions, &Context) -> T) -> T {
            let context = context(Some(&self.row), &self.meta, &self.mirror, &self.tools);
            then(&mut self.tab, &context)
        }

        fn due(&mut self) -> Effects {
            let mut effects = Effects::default();
            self.with(|tab, context| tab.due(context, &mut effects));
            effects
        }

        fn answer(&mut self, tag: u32, answer: Answer) -> Effects {
            let mut effects = Effects::default();
            self.with(|tab, context| tab.answer(tag, answer, context, &mut effects));
            effects
        }

        /// With the apps listed.
        fn loaded(mut self) -> Self {
            self.due();
            self.answer(LIST, Answer::Done(app_list()));
            self
        }

        fn key(&mut self, key: Key) -> Effects {
            let mut effects = Effects::default();
            assert!(
                self.with(|tab, context| tab.key(key, context, &mut effects)),
                "{key:?}"
            );
            effects
        }

        fn chosen(&mut self, id: u32, text: Option<&str>) -> Effects {
            let mut effects = Effects::default();
            let text = text.map(str::to_owned);
            self.with(|tab, context| tab.chosen(id, text, context, &mut effects));
            effects
        }

        /// The lines without styles or trailing spaces.
        fn draw(&mut self, width: usize, rows: usize) -> Vec<String> {
            let lines = self.with(|tab, context| tab.draw(width, rows, true, context));
            lines
                .iter()
                .map(|line| {
                    assert_eq!(strip(line).chars().count(), width, "{:?}", strip(line));
                    strip(line).trim_end().to_owned()
                })
                .collect()
        }

        /// The line that starts with `label`, among the rows drawn.
        fn line(&mut self, label: &str) -> usize {
            let lines = self.draw(60, 200);
            lines
                .iter()
                // Rows are indented by two, titles by one.
                .position(|line| {
                    line.strip_prefix("  ").is_some_and(|rest| {
                        rest.strip_prefix(label)
                            .is_some_and(|after| after.is_empty() || after.starts_with("  "))
                    })
                })
                .unwrap_or_else(|| panic!("no {label} in {lines:#?}"))
        }

        /// Return on the row `label`.
        fn activate(&mut self, label: &str) -> Effects {
            let line = self.line(label);
            let form = if self.tab.choosing.is_some() {
                &mut self.tab.list
            } else {
                &mut self.tab.form
            };
            form.click(line).expect("a row");
            self.key(Key::Enter)
        }

        /// Left or right on the row `label`.
        fn step(&mut self, label: &str, key: Key) -> Effects {
            let line = self.line(label);
            self.tab.form.click(line).expect("a row");
            self.key(key)
        }

        /// Return on `label`, then `text` typed into the prompt it opens.
        fn type_in(&mut self, label: &str, text: &str) -> Effects {
            let asked = self.activate(label);
            assert!(
                matches!(asked.ui, Some(Ui::Prompt { .. })),
                "{:?}",
                asked.ui
            );
            self.chosen(TYPED, Some(text))
        }
    }

    fn app_list() -> Value {
        let app = |name: &str, id: &str, developer: bool, running: bool| {
            json!({"name": name, "bundleId": id, "system": !developer, "developer": developer,
                   "removable": developer, "running": running})
        };
        text(
            &json!({"apps": [
                app("Maps", "com.apple.Maps", false, true),
                app("Zeta", "com.example.zeta", true, true),
                app("Alpha", "com.example.alpha", true, false),
            ]})
            .to_string(),
            false,
        )
    }

    fn sent(effects: &Effects) -> Vec<(&'static str, Value)> {
        effects
            .calls
            .iter()
            .map(|ask| (ask.tool, Value::Object(ask.arguments.clone())))
            .collect()
    }

    fn headings(lines: &[String]) -> Vec<&str> {
        lines
            .iter()
            .filter(|line| line.starts_with(' ') && !line.starts_with("  "))
            .map(|line| line.trim())
            .collect()
    }

    #[test]
    fn an_ios_simulator_has_the_macs_sections_in_order() {
        let mut tab = Fixture::simulator();
        let lines = tab.draw(60, 200);
        assert_eq!(
            headings(&lines),
            [
                "Target App",
                "Push Notification",
                "Permissions",
                "Status Bar",
                "Keychain"
            ]
        );
        for row in [
            "App",
            "Title",
            "Body",
            "Payload",
            "Send",
            "Service",
            "Grant",
            "Revoke",
            "Reset",
            "Clean (9:41)",
            "Time",
            "Data Network",
            "Wi-Fi",
            "Cellular",
            "Carrier",
            "Battery",
            "Battery Level",
            "Apply",
            "Reset Keychain…",
        ] {
            tab.line(row);
        }
    }

    #[test]
    fn android_has_the_permissions_and_the_status_bar_only() {
        for kind in ["emulator", "physical"] {
            let mut tab = Fixture::new(kind, "android").loaded();
            let lines = tab.draw(60, 200);
            assert_eq!(
                headings(&lines),
                ["Target App", "Permissions", "Status Bar"]
            );
            tab.line("Permission");
            let text = lines.join("\n");
            assert!(!text.contains("Carrier"), "{text}");
            assert!(text.contains("Uses Android System UI Demo Mode."), "{text}");
        }
    }

    #[test]
    fn devices_without_app_actions_say_so() {
        for (kind, platform) in [
            ("physical", "iOS"),
            ("simulator", "watchOS"),
            ("simulator", "tvOS"),
        ] {
            let mut tab = Fixture::new(kind, platform);
            let why = tab.with(|tab, context| tab.unavailable(context));
            assert!(why.expect("why").contains("not available on Test Device"));
            assert!(tab.due().calls.is_empty());
        }
    }

    #[test]
    fn missing_tools_and_a_stopped_device_are_said() {
        let mut tab = Fixture::new("simulator", "iOS");
        tab.tools = vec!["list_apps".into()];
        let why = tab.with(|tab, context| tab.unavailable(context));
        assert!(why.expect("why").contains("has no app action tools"));

        tab.tools = vec!["reset_keychain".into()];
        assert!(tab.with(|tab, context| tab.unavailable(context)).is_none());
        // Nothing to list apps for.
        assert!(tab.due().calls.is_empty());
        assert_eq!(headings(&tab.draw(60, 40)), ["Keychain"]);

        tab.row.state = "shutdown".into();
        let why = tab.with(|tab, context| tab.unavailable(context));
        assert!(why.expect("why").contains("not running"));
    }

    #[test]
    fn opening_lists_the_apps_and_reads_the_chosen_ones_permissions() {
        let mut tab = Fixture::new("simulator", "iOS");
        assert_eq!(
            sent(&tab.due()),
            [(
                "list_apps",
                json!({"include_system": true, "format": "json"})
            )]
        );
        assert!(tab.due().calls.is_empty());
        // The developer's running app is acted on first.
        let effects = tab.answer(LIST, Answer::Done(app_list()));
        assert_eq!(
            sent(&effects),
            [(
                "list_app_permissions",
                json!({"bundle_id": "com.example.zeta"})
            )]
        );
        tab.answer(
            PERMISSIONS,
            Answer::Done(text(
                r#"{"entries":[{"bundle_id":"com.example.zeta","service":"camera","authorization":"allowed"},
                               {"bundle_id":"com.example.other","service":"photos","authorization":"denied"}]}"#,
                false,
            )),
        );
        let lines = tab.draw(60, 200).join("\n");
        assert!(lines.contains("Camera: Allowed"), "{lines}");
        assert!(!lines.contains("Denied"), "{lines}");
        // Control-R reads both again.
        let effects = tab.key(Key::Control('r'));
        assert_eq!(effects.calls.len(), 2);
    }

    #[test]
    fn no_decisions_and_an_unreadable_list_are_said() {
        let mut tab = Fixture::simulator();
        tab.answer(PERMISSIONS, Answer::Done(text(r#"{"entries":[]}"#, false)));
        let lines = tab.draw(60, 200).join("\n");
        assert!(
            lines.contains("No recorded permission decisions."),
            "{lines}"
        );
        tab.answer(
            PERMISSIONS,
            Answer::Failed("This device does not support listing permissions.".into()),
        );
        let lines = tab.draw(60, 200).join("\n");
        assert!(lines.contains("does not support listing"), "{lines}");

        let mut tab = Fixture::new("simulator", "iOS");
        tab.due();
        tab.answer(LIST, Answer::Failed("The apps could not be listed.".into()));
        let lines = tab.draw(60, 200).join("\n");
        assert!(lines.contains("Choose an App"), "{lines}");
        assert!(lines.contains("could not be listed."), "{lines}");
        tab.answer(LIST, Answer::Done(text("not JSON", false)));
        assert!(tab.draw(60, 200).join("\n").contains("could not be read"));
    }

    #[test]
    fn the_app_is_chosen_from_the_list_stepped_or_typed() {
        let mut tab = Fixture::simulator();
        tab.activate("App");
        let lines = tab.draw(60, 200);
        let names: Vec<&str> = ["Alpha", "Zeta", "Maps"]
            .into_iter()
            .filter(|name| lines.iter().any(|line| line.trim() == *name))
            .collect();
        assert_eq!(names, ["Alpha", "Zeta", "Maps"]);
        let effects = tab.activate("Alpha");
        assert_eq!(
            sent(&effects),
            [(
                "list_app_permissions",
                json!({"bundle_id": "com.example.alpha"})
            )]
        );
        assert!(tab.tab.choosing.is_none());

        tab.step("App", Key::Right);
        assert_eq!(tab.tab.target.as_deref(), Some("com.example.zeta"));
        tab.step("App", Key::Left);
        assert_eq!(tab.tab.target.as_deref(), Some("com.example.alpha"));

        tab.activate("App");
        tab.key(Key::Escape);
        assert!(tab.tab.choosing.is_none());

        tab.activate("App");
        tab.type_in("Type a Bundle ID…", "com.example.typed");
        assert_eq!(tab.tab.target.as_deref(), Some("com.example.typed"));
        assert!(tab.tab.choosing.is_none());
        tab.activate("App");
        let effects = tab.type_in("Type a Bundle ID…", "two words");
        assert_eq!(effects.say.as_deref(), Some("A bundle ID has no spaces."));
    }

    #[test]
    fn a_notification_is_made_of_the_title_and_body_or_of_a_payload() {
        let mut tab = Fixture::simulator();
        tab.type_in("Title", "Build ready");
        tab.type_in("Body", "Version 2 is out.");
        let effects = tab.activate("Send");
        assert_eq!(
            sent(&effects),
            [(
                "send_push_notification",
                json!({"bundle_id": "com.example.zeta", "payload": {"aps": {
                    "alert": {"title": "Build ready", "body": "Version 2 is out."},
                    "badge": 1, "sound": "default"}}})
            )]
        );
        assert!(tab.draw(60, 40).join("\n").contains("Sending to Zeta…"));
        let effects = tab.answer(PUSH, Answer::Done(text("Sent a push notification.", false)));
        assert_eq!(effects.say.as_deref(), Some("Sent a push notification."));

        let effects = tab.type_in("Payload", "{\"aps\"");
        assert!(
            effects
                .say
                .expect("why")
                .starts_with("The payload is not JSON")
        );
        assert!(tab.activate("Send").calls.is_empty());
        let effects = tab.type_in("Payload", "{}");
        assert_eq!(
            effects.say.as_deref(),
            Some("The payload needs an \"aps\" object.")
        );

        // A payload that names its app chooses it.
        let payload = r#"{"aps":{"badge":2},"Simulator Target Bundle":"com.example.alpha"}"#;
        tab.type_in("Payload", payload);
        let effects = tab.activate("Send");
        assert_eq!(effects.calls[0].arguments["bundle_id"], "com.example.alpha");
        assert_eq!(
            effects.calls[0].arguments["payload"]["aps"],
            json!({"badge": 2})
        );

        tab.type_in("Payload", "");
        assert!(tab.tab.payload.is_none());
    }

    #[test]
    fn permissions_are_granted_revoked_and_reset_and_read_again() {
        let mut tab = Fixture::simulator();
        tab.activate("Service");
        tab.activate("Camera");
        assert!(tab.draw(60, 200).join("\n").contains("Camera ▾"));
        for (row, action) in [("Grant", "grant"), ("Revoke", "revoke"), ("Reset", "reset")] {
            // "Reset" is also the status bar's: the first is this one.
            let effects = tab.activate(row);
            assert_eq!(
                sent(&effects),
                [(
                    "set_app_permission",
                    json!({"action": action, "service": "camera",
                           "bundle_id": "com.example.zeta"})
                )]
            );
            let effects = tab.answer(PERMIT, Answer::Done(text("Done.", false)));
            assert_eq!(effects.say.as_deref(), Some("Done."));
            assert_eq!(effects.calls[0].tool, "list_app_permissions");
        }
        tab.step("Service", Key::Right);
        assert_eq!(tab.tab.service, "notifications");
        let effects = tab.answer(PERMIT, Answer::Declined);
        assert!(effects.say.expect("why").ends_with("declined."));
    }

    #[test]
    fn nothing_is_done_to_no_app() {
        let mut tab = Fixture::new("simulator", "iOS");
        for row in ["Send", "Grant"] {
            let effects = tab.activate(row);
            assert!(effects.calls.is_empty());
            assert_eq!(effects.say.as_deref(), Some("Choose an app first."));
        }
    }

    #[test]
    fn the_clean_status_bar_and_its_reset() {
        let mut tab = Fixture::simulator();
        let effects = tab.activate("Clean (9:41)");
        assert_eq!(sent(&effects), [("set_status_bar", json!({"clean": true}))]);
        let lines = tab.draw(60, 200).join("\n");
        for value in [
            "9:41",
            "‹",
            "Wi-Fi ▾",
            "3 Bars ▾",
            "4 Bars ▾",
            "Charged ▾",
            "100%",
        ] {
            assert!(value == "‹" || lines.contains(value), "{value} in {lines}");
        }
        tab.answer(APPLY, Answer::Done(text("Set.", false)));

        // "Reset" under Status Bar, below the permissions' one.
        let lines = tab.draw(60, 200);
        let line = lines
            .iter()
            .rposition(|line| line.trim() == "Reset")
            .expect("Reset");
        tab.tab.form.click(line);
        let effects = tab.key(Key::Enter);
        assert_eq!(sent(&effects), [("clear_status_bar", json!({}))]);
        tab.answer(CLEAR, Answer::Done(text("Removed.", false)));
        assert_eq!(tab.tab.bar, StatusBar::default());
    }

    #[test]
    fn apply_sends_what_the_controls_show() {
        let mut tab = Fixture::simulator();
        // All real: no override.
        assert_eq!(
            sent(&tab.activate("Apply")),
            [("clear_status_bar", json!({}))]
        );
        tab.type_in("Time", "10:00");
        let menu = tab.activate("Data Network");
        let Some(Ui::Menu { title, choices }) = menu.ui else {
            panic!("a menu");
        };
        assert_eq!(title, "Data Network");
        assert_eq!(choices.len(), 12);
        assert_eq!(choices[8], ('9', "5G".to_owned(), 8));
        tab.chosen(8, Some(""));
        tab.step("Wi-Fi", Key::Right);
        tab.step("Cellular", Key::Right);
        tab.step("Cellular", Key::Right);
        tab.step("Cellular", Key::Left);
        tab.step("Carrier", Key::Right);
        tab.step("Carrier", Key::Right);
        tab.step("Carrier", Key::Right);
        tab.type_in("Carrier Name", "Test Net");
        tab.activate("Battery");
        tab.chosen(3, Some(""));
        tab.type_in("Battery Level", "55%");
        let effects = tab.activate("Apply");
        assert_eq!(
            sent(&effects),
            [(
                "set_status_bar",
                json!({"time": "10:00", "data_network": "5g", "wifi_mode": "active",
                       "wifi_bars": 3, "cellular_mode": "active", "cellular_bars": 4,
                       "operator_name": "Test Net", "battery_state": "discharging",
                       "battery_level": 55})
            )]
        );
        let effects = tab.type_in("Battery Level", "120");
        assert!(effects.say.expect("why").contains("from 0 to 100"));
        assert_eq!(tab.tab.bar.level, "55");
    }

    #[test]
    fn the_keychain_is_reset_by_tether_which_asks() {
        let mut tab = Fixture::simulator();
        let effects = tab.activate("Reset Keychain…");
        assert!(effects.ui.is_none());
        assert_eq!(sent(&effects), [("reset_keychain", json!({}))]);
        let effects = tab.answer(KEYCHAIN, Answer::Declined);
        assert_eq!(
            effects.say.as_deref(),
            Some("Resetting the keychain: declined.")
        );
    }

    #[test]
    fn a_click_does_what_return_does() {
        let mut tab = Fixture::simulator();
        let line = tab.line("Send");
        let mut effects = Effects::default();
        tab.with(|tab, context| tab.click(line, context, &mut effects));
        assert_eq!(effects.calls[0].tool, "send_push_notification");
    }

    #[test]
    fn every_line_is_as_wide_as_the_panel() {
        let mut tab = Fixture::simulator();
        for width in [20, 32, 48] {
            tab.draw(width, 20);
            tab.activate("App");
            tab.draw(width, 20);
            tab.key(Key::Escape);
        }
    }

    #[test]
    fn a_decision_without_its_parts_is_left_out() {
        let result = text(
            r#"{"entries":[{"service":"camera"},{"bundle_id":"a","service":"camera","authorization":"denied"}]}"#,
            false,
        );
        assert_eq!(parse_permissions(&result).expect("list").len(), 1);
        assert_eq!(parse_permissions(&text("{}", false)), None);
    }
}
