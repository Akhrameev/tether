//! The person's side of `tether watch` when it controls the device: the toolbar row, the mouse
//! over the picture, the keyboard, and Tether's questions about calls.
//!
//! Keys are the viewer's shortcuts (each toolbar button's key, `?` for the list, `q` to quit)
//! until the Keyboard button is on; then what is typed goes to the device, Control-] gives the
//! keyboard back and Control-C still quits. A question from Tether is shown in the status row,
//! anything typed before it appeared is thrown away, and only y, n, Return or Esc answer it.

use std::io;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use tether_core::terminal::{Question, Reply};

use super::control::{Call, Controls, Notice, Screen as Facing};
use super::frame::{self, Bezel, Family};
use super::gesture::{Map, Spot, Tracker};
use super::input::{self, Button as MouseButton, Input, Key, MouseKind, Parser};
use super::kitty::{Cells, Window};
use super::toolbar::{self, Action, Bar, Button};
use super::{Meta, Screen};

/// How long a message stays in the status row.
const MESSAGE_SHOWN: Duration = Duration::from_secs(6);

/// What the view does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Go,
    Quit,
}

/// What is on screen, as the input needs it.
pub struct Picture<'a> {
    pub cells: Option<Cells>,
    pub bezel: Option<&'a Bezel>,
    pub meta: &'a Meta,
    pub size: Option<(u32, u32)>,
}

impl Picture<'_> {
    fn facing(&self) -> Facing {
        Facing {
            points: self.meta.points,
            landscape: self.size.is_some_and(|(width, height)| width > height),
        }
    }

    fn family(&self) -> Family {
        let (width, height) = self.meta.points.unwrap_or_else(|| {
            self.size
                .map_or((1.0, 2.0), |(w, h)| (f64::from(w), f64::from(h)))
        });
        frame::family(&self.meta.device, width, height)
    }
}

/// What the status row ends with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tail {
    Text(String),
    /// A question, which takes the whole row.
    Question(String),
}

pub struct Interaction<'a> {
    controls: &'a mut dyn Controls,
    tools: Vec<String>,
    /// The mouse reports pixels.
    pixels: bool,
    parser: Parser,
    tracker: Tracker,
    /// The buttons for the device on screen, and what they were worked out for.
    buttons: Vec<Button>,
    buttons_for: Option<(Meta, Family)>,
    bar: Option<Bar>,
    bar_for: Option<(u16, usize)>,
    hover: Option<Action>,
    pressed: Option<Action>,
    capture: bool,
    help: bool,
    message: Option<(String, Instant)>,
    asking: Option<(Question, Sender<Option<Reply>>)>,
    drawn_bar: String,
}

impl<'a> Interaction<'a> {
    /// `tools` are the names of this Tether's tools; `pixels` says the terminal reports the mouse
    /// in pixels.
    pub fn new(controls: &'a mut dyn Controls, tools: Vec<String>, pixels: bool) -> Self {
        Self {
            controls,
            tools,
            pixels,
            parser: Parser::default(),
            tracker: Tracker::default(),
            buttons: Vec::new(),
            buttons_for: None,
            bar: None,
            bar_for: None,
            hover: None,
            pressed: None,
            capture: false,
            help: false,
            message: None,
            asking: None,
            drawn_bar: String::new(),
        }
    }

    /// The terminal modes the view turns on: mouse reports, in pixels when the terminal has
    /// them, and marked pastes.
    pub fn modes(&self) -> Vec<u8> {
        let mut modes = input::MOUSE_ON.to_vec();
        if self.pixels {
            modes.extend_from_slice(input::PIXELS_ON);
        }
        modes.extend_from_slice(input::PASTE_ON);
        modes
    }

    fn has(&self, tool: &str) -> bool {
        self.tools.iter().any(|name| name == tool)
    }

    /// Works the buttons out again when the device or its shape changed, and lays them out for
    /// the window.
    fn arrange(&mut self, picture: &Picture, columns: u16, name: &str) {
        let key = (picture.meta.clone(), picture.family());
        if self.buttons_for.as_ref() != Some(&key) {
            let tools = self.tools.clone();
            let has = move |tool: &str| tools.iter().any(|name| name == tool);
            self.buttons = toolbar::buttons(&key.0.device, key.1, &has);
            self.buttons_for = Some(key);
            self.bar_for = None;
        }
        let shape = (columns, self.buttons.len());
        if self.bar_for != Some(shape) {
            self.bar = Some(Bar::lay_out(name, &self.buttons, columns));
            self.bar_for = Some(shape);
        }
    }

