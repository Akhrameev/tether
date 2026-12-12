//! The regions of the `tether watch` window, as the Mac app's main window has them: the toolbar
//! row at the top, then a sidebar of devices on the left, the mirror in the middle and room for
//! an inspector on the right, and the status row at the bottom. Nothing here talks to a terminal.
//!
//! A side panel is a box of text cells with a separator line on the mirror's side. When the
//! window is too narrow to keep the mirror usable beside the panels, they are drawn over the
//! mirror instead, which keeps its size; the part of the screen they cover is not shown.
//!
//! The inspector is wider in a wider window, a share of it between a least and a most width.
//! When both side panels are open and the window cannot keep the mirror usable beside both, the
//! one opened last is shown and the other waits, hidden, until there is room again or the one
//! shown is closed: two panels over a mirror that narrow would leave no screen to see, and the
//! person just asked for the one they opened.
//!
//! [`Canvas`] keeps what a panel last drew, so that only the rows that changed are written, and
//! nothing at all when nothing did.

use super::frame::Area;
use super::kitty::Window;

/// The sidebar's width, its separator included.
pub const SIDEBAR_COLUMNS: u16 = 34;
/// The inspector's least and most width, its separator included, and the share of the window
/// it takes between them, in tenths.
pub const INSPECTOR_LEAST: u16 = 36;
pub const INSPECTOR_MOST: u16 = 64;
const INSPECTOR_TENTHS: u32 = 3;
/// The narrowest the mirror gets beside the panels; narrower, they go over it.
pub const SMALLEST_MIRROR: u16 = 40;

/// A part of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Toolbar,
    Sidebar,
    Mirror,
    Inspector,
    Status,
}

/// What is shown besides the mirror.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sides {
    pub toolbar: bool,
    pub sidebar: bool,
    pub inspector: bool,
    /// With both side panels open and too little room for both, the inspector is the one shown.
    pub inspector_last: bool,
}

/// The inspector's width, its separator included, in a window `columns` wide.
pub fn inspector_columns(columns: u16) -> u16 {
    let share = u32::from(columns) * INSPECTOR_TENTHS / 10;
    (share as u16)
        .clamp(INSPECTOR_LEAST, INSPECTOR_MOST)
        .min(columns)
}

/// Where each region is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panes {
    pub toolbar: Option<Area>,
    pub sidebar: Option<Area>,
    /// The room the device is fitted to.
    pub mirror: Area,
    pub inspector: Option<Area>,
    pub status: Area,
    /// The side panels are drawn over the mirror.
    pub overlay: bool,
}

impl Area {
    /// Whether the cell at `column` and `row` (from 1) is inside.
    pub fn contains(&self, column: u16, row: u16) -> bool {
        column >= self.column
            && row >= self.row
            && u32::from(column) < u32::from(self.column) + u32::from(self.columns)
            && u32::from(row) < u32::from(self.row) + u32::from(self.rows)
    }
}

impl Panes {
    pub fn lay_out(window: Window, sides: Sides) -> Self {
        let columns = window.columns.max(1);
        let top = u16::from(sides.toolbar);
        let rows = window.rows.saturating_sub(1 + top);
        let row = 1 + top;
        let mut sides = sides;
        if sides.sidebar
            && sides.inspector
            && columns < SIDEBAR_COLUMNS + inspector_columns(columns) + SMALLEST_MIRROR
        {
            // No room for both beside the mirror: the one opened last.
            sides.sidebar = !sides.inspector_last;
            sides.inspector = sides.inspector_last;
        }
        let left = if sides.sidebar {
            SIDEBAR_COLUMNS.min(columns)
        } else {
            0
        };
        let right = if sides.inspector {
            inspector_columns(columns).min(columns - left)
        } else {
            0
        };
        let beside = columns.saturating_sub(left + right);
        let overlay = (left > 0 || right > 0) && beside < SMALLEST_MIRROR;
        let mirror = if overlay {
            Area::across(window, row, rows)
        } else {
            Area {
                column: 1 + left,
                columns: beside,
                row,
                rows,
            }
        };
        let side = |column: u16, width: u16| {
            (width > 0).then_some(Area {
                column,
                columns: width,
                row,
                rows,
            })
        };
        Self {
            toolbar: sides.toolbar.then_some(Area::across(window, 1, 1)),
            sidebar: side(1, left),
            mirror,
            inspector: side(columns - right + 1, right),
            status: Area::across(window, window.rows.max(1), 1),
            overlay,
        }
    }

