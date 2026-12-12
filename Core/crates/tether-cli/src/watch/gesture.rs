//! What the mouse does over the picture, turned into touches: where a pointer is on the device's
//! screen, and which gesture a press, the moves after it and its release make. Nothing here
//! talks to a terminal or to Tether, and time is passed in, so all of it is tested directly.
//!
//! The rules follow the Mac app's mirror window: a click is a tap, a press held without moving
//! is a long press, a press that moves is a swipe, or a drag when it was held first; the right
//! button is a long press; a press on the body just below a screen without a Home button starts
//! at the screen's bottom edge, so dragging up from there goes Home. Turns of the wheel with
//! Control held are a pinch, as a trackpad's pinch is on the Mac: turns in a row make one pinch,
//! sent when they pause.

use std::time::{Duration, Instant};

use super::frame::Bezel;
use super::kitty::{Cells, Window};

/// A press held this long without moving is a long press, as on the Mac.
pub const LONG_PRESS: Duration = Duration::from_millis(650);
/// How far a press may wander, in terminal pixels (or a cell's worth), and still be a tap.
const SLOP_PIXELS: f64 = 6.0;
/// The most points a `swipe` or `drag` path takes.
const MOST_POINTS: usize = 500;
/// How long the wheel must rest before the turns so far are sent as one pinch.
pub const PINCH_PAUSE: Duration = Duration::from_millis(300);
/// How much one turn of the wheel zooms.
const PINCH_STEP: f64 = 1.25;

/// A place on the device's screen, as fractions of its width and height from the top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
}

/// Where a pointer is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    Screen(Pos),
    /// On the body just below the screen, on a device without a Home button: the bottom edge,
    /// straight above the pointer.
    Below(Pos),
    /// On the Home button drawn on the body.
    HomeButton,
    /// Elsewhere on the body or off the device.
    Outside,
}

/// The screen and its body as drawn, in the units the mouse reports: pixels when the terminal
/// reports pixels, else cells, counted from 0 at the top left of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Map {
    /// The whole screen's box: left, top, width, height. Zoomed in, it is larger than the room
    /// and partly off it.
    screen: (f64, f64, f64, f64),
    /// The part of it that is shown: left, top, right, bottom.
    shown: (f64, f64, f64, f64),
    /// How far below the screen the body reaches, and the Home button's centre and radius.
    below: f64,
    home_button: Option<(f64, f64, f64)>,
    /// A unit is this many pixels across, for the slop.
    unit: f64,
}

impl Map {
    /// The map for a screen drawn over `cells` with this body. `pixels` says the mouse reports
    /// pixels; without them a pointer is at the centre of its cell.
    pub fn new(window: Window, cells: Cells, bezel: Option<&Bezel>, pixels: bool) -> Self {
        let cell = super::frame::cell_size(window);
        let (width, height) = match (pixels, cell) {
            (true, Some((width, height))) => (f64::from(width), f64::from(height)),
            _ => (1.0, 1.0),
        };
        let left = f64::from(cells.column - 1) * width;
        let top = f64::from(cells.row - 1) * height;
        let screen = (
            left,
            top,
            f64::from(cells.columns) * width,
            f64::from(cells.rows) * height,
        );
        // The body is in pixels; in cells it is a row or so below the screen.
        let (below, home_button) = match (bezel, pixels && cell.is_some()) {
            (Some(bezel), true) => {
                let bottom = bezel.screen.y + bezel.screen.height;
                let origin_x = left - bezel.screen.x;
                let origin_y = top - bezel.screen.y;
                (
                    f64::from(bezel.height) - bottom,
                    bezel
                        .home_button
                        .map(|(x, y, radius)| (origin_x + x, origin_y + y, radius)),
                )
            }
            (Some(bezel), false) => {
                let rows = cell.map_or(1.0, |(_, cell_height)| {
                    ((f64::from(bezel.height) - bezel.screen.y - bezel.screen.height)
                        / f64::from(cell_height))
                    .ceil()
                });
                (rows.max(1.0), None)
            }
            (None, _) => (if pixels { height } else { 1.0 }, None),
        };
        let unit = if pixels { 1.0 } else { width.max(SLOP_PIXELS) };
        Self {
            screen,
            shown: (left, top, left + screen.2, top + screen.3),
            below,
            home_button,
            unit,
        }
    }

