//! What the inspector's longer tabs share: a page of lines that scrolls, some of which can be
//! chosen, text wrapped to the panel, and the Mac's way of writing sizes and durations.
//!
//! A tab builds its [`Line`]s again for every draw and hands them to its [`Page`], which keeps
//! the place: how far it is scrolled, which line is chosen, and which line of the panel a click
//! fell on. A chosen line is named by an action number, so it stays chosen as the lines around it
//! change. Text from a device or a server has its control characters taken out before it is drawn,
//! so that nothing in it can reach the terminal as a command.

use serde_json::Value;

use super::super::input::Key;
use super::super::panel::fit_text;
use super::{Answer, selected};

/// The width of the label column of a [`Line::labelled`].
const LABEL: usize = 16;

/// `text` without control characters, a tab being two spaces.
pub fn clean(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// `text` as lines of at most `width` characters, broken at spaces where it can be. Lines that
/// continue a line are indented as it is.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for line in text.split('\n') {
        let chars: Vec<char> = clean(line).chars().collect();
        let indent = chars
            .iter()
            .take_while(|c| **c == ' ')
            .count()
            .min(width / 2);
        let mut at = 0;
        loop {
            let pad = if at == 0 { 0 } else { indent };
            let room = width - pad;
            let mut end = (at + room).min(chars.len());
            if end < chars.len()
                && let Some(space) = chars[at..=end].iter().rposition(|c| *c == ' ')
                && space > indent
            {
                end = at + space;
            }
            let piece: String = chars[at..end].iter().collect();
            out.push(format!("{}{piece}", " ".repeat(pad)));
            at = end;
            while at < chars.len() && chars[at] == ' ' {
                at += 1;
            }
            if at >= chars.len() {
                break;
            }
        }
    }
    out
}

/// "0 B", "512 B", "4.2 KB", "1.3 MB", as the Mac writes sizes.
pub fn bytes(count: u64) -> String {
    if count < 1_000 {
        return format!("{count} B");
    }
    let mut value = count as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        value /= 1_000.0;
        unit = next;
        if value < 999.95 {
            break;
        }
    }
    let text = format!("{value:.1}");
    format!("{} {unit}", text.strip_suffix(".0").unwrap_or(&text))
}

/// "85 ms", "1.24 s", "12.5 s", "2 min 5 s", as the Mac writes durations.
pub fn duration(milliseconds: u64) -> String {
    let seconds = milliseconds as f64 / 1_000.0;
    if milliseconds < 1_000 {
        format!("{milliseconds} ms")
    } else if seconds < 10.0 {
        format!("{seconds:.2} s")
    } else if seconds < 60.0 {
        format!("{seconds:.1} s")
    } else {
        let whole = seconds.round() as u64;
        format!("{} min {} s", whole / 60, whole % 60)
    }
}

/// A call's result, or why there is none in a line.
pub fn result_of(answer: Answer) -> Result<Value, String> {
    match answer {
        Answer::Done(result) => Ok(result),
        Answer::Failed(text) => Err(text),
        Answer::Declined => Err("Declined.".into()),
        Answer::Missing(tool) => Err(format!("This Tether does not offer {tool}.")),
    }
}

/// One line of a page.
#[derive(Debug, Clone, Default)]
pub struct Line {
    /// Drawn dim in a column before the text.
    label: Option<String>,
    pub text: String,
    style: &'static str,
    /// What choosing it does; lines in a row with the same one are chosen together.
    action: Option<u32>,
}

impl Line {
    pub fn styled(text: impl Into<String>, style: &'static str) -> Self {
        Self {
            text: text.into(),
            style,
            ..Self::default()
        }
    }

    pub fn dim(text: impl Into<String>) -> Self {
        Self::styled(text, "2")
    }

    /// A section's title, as the Mac's inspector titles its cards.
    pub fn heading(text: &str) -> Self {
        Self::styled(format!(" {text}"), "1")
    }

    pub fn blank() -> Self {
        Self::default()
    }

