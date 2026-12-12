//! The rows a form tab is made of, as the cards of the Mac's inspector: toggles, pickers,
//! steppers, text fields, buttons and list entries, with section titles and notes around them.
//! A [`Form`] keeps one of them selected, scrolls so that it stays in view, and says what a key
//! or a click asks of it; the tab that owns it decides what that does.
//!
//! The selection is kept by the row's id, so it stays on the same control when rows come and go
//! after the values are read again.

use super::super::input::Key;
use super::super::panel::fit_text;
use super::{Cursor, dim, heading, middle, selected};

/// What a row does and the value it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    /// On or off; `None` when it could not be read.
    Toggle(Option<bool>),
    /// One of a few named values, chosen from a menu; `None` when it could not be read.
    Picker(Option<String>),
    /// A number moved down and up; `None` when it could not be read.
    Stepper(Option<String>),
    /// Text typed into a prompt; `None` when nothing is, with what would be shown instead.
    Text(Option<String>, &'static str),
    /// Something to do.
    Button,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item<I> {
    /// A section's title.
    Heading(String),
    /// A dim explanation, wrapped to the width.
    Note(String),
    Row {
        id: I,
        label: String,
        control: Control,
    },
    /// One item of a list: its name, and a dim line about it under the name.
    Entry {
        id: I,
        title: String,
        detail: String,
    },
}

impl<I> Item<I> {
    pub fn row(id: I, label: impl Into<String>, control: Control) -> Self {
        Self::Row {
            id,
            label: label.into(),
            control,
        }
    }

    fn id(&self) -> Option<&I> {
        match self {
            Self::Row { id, .. } | Self::Entry { id, .. } => Some(id),
            Self::Heading(_) | Self::Note(_) => None,
        }
    }
}

/// What a key asks of the selected row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act<I> {
    /// The selection moved.
    Moved,
    /// Return or Space on the row.
    Activate(I),
    /// Left (-1) or right (1) on the row.
    Step(I, isize),
}

#[derive(Debug, Clone)]
pub struct Form<I> {
    /// The selected row, and its place among the rows, used when it is no longer listed.
    chosen: Option<I>,
    cursor: Cursor,
    /// The first line drawn.
    top: usize,
    /// The row each drawn line belongs to.
    drawn: Vec<Option<I>>,
    /// The rows of the last draw, for the wheel.
    order: Vec<I>,
    /// How many lines the last draw had room for.
    page: usize,
}

impl<I> Default for Form<I> {
    fn default() -> Self {
        Self {
            chosen: None,
            cursor: Cursor::default(),
            top: 0,
            drawn: Vec::new(),
            order: Vec::new(),
            page: 1,
        }
    }
}

fn ids_of<I: Clone>(items: &[Item<I>]) -> Vec<I> {
    items.iter().filter_map(Item::id).cloned().collect()
}

/// `text` broken at spaces into lines of at most `width` characters; a longer word is cut.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// The value at the right of a row, as plain text.
fn value_of(control: &Control) -> String {
    let unread = || "—".to_owned();
    match control {
        Control::Toggle(Some(true)) => "● On".into(),
        Control::Toggle(Some(false)) => "○ Off".into(),
        Control::Toggle(None) => unread(),
        Control::Picker(Some(value)) => format!("{value} ▾"),
        Control::Stepper(Some(value)) => format!("‹ {value} ›"),
        Control::Picker(None) | Control::Stepper(None) => unread(),
        Control::Text(Some(text), _) => text.clone(),
        Control::Text(None, placeholder) => (*placeholder).to_owned(),
        Control::Button => String::new(),
    }
}

/// One row: the label at the left, the value against the right edge. The value takes at most two
/// thirds of the width and is cut in its middle past that.
fn row_line(label: &str, control: &Control, width: usize, chosen: bool, focused: bool) -> String {
    let value = middle(&value_of(control), (width * 2 / 3).max(1));
    let taken = value.chars().count();
    let room = width.saturating_sub(taken + usize::from(taken > 0) * 2);
    let name = fit_text(&format!("  {label}"), room);
    let gap = width.saturating_sub(room + taken + usize::from(taken > 0));
    let tail = if taken > 0 { " " } else { "" };
    if chosen {
        let text = format!("{name}{}{value}{tail}", " ".repeat(gap));
        return selected(&text, width, focused);
    }
    let (name, value) = match control {
        Control::Button => (format!("\x1b[38;5;39m{name}\x1b[0m"), value),
        Control::Text(None, _) => (name, format!("\x1b[2m{value}\x1b[0m")),
        _ => (name, value),
    };
    // Narrower than the value and its margins: what fits of the label alone.
    if room + gap + taken + tail.len() > width {
        return fit_text(&format!("  {label}"), width);
    }
    format!("{name}{}{value}{tail}", " ".repeat(gap))
}