    /// The map for a screen whose whole box is `whole` in cells (left and top from 1, columns,
    /// rows), of which only `shown` is drawn, without its body: zoomed in, or partly covered.
    pub fn part(window: Window, whole: (i32, i32, i32, i32), shown: Cells, pixels: bool) -> Self {
        let cell = super::frame::cell_size(window);
        let (width, height) = match (pixels, cell) {
            (true, Some((width, height))) => (f64::from(width), f64::from(height)),
            _ => (1.0, 1.0),
        };
        let (left, top, columns, rows) = whole;
        let screen = (
            f64::from(left - 1) * width,
            f64::from(top - 1) * height,
            f64::from(columns) * width,
            f64::from(rows) * height,
        );
        let shown_left = f64::from(shown.column - 1) * width;
        let shown_top = f64::from(shown.row - 1) * height;
        Self {
            screen,
            shown: (
                shown_left,
                shown_top,
                shown_left + f64::from(shown.columns) * width,
                shown_top + f64::from(shown.rows) * height,
            ),
            below: 0.0,
            home_button: None,
            unit: if pixels { 1.0 } else { width.max(SLOP_PIXELS) },
        }
    }

    /// Where the pointer at `(x, y)` is. In cells, a pointer stands for its cell's centre.
    pub fn locate(&self, x: u32, y: u32, has_home_button: bool) -> Spot {
        let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        if let Some((cx, cy, radius)) = self.home_button
            && (x - cx).hypot(y - cy) <= radius
        {
            return Spot::HomeButton;
        }
        let (left, top, width, height) = self.screen;
        let pos = Pos {
            x: ((x - left) / width).clamp(0.0, 1.0),
            y: ((y - top) / height).clamp(0.0, 1.0),
        };
        let (shown_left, shown_top, shown_right, shown_bottom) = self.shown;
        let across = x >= left && x < left + width && x >= shown_left && x < shown_right;
        if across && y >= top && y < top + height && y >= shown_top && y < shown_bottom {
            Spot::Screen(pos)
        } else if across && !has_home_button && y >= top + height && y < top + height + self.below {
            Spot::Below(Pos { y: 1.0, ..pos })
        } else {
            Spot::Outside
        }
    }

    /// Where the pointer at `(x, y)` is on the screen during a gesture, kept to the screen's edges.
    pub fn follow(&self, x: u32, y: u32) -> Pos {
        let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        let (left, top, width, height) = self.screen;
        Pos {
            x: ((x - left) / width).clamp(0.0, 1.0),
            y: ((y - top) / height).clamp(0.0, 1.0),
        }
    }

    /// How far apart two places are, in terminal pixels.
    fn distance(&self, a: Pos, b: Pos) -> f64 {
        let (_, _, width, height) = self.screen;
        ((a.x - b.x) * width).hypot((a.y - b.y) * height) * self.unit
    }
}

/// A finished gesture, with its times in milliseconds.
#[derive(Debug, Clone, PartialEq)]
pub enum Gesture {
    Tap(Pos),
    LongPress(Pos, u64),
    Swipe(Vec<Pos>, u64),
    /// Held for the first number, then moved along the path for the second.
    Drag(Vec<Pos>, u64, u64),
}

struct Press {
    started: Instant,
    path: Vec<Pos>,
    /// When it first moved beyond the slop.
    moved: Option<Instant>,
    /// From the right button: a long press wherever it ends.
    right: bool,
    /// Started on the body below the screen: only a move counts.
    from_edge: bool,
}

/// Follows one press at a time.
#[derive(Default)]
pub struct Tracker {
    press: Option<Press>,
}

impl Tracker {
    pub fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// A press starts at `pos`.
    pub fn press(&mut self, pos: Pos, right: bool, from_edge: bool, now: Instant) {
        self.press = Some(Press {
            started: now,
            path: vec![pos],
            moved: None,
            right,
            from_edge,
        });
    }

    /// The pointer moved to `pos` with the button down.
    pub fn moved(&mut self, map: &Map, pos: Pos, now: Instant) {
        let Some(press) = &mut self.press else {
            return;
        };
        if press.path.last() == Some(&pos) {
            return;
        }
        if press.moved.is_none() && map.distance(press.path[0], pos) > SLOP_PIXELS {
            press.moved = Some(now);
        }
        press.path.push(pos);
    }