    /// A label and its value, the label dim in a column of its own.
    pub fn labelled(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: Some(format!(" {label}")),
            text: value.into(),
            ..Self::default()
        }
    }

    pub fn on(mut self, action: u32) -> Self {
        self.action = Some(action);
        self
    }

    /// `text` wrapped to `width`, each line indented by `indent` spaces and styled `style`.
    pub fn paragraph(text: &str, indent: usize, width: usize, style: &'static str) -> Vec<Line> {
        wrap(text, width.saturating_sub(indent + 1))
            .into_iter()
            .map(|line| Line::styled(format!("{}{line}", " ".repeat(indent)), style))
            .collect()
    }

    fn draw(&self, width: usize, chosen: bool, focused: bool) -> String {
        if chosen {
            let text = match &self.label {
                Some(label) => format!("{}{}", fit_text(label, LABEL.min(width)), self.text),
                None => self.text.clone(),
            };
            return selected(&text, width, focused);
        }
        match &self.label {
            Some(label) => {
                let column = LABEL.min(width);
                format!(
                    "\x1b[2m{}\x1b[0m\x1b[{}m{}\x1b[0m",
                    fit_text(label, column),
                    self.style,
                    fit_text(&self.text, width - column)
                )
            }
            None => format!("\x1b[{}m{}\x1b[0m", self.style, fit_text(&self.text, width)),
        }
    }
}

/// Where a page of [`Line`]s is scrolled to, and which line is chosen.
#[derive(Debug, Clone, Default)]
pub struct Page {
    top: usize,
    chosen: Option<u32>,
    /// Bring the chosen line into view at the next draw.
    follow: bool,
    /// The lines that fit, and how many there were, at the last draw.
    rows: usize,
    count: usize,
    /// The action of each line drawn, for clicks.
    drawn: Vec<Option<u32>>,
    /// Each action of the whole page, with its first and last line.
    actions: Vec<(u32, usize, usize)>,
}

impl Page {
    /// The action chosen, once a draw found one.
    pub fn chosen(&self) -> Option<u32> {
        self.chosen
    }

    pub fn choose(&mut self, action: u32) {
        self.chosen = Some(action);
        self.follow = true;
    }

    /// Back to the top, with nothing chosen.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The `rows` lines shown of `lines`, each `width` wide.
    pub fn render(
        &mut self,
        lines: &[Line],
        width: usize,
        rows: usize,
        focused: bool,
    ) -> Vec<String> {
        self.rows = rows;
        self.count = lines.len();
        self.actions.clear();
        for (index, line) in lines.iter().enumerate() {
            let Some(action) = line.action else { continue };
            match self
                .actions
                .iter_mut()
                .find(|(known, _, _)| *known == action)
            {
                Some((_, _, last)) => *last = index,
                None => self.actions.push((action, index, index)),
            }
        }
        if !self.actions.iter().any(|(a, _, _)| Some(*a) == self.chosen) {
            self.chosen = self.actions.first().map(|(a, _, _)| *a);
        }
        if self.follow
            && let Some(&(_, first, last)) = self
                .actions
                .iter()
                .find(|(a, _, _)| Some(*a) == self.chosen)
        {
            if last >= self.top + rows {
                self.top = (last + 1).saturating_sub(rows);
            }
            self.top = self.top.min(first);
        }
        self.follow = false;
        self.top = self.top.min(lines.len().saturating_sub(rows));
        let shown = &lines[self.top..lines.len().min(self.top + rows)];
        self.drawn = shown.iter().map(|line| line.action).collect();
        shown
            .iter()
            .map(|line| {
                let chosen = line.action.is_some() && line.action == self.chosen;
                line.draw(width, chosen, focused)
            })
            .collect()
    }

    /// Arrows, j and k move between the lines that can be chosen, scrolling where there are
    /// none; the page keys, Home, End and G scroll. `false` when `key` is not one of them.
    pub fn key(&mut self, key: Key) -> bool {
        let page = self.rows.saturating_sub(1).max(1) as isize;
        match key {
            Key::Up | Key::Char('k') => self.step(-1),
            Key::Down | Key::Char('j') => self.step(1),
            Key::PageUp => self.scroll(-page),
            Key::PageDown => self.scroll(page),
            Key::Home => {
                self.top = 0;
                self.chosen = self.actions.first().map(|(a, _, _)| *a);
            }
            Key::End | Key::Char('G') => {
                self.top = self.count.saturating_sub(self.rows);
                self.chosen = self.actions.last().map(|(a, _, _)| *a);
            }
            _ => return false,
        }
        true
    }