impl<I: Clone + PartialEq> Form<I> {
    /// Keeps the selection among `ids`, following it by id.
    fn settle(&mut self, ids: &[I]) -> usize {
        let found = self
            .chosen
            .as_ref()
            .and_then(|chosen| ids.iter().position(|id| id == chosen));
        self.cursor.selected = found
            .unwrap_or(self.cursor.selected)
            .min(ids.len().saturating_sub(1));
        self.chosen = ids.get(self.cursor.selected).cloned();
        self.cursor.selected
    }

    /// The selected row.
    pub fn chosen(&self) -> Option<&I> {
        self.chosen.as_ref()
    }

    /// Selects the row `id`.
    #[cfg(test)]
    pub fn choose(&mut self, id: I) {
        self.chosen = Some(id);
    }

    /// A key on the rows; `None` when it is not one of theirs.
    pub fn key(&mut self, key: Key, items: &[Item<I>]) -> Option<Act<I>> {
        let ids = ids_of(items);
        self.settle(&ids);
        if self.cursor.key(key, ids.len(), self.page) {
            self.chosen = ids.get(self.cursor.selected).cloned();
            return Some(Act::Moved);
        }
        let chosen = self.chosen.clone();
        match key {
            Key::Enter | Key::Char(' ') => chosen.map(Act::Activate),
            Key::Left => chosen.map(|id| Act::Step(id, -1)),
            Key::Right => chosen.map(|id| Act::Step(id, 1)),
            _ => None,
        }
    }

    /// A press on the drawn line `line`: selects its row and says which it is.
    pub fn click(&mut self, line: usize) -> Option<I> {
        let id = self.drawn.get(line)?.clone()?;
        self.chosen = Some(id.clone());
        Some(id)
    }

    /// The wheel: moves the selection.
    pub fn scroll(&mut self, by: isize) {
        let ids = std::mem::take(&mut self.order);
        self.settle(&ids);
        self.cursor.move_by(by, ids.len());
        self.chosen = ids.get(self.cursor.selected).cloned();
        self.order = ids;
    }