    /// The button came up at `pos`: the gesture it made, if any.
    pub fn release(&mut self, map: &Map, pos: Pos, now: Instant) -> Option<Gesture> {
        self.moved(map, pos, now);
        let press = self.press.take()?;
        let held = now.saturating_duration_since(press.started);
        let start = press.path[0];
        let Some(moved) = press.moved else {
            if press.from_edge {
                return None;
            }
            if press.right {
                return Some(Gesture::LongPress(
                    start,
                    milliseconds(held.max(LONG_PRESS)),
                ));
            }
            return Some(if held >= LONG_PRESS {
                Gesture::LongPress(start, milliseconds(held))
            } else {
                Gesture::Tap(start)
            });
        };
        let path = thinned(press.path);
        let still = moved.saturating_duration_since(press.started);
        if still >= LONG_PRESS && !press.from_edge {
            let moving = now.saturating_duration_since(moved);
            Some(Gesture::Drag(
                path,
                milliseconds(still).min(10_000),
                milliseconds(moving).max(1),
            ))
        } else {
            Some(Gesture::Swipe(path, milliseconds(held).max(1)))
        }
    }

    pub fn cancel(&mut self) {
        self.press = None;
    }
}

/// Turns of the wheel with Control held, gathered into one pinch.
#[derive(Debug, Default)]
pub struct Pincher {
    /// Where the turns started, how many there were (up counts one, down minus one), and when
    /// the last came.
    turns: Option<(Pos, i32, Instant)>,
}

impl Pincher {
    /// A turn at `pos`: up zooms in, down zooms out.
    pub fn turn(&mut self, pos: Pos, up: bool, now: Instant) {
        let step = if up { 1 } else { -1 };
        self.turns = Some(match self.turns {
            Some((at, turns, _)) => (at, turns + step, now),
            None => (pos, step, now),
        });
    }

    /// When the turns so far are due to be sent.
    pub fn due_at(&self) -> Option<Instant> {
        self.turns.map(|(_, _, last)| last + PINCH_PAUSE)
    }

    /// The pinch to send, once the wheel has rested: where, and the scale (above 1 zooms in).
    /// Turns that cancel out send nothing.
    pub fn take(&mut self, now: Instant) -> Option<(Pos, f64)> {
        let (at, turns, last) = self.turns?;
        if now.saturating_duration_since(last) < PINCH_PAUSE {
            return None;
        }
        self.turns = None;
        (turns != 0).then(|| (at, PINCH_STEP.powi(turns).clamp(0.1, 10.0)))
    }

    pub fn cancel(&mut self) {
        self.turns = None;
    }
}

fn milliseconds(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis())
        .unwrap_or(u64::MAX)
        .min(60_000)
}

