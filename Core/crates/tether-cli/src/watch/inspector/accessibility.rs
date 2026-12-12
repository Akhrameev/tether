//! The Accessibility tab, as the Mac's: an **Audit** of the screen (`accessibility_audit`), its
//! findings by kind, and **VoiceOver** (TalkBack on Android), the screen's elements in the order
//! the reader reads them (`describe_ui`), stepped through and tapped.
//!
//! The finding chosen, and the element being read, are outlined on the mirror (see
//! [`super::super::outline`]) and their frames written in points.

use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::super::control::Screen;
use super::super::gesture::Pos;
use super::super::input::Key;
use super::super::outline::Outline;
use super::super::panel::fit_text;
use super::calls::all_text;
use super::table::{Line, Page, clean, result_of};
use super::{Answer, Ask, Context, Effects, Tab, json_of};

/// Kinds of call.
const AUDIT: u32 = 1;
const ORDER: u32 = 2;

/// Lines that can be chosen.
const LARGEST: u32 = 1;
const RUN: u32 = 2;
const BACK: u32 = 3;
const ACTIVATE: u32 = 4;
const ITEM: u32 = 100;

/// How long after a tap the screen is read again, as on the Mac.
const SETTLE: Duration = Duration::from_millis(900);

/// The findings' kinds, with the headings they are listed under.
const KINDS: [(&str, &str); 6] = [
    ("label", "Missing Labels"),
    ("touch-target", "Small Touch Targets"),
    ("contrast", "Low Contrast"),
    ("image", "Unlabelled Images"),
    ("duplicate-label", "Repeated Labels"),
    ("large-text", "Large Text"),
];

type Frame = [f64; 4];

fn frame(value: &Value) -> Option<Frame> {
    let number = |key: &str| value.get(key).and_then(Value::as_f64);
    Some([
        number("x")?,
        number("y")?,
        number("width")?,
        number("height")?,
    ])
}

fn size(value: &Value) -> Option<(f64, f64)> {
    Some((
        value.pointer("/screen/width")?.as_f64()?,
        value.pointer("/screen/height")?.as_f64()?,
    ))
}

fn text_of(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(clean)
}