    /// The lines of `items`, scrolled so that the selection is in view, with `footer` on the last
    /// row when there is one.
    pub fn draw(
        &mut self,
        items: &[Item<I>],
        footer: Option<String>,
        width: usize,
        rows: usize,
        focused: bool,
    ) -> Vec<String> {
        let ids = ids_of(items);
        let at = self.settle(&ids);
        let mut lines: Vec<String> = Vec::new();
        let mut owners: Vec<Option<I>> = Vec::new();
        for item in items {
            match item {
                Item::Heading(text) => {
                    if !lines.is_empty() {
                        lines.push(" ".repeat(width));
                        owners.push(None);
                    }
                    lines.push(heading(text, width));
                    owners.push(None);
                }
                Item::Note(text) => {
                    for part in wrap(text, width.saturating_sub(3)) {
                        lines.push(dim(&format!("  {part}"), width));
                        owners.push(None);
                    }
                }
                Item::Row { id, label, control } => {
                    let chosen = self.chosen.as_ref() == Some(id);
                    lines.push(row_line(label, control, width, chosen, focused));
                    owners.push(Some(id.clone()));
                }
                Item::Entry { id, title, detail } => {
                    let title = fit_text(&format!("  {title}"), width);
                    let detail = fit_text(&format!("    {detail}"), width);
                    if self.chosen.as_ref() == Some(id) {
                        lines.push(selected(&title, width, focused));
                        lines.push(selected(&detail, width, focused));
                    } else {
                        lines.push(title);
                        lines.push(format!("\x1b[2m{detail}\x1b[0m"));
                    }
                    owners.push(Some(id.clone()));
                    owners.push(Some(id.clone()));
                }
            }
        }
        let room = rows.saturating_sub(usize::from(footer.is_some())).max(1);
        self.page = room;
        let chosen = self.chosen.clone();
        let first = owners
            .iter()
            .position(|owner| *owner == chosen)
            .unwrap_or(0);
        let last = owners
            .iter()
            .rposition(|owner| *owner == chosen)
            .unwrap_or(0);
        // The first and last rows bring the titles and notes beyond them into view.
        let wanted_top = if at == 0 { 0 } else { first.saturating_sub(1) };
        let wanted_bottom = if at + 1 >= ids.len() {
            lines.len()
        } else {
            last + 1
        };
        if wanted_top < self.top {
            self.top = wanted_top;
        }
        if wanted_bottom > self.top + room {
            self.top = wanted_bottom - room;
        }
        // Never past the selection itself, nor past the end.
        self.top = self.top.min(first).min(lines.len().saturating_sub(room));
        self.order = ids;
        let end = (self.top + room).min(lines.len());
        self.drawn = owners[self.top..end].to_vec();
        let mut shown: Vec<String> = lines[self.top..end].to_vec();
        if let Some(footer) = footer {
            while shown.len() + 1 < rows {
                shown.push(" ".repeat(width));
            }
            shown.push(footer);
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::super::strip;
    use super::*;

    fn items() -> Vec<Item<u32>> {
        vec![
            Item::row(1, "Appearance", Control::Picker(Some("Light".into()))),
            Item::row(2, "Reduce Motion", Control::Toggle(Some(true))),
            Item::Heading("Sound".into()),
            Item::row(3, "Sound", Control::Stepper(None)),
            Item::row(4, "From", Control::Text(None, "5550100")),
            Item::row(5, "Ring", Control::Button),
            Item::Entry {
                id: 6,
                title: "Signed in".into(),
                detail: "1 Aug · 2 GB".into(),
            },
            Item::Note("A note that is long enough to be wrapped onto two lines here.".into()),
        ]
    }

    fn plain(lines: &[String]) -> Vec<String> {
        lines
            .iter()
            .map(|line| strip(line).trim_end().to_owned())
            .collect()
    }

    #[test]
    fn rows_show_their_value_against_the_right_edge() {
        let mut form = Form::default();
        let lines = form.draw(&items(), None, 34, 40, true);
        for line in &lines {
            assert_eq!(strip(line).chars().count(), 34, "{:?}", strip(line));
        }
        assert_eq!(
            plain(&lines),
            [
                "  Appearance              Light ▾",
                "  Reduce Motion              ● On",
                "",
                " Sound",
                "  Sound                         —",
                "  From                    5550100",
                "  Ring",
                "  Signed in",
                "    1 Aug · 2 GB",
                "  A note that is long enough to",
                "  be wrapped onto two lines here.",
            ]
        );
    }

    #[test]
    fn a_narrow_row_cuts_the_value_and_keeps_its_width() {
        let items = [Item::row(
            1u32,
            "Appearance",
            Control::Picker(Some("A value far too long for this".into())),
        )];
        for width in [0, 1, 2, 3, 5, 12, 20] {
            let mut form = Form::default();
            let lines = form.draw(&items, None, width, 3, true);
            assert_eq!(strip(&lines[0]).chars().count(), width);
        }
    }

    #[test]
    fn keys_move_the_selection_and_ask_things_of_the_row() {
        let mut form = Form::default();
        let items = items();
        assert_eq!(form.key(Key::Enter, &items), Some(Act::Activate(1)));
        assert_eq!(form.key(Key::Down, &items), Some(Act::Moved));
        assert_eq!(form.key(Key::Char(' '), &items), Some(Act::Activate(2)));
        assert_eq!(form.key(Key::Char('j'), &items), Some(Act::Moved));
        assert_eq!(form.key(Key::Left, &items), Some(Act::Step(3, -1)));
        assert_eq!(form.key(Key::Right, &items), Some(Act::Step(3, 1)));
        assert_eq!(form.key(Key::End, &items), Some(Act::Moved));
        assert_eq!(form.chosen(), Some(&6));
        assert_eq!(form.key(Key::Home, &items), Some(Act::Moved));
        assert_eq!(form.chosen(), Some(&1));
        assert_eq!(form.key(Key::Char('x'), &items), None);
        assert_eq!(form.key(Key::Enter, &[]), None);
    }

    #[test]
    fn the_selection_stays_on_its_row_when_rows_come_and_go() {
        let mut form = Form::default();
        let mut items = items();
        form.choose(5);
        form.draw(&items, None, 30, 40, true);
        items.remove(0);
        form.draw(&items, None, 30, 40, true);
        assert_eq!(form.chosen(), Some(&5));
        // Its row gone: the one now at its place.
        items.retain(|item| item.id() != Some(&5));
        form.draw(&items, None, 30, 40, true);
        assert_eq!(form.chosen(), Some(&6));
    }

    #[test]
    fn a_click_selects_the_row_under_it() {
        let mut form = Form::default();
        let items = items();
        form.draw(&items, None, 30, 40, true);
        assert_eq!(form.click(1), Some(2));
        assert_eq!(form.chosen(), Some(&2));
        // Both lines of an entry are its own; titles, blanks and notes are no row.
        assert_eq!(form.click(8), Some(6));
        assert_eq!(form.click(3), None);
        assert_eq!(form.click(10), None);
        assert_eq!(form.click(99), None);
    }

    #[test]
    fn the_wheel_moves_the_selection_over_the_rows_drawn() {
        let mut form = Form::default();
        form.draw(&items(), None, 30, 40, true);
        form.scroll(3);
        assert_eq!(form.chosen(), Some(&4));
        form.scroll(-9);
        assert_eq!(form.chosen(), Some(&1));
    }

    #[test]
    fn a_short_panel_scrolls_to_the_selection_and_keeps_the_footer_last() {
        let mut form = Form::default();
        let items = items();
        let draw =
            |form: &mut Form<u32>| plain(&form.draw(&items, Some("busy".into()), 30, 4, true));
        assert_eq!(draw(&mut form)[0], "  Appearance          Light ▾");
        form.key(Key::End, &items);
        let lines = draw(&mut form);
        // The last row brings the note under it into view as far as it can.
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains("Signed in"), "{lines:?}");
        assert_eq!(lines[3], "busy");
        assert_eq!(form.click(0), Some(6));
        form.key(Key::Home, &items);
        assert_eq!(draw(&mut form)[0], "  Appearance          Light ▾");
    }
}