    /// The region at the cell `column`, `row` (from 1). A panel drawn over the mirror is what
    /// is there.
    pub fn at(&self, column: u16, row: u16) -> Region {
        if row == self.status.row {
            return Region::Status;
        }
        if self
            .toolbar
            .is_some_and(|toolbar| toolbar.contains(column, row))
        {
            return Region::Toolbar;
        }
        if self.sidebar.is_some_and(|area| area.contains(column, row)) {
            return Region::Sidebar;
        }
        if self
            .inspector
            .is_some_and(|area| area.contains(column, row))
        {
            return Region::Inspector;
        }
        Region::Mirror
    }

    /// The part of the mirror no panel covers, where the screen may be shown.
    pub fn uncovered(&self) -> Area {
        if !self.overlay {
            return self.mirror;
        }
        let mut area = self.mirror;
        if let Some(sidebar) = self.sidebar {
            let cut = sidebar.columns.min(area.columns);
            area.column += cut;
            area.columns -= cut;
        }
        if let Some(inspector) = self.inspector {
            area.columns = area.columns.saturating_sub(inspector.columns);
        }
        area
    }

    /// The regions that take the keyboard, in the order Tab goes through them.
    pub fn focusable(&self) -> Vec<Region> {
        let mut out = Vec::new();
        if self.sidebar.is_some() {
            out.push(Region::Sidebar);
        }
        out.push(Region::Mirror);
        if self.inspector.is_some() {
            out.push(Region::Inspector);
        }
        out
    }

    /// The region after `from` for Tab, or before it with `back`.
    pub fn next_focus(&self, from: Region, back: bool) -> Region {
        let order = self.focusable();
        let at = order.iter().position(|region| *region == from).unwrap_or(0);
        let next = if back {
            (at + order.len() - 1) % order.len()
        } else {
            (at + 1) % order.len()
        };
        order[next]
    }
}

/// `text` cut or padded to exactly `width` characters, with an ellipsis where it was cut.
pub fn fit_text(text: &str, width: usize) -> String {
    let clean: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
    if clean.len() > width {
        let mut out: String = clean[..width.saturating_sub(1)].iter().collect();
        if width > 0 {
            out.push('…');
        }
        return out;
    }
    let mut out: String = clean.into_iter().collect();
    let length = out.chars().count();
    out.extend(std::iter::repeat_n(' ', width - length));
    out
}

/// What a text panel last drew, so that it writes only what changed.
#[derive(Debug, Default)]
pub struct Canvas {
    area: Option<Area>,
    rows: Vec<String>,
}

impl Canvas {
    /// What makes `area` show `lines`, one a row, each already the area's width (styled as
    /// they need, ending with their style reset); rows past the last line are blank. Only rows
    /// that differ from the last paint of the same area are written; `again` writes them all.
    pub fn paint(&mut self, area: Area, lines: &[String], again: bool) -> String {
        if self.area != Some(area) {
            self.area = Some(area);
            self.rows.clear();
        }
        let blank = " ".repeat(usize::from(area.columns));
        let mut out = String::new();
        for index in 0..usize::from(area.rows) {
            let line = lines.get(index).map_or(blank.as_str(), String::as_str);
            if !again && self.rows.get(index).is_some_and(|drawn| drawn == line) {
                continue;
            }
            out.push_str(&format!(
                "\x1b[{};{}H\x1b[0m{line}\x1b[0m",
                area.row + index as u16,
                area.column
            ));
            if index < self.rows.len() {
                self.rows[index] = line.to_owned();
            } else {
                self.rows.resize(index, String::new());
                self.rows.push(line.to_owned());
            }
        }
        out
    }

    /// Forgets what was drawn: the next paint writes every row.
    pub fn forget(&mut self) {
        self.area = None;
        self.rows.clear();
    }
}