/// "x 16, y 96 · 361 × 44".
fn frame_text([x, y, width, height]: Frame) -> String {
    let number = |value: f64| (value * 10.0).round() / 10.0;
    format!(
        "x {}, y {} · {} × {}",
        number(x),
        number(y),
        number(width),
        number(height)
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub role: String,
    pub label: Option<String>,
    pub identifier: Option<String>,
    pub frame: Frame,
}

impl Element {
    /// `Button "Close"`.
    fn name(&self) -> String {
        match self.label.as_ref().or(self.identifier.as_ref()) {
            Some(label) => format!("{} \"{label}\"", self.role),
            None => self.role.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub check: String,
    /// "error", "warning" or "notice".
    pub severity: String,
    pub title: String,
    pub why: Option<String>,
    pub fix: Option<String>,
    pub detail: Option<String>,
    pub estimated: bool,
    pub elements: Vec<Element>,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub screen: Option<(f64, f64)>,
    pub checked: u64,
    /// By kind, then errors first.
    pub issues: Vec<Issue>,
    pub notes: Vec<String>,
    /// The report as Tether writes it, to copy.
    pub text: String,
}

impl Report {
    /// "2 errors, 1 warning", or that there are none.
    fn summary(&self) -> String {
        if self.issues.is_empty() {
            return format!("No issues in {} elements", self.checked);
        }
        let counts: Vec<String> = ["error", "warning", "notice"]
            .iter()
            .filter_map(|severity| {
                let count = self
                    .issues
                    .iter()
                    .filter(|i| i.severity == *severity)
                    .count();
                let plural = if count == 1 { "" } else { "s" };
                (count > 0).then(|| format!("{count} {severity}{plural}"))
            })
            .collect();
        counts.join(", ")
    }
}

pub fn parse_report(result: &Value) -> Option<Report> {
    let value = json_of(result)?;
    let issues = value.get("issues")?.as_array()?;
    let mut issues: Vec<Issue> = issues
        .iter()
        .filter_map(|issue| {
            Some(Issue {
                check: text_of(issue, "check")?,
                severity: text_of(issue, "severity")?,
                title: text_of(issue, "title")?,
                why: text_of(issue, "why"),
                fix: text_of(issue, "fix"),
                detail: text_of(issue, "detail"),
                estimated: issue.get("estimated").and_then(Value::as_bool) == Some(true),
                elements: issue
                    .get("elements")?
                    .as_array()?
                    .iter()
                    .filter_map(|element| {
                        Some(Element {
                            role: text_of(element, "role").unwrap_or_else(|| "Element".into()),
                            label: text_of(element, "label"),
                            identifier: text_of(element, "identifier"),
                            frame: frame(element.get("frame")?)?,
                        })
                    })
                    .collect(),
            })
        })
        .collect();
    issues.sort_by_key(|issue| {
        let kind = KINDS.iter().position(|(check, _)| *check == issue.check);
        let severity = ["error", "warning", "notice"]
            .iter()
            .position(|s| *s == issue.severity);
        (kind.unwrap_or(KINDS.len()), severity)
    });
    Some(Report {
        screen: size(&value),
        checked: value
            .get("elementsChecked")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        issues,
        notes: value
            .get("notes")
            .and_then(Value::as_array)
            .map(|notes| notes.iter().filter_map(Value::as_str).map(clean).collect())
            .unwrap_or_default(),
        text: value
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    })
}

/// One stop of the reading order.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub announcement: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub hint: Option<String>,
    pub traits: Vec<String>,
    pub heading: bool,
    pub frame: Frame,
    /// Where activating it taps.
    pub point: (f64, f64),
}

#[derive(Debug, Clone, Default)]
pub struct Order {
    pub screen: (f64, f64),
    pub omitted: u64,
    pub stops: Vec<Stop>,
}

pub fn parse_order(result: &Value) -> Option<Order> {
    let value = json_of(result)?;
    let stops = value.get("stops")?.as_array()?;
    Some(Order {
        screen: size(&value)?,
        omitted: value.get("omitted").and_then(Value::as_u64).unwrap_or(0),
        stops: stops
            .iter()
            .filter_map(|stop| {
                let point = stop.get("activation_point")?;
                Some(Stop {
                    announcement: text_of(stop, "announcement").unwrap_or_default(),
                    label: text_of(stop, "label"),
                    value: text_of(stop, "value"),
                    hint: text_of(stop, "hint"),
                    traits: stop
                        .get("traits")
                        .and_then(Value::as_array)
                        .map(|t| t.iter().filter_map(Value::as_str).map(clean).collect())
                        .unwrap_or_default(),
                    heading: stop.get("heading").and_then(Value::as_bool) == Some(true),
                    frame: frame(stop.get("frame")?)?,
                    point: (point.get("x")?.as_f64()?, point.get("y")?.as_f64()?),
                })
            })
            .collect(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Section {
    #[default]
    Audit,
    Reader,
}

#[derive(Default)]
pub struct Accessibility {
    section: Section,
    largest: bool,
    show_all: bool,
    /// Since when an audit has run.
    auditing: Option<Instant>,
    report: Option<Report>,
    audit_failed: Option<String>,
    /// The finding open.
    open: Option<usize>,
    audit_page: Page,
    order: Option<Order>,
    order_failed: Option<String>,
    reading: bool,
    /// The reading order was asked for since the section was last opened.
    asked: bool,
    reread: Option<Instant>,
    at: usize,
    order_page: Page,
    /// Lines above the reading order at the last draw.
    header: usize,
}

fn reader(context: &Context) -> &'static str {
    if context.is_android() {
        "TalkBack"
    } else {
        "VoiceOver"
    }
}

impl Accessibility {
    fn run_audit(&mut self, context: &Context, effects: &mut Effects) {
        if self.auditing.is_some() {
            return;
        }
        if !context.has("accessibility_audit") {
            effects.say("This Tether does not offer accessibility_audit.");
            return;
        }
        let mut arguments = Map::new();
        arguments.insert("format".into(), json!("json"));
        if self.largest {
            arguments.insert("largest_text".into(), json!(true));
        }
        effects.call(Ask::read(AUDIT, "accessibility_audit", arguments));
        self.auditing = Some(context.now);
        self.audit_failed = None;
        self.open = None;
    }

    fn read_order(&mut self, context: &Context, effects: &mut Effects) {
        self.asked = true;
        if self.reading || !context.has("describe_ui") {
            return;
        }
        let mut arguments = Map::new();
        arguments.insert("reading_order".into(), json!(true));
        arguments.insert("format".into(), json!("json"));
        effects.call(Ask::read(ORDER, "describe_ui", arguments));
        self.reading = true;
    }

    fn stops(&self) -> &[Stop] {
        self.order.as_ref().map_or(&[], |order| &order.stops)
    }

    /// Reads the stop `to`, held within the order.
    fn go(&mut self, to: usize) {
        let count = self.stops().len();
        if count > 0 {
            self.at = to.min(count - 1);
            self.order_page.choose(ITEM + self.at as u32);
        }
    }

    /// To the next heading after this stop, or the one before it.
    fn go_heading(&mut self, forward: bool) {
        let stops = self.stops();
        let found = if forward {
            (self.at + 1..stops.len()).find(|&i| stops[i].heading)
        } else {
            (0..self.at.min(stops.len()))
                .rev()
                .find(|&i| stops[i].heading)
        };
        if let Some(found) = found {
            self.go(found);
        }
    }

    /// Taps the stop being read, and reads the screen again once it has settled.
    fn activate(&mut self, context: &Context, effects: &mut Effects) {
        let Some(order) = &self.order else { return };
        let Some(stop) = order.stops.get(self.at) else {
            return;
        };
        if !context.has("tap") {
            effects.say("This Tether does not offer tap.");
            return;
        }
        let (width, height) = order.screen;
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        effects.tap = Some((
            Pos {
                x: stop.point.0 / width,
                y: stop.point.1 / height,
            },
            Screen {
                points: Some(order.screen),
                landscape: width > height,
            },
        ));
        self.reread = Some(context.now + SETTLE);
    }

    fn press(&mut self, action: u32, context: &Context, effects: &mut Effects) {
        match action {
            LARGEST => self.largest = !self.largest,
            RUN => self.run_audit(context, effects),
            BACK => {
                let open = self.open.take();
                self.audit_page.reset();
                if let Some(open) = open {
                    self.audit_page.choose(ITEM + open as u32);
                }
            }
            ACTIVATE => self.activate(context, effects),
            item if item >= ITEM => {
                let index = (item - ITEM) as usize;
                match self.section {
                    Section::Audit => {
                        self.open = Some(index);
                        self.audit_page.reset();
                    }
                    Section::Reader => self.go(index),
                }
            }
            _ => {}
        }
    }

    fn switch(&mut self, to: Section) {
        self.section = to;
        self.asked = false;
    }

    /// The finding chosen or open.
    fn finding(&self) -> Option<&Issue> {
        let report = self.report.as_ref()?;
        let index = self.open.or_else(|| {
            self.audit_page
                .chosen()?
                .checked_sub(ITEM)
                .map(|i| i as usize)
        })?;
        report.issues.get(index)
    }

    fn audit_lines(&self, width: usize, context: &Context) -> Vec<Line> {
        if let (Some(_), Some(issue)) = (self.open, self.finding()) {
            return detail_lines(issue, width);
        }
        let largest = if context.is_android() {
            "Largest Font Size"
        } else {
            "Largest Text Size"
        };
        let state = if self.largest { "On" } else { "Off" };
        let run = match self.auditing {
            Some(since) => format!(
                " ● Auditing… {} s",
                context.now.saturating_duration_since(since).as_secs()
            ),
            None => " ▶ Run Audit".into(),
        };
        let mut lines = vec![
            Line::styled(format!(" {largest:<19}{state}"), "").on(LARGEST),
            Line::styled(run, "1").on(RUN),
        ];
        if let Some(failed) = &self.audit_failed {
            lines.extend(Line::paragraph(failed, 1, width, "31"));
        }
        let Some(report) = &self.report else {
            if self.auditing.is_none() {
                lines.extend(Line::paragraph(
                    "Checks the screen the device shows now: labels, touch targets, text \
                     contrast, images and repeated labels.",
                    1,
                    width,
                    "2",
                ));
            }
            return lines;
        };
        lines.push(Line::blank());
        lines.extend(Line::paragraph(&report.summary(), 1, width, "1"));
        let mut kind = None;
        for (index, issue) in report.issues.iter().enumerate() {
            if kind != Some(&issue.check) {
                kind = Some(&issue.check);
                let title = KINDS
                    .iter()
                    .find(|(check, _)| *check == issue.check)
                    .map_or(issue.check.as_str(), |(_, title)| title);
                let count = report
                    .issues
                    .iter()
                    .filter(|other| other.check == issue.check)
                    .count();
                lines.push(Line::heading(&format!("{title} ({count})")));
            }
            let (mark, style) = match issue.severity.as_str() {
                "error" => ("✗", "31"),
                "warning" => ("!", "33"),
                _ => ("·", ""),
            };
            let action = ITEM + index as u32;
            lines.push(Line::styled(format!(" {mark} {}", issue.title), style).on(action));
            if !issue.elements.is_empty() {
                let names: Vec<String> = issue.elements.iter().map(Element::name).collect();
                lines.push(Line::dim(format!("   {}", names.join(", "))).on(action));
            }
        }
        if !report.notes.is_empty() {
            lines.push(Line::blank());
            for note in &report.notes {
                lines.extend(Line::paragraph(note, 1, width, "2"));
            }
        }
        lines
    }

    /// What stands above the reading order: the note and the element being read.
    fn now_reading(&self, width: usize, context: &Context) -> Vec<Line> {
        let reader = reader(context);
        let mut lines = Vec::new();
        if let Some(failed) = &self.order_failed {
            lines.extend(Line::paragraph(failed, 1, width, "31"));
        }
        let Some(stop) = self.stops().get(self.at) else {
            if self.reading {
                lines.push(Line::dim(" Reading the screen…"));
            } else if self.order.is_some() {
                lines.extend(Line::paragraph(
                    &format!("Nothing on screen for {reader} to read."),
                    1,
                    width,
                    "2",
                ));
            }
            return lines;
        };
        lines.push(Line::heading(&format!(
            "Now Reading · {} of {}",
            self.at + 1,
            self.stops().len()
        )));
        lines.extend(Line::paragraph(&stop.announcement, 1, width, "1"));
        let traits = (!stop.traits.is_empty()).then(|| stop.traits.join(", "));
        for (label, value) in [
            ("Label", stop.label.clone()),
            ("Value", stop.value.clone()),
            ("Traits", traits),
            ("Hint", stop.hint.clone()),
            ("Frame", Some(frame_text(stop.frame))),
        ] {
            if let Some(value) = value {
                lines.push(Line::labelled(label, value));
            }
        }
        lines
    }

    fn order_lines(&self, width: usize, context: &Context) -> Vec<Line> {
        let mut lines = Vec::new();
        if !self.stops().is_empty() {
            lines.push(Line::styled(" ◉ Activate (tap it)", "1").on(ACTIVATE));
            lines.push(Line::heading("Reading Order"));
        }
        for (index, stop) in self.stops().iter().enumerate() {
            let heading = if stop.heading { "1" } else { "" };
            lines.push(
                Line::styled(format!(" {:>3}. {}", index + 1, stop.announcement), heading)
                    .on(ITEM + index as u32),
            );
        }
        if let Some(order) = &self.order
            && order.omitted > 0
        {
            lines.push(Line::dim(format!(" {} more not shown", order.omitted)));
        }
        let reader = reader(context);
        lines.push(Line::blank());
        lines.extend(Line::paragraph(
            &format!(
                "Reproduces {reader} from the accessibility tree; it isn’t the real {reader}, and \
                 an app that sets its own reading order may be read differently."
            ),
            1,
            width,
            "2",
        ));
        lines
    }
}

/// One finding in full.
fn detail_lines(issue: &Issue, width: usize) -> Vec<Line> {
    let mut lines = vec![Line::styled(" ‹ Audit", "1").on(BACK)];
    lines.extend(Line::paragraph(&issue.title, 1, width, "1"));
    let mut severity = issue.severity.clone();
    if let Some(first) = severity.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    if issue.estimated {
        severity.push_str(" · Estimate");
    }
    lines.push(Line::dim(format!(" {severity}")));
    if let Some(detail) = &issue.detail {
        lines.extend(Line::paragraph(detail, 1, width, ""));
    }
    for element in &issue.elements {
        lines.push(Line::blank());
        lines.extend(Line::paragraph(&element.name(), 1, width, ""));
        if let Some(identifier) = &element.identifier {
            lines.extend(Line::paragraph(identifier, 3, width, "2"));
        }
        lines.extend(Line::paragraph(&frame_text(element.frame), 3, width, "2"));
    }
    for (title, text) in [
        ("Why it matters", &issue.why),
        ("How to fix it", &issue.fix),
    ] {
        if let Some(text) = text {
            lines.push(Line::blank());
            lines.push(Line::heading(title));
            lines.extend(Line::paragraph(text, 1, width, ""));
        }
    }
    lines
}

impl Tab for Accessibility {
    fn title(&self) -> &'static str {
        "Accessibility"
    }

    fn short(&self) -> &'static str {
        "A11y"
    }

    fn unavailable(&self, context: &Context) -> Option<String> {
        if !context.has("accessibility_audit") && !context.has("describe_ui") {
            return Some("This Tether does not check accessibility (accessibility_audit).".into());
        }
        context.is_off().then(|| {
            format!(
                "{} is not running: start it to check its accessibility.",
                context.name()
            )
        })
    }

    fn reset(&mut self) {
        *self = Self {
            section: self.section,
            largest: self.largest,
            ..Self::default()
        };
    }

    fn due(&mut self, context: &Context, effects: &mut Effects) {
        if self.section != Section::Reader {
            return;
        }
        if self.reread.is_some_and(|at| context.now >= at) {
            self.reread = None;
            self.read_order(context, effects);
        } else if !self.asked {
            self.read_order(context, effects);
        }
    }

    fn deadline(&self) -> Option<Instant> {
        // The clock of an audit, or the reading after a tap.
        let clock = self
            .auditing
            .map(|since| since + Duration::from_secs(since.elapsed().as_secs() + 1));
        let reread = self.reread.filter(|_| self.section == Section::Reader);
        [clock, reread].into_iter().flatten().min()
    }

    fn answer(&mut self, tag: u32, answer: Answer, _: &Context, effects: &mut Effects) {
        match tag {
            AUDIT => {
                self.auditing = None;
                match result_of(answer) {
                    Ok(result) => match parse_report(&result) {
                        Some(report) => {
                            effects.say(report.summary());
                            self.report = Some(report);
                            self.audit_page.reset();
                        }
                        None => self.audit_failed = Some(clean(&all_text(&result))),
                    },
                    Err(text) => self.audit_failed = Some(text),
                }
            }
            ORDER => {
                self.reading = false;
                match result_of(answer) {
                    Ok(result) => match parse_order(&result) {
                        Some(order) => {
                            self.order_failed = None;
                            self.order = Some(order);
                            self.go(self.at);
                        }
                        None => self.order_failed = Some(clean(&all_text(&result))),
                    },
                    Err(text) => self.order_failed = Some(text),
                }
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key, context: &Context, effects: &mut Effects) -> bool {
        if let Key::Char('<' | '>') = key {
            self.switch(match self.section {
                Section::Audit => Section::Reader,
                Section::Reader => Section::Audit,
            });
            return true;
        }
        match self.section {
            Section::Audit => match key {
                Key::Char('r') | Key::Control('r') => self.run_audit(context, effects),
                Key::Char('t') => self.largest = !self.largest,
                Key::Char('a') => self.show_all = !self.show_all,
                Key::Char('y') => match &self.report {
                    Some(report) => {
                        effects.copy = Some((report.text.clone(), "The report".into()));
                    }
                    None => effects.say("Run the audit first."),
                },
                Key::Escape | Key::Backspace if self.open.is_some() => {
                    self.press(BACK, context, effects);
                }
                Key::Enter => {
                    if let Some(action) = self.audit_page.chosen() {
                        self.press(action, context, effects);
                    }
                }
                key => return self.audit_page.key(key),
            },
            Section::Reader => match key {
                Key::Right | Key::Char('j') => self.go(self.at + 1),
                Key::Left | Key::Char('k') => self.go(self.at.saturating_sub(1)),
                Key::Down => self.go_heading(true),
                Key::Up => self.go_heading(false),
                Key::Home => self.go(0),
                Key::End => self.go(usize::MAX),
                Key::Enter | Key::Char(' ') => self.activate(context, effects),
                Key::Char('r') | Key::Control('r') => self.read_order(context, effects),
                key => return self.order_page.key(key),
            },
        }
        true
    }

    fn click(&mut self, line: usize, context: &Context, effects: &mut Effects) {
        // The row of sections.
        if line == 0 {
            self.switch(match self.section {
                Section::Audit => Section::Reader,
                Section::Reader => Section::Audit,
            });
            return;
        }
        let action = match self.section {
            Section::Audit => self.audit_page.click(line - 1),
            Section::Reader => line
                .checked_sub(1 + self.header)
                .and_then(|line| self.order_page.click(line)),
        };
        if let Some(action) = action {
            self.press(action, context, effects);
        }
    }

    fn scroll(&mut self, by: isize) {
        match self.section {
            Section::Audit => self.audit_page.scroll(by),
            Section::Reader => self.order_page.scroll(by),
        }
    }

    fn draw(&mut self, width: usize, rows: usize, focused: bool, context: &Context) -> Vec<String> {
        let mut bar = String::new();
        let mut plain = 0;
        for (section, title) in [
            (Section::Audit, "Audit"),
            (Section::Reader, reader(context)),
        ] {
            let text = format!(" {title} ");
            plain += text.chars().count();
            let style = if section == self.section { "7" } else { "2" };
            bar.push_str(&format!("\x1b[{style}m{text}\x1b[0m"));
        }
        let mut lines = vec![if plain <= width {
            format!("{bar}{}", " ".repeat(width - plain))
        } else {
            fit_text(" ‹ › sections", width)
        }];
        let room = rows.saturating_sub(1);
        match self.section {
            Section::Audit => {
                let page = self.audit_lines(width, context);
                lines.extend(self.audit_page.render(&page, width, room, focused));
            }
            Section::Reader => {
                let card = self.now_reading(width, context);
                // The order keeps a few rows however long the card is.
                self.header = card.len().min(room.saturating_sub(4));
                lines.extend(Page::default().render(&card, width, self.header, focused));
                let page = self.order_lines(width, context);
                lines.extend(
                    self.order_page
                        .render(&page, width, room - self.header, focused),
                );
            }
        }
        lines.truncate(rows);
        lines
    }

    fn hint(&self, _: &Context) -> String {
        match self.section {
            Section::Audit if self.open.is_some() => {
                "< > section · r run · y Copy Report · arrows scroll · Esc back".into()
            }
            Section::Audit => "< > section · r Run Audit · t largest text · Return opens · \
                               a Show All on Canvas · y Copy Report"
                .into(),
            Section::Reader => "< > section · ← → element · ↑ ↓ heading · Home End · \
                                Return Activate · r Refresh"
                .into(),
        }
    }

    fn outline(&self) -> Option<Outline> {
        match self.section {
            Section::Audit => {
                let report = self.report.as_ref()?;
                let issues: Vec<&Issue> = if self.show_all {
                    report.issues.iter().collect()
                } else {
                    self.finding().into_iter().collect()
                };
                let frames: Vec<Frame> = issues
                    .iter()
                    .flat_map(|issue| issue.elements.iter().map(|element| element.frame))
                    .collect();
                (!frames.is_empty()).then_some(Outline {
                    screen: report.screen?,
                    frames,
                })
            }
            Section::Reader => {
                let order = self.order.as_ref()?;
                Some(Outline {
                    screen: order.screen,
                    frames: vec![order.stops.get(self.at)?.frame],
                })
            }
        }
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

    fn tools() -> Vec<String> {
        ["accessibility_audit", "describe_ui", "tap"]
            .map(str::to_owned)
            .to_vec()
    }

    fn row(platform: &str) -> Row {
        Row {
            id: "00000000-0000-0000-0000-00000000A001".into(),
            name: "Test iPhone".into(),
            kind: "simulator".into(),
            platform: platform.into(),
            os: "26".into(),
            state: "booted".into(),
            reason: None,
        }
    }

    fn audit() -> Value {
        let element = |role: &str, label: Value, y: u32| {
            json!({"role": role, "label": label, "identifier": null,
                   "frame": {"x": 16, "y": y, "width": 30, "height": 30}})
        };
        text(
            &json!({
                "screen": {"width": 400, "height": 800}, "elementsChecked": 12,
                "contrastChecked": true,
                "issues": [
                    {"id": "b", "check": "touch-target", "severity": "warning",
                     "title": "Touch target is small", "why": "Hard to tap.",
                     "fix": "Make it 44×44.", "detail": "30×30 pt", "estimated": false,
                     "elements": [element("Button", json!("Close"), 100)]},
                    {"id": "a", "check": "label", "severity": "error",
                     "title": "Button has no label", "why": "Nothing is read.",
                     "fix": "Add a label.", "detail": null, "estimated": true,
                     "elements": [element("Button", Value::Null, 40)]}
                ],
                "notes": ["Contrast is estimated."], "text": "Audit: 1 error, 1 warning"
            })
            .to_string(),
            false,
        )
    }

    fn order() -> Value {
        let stop = |name: &str, heading: bool, y: u32| {
            json!({"announcement": name, "label": name, "traits": ["Button"],
                   "heading": heading,
                   "frame": {"x": 0, "y": y, "width": 400, "height": 40},
                   "activation_point": {"x": 200, "y": y + 20}})
        };
        text(
            &json!({"screen": {"width": 400, "height": 800}, "reader": "VoiceOver",
                    "omitted": 0,
                    "stops": [stop("Settings", true, 0), stop("General", false, 40),
                              stop("About", true, 80)]})
            .to_string(),
            false,
        )
    }

    fn drawn(tab: &mut Accessibility, width: usize, rows: usize, context: &Context) -> Vec<String> {
        tab.draw(width, rows, true, context)
            .iter()
            .map(|line| {
                let line = strip(line);
                assert_eq!(line.chars().count(), width, "{line:?}");
                line.trim_end().to_owned()
            })
            .collect()
    }

    fn has(lines: &[String], text: &str) -> bool {
        lines.iter().any(|line| line.contains(text))
    }

    #[test]
    fn the_audit_lists_findings_by_kind_and_opens_one() {
        let (meta, mirror, tools) = (Meta::default(), Mirror::default(), tools());
        let row = row("iOS");
        let context = context(Some(&row), &meta, &mirror, &tools);
        let mut tab = Accessibility::default();
        let mut effects = Effects::default();
        tab.due(&context, &mut effects);
        assert!(effects.calls.is_empty(), "nothing runs until asked");
        let lines = drawn(&mut tab, 60, 20, &context);
        assert!(
            has(&lines, "Audit") && has(&lines, "VoiceOver"),
            "{lines:?}"
        );
        assert!(has(&lines, "Largest Text Size  Off"), "{lines:?}");
        tab.key(Key::Char('t'), &context, &mut effects);
        tab.key(Key::Char('r'), &context, &mut effects);
        let ask = effects.calls.remove(0);
        assert_eq!(ask.tool, "accessibility_audit");
        assert_eq!(ask.arguments["largest_text"], json!(true));
        assert_eq!(ask.arguments["format"], json!("json"));
        assert!(has(&drawn(&mut tab, 60, 20, &context), "Auditing…"));
        tab.key(Key::Char('r'), &context, &mut effects);
        assert!(effects.calls.is_empty(), "one at a time");
        tab.answer(AUDIT, Answer::Done(audit()), &context, &mut effects);
        assert_eq!(effects.say.as_deref(), Some("1 error, 1 warning"));
        let lines = drawn(&mut tab, 60, 30, &context);
        let at = |text: &str| lines.iter().position(|l| l.contains(text)).unwrap();
        assert!(at("Missing Labels (1)") < at("Small Touch Targets (1)"));
        assert!(has(&lines, "✗ Button has no label"), "{lines:?}");
        assert!(has(&lines, "Button \"Close\""), "{lines:?}");
        assert!(has(&lines, "Contrast is estimated."), "{lines:?}");
        assert_eq!(tab.outline(), None, "no finding chosen yet");
        for _ in 0..2 {
            tab.key(Key::Down, &context, &mut effects);
        }
        assert_eq!(tab.outline().unwrap().frames, [[16.0, 40.0, 30.0, 30.0]]);
        tab.key(Key::Char('a'), &context, &mut effects);
        assert_eq!(tab.outline().unwrap().frames.len(), 2);
        tab.key(Key::Char('a'), &context, &mut effects);
        tab.key(Key::Enter, &context, &mut effects);
        let lines = drawn(&mut tab, 50, 30, &context);
        for expected in [
            "‹ Audit",
            "Error · Estimate",
            "x 16, y 40 · 30 × 30",
            "Why it matters",
            "Add a label.",
        ] {
            assert!(has(&lines, expected), "{expected}: {lines:?}");
        }
        assert!(tab.outline().is_some());
        tab.key(Key::Escape, &context, &mut effects);
        assert!(has(&drawn(&mut tab, 50, 30, &context), "Missing Labels"));
        tab.key(Key::Char('y'), &context, &mut effects);
        assert_eq!(effects.copy.take().unwrap().0, "Audit: 1 error, 1 warning");
    }

    #[test]
    fn the_reading_order_is_stepped_through_and_activated() {
        let (meta, mirror, tools) = (Meta::default(), Mirror::default(), tools());
        let row = row("iOS");
        let mut context = context(Some(&row), &meta, &mirror, &tools);
        let mut tab = Accessibility::default();
        let mut effects = Effects::default();
        tab.key(Key::Char('>'), &context, &mut effects);
        tab.due(&context, &mut effects);
        let ask = effects.calls.remove(0);
        assert_eq!(ask.tool, "describe_ui");
        assert_eq!(ask.arguments["reading_order"], json!(true));
        assert!(has(
            &drawn(&mut tab, 40, 30, &context),
            "Reading the screen"
        ));
        tab.answer(ORDER, Answer::Done(order()), &context, &mut effects);
        let lines = drawn(&mut tab, 60, 30, &context);
        for expected in [
            "Now Reading · 1 of 3",
            "Label          Settings",
            "Traits         Button",
            "Frame          x 0, y 0 · 400 × 40",
            "2. General",
        ] {
            assert!(has(&lines, expected), "{expected}: {lines:?}");
        }
        tab.key(Key::Right, &context, &mut effects);
        assert_eq!(tab.outline().unwrap().frames, [[0.0, 40.0, 400.0, 40.0]]);
        tab.key(Key::Down, &context, &mut effects);
        assert_eq!(tab.at, 2, "the next heading");
        tab.key(Key::Up, &context, &mut effects);
        assert_eq!(tab.at, 0);
        tab.key(Key::End, &context, &mut effects);
        assert_eq!(tab.at, 2);
        tab.key(Key::Left, &context, &mut effects);
        tab.key(Key::Enter, &context, &mut effects);
        let (pos, screen) = effects.tap.take().unwrap();
        assert_eq!((pos.x, pos.y), (0.5, 0.075));
        assert_eq!(screen.points, Some((400.0, 800.0)));
        // The screen is read again once it has settled.
        tab.due(&context, &mut effects);
        assert!(effects.calls.is_empty());
        assert_eq!(tab.deadline(), Some(context.now + SETTLE));
        context.now += SETTLE;
        tab.due(&context, &mut effects);
        assert_eq!(effects.calls.len(), 1);
        tab.answer(ORDER, Answer::Done(order()), &context, &mut effects);
        assert_eq!(tab.at, 1, "where it was");
        // A click on a stop reads it.
        let lines = drawn(&mut tab, 60, 30, &context);
        let line = lines.iter().position(|l| l.contains("3. About")).unwrap();
        tab.click(line, &context, &mut effects);
        assert_eq!(tab.at, 2);
    }

    #[test]
    fn errors_android_names_and_missing_tools_are_said() {
        let (meta, mirror) = (Meta::default(), Mirror::default());
        let none = Vec::new();
        let why = Accessibility::default().unavailable(&context(None, &meta, &mirror, &none));
        assert!(why.unwrap().contains("accessibility_audit"));
        let tools = tools();
        let row = row("android");
        let context = context(Some(&row), &meta, &mirror, &tools);
        let mut tab = Accessibility::default();
        let mut effects = Effects::default();
        let lines = drawn(&mut tab, 60, 20, &context);
        assert!(
            has(&lines, "TalkBack") && has(&lines, "Largest Font Size"),
            "{lines:?}"
        );
        tab.run_audit(&context, &mut effects);
        tab.answer(
            AUDIT,
            Answer::Failed("This device cannot be audited.".into()),
            &context,
            &mut effects,
        );
        assert!(has(&drawn(&mut tab, 60, 20, &context), "cannot be audited"));
        tab.run_audit(&context, &mut effects);
        let empty = json!({"screen": {"width": 400, "height": 800}, "elementsChecked": 5,
                           "issues": [], "notes": [], "text": ""});
        tab.answer(
            AUDIT,
            Answer::Done(text(&empty.to_string(), false)),
            &context,
            &mut effects,
        );
        assert!(has(
            &drawn(&mut tab, 60, 20, &context),
            "No issues in 5 elements"
        ));
        tab.key(Key::Char('>'), &context, &mut effects);
        tab.answer(
            ORDER,
            Answer::Failed("No accessibility tree.".into()),
            &context,
            &mut effects,
        );
        assert!(has(
            &drawn(&mut tab, 60, 20, &context),
            "No accessibility tree."
        ));
    }
}