    /// Draws the toolbar on the first row when it changed; `again` draws it anyway, after the
    /// screen was cleared.
    pub fn draw_bar(
        &mut self,
        screen: &mut dyn Screen,
        picture: &Picture,
        name: &str,
        again: bool,
    ) -> io::Result<()> {
        let window = screen.window();
        self.arrange(picture, window.columns, name);
        let Some(bar) = &self.bar else {
            return Ok(());
        };
        let active: &[Action] = if self.capture {
            &[Action::Keyboard]
        } else {
            &[]
        };
        let line = bar.draw(1, self.hover, self.pressed, active);
        if again || line != self.drawn_bar {
            screen.write(line.as_bytes())?;
            self.drawn_bar = line;
        }
        Ok(())
    }

    /// The end of the status row.
    pub fn tail(&mut self, now: Instant) -> Tail {
        if let Some((question, _)) = &self.asking {
            return Tail::Question(prompt(question));
        }
        if self
            .message
            .as_ref()
            .is_some_and(|(_, since)| now.duration_since(*since) > MESSAGE_SHOWN)
        {
            self.message = None;
        }
        if self.help {
            return Tail::Text(toolbar::help(&self.buttons));
        }
        if let Some((message, _)) = &self.message {
            return Tail::Text(message.clone());
        }
        if self.capture {
            return Tail::Text("typing into the device · Control-] stops · Control-C quits".into());
        }
        let overflow = self.bar.as_ref().is_some_and(|bar| bar.overflow);
        Tail::Text(if overflow {
            "more buttons: ? lists every key · q to quit".into()
        } else {
            "? for keys · q to quit".into()
        })
    }

    fn say(&mut self, message: impl Into<String>, now: Instant) {
        self.message = Some((message.into(), now));
    }

    /// Takes in what the terminal sent.
    pub fn input(&mut self, bytes: &[u8], window: Window, picture: &Picture, now: Instant) -> Flow {
        for input in self.parser.feed(bytes) {
            if self.read(input, window, picture, now) == Flow::Quit {
                return Flow::Quit;
            }
        }
        Flow::Go
    }

    fn read(&mut self, input: Input, window: Window, picture: &Picture, now: Instant) -> Flow {
        if self.asking.is_some() {
            if let Input::Key(key) = input {
                return self.answer(key);
            }
            return Flow::Go;
        }
        match input {
            Input::Key(key) if self.capture => self.typed(key, now),
            Input::Key(key) => self.shortcut(key, now),
            Input::Paste(text) if self.capture => {
                self.send(Call::Type(text), now);
                Flow::Go
            }
            Input::Paste(_) => {
                self.say("Turn on Keyboard (k) to paste into the device.", now);
                Flow::Go
            }
            Input::Mouse(mouse) => {
                self.mouse(mouse, window, picture, now);
                Flow::Go
            }
        }
    }

    fn answer(&mut self, key: Key) -> Flow {
        let reply = match key {
            Key::Char('y' | 'Y') => Some(Reply::Yes),
            Key::Enter if matches!(self.asking, Some((Question::HandOver { .. }, _))) => {
                Some(Reply::Yes)
            }
            Key::Char('n' | 'N') | Key::Enter | Key::Escape => Some(Reply::No),
            Key::Control('c') => {
                self.asking = None;
                return Flow::Quit;
            }
            _ => return Flow::Go,
        };
        if let Some((_, answer)) = self.asking.take() {
            let _ = answer.send(reply);
        }
        Flow::Go
    }

    fn typed(&mut self, key: Key, now: Instant) -> Flow {
        let name = match key {
            Key::Control('c') => return Flow::Quit,
            Key::Control(']') => {
                self.capture = false;
                return Flow::Go;
            }
            Key::Char(character) => {
                self.send(Call::Type(character.to_string()), now);
                return Flow::Go;
            }
            Key::Enter => "return",
            Key::Tab => "tab",
            Key::Backspace => "delete",
            Key::Escape => "escape",
            Key::Up => "up",
            Key::Down => "down",
            Key::Left => "left",
            Key::Right => "right",
            Key::Home => "home",
            Key::End => "end",
            Key::PageUp => "pageup",
            Key::PageDown => "pagedown",
            Key::Control(_) | Key::Delete => return Flow::Go,
        };
        self.send(Call::Key(name), now);
        Flow::Go
    }

    fn shortcut(&mut self, key: Key, now: Instant) -> Flow {
        match key {
            Key::Char('q') | Key::Control('c') | Key::Escape => Flow::Quit,
            Key::Char(character) => {
                if let Some(action) = toolbar::action_for(&self.buttons, character) {
                    self.act(action, now);
                }
                Flow::Go
            }
            _ => Flow::Go,
        }
    }