/// At most [`MOST_POINTS`] of `path`, evenly spread, always with its first and last.
fn thinned(path: Vec<Pos>) -> Vec<Pos> {
    let mut path = path;
    if path.len() == 1 {
        path.push(path[0]);
    }
    if path.len() <= MOST_POINTS {
        return path;
    }
    let last = path.len() - 1;
    (0..MOST_POINTS)
        .map(|n| path[n * last / (MOST_POINTS - 1)])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::frame::{self, Area, Device};
    use super::*;

    fn window() -> Window {
        // Cells of 10 by 20 pixels.
        Window {
            rows: 50,
            columns: 200,
            width: 2000,
            height: 1000,
        }
    }

    fn phone(model: &str) -> Device {
        Device {
            platform: Some("iOS".into()),
            kind: Some("simulator".into()),
            model: Some(model.into()),
        }
    }

    fn laid_out(device: &Device, points: (f64, f64)) -> (Cells, Bezel) {
        let image = (points.0 as u32, points.1 as u32);
        let area = Area::across(window(), 2, 47);
        let layout = frame::layout(window(), area, image, Some(points), device, true).unwrap();
        (layout.screen, layout.bezel.unwrap())
    }

    #[test]
    fn pixels_map_to_the_screen_up_to_its_edges_and_corners() {
        let (cells, bezel) = laid_out(&phone("iPhone 17 Pro"), (402.0, 874.0));
        let map = Map::new(window(), cells, Some(&bezel), true);
        let left = u32::from(cells.column - 1) * 10;
        let top = u32::from(cells.row - 1) * 20;
        let right = left + u32::from(cells.columns) * 10 - 1;
        let bottom = top + u32::from(cells.rows) * 20 - 1;
        let at = |x, y| map.locate(x, y, false);
        let Spot::Screen(corner) = at(left, top) else {
            panic!("the top left pixel is the screen's");
        };
        assert!(corner.x < 0.01 && corner.y < 0.01, "{corner:?}");
        let Spot::Screen(corner) = at(right, bottom) else {
            panic!("the bottom right pixel is the screen's");
        };
        assert!(corner.x > 0.99 && corner.y > 0.99, "{corner:?}");
        let Spot::Screen(middle) = at((left + right) / 2, (top + bottom) / 2) else {
            panic!("the middle");
        };
        assert!((middle.x - 0.5).abs() < 0.01 && (middle.y - 0.5).abs() < 0.01);
        // A pixel past the left or the top edge is the body.
        assert_eq!(at(left - 1, top + 100), Spot::Outside);
        assert_eq!(at(left + 100, top - 1), Spot::Outside);
        // Just below the screen: its bottom edge, for the Home gesture.
        let Spot::Below(edge) = at(left + 100, bottom + 3) else {
            panic!("below the screen");
        };
        assert_eq!(edge.y, 1.0);
        // Below the body: nothing.
        assert_eq!(at(left + 100, bottom + 200), Spot::Outside);
        // A device with a Home button has none of that.
        assert_eq!(map.locate(left + 100, bottom + 3, true), Spot::Outside);
    }

    #[test]
    fn the_drawn_home_button_is_found_where_it_is_drawn() {
        let (cells, bezel) = laid_out(&phone("iPhone SE (3rd generation)"), (375.0, 667.0));
        let (x, y, _) = bezel.home_button.unwrap();
        let map = Map::new(window(), cells, Some(&bezel), true);
        let origin_x = f64::from(cells.column - 1) * 10.0 - bezel.screen.x;
        let origin_y = f64::from(cells.row - 1) * 20.0 - bezel.screen.y;
        let (cx, cy) = ((origin_x + x) as u32, (origin_y + y) as u32);
        assert_eq!(map.locate(cx, cy, true), Spot::HomeButton);
        assert_eq!(map.locate(cx + 200, cy, true), Spot::Outside);
    }

    #[test]
    fn cells_stand_for_their_centres() {
        let (cells, bezel) = laid_out(&phone("iPhone 17 Pro"), (402.0, 874.0));
        let map = Map::new(window(), cells, Some(&bezel), false);
        let column = u32::from(cells.column - 1);
        let row = u32::from(cells.row - 1);
        let Spot::Screen(first) = map.locate(column, row, false) else {
            panic!("the first cell");
        };
        let half = 0.5 / f64::from(cells.columns);
        assert!((first.x - half).abs() < 1e-9, "{first:?}");
        assert_eq!(map.locate(column - 1, row, false), Spot::Outside);
        let below = row + u32::from(cells.rows);
        assert!(matches!(map.locate(column, below, false), Spot::Below(_)));
    }

    fn plain_map() -> Map {
        let cells = Cells {
            column: 1,
            row: 1,
            columns: 40,
            rows: 50,
        };
        // 400 by 1000 pixels.
        Map::new(window(), cells, None, true)
    }

    fn pos(x: f64, y: f64) -> Pos {
        Pos { x, y }
    }

    #[test]
    fn a_click_is_a_tap_and_a_held_press_a_long_press() {
        let map = plain_map();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut tracker = Tracker::default();
        tracker.press(pos(0.5, 0.5), false, false, at(0));
        // A wobble of a pixel or two is still a tap.
        tracker.moved(&map, pos(0.502, 0.501), at(40));
        assert_eq!(
            tracker.release(&map, pos(0.502, 0.501), at(90)),
            Some(Gesture::Tap(pos(0.5, 0.5)))
        );
        assert!(!tracker.pressed());
        tracker.press(pos(0.5, 0.5), false, false, at(1000));
        assert_eq!(
            tracker.release(&map, pos(0.5, 0.5), at(1900)),
            Some(Gesture::LongPress(pos(0.5, 0.5), 900))
        );
        // The right button: a long press, at least as long as one.
        tracker.press(pos(0.2, 0.2), true, false, at(2000));
        assert_eq!(
            tracker.release(&map, pos(0.2, 0.2), at(2050)),
            Some(Gesture::LongPress(pos(0.2, 0.2), 650))
        );
        // A release without a press is nothing.
        assert_eq!(tracker.release(&map, pos(0.2, 0.2), at(3000)), None);
    }

    #[test]
    fn a_moving_press_is_a_swipe_and_a_held_one_a_drag() {
        let map = plain_map();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut tracker = Tracker::default();
        tracker.press(pos(0.5, 0.8), false, false, at(0));
        tracker.moved(&map, pos(0.5, 0.6), at(100));
        tracker.moved(&map, pos(0.5, 0.4), at(200));
        assert_eq!(
            tracker.release(&map, pos(0.5, 0.3), at(250)),
            Some(Gesture::Swipe(
                vec![pos(0.5, 0.8), pos(0.5, 0.6), pos(0.5, 0.4), pos(0.5, 0.3)],
                250
            ))
        );
        // Held 800 ms, then moved for 300.
        tracker.press(pos(0.2, 0.2), false, false, at(1000));
        tracker.moved(&map, pos(0.6, 0.2), at(1800));
        assert_eq!(
            tracker.release(&map, pos(0.8, 0.2), at(2100)),
            Some(Gesture::Drag(
                vec![pos(0.2, 0.2), pos(0.6, 0.2), pos(0.8, 0.2)],
                800,
                300
            ))
        );
    }

    #[test]
    fn a_press_below_the_screen_only_counts_when_it_moves_up() {
        let map = plain_map();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut tracker = Tracker::default();
        tracker.press(pos(0.5, 1.0), false, true, at(0));
        assert_eq!(tracker.release(&map, pos(0.5, 1.0), at(100)), None);
        // Held, then dragged up: still the Home swipe, never a drag.
        tracker.press(pos(0.5, 1.0), false, true, at(1000));
        tracker.moved(&map, pos(0.5, 0.7), at(1800));
        assert!(matches!(
            tracker.release(&map, pos(0.5, 0.5), at(1900)),
            Some(Gesture::Swipe(path, 900)) if path[0] == pos(0.5, 1.0)
        ));
    }

    #[test]
    fn a_long_path_is_thinned_to_what_swipe_takes() {
        let path: Vec<Pos> = (0..2000).map(|n| pos(f64::from(n) / 2000.0, 0.5)).collect();
        let thinned = thinned(path.clone());
        assert_eq!(thinned.len(), MOST_POINTS);
        assert_eq!(thinned[0], path[0]);
        assert_eq!(thinned[MOST_POINTS - 1], path[1999]);
        assert_eq!(thinned_one(), vec![pos(0.1, 0.1), pos(0.1, 0.1)]);
    }

    #[test]
    fn a_zoomed_screen_maps_the_shown_part_to_its_place_on_the_screen() {
        // A screen of 80 by 88 cells, starting above the room: rows 2 to 48 of the window show
        // its rows 22 to 68. Cells are 10 by 20 pixels.
        let shown = Cells {
            column: 61,
            row: 2,
            columns: 80,
            rows: 47,
        };
        let map = Map::part(window(), (61, -19, 80, 88), shown, true);
        // The middle of the room is a little below the middle of the screen.
        let Spot::Screen(middle) = map.locate(1000, 490, false) else {
            panic!("on the screen");
        };
        assert!((middle.x - 0.5).abs() < 0.01, "{middle:?}");
        let expected = (490.5 + 20.0 * 20.0) / (88.0 * 20.0);
        assert!((middle.y - expected).abs() < 1e-9, "{middle:?}");
        // The top row of the room is part way down the screen, not its top.
        let Spot::Screen(top) = map.locate(1000, 20, false) else {
            panic!("on the screen");
        };
        assert!(top.y > 0.2 && top.y < 0.25, "{top:?}");
        // Off the shown part: the toolbar above, the room's edge beside it.
        assert_eq!(map.locate(1000, 10, false), Spot::Outside);
        assert_eq!(map.locate(599, 490, false), Spot::Outside);
        // Nothing below the screen goes Home while zoomed.
        assert_eq!(map.locate(1000, 985, false), Spot::Outside);
    }

    #[test]
    fn turns_of_the_wheel_with_control_make_one_pinch_when_they_pause() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut pincher = Pincher::default();
        assert_eq!(pincher.take(at(0)), None);
        pincher.turn(pos(0.3, 0.4), true, at(0));
        pincher.turn(pos(0.31, 0.4), true, at(50));
        assert_eq!(pincher.due_at(), Some(at(350)));
        assert_eq!(pincher.take(at(200)), None);
        let (where_, scale) = pincher.take(at(350)).unwrap();
        assert_eq!(where_, pos(0.3, 0.4));
        assert!((scale - 1.5625).abs() < 1e-9);
        assert_eq!(pincher.due_at(), None);
        // Down zooms out; turns that cancel out send nothing.
        pincher.turn(pos(0.5, 0.5), false, at(1000));
        assert!(pincher.take(at(1400)).unwrap().1 < 1.0);
        pincher.turn(pos(0.5, 0.5), false, at(2000));
        pincher.turn(pos(0.5, 0.5), true, at(2010));
        assert_eq!(pincher.take(at(3000)), None);
        // However far it is turned, the scale stays within what pinch takes.
        for _ in 0..40 {
            pincher.turn(pos(0.5, 0.5), true, at(4000));
        }
        assert_eq!(pincher.take(at(5000)).unwrap().1, 10.0);
    }

    fn thinned_one() -> Vec<Pos> {
        thinned(vec![pos(0.1, 0.1)])
    }
}
