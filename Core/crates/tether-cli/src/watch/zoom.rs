//! Zooming the mirror in place and moving around it, and showing only the part of the screen
//! that is not covered: what part of the image is shown, over which cells. Nothing here talks to
//! a terminal.
//!
//! The screen is drawn as a box of whole cells, the fitted box times the zoom level, placed so
//! that the chosen point of the screen (`centre`) is in the middle of the room it has, and kept
//! from leaving a gap at an edge. Only the part of that box inside the room is shown: the terminal
//! is told to show that part of the image it already has (the Kitty source rectangle), so zooming
//! and moving never send the image again.

use super::frame::Area;
use super::kitty::{Cells, Placing, Source};

/// The zoom levels, from the fitted size up.
pub const LEVELS: [f64; 7] = [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];

/// How far the mirror is zoomed, and where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    /// An index into [`LEVELS`]; 0 is the fitted size.
    step: usize,
    /// The point of the screen in the middle of the room, as fractions of its width and height.
    pub centre: (f64, f64),
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            step: 0,
            centre: (0.5, 0.5),
        }
    }
}

impl Zoom {
    pub fn level(&self) -> f64 {
        LEVELS[self.step]
    }

    pub fn is_zoomed(&self) -> bool {
        self.step > 0
    }

    /// One level closer; `false` at the closest.
    pub fn zoom_in(&mut self) -> bool {
        if self.step + 1 < LEVELS.len() {
            self.step += 1;
            true
        } else {
            false
        }
    }

    /// One level further; back at the fitted size the screen is centred again.
    pub fn zoom_out(&mut self) -> bool {
        if self.step == 0 {
            return false;
        }
        self.step -= 1;
        if self.step == 0 {
            self.centre = (0.5, 0.5);
        }
        true
    }

    /// Back to the fitted size; `false` when it already was.
    pub fn fit(&mut self) -> bool {
        let was = *self != Self::default();
        *self = Self::default();
        was
    }

    /// Moves the view by `columns` and `rows` cells of the zoomed screen (right and down are
    /// positive), no further than its edges.
    pub fn pan(&mut self, columns: f64, rows: f64, fit: Cells, room: Area) {
        if !self.is_zoomed() {
            return;
        }
        let (width, height) = self.size(fit);
        let half = |room: u16, size: i32| (f64::from(room) / f64::from(size)).min(1.0) / 2.0;
        let (half_x, half_y) = (half(room.columns, width), half(room.rows, height));
        self.centre.0 = (self.centre.0 + columns / f64::from(width)).clamp(half_x, 1.0 - half_x);
        self.centre.1 = (self.centre.1 + rows / f64::from(height)).clamp(half_y, 1.0 - half_y);
    }

    /// The zoomed screen's size in cells.
    fn size(&self, fit: Cells) -> (i32, i32) {
        let scale = |cells: u16| ((f64::from(cells) * self.level()).round() as i32).max(1);
        (scale(fit.columns), scale(fit.rows))
    }
}

/// The screen as drawn: where its whole box would be, which cells show it, and which part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The whole screen's box in cells: left and top counted from 1 (either may be off the
    /// room, even below 1), columns and rows.
    pub whole: (i32, i32, i32, i32),
    /// The cells that show part of it, when any do.
    pub shown: Option<Cells>,
    /// The part shown, as fractions of the screen: left, top, width, height.
    pub part: (f64, f64, f64, f64),
}

impl View {
    /// Whether all of the screen is shown.
    pub fn is_whole(&self) -> bool {
        self.part == (0.0, 0.0, 1.0, 1.0)
    }

    /// How to show an image of `size` pixels this way; `None` when nothing of it is shown.
    pub fn placing(&self, size: (u32, u32)) -> Option<Placing> {
        let cells = self.shown?;
        if self.is_whole() {
            return Some(Placing::whole(cells));
        }
        let (left, top, width, height) = self.part;
        let pixels = |fraction: f64, length: u32| (fraction * f64::from(length)).round() as u32;
        let x = pixels(left, size.0).min(size.0 - 1);
        let y = pixels(top, size.1).min(size.1 - 1);
        Some(Placing {
            cells,
            source: Some(Source {
                x,
                y,
                width: pixels(width, size.0).clamp(1, size.0 - x),
                height: pixels(height, size.1).clamp(1, size.1 - y),
            }),
        })
    }
}