    fn act(&mut self, action: Action, now: Instant) {
        match action {
            Action::Keyboard => {
                self.capture = !self.capture;
                self.help = false;
            }
            Action::Keys => self.help = !self.help,
            _ => self.send(Call::Act(action), now),
        }
    }

    fn send(&mut self, call: Call, now: Instant) {
        if !self.controls.send(call) {
            self.say(
                "Too much at once: Tether is still busy with what was sent.",
                now,
            );
        }
    }

    /// The cell under a mouse report, from 0.
    fn cell(&self, window: Window, x: u32, y: u32) -> (u32, u32) {
        match (self.pixels, frame::cell_size(window)) {
            (true, Some((width, height))) => (x / width, y / height),
            _ => (x, y),
        }
    }

    fn mouse(&mut self, mouse: input::Mouse, window: Window, picture: &Picture, now: Instant) {
        let (column, row) = self.cell(window, mouse.x, mouse.y);
        let on_bar = row == 0;
        let button = if on_bar {
            self.bar.as_ref().and_then(|bar| bar.at(column))
        } else {
            None
        };
        let map = picture
            .cells
            .map(|cells| Map::new(window, cells, picture.bezel, self.pixels));
        let has_home_button = picture
            .bezel
            .is_some_and(|bezel| bezel.home_button.is_some());
        match mouse.kind {
            MouseKind::Move => self.hover = button,
            MouseKind::Press(MouseButton::Middle) => {}
            MouseKind::Press(pressed) => {
                if on_bar {
                    self.pressed = button;
                    return;
                }
                let Some(map) = map else {
                    return;
                };
                let right = pressed == MouseButton::Right;
                match map.locate(mouse.x, mouse.y, has_home_button) {
                    Spot::Screen(pos) => self.tracker.press(pos, right, false, now),
                    Spot::Below(pos) if !right => self.tracker.press(pos, false, true, now),
                    Spot::HomeButton => self.send(Call::Act(Action::Home), now),
                    Spot::Below(_) | Spot::Outside => {}
                }
            }
            MouseKind::Drag => {
                if self.pressed.is_some() {
                    self.hover = button;
                } else if let Some(map) = map {
                    self.tracker.moved(&map, map.follow(mouse.x, mouse.y), now);
                }
            }
            MouseKind::Release => {
                if let Some(pressed) = self.pressed.take() {
                    if button == Some(pressed) {
                        self.act(pressed, now);
                    }
                    return;
                }
                let Some(map) = map else {
                    self.tracker.cancel();
                    return;
                };
                let at = map.follow(mouse.x, mouse.y);
                if let Some(gesture) = self.tracker.release(&map, at, now) {
                    self.send(Call::Gesture(gesture, picture.facing()), now);
                }
            }
            MouseKind::Wheel(right, down) => {
                if self.tracker.pressed() {
                    return;
                }
                let Some(map) = map else {
                    return;
                };
                if let Spot::Screen(pos) = map.locate(mouse.x, mouse.y, has_home_button) {
                    let call = if picture.meta.device.is_watch() && self.has("rotate_crown") {
                        Call::Crown(f64::from(down))
                    } else {
                        Call::Wheel(pos, (f64::from(right), f64::from(down)), picture.facing())
                    };
                    self.send(call, now);
                }
            }
        }
    }

    /// Takes what the calls' thread has to say. A question throws away what was typed before it
    /// appeared, so that only keys pressed after seeing it answer it.
    pub fn notices(&mut self, screen: &mut dyn Screen, now: Instant) {
        while let Some(notice) = self.controls.take() {
            match notice {
                Notice::Done(Some(text)) | Notice::Failed(text) => self.say(text, now),
                Notice::Done(None) => {}
                Notice::Declined(label) => self.say(format!("{label} declined."), now),
                Notice::Question(question, answer) => {
                    screen.discard_input();
                    self.parser.reset();
                    self.tracker.cancel();
                    self.pressed = None;
                    self.help = false;
                    // Only one call runs at a time, so an earlier question is no longer asked.
                    self.asking = Some((question, answer));
                }
            }
        }
    }
}

/// A question in one line, with how to answer it.
fn prompt(question: &Question) -> String {
    match question {
        Question::Approve {
            title,
            detail,
            erases_data,
            ..
        } => {
            let mut line = title.clone();
            if let Some(detail) = detail {
                line.push_str(&format!(" {detail}"));
            }
            if *erases_data {
                line.push_str(" This cannot be undone.");
            }
            line.push_str(" Allow it this once? y/N");
            line
        }
        Question::HandOver {
            client,
            device,
            message,
        } => {
            let target = device
                .as_deref()
                .map(|name| format!(" on {name}"))
                .unwrap_or_default();
            format!("{client} needs you{target}: {message} Return when done, n if you will not.")
        }
    }
}