    fn step(&mut self, by: isize) {
        let at = self
            .actions
            .iter()
            .position(|(a, _, _)| Some(*a) == self.chosen);
        // From a chosen line scrolled out of sight, the arrows scroll.
        let visible = at.is_some_and(|at| {
            let (_, first, last) = self.actions[at];
            last >= self.top && first < self.top + self.rows
        });
        let next = at
            .filter(|_| visible)
            .and_then(|at| at.checked_add_signed(by))
            .and_then(|next| self.actions.get(next));
        match next {
            Some(&(action, _, _)) => self.choose(action),
            None => self.scroll(by),
        }
    }

    /// The wheel: down positive.
    pub fn scroll(&mut self, by: isize) {
        self.top = self
            .top
            .saturating_add_signed(by)
            .min(self.count.saturating_sub(self.rows));
    }

    /// A press on drawn line `line`: chooses what is there and returns it.
    pub fn click(&mut self, line: usize) -> Option<u32> {
        let action = self.drawn.get(line).copied().flatten()?;
        self.chosen = Some(action);
        Some(action)
    }
}

#[cfg(test)]
mod tests {
    use super::super::strip;
    use super::*;

    #[test]
    fn text_is_wrapped_at_spaces_and_cannot_reach_the_terminal() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"],);
        assert_eq!(
            wrap("  \"name\": \"a long value\"", 12),
            ["  \"name\": \"a", "  long", "  value\""]
        );
        assert_eq!(wrap("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrap("a\n\nb", 8), ["a", "", "b"]);
        assert_eq!(wrap("\x1b]52;c;eA==\x07ok\tx", 40), ["]52;c;eA==ok x"]);
    }

    #[test]
    fn sizes_and_durations_read_as_on_the_mac() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(4_200), "4.2 KB");
        assert_eq!(bytes(12_000), "12 KB");
        assert_eq!(bytes(999_999), "1 MB");
        assert_eq!(bytes(1_300_000), "1.3 MB");
        assert_eq!(duration(85), "85 ms");
        assert_eq!(duration(1_240), "1.24 s");
        assert_eq!(duration(12_500), "12.5 s");
        assert_eq!(duration(125_000), "2 min 5 s");
    }

    fn lines() -> Vec<Line> {
        let mut lines = vec![
            Line::heading("Card"),
            Line::labelled("Project", "Notes").on(1),
            Line::labelled("Scheme", "Automatic").on(2),
        ];
        lines.extend((0..10).map(|n| Line::styled(format!(" row {n}"), "")));
        lines.push(Line::styled(" two", "").on(3));
        lines.push(Line::styled(" lines", "").on(3));
        lines
    }

    fn plain(page: &mut Page, rows: usize) -> Vec<String> {
        page.render(&lines(), 30, rows, true)
            .iter()
            .map(|line| {
                assert_eq!(strip(line).chars().count(), 30, "{line:?}");
                strip(line).trim_end().to_owned()
            })
            .collect()
    }

    #[test]
    fn a_page_chooses_lines_scrolls_past_them_and_is_clicked() {
        let mut page = Page::default();
        let drawn = plain(&mut page, 5);
        assert_eq!(drawn[0], " Card");
        assert_eq!(drawn[1], " Project        Notes");
        assert_eq!(drawn[3], " row 0");
        assert_eq!(page.chosen(), Some(1));
        assert!(page.key(Key::Down));
        assert_eq!(page.chosen(), Some(2));
        // The next one is far below: chosen, and brought into view whole.
        page.key(Key::Down);
        assert_eq!(page.chosen(), Some(3));
        let drawn = plain(&mut page, 5);
        assert_eq!(&drawn[3..], [" two", " lines"]);
        // Past the last, and from a choice scrolled away, the arrows scroll.
        page.key(Key::Down);
        page.scroll(-100);
        plain(&mut page, 5);
        page.key(Key::Down);
        assert_eq!(page.chosen(), Some(3));
        assert_eq!(plain(&mut page, 5)[0], " Project        Notes");
        assert_eq!(page.click(1), Some(2));
        assert_eq!(page.chosen(), Some(2));
        assert_eq!(page.click(3), None);
        page.key(Key::End);
        assert_eq!(plain(&mut page, 5)[4], " lines");
        page.key(Key::Home);
        assert_eq!(plain(&mut page, 5)[0], " Card");
        assert!(!page.key(Key::Char('x')));
        assert!(page.render(&[], 20, 5, true).is_empty());
        assert_eq!(page.chosen(), None);
    }
}