/// The screen fitted to `fit`, zoomed by `zoom` and shown only within `room`.
pub fn view(fit: Cells, room: Area, zoom: &Zoom) -> View {
    let (width, height) = zoom.size(fit);
    let place = |fitted: u16, room_start: u16, room_length: u16, size: i32, centre: f64| {
        let start = i32::from(room_start);
        let length = i32::from(room_length);
        if !zoom.is_zoomed() {
            return i32::from(fitted);
        }
        if size <= length {
            return start + (length - size) / 2;
        }
        let middle = f64::from(start) + f64::from(length) / 2.0;
        let ideal = (middle - centre * f64::from(size)).round() as i32;
        ideal.clamp(start + length - size, start)
    };
    let left = place(fit.column, room.column, room.columns, width, zoom.centre.0);
    let top = place(fit.row, room.row, room.rows, height, zoom.centre.1);
    let x0 = left.max(i32::from(room.column));
    let x1 = (left + width).min(i32::from(room.column) + i32::from(room.columns));
    let y0 = top.max(i32::from(room.row));
    let y1 = (top + height).min(i32::from(room.row) + i32::from(room.rows));
    if x1 <= x0 || y1 <= y0 {
        return View {
            whole: (left, top, width, height),
            shown: None,
            part: (0.0, 0.0, 0.0, 0.0),
        };
    }
    let fraction = |at: i32, from: i32, size: i32| f64::from(at - from) / f64::from(size);
    View {
        whole: (left, top, width, height),
        shown: Some(Cells {
            column: x0 as u16,
            row: y0 as u16,
            columns: (x1 - x0) as u16,
            rows: (y1 - y0) as u16,
        }),
        part: (
            fraction(x0, left, width),
            fraction(y0, top, height),
            fraction(x1, x0, width),
            fraction(y1, y0, height),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIT: Cells = Cells {
        column: 81,
        row: 3,
        columns: 40,
        rows: 44,
    };

    fn room() -> Area {
        Area {
            column: 1,
            columns: 200,
            row: 2,
            rows: 47,
        }
    }

    #[test]
    fn at_the_fitted_size_all_of_the_screen_is_shown_where_it_was_fitted() {
        let view = view(FIT, room(), &Zoom::default());
        assert_eq!(view.shown, Some(FIT));
        assert!(view.is_whole());
        assert_eq!(view.placing((402, 874)), Some(Placing::whole(FIT)));
    }

    #[test]
    fn a_covered_part_is_cut_off_without_moving_the_rest() {
        // A sidebar over the first 90 columns: the screen's first 10 columns are hidden.
        let uncovered = Area {
            column: 91,
            columns: 110,
            ..room()
        };
        let view = view(FIT, uncovered, &Zoom::default());
        assert_eq!(
            view.shown,
            Some(Cells {
                column: 91,
                columns: 30,
                ..FIT
            })
        );
        assert_eq!(view.part, (0.25, 0.0, 0.75, 1.0));
        let placing = view.placing((400, 880)).unwrap();
        assert_eq!(
            placing.source,
            Some(Source {
                x: 100,
                y: 0,
                width: 300,
                height: 880
            })
        );
        // Covered entirely: nothing to show.
        let gone = Area {
            column: 150,
            columns: 51,
            ..room()
        };
        assert_eq!(super::view(FIT, gone, &Zoom::default()).shown, None);
    }

    #[test]
    fn zooming_in_shows_the_middle_larger_then_the_view_moves_to_the_edges() {
        let mut zoom = Zoom::default();
        assert!(zoom.zoom_in() && zoom.zoom_in());
        assert_eq!(zoom.level(), 2.0);
        let view = view(FIT, room(), &zoom);
        // 80 by 88 cells: as wide as fits across, taller than the 47 rows, so cut top and bottom.
        assert_eq!(view.whole.2, 80);
        assert_eq!(view.whole.3, 88);
        let shown = view.shown.unwrap();
        assert_eq!((shown.columns, shown.rows), (80, 47));
        assert_eq!(shown.column, 61);
        assert_eq!(shown.row, 2);
        let (_, top, _, height) = view.part;
        assert!((top + height / 2.0 - 0.5).abs() < 0.02, "{:?}", view.part);
        // Down as far as it goes: the bottom of the screen at the bottom of the room.
        zoom.pan(0.0, 1000.0, FIT, room());
        let view = super::view(FIT, room(), &zoom);
        let (_, top, _, height) = view.part;
        assert!((top + height - 1.0).abs() < 1e-9, "{:?}", view.part);
        assert_eq!(view.whole.1 + view.whole.3, 49);
        // Across, it all fits, so it cannot move sideways.
        let before = view.whole.0;
        zoom.pan(30.0, 0.0, FIT, room());
        assert_eq!(super::view(FIT, room(), &zoom).whole.0, before);
        // Out again to the fitted size: centred as before.
        assert!(zoom.zoom_out() && zoom.zoom_out());
        assert!(!zoom.zoom_out());
        assert_eq!(super::view(FIT, room(), &zoom).shown, Some(FIT));
    }

    #[test]
    fn the_closest_level_stops_and_fit_resets() {
        let mut zoom = Zoom::default();
        while zoom.zoom_in() {}
        assert_eq!(zoom.level(), 8.0);
        zoom.pan(-5.0, -5.0, FIT, room());
        assert!(zoom.fit());
        assert!(!zoom.fit());
        assert_eq!(zoom, Zoom::default());
    }

    #[test]
    fn the_part_shown_is_always_inside_the_image() {
        let mut zoom = Zoom::default();
        for _ in 0..LEVELS.len() {
            for (columns, rows) in [(-1e6, -1e6), (1e6, 1e6), (3.0, -7.0)] {
                zoom.pan(columns, rows, FIT, room());
                let view = view(FIT, room(), &zoom);
                for size in [(402, 874), (1206, 2622), (17, 33)] {
                    let placing = view.placing(size).unwrap();
                    if let Some(source) = placing.source {
                        assert!(source.x + source.width <= size.0, "{source:?}");
                        assert!(source.y + source.height <= size.1, "{source:?}");
                        assert!(source.width > 0 && source.height > 0);
                    }
                    let cells = placing.cells;
                    assert!(cells.column >= 1 && cells.column + cells.columns <= 201);
                    assert!(cells.row >= 2 && cells.row + cells.rows <= 49);
                }
            }
            zoom.zoom_in();
        }
    }
}