/// The first line of a list that keeps the `selected` one in view, scrolled as little as
/// possible from `first`, in `rows` rows.
pub fn keep_in_view(first: usize, selected: usize, rows: usize, count: usize) -> usize {
    if rows == 0 || count <= rows {
        return 0;
    }
    let first = first.min(count - rows);
    if selected < first {
        selected
    } else if selected >= first + rows {
        selected + 1 - rows
    } else {
        first
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(columns: u16) -> Window {
        Window {
            rows: 50,
            columns,
            width: columns * 10,
            height: 1000,
        }
    }

    const ALL: Sides = Sides {
        toolbar: true,
        sidebar: true,
        inspector: false,
        inspector_last: false,
    };

    #[test]
    fn without_panels_the_mirror_has_the_whole_width_as_before() {
        for columns in [1, 20, 80, 200] {
            let panes = Panes::lay_out(
                window(columns),
                Sides {
                    toolbar: true,
                    ..Sides::default()
                },
            );
            assert_eq!(panes.mirror, Area::across(window(columns), 2, 48));
            assert_eq!(panes.uncovered(), panes.mirror);
            assert_eq!(panes.toolbar, Some(Area::across(window(columns), 1, 1)));
            assert_eq!(panes.status.row, 50);
            assert_eq!(panes.sidebar, None);
            assert!(!panes.overlay);
            assert_eq!(panes.focusable(), [Region::Mirror]);
        }
        // View only: no toolbar, the mirror from the first row.
        let bare = Panes::lay_out(window(80), Sides::default());
        assert_eq!(bare.mirror, Area::across(window(80), 1, 49));
    }

    #[test]
    fn a_wide_window_puts_the_sidebar_beside_the_mirror() {
        for columns in [160, 100, SIDEBAR_COLUMNS + SMALLEST_MIRROR] {
            let panes = Panes::lay_out(window(columns), ALL);
            let sidebar = panes.sidebar.unwrap();
            assert_eq!(
                (sidebar.column, sidebar.columns, sidebar.row, sidebar.rows),
                (1, SIDEBAR_COLUMNS, 2, 48)
            );
            assert!(!panes.overlay);
            assert_eq!(panes.mirror.column, SIDEBAR_COLUMNS + 1);
            assert_eq!(panes.mirror.columns, columns - SIDEBAR_COLUMNS);
            assert_eq!(panes.uncovered(), panes.mirror);
            assert_eq!(panes.at(1, 2), Region::Sidebar);
            assert_eq!(panes.at(SIDEBAR_COLUMNS, 49), Region::Sidebar);
            assert_eq!(panes.at(SIDEBAR_COLUMNS + 1, 2), Region::Mirror);
            assert_eq!(panes.at(1, 1), Region::Toolbar);
            assert_eq!(panes.at(columns, 50), Region::Status);
        }
    }

    #[test]
    fn a_narrow_window_draws_the_sidebar_over_the_mirror() {
        for columns in [SIDEBAR_COLUMNS + SMALLEST_MIRROR - 1, 60, 40, 34, 10, 1] {
            let panes = Panes::lay_out(window(columns), ALL);
            assert!(panes.overlay, "{columns}");
            // The mirror keeps the whole width; the sidebar covers its left side.
            assert_eq!(panes.mirror, Area::across(window(columns), 2, 48));
            let sidebar = panes.sidebar.unwrap();
            assert_eq!(sidebar.columns, SIDEBAR_COLUMNS.min(columns));
            let uncovered = panes.uncovered();
            assert_eq!(uncovered.column, 1 + sidebar.columns);
            assert_eq!(uncovered.columns, columns - sidebar.columns);
            assert_eq!(panes.at(1, 10), Region::Sidebar);
            if columns > SIDEBAR_COLUMNS {
                assert_eq!(panes.at(SIDEBAR_COLUMNS + 1, 10), Region::Mirror);
            }
        }
    }

    #[test]
    fn an_inspector_takes_the_right_side_and_tab_goes_round() {
        let sides = Sides {
            inspector: true,
            ..ALL
        };
        let panes = Panes::lay_out(window(200), sides);
        let inspector = panes.inspector.unwrap();
        let width = inspector_columns(200);
        assert_eq!(width, 60);
        assert_eq!(inspector.column, 200 - width + 1);
        assert_eq!(panes.mirror.columns, 200 - SIDEBAR_COLUMNS - width);
        assert_eq!(panes.at(200, 10), Region::Inspector);
        assert_eq!(
            panes.focusable(),
            [Region::Sidebar, Region::Mirror, Region::Inspector]
        );
        assert_eq!(panes.next_focus(Region::Inspector, false), Region::Sidebar);
        assert_eq!(panes.next_focus(Region::Sidebar, true), Region::Inspector);
    }

    #[test]
    fn the_inspector_grows_with_the_window_within_its_limits() {
        assert_eq!(inspector_columns(400), INSPECTOR_MOST);
        assert_eq!(inspector_columns(160), 48);
        assert_eq!(inspector_columns(100), INSPECTOR_LEAST);
        assert_eq!(inspector_columns(20), 20);
        // Alone, it sits beside the mirror until the mirror would be too narrow.
        let alone = Sides {
            toolbar: true,
            inspector: true,
            ..Sides::default()
        };
        let panes = Panes::lay_out(window(100), alone);
        assert!(!panes.overlay);
        assert_eq!(panes.mirror.columns, 100 - INSPECTOR_LEAST);
        let narrow = Panes::lay_out(window(60), alone);
        assert!(narrow.overlay);
        assert_eq!(narrow.uncovered().columns, 60 - INSPECTOR_LEAST);
        assert_eq!(narrow.focusable(), [Region::Mirror, Region::Inspector]);
    }

    #[test]
    fn with_no_room_for_both_panels_the_one_opened_last_is_shown() {
        let both = |inspector_last| Sides {
            inspector: true,
            inspector_last,
            ..ALL
        };
        // 160 columns hold both beside the mirror.
        let wide = Panes::lay_out(window(160), both(true));
        assert!(wide.sidebar.is_some() && wide.inspector.is_some() && !wide.overlay);
        assert_eq!(wide.mirror.columns, 160 - SIDEBAR_COLUMNS - 48);
        for columns in [100, 60] {
            let inspector = Panes::lay_out(window(columns), both(true));
            assert_eq!(inspector.sidebar, None, "{columns}");
            assert!(inspector.inspector.is_some());
            let sidebar = Panes::lay_out(window(columns), both(false));
            assert_eq!(sidebar.inspector, None, "{columns}");
            assert!(sidebar.sidebar.is_some());
            assert_eq!(sidebar.focusable(), [Region::Sidebar, Region::Mirror]);
        }
        // At 100 columns the one shown sits beside the mirror; at 60 it goes over it.
        assert!(!Panes::lay_out(window(100), both(true)).overlay);
        assert!(Panes::lay_out(window(60), both(false)).overlay);
    }

    #[test]
    fn text_is_cut_with_an_ellipsis_or_padded() {
        assert_eq!(fit_text("iPhone 17 Pro", 8), "iPhone …");
        assert_eq!(fit_text("iPad", 6), "iPad  ");
        assert_eq!(fit_text("a\x1b[2Jb", 3), "a[…");
        assert_eq!(fit_text("a\x1b[2Jb", 6), "a[2Jb ");
        assert_eq!(fit_text("abc", 0), "");
    }

    #[test]
    fn the_canvas_writes_only_rows_that_changed() {
        let area = Area {
            column: 1,
            columns: 4,
            row: 2,
            rows: 3,
        };
        let mut canvas = Canvas::default();
        let first = canvas.paint(area, &["ab  ".into(), "cd  ".into()], false);
        // Three rows: two lines and a blank one.
        assert_eq!(first.matches("\x1b[").count(), 9);
        assert!(first.contains("\x1b[4;1H\x1b[0m    "));
        assert_eq!(
            canvas.paint(area, &["ab  ".into(), "cd  ".into()], false),
            ""
        );
        let changed = canvas.paint(area, &["ab  ".into(), "ce  ".into()], false);
        assert_eq!(changed, "\x1b[3;1H\x1b[0mce  \x1b[0m");
        assert_eq!(
            canvas
                .paint(area, &["ab  ".into(), "ce  ".into()], true)
                .matches("H")
                .count(),
            3
        );
        // Somewhere else: everything again.
        let moved = Area { column: 2, ..area };
        assert_eq!(canvas.paint(moved, &[], false).matches("H").count(), 3);
        canvas.forget();
        assert_eq!(canvas.paint(moved, &[], false).matches("H").count(), 3);
    }

    #[test]
    fn a_list_scrolls_just_enough_to_keep_the_selection_in_view() {
        assert_eq!(keep_in_view(0, 3, 10, 5), 0);
        assert_eq!(keep_in_view(0, 12, 10, 30), 3);
        assert_eq!(keep_in_view(3, 5, 10, 30), 3);
        assert_eq!(keep_in_view(8, 2, 10, 30), 2);
        // A list that got shorter does not leave blank rows at the end.
        assert_eq!(keep_in_view(25, 21, 10, 22), 12);
        assert_eq!(keep_in_view(5, 0, 0, 30), 0);
    }
}
