//! The device drawn around the screen in `tether watch`: which kind of body a device gets, its
//! measurements, where the screen and the body land on the terminal, and the body as an RGBA
//! image. Nothing here touches a terminal.
//!
//! The kinds and measurements are those of Tether's Mac window (`DeviceShape` in the app) and its
//! browser page (`frame.ts`), in points for a screen of a given size: a body with rounded corners
//! in the dark grey of the Mac frame, a thin lighter band at its edge, the screen's own rounded
//! corners, and the Dynamic Island, notch, camera hole or Home button where the shape has one.
//!
//! The screen is drawn as today, a PNG scaled by the terminal to fill a box of whole cells. The
//! body is a second image, as large in pixels as it is drawn, placed over the screen with a
//! higher z-index: it is transparent where the screen shows and opaque in the screen's corners,
//! so it rounds them. Its top left corner rarely falls on a cell's corner, so it is placed in a
//! cell with a pixel offset. That needs the terminal's size in pixels; without it no body is
//! drawn rather than one that misses the screen.

use std::io::Write;

use super::kitty::{Cells, Window};

/// What the frames say about the device, when they say it (`watch_frame` lines from a Tether
/// that has them).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Device {
    /// "iOS", "iPadOS", "watchOS", "tvOS", "visionOS" or "android".
    pub platform: Option<String>,
    /// "simulator", "emulator" or "physical".
    pub kind: Option<String>,
    /// The marketing model name, such as "iPhone 17 Pro".
    pub model: Option<String>,
}

impl Device {
    fn model_has(&self, needles: &[&str]) -> bool {
        let model = self.model.as_deref().unwrap_or_default().to_lowercase();
        needles
            .iter()
            .any(|needle| model.contains(&needle.to_lowercase()))
    }

    pub fn is_android(&self) -> bool {
        self.platform.as_deref() == Some("android")
    }

    pub fn is_watch(&self) -> bool {
        self.platform.as_deref() == Some("watchOS")
    }

    /// Whether `rotate` may turn it: a simulator or an emulator, or a device an older Tether
    /// does not describe. A real device is turned by hand.
    pub fn may_turn(&self) -> bool {
        matches!(self.kind.as_deref(), None | Some("simulator" | "emulator"))
    }
}

/// The kind of body drawn around a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    PhoneWithIsland,
    PhoneWithNotch,
    PhoneWithHomeButton,
    Tablet,
    TabletWithHomeButton,
    FoldableCover,
    FoldableInner,
    AndroidPhone,
    AndroidTablet,
    AndroidFoldableCover,
    AndroidFoldableInner,
    AndroidFlipCover,
    AndroidFlipInner,
    Watch,
    WatchWithActionButton,
    /// A plain rounded body, for a device the frames say nothing about.
    Generic,
}

impl Family {
    pub fn is_foldable(self) -> bool {
        matches!(
            self,
            Self::FoldableCover
                | Self::FoldableInner
                | Self::AndroidFoldableCover
                | Self::AndroidFoldableInner
                | Self::AndroidFlipCover
                | Self::AndroidFlipInner
        )
    }

    /// A foldable showing its inner (unfolded) display.
    pub fn is_open(self) -> bool {
        matches!(
            self,
            Self::FoldableInner | Self::AndroidFoldableInner | Self::AndroidFlipInner
        )
    }
}

fn aspect(width: f64, height: f64) -> f64 {
    let short = width.min(height);
    if short > 0.0 {
        width.max(height) / short
    } else {
        0.0
    }
}

/// The body for `device` with a screen of `width` × `height` points, as the Mac window chooses it
/// (`DeviceShapeCatalog`).
pub fn family(device: &Device, width: f64, height: f64) -> Family {
    let short = width.min(height);
    let long = width.max(height);
    let platform = device.platform.as_deref();
    if platform == Some("iOS") && device.model_has(&["iPhone Duo"]) {
        return if short >= 560.0 {
            Family::FoldableInner
        } else {
            Family::FoldableCover
        };
    }
    match platform {
        Some("android") => {
            if device.model_has(&["flip", "razr", "6.7in", "clamshell"]) {
                if long >= 500.0 && aspect(width, height) >= 1.6 {
                    Family::AndroidFlipInner
                } else {
                    Family::AndroidFlipCover
                }
            } else if device.model_has(&["fold"]) {
                if short >= 560.0 || aspect(width, height) < 1.55 {
                    Family::AndroidFoldableInner
                } else {
                    Family::AndroidFoldableCover
                }
            } else if device.model_has(&["tablet", "tab ", "pixel c", "tangorpro"])
                || short >= 600.0
            {
                Family::AndroidTablet
            } else {
                Family::AndroidPhone
            }
        }
        Some("iOS") => {
            if device.model_has(&["iPhone SE", "iPhone 8", "iPhone 7", "iPhone 6"])
                || aspect(width, height) < 2.0
            {
                Family::PhoneWithHomeButton
            } else if device.model_has(&["iPhone 14"]) && device.model_has(&["Pro"]) {
                Family::PhoneWithIsland
            } else if device.model_has(&[
                "iPhone X",
                "iPhone 11",
                "iPhone 12",
                "iPhone 13",
                "iPhone 14",
                "iPhone 16e",
            ]) {
                Family::PhoneWithNotch
            } else {
                Family::PhoneWithIsland
            }
        }
        Some("iPadOS") => {
            if device.model_has(&[
                "iPad (5th",
                "iPad (6th",
                "iPad (7th",
                "iPad (8th",
                "iPad (9th",
                "iPad mini 4",
                "iPad mini (5th",
                "iPad Air 2",
                "iPad Air (3rd",
                "iPad Pro (9.7",
                "iPad Pro (10.5",
                "(12.9-inch) (2nd",
                "(12.9-inch) (1st",
            ]) {
                Family::TabletWithHomeButton
            } else {
                Family::Tablet
            }
        }
        Some("watchOS") => {
            if device.model_has(&["Ultra"]) {
                Family::WatchWithActionButton
            } else {
                Family::Watch
            }
        }
        _ => Family::Generic,
    }
}

/// Space on each side, in points or pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Insets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Insets {
    fn uniform(value: f64) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    /// A quarter turn counter-clockwise: the top edge goes to the left.
    fn turned(self) -> Self {
        Self {
            top: self.right,
            right: self.bottom,
            bottom: self.left,
            left: self.top,
        }
    }
}

/// What sits at the top of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CutoutKind {
    Island,
    Notch,
    PunchHole,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cutout {
    pub kind: CutoutKind,
    pub width: f64,
    pub height: f64,
    /// From the top of the screen.
    pub top: f64,
}

/// A body's measurements for one screen, in points. Corners go top left, top right, bottom
/// right, bottom left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub family: Family,
    pub insets: Insets,
    pub screen_corners: [f64; 4],
    pub body_corners: [f64; 4],
    /// The width of the lighter band at the body's edge.
    pub band: f64,
    pub cutout: Option<Cutout>,
    /// The Home button's diameter, centred in the bottom inset.
    pub home_button: Option<f64>,
}

/// The body of `family` for a screen of `width` × `height` points, upright as the family is
/// made (portrait). The numbers are the Mac window's.
pub fn shape(family: Family, width: f64, height: f64) -> Shape {
    let short = width.min(height);
    let plain = |insets: Insets, screen: f64, body: f64, band: f64| Shape {
        family,
        insets,
        screen_corners: [screen; 4],
        body_corners: [body; 4],
        band,
        cutout: None,
        home_button: None,
    };
    let cutout = |kind, width, height, top| {
        Some(Cutout {
            kind,
            width,
            height,
            top,
        })
    };
    let edges = |top, right, bottom, left| Insets {
        top,
        right,
        bottom,
        left,
    };
    match family {
        Family::PhoneWithIsland => {
            let u = short / 402.0;
            Shape {
                cutout: cutout(CutoutKind::Island, 125.0 * u, 37.0 * u, 11.0 * u),
                ..plain(Insets::uniform(17.0 * u), 55.0 * u, 72.0 * u, 4.0 * u)
            }
        }
        Family::PhoneWithNotch => {
            let u = short / 390.0;
            Shape {
                cutout: cutout(CutoutKind::Notch, 162.0 * u, 33.0 * u, 0.0),
                ..plain(Insets::uniform(19.0 * u), 47.0 * u, 66.0 * u, 4.0 * u)
            }
        }
        Family::PhoneWithHomeButton => {
            let u = short / 375.0;
            Shape {
                home_button: Some(62.0 * u),
                ..plain(
                    edges(104.0 * u, 22.0 * u, 104.0 * u, 22.0 * u),
                    0.0,
                    62.0 * u,
                    4.0 * u,
                )
            }
        }
        Family::Tablet => {
            let u = short / 820.0;
            plain(Insets::uniform(30.0 * u), 20.0 * u, 50.0 * u, 4.0 * u)
        }
        Family::TabletWithHomeButton => {
            let u = short / 810.0;
            Shape {
                home_button: Some(58.0 * u),
                ..plain(
                    edges(96.0 * u, 44.0 * u, 96.0 * u, 44.0 * u),
                    0.0,
                    56.0 * u,
                    4.0 * u,
                )
            }
        }
        Family::FoldableCover => {
            let u = width.min(height) / 466.0;
            Shape {
                screen_corners: [8.0, 59.0, 59.0, 8.0].map(|r| r * u),
                body_corners: [18.0, 80.0, 80.0, 18.0].map(|r| r * u),
                ..plain(
                    edges(14.0 * u, 22.0 * u, 14.0 * u, 26.0 * u),
                    0.0,
                    0.0,
                    3.0 * u,
                )
            }
        }
        Family::FoldableInner => {
            let u = width.min(height) / 669.0;
            plain(Insets::uniform(17.0 * u), 55.0 * u, 72.0 * u, 3.0 * u)
        }
        Family::AndroidPhone => {
            let u = short / 412.0;
            Shape {
                cutout: cutout(CutoutKind::PunchHole, 18.0 * u, 18.0 * u, 13.0 * u),
                ..plain(Insets::uniform(15.0 * u), 42.0 * u, 56.0 * u, 3.5 * u)
            }
        }
        Family::AndroidTablet => {
            let u = short / 800.0;
            plain(Insets::uniform(28.0 * u), 18.0 * u, 46.0 * u, 3.5 * u)
        }
        Family::AndroidFoldableCover => {
            let u = short / 412.0;
            Shape {
                screen_corners: [10.0, 44.0, 44.0, 10.0].map(|r| r * u),
                body_corners: [18.0, 58.0, 58.0, 18.0].map(|r| r * u),
                cutout: cutout(CutoutKind::PunchHole, 17.0 * u, 17.0 * u, 12.0 * u),
                ..plain(
                    edges(14.0 * u, 16.0 * u, 14.0 * u, 24.0 * u),
                    0.0,
                    0.0,
                    3.0 * u,
                )
            }
        }
        Family::AndroidFoldableInner => {
            let u = short / 790.0;
            plain(Insets::uniform(20.0 * u), 26.0 * u, 46.0 * u, 3.5 * u)
        }
        Family::AndroidFlipCover => {
            let u = short / 400.0;
            Shape {
                screen_corners: [10.0, 10.0, 38.0, 38.0].map(|r| r * u),
                body_corners: [18.0, 18.0, 52.0, 52.0].map(|r| r * u),
                ..plain(
                    edges(24.0 * u, 15.0 * u, 15.0 * u, 15.0 * u),
                    0.0,
                    0.0,
                    3.0 * u,
                )
            }
        }
        Family::AndroidFlipInner => {
            let u = short / 412.0;
            Shape {
                cutout: cutout(CutoutKind::PunchHole, 18.0 * u, 18.0 * u, 12.0 * u),
                ..plain(Insets::uniform(15.0 * u), 40.0 * u, 54.0 * u, 3.5 * u)
            }
        }
        Family::Watch | Family::WatchWithActionButton => {
            let ultra = family == Family::WatchWithActionButton;
            let u = short / 208.0;
            let (inset, screen, body) = if ultra {
                (20.0, 30.0, 46.0)
            } else {
                (16.0, 40.0, 54.0)
            };
            plain(Insets::uniform(inset * u), screen * u, body * u, 4.0 * u)
        }
        Family::Generic => {
            let inset = (short * 0.04).max(10.0);
            let radius = short * 0.06;
            plain(
                Insets::uniform(inset),
                radius,
                radius + inset,
                (inset * 0.2).max(2.0),
            )
        }
    }
}

/// The shape to draw around a screen of `width` × `height` points as it is shown. A screen wider
/// than tall on a device made upright is turned: its body is the upright one a quarter turn round,
/// without the cutout or Home button, since which way it was turned is not known.
pub fn shape_for(device: &Device, width: f64, height: f64) -> Shape {
    let (short, long) = (width.min(height), width.max(height));
    let family = family(device, short, long);
    let upright = shape(family, short, long);
    if width <= height {
        return upright;
    }
    let [top_left, top_right, bottom_right, bottom_left] = upright.screen_corners;
    let [
        body_top_left,
        body_top_right,
        body_bottom_right,
        body_bottom_left,
    ] = upright.body_corners;
    Shape {
        insets: upright.insets.turned(),
        screen_corners: [top_right, bottom_right, bottom_left, top_left],
        body_corners: [
            body_top_right,
            body_bottom_right,
            body_bottom_left,
            body_top_left,
        ],
        cutout: None,
        home_button: None,
        ..upright
    }
}

/// The cells the device may fill: from `column` and `row` (counted from 1), `columns` by `rows`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub column: u16,
    pub columns: u16,
    pub row: u16,
    pub rows: u16,
}

impl Area {
    /// `rows` rows from `row`, across the whole window.
    pub fn across(window: Window, row: u16, rows: u16) -> Self {
        Self {
            column: 1,
            columns: window.columns,
            row,
            rows,
        }
    }
}

/// The body image: its size in pixels, the cell its top left corner is in and its offset in that
/// cell, and its measurements in pixels, relative to its own top left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Bezel {
    pub width: u32,
    pub height: u32,
    pub column: u16,
    pub row: u16,
    /// The offset within the cell, less than a cell each way.
    pub x: u32,
    pub y: u32,
    /// Where the screen's box is in the image.
    pub screen: Rect,
    pub screen_corners: [f64; 4],
    pub body_corners: [f64; 4],
    pub band: f64,
    /// The cutout's box in the image, and its kind.
    pub cutout: Option<(CutoutKind, Rect)>,
    /// The Home button's centre and radius in the image.
    pub home_button: Option<(f64, f64, f64)>,
}

/// Whether `a` and `b` are the same picture, wherever each is placed.
pub fn same_picture(a: &Bezel, b: &Bezel) -> bool {
    let placed = |bezel: &Bezel| Bezel {
        column: 0,
        row: 0,
        x: 0,
        y: 0,
        ..bezel.clone()
    };
    placed(a) == placed(b)
}

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where the screen and its body go.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The cells the screen image fills.
    pub screen: Cells,
    pub bezel: Option<Bezel>,
}

/// A cell's size in whole pixels, when the terminal gives its size in pixels.
pub fn cell_size(window: Window) -> Option<(u32, u32)> {
    if window.width == 0 || window.height == 0 || window.columns == 0 || window.rows == 0 {
        return None;
    }
    let width = u32::from(window.width) / u32::from(window.columns);
    let height = u32::from(window.height) / u32::from(window.rows);
    (width > 0 && height > 0).then_some((width, height))
}

/// Where a screen of `image` pixels (any scale: only its shape counts) is drawn in `area`, and
/// the body around it. `points` is the screen in points, when known, for choosing the body.
/// `framed: false` draws the screen alone. `None` when there is no room.
pub fn layout(
    window: Window,
    area: Area,
    image: (u32, u32),
    points: Option<(f64, f64)>,
    device: &Device,
    framed: bool,
) -> Option<Layout> {
    if image.0 == 0 || image.1 == 0 || area.rows == 0 || area.columns == 0 || window.columns == 0 {
        return None;
    }
    let bare = || {
        let screen = super::kitty::fit_in(window, area, image)?;
        Some(Layout {
            screen,
            bezel: None,
        })
    };
    let Some((cell_width, cell_height)) = cell_size(window).filter(|_| framed) else {
        return bare();
    };
    let (width, height) = points.unwrap_or((f64::from(image.0), f64::from(image.1)));
    let shape = shape_for(device, width, height);
    let insets = shape.insets;
    let (cell_width, cell_height) = (f64::from(cell_width), f64::from(cell_height));
    let room_width = f64::from(area.columns) * cell_width;
    let room_height = f64::from(area.rows) * cell_height;
    let body_width = width + insets.left + insets.right;
    let body_height = height + insets.top + insets.bottom;
    let mut scale = (room_width / body_width).min(room_height / body_height);
    // Whole cells are smaller than the ideal box; a cell less each way until the body fits.
    for _ in 0..4 {
        let columns = ((width * scale / cell_width).floor() as u16).clamp(1, area.columns);
        let rows = ((height * scale / cell_height).floor() as u16).clamp(1, area.rows);
        let screen_width = f64::from(columns) * cell_width;
        let screen_height = f64::from(rows) * cell_height;
        // The box is not quite the screen's shape: each side is scaled on its own.
        let (sx, sy) = (screen_width / width, screen_height / height);
        let left = (insets.left * sx).round();
        let right = (insets.right * sx).round();
        let top = (insets.top * sy).round();
        let bottom = (insets.bottom * sy).round();
        let total_width = left + screen_width + right;
        let total_height = top + screen_height + bottom;
        if total_width > room_width || total_height > room_height {
            scale *= 0.97;
            continue;
        }
        // Centre the body, then put the screen on the nearest cell that keeps it inside.
        let place = |room: f64, total: f64, before: f64, length: f64, cell: f64| {
            let ideal = (room - total) / 2.0 + before;
            let lowest = (before / cell).ceil();
            let highest = ((room - length - (total - length - before)) / cell).floor();
            (ideal / cell).round().clamp(lowest, highest.max(lowest))
        };
        let column = place(room_width, total_width, left, screen_width, cell_width);
        let row = place(room_height, total_height, top, screen_height, cell_height);
        let screen_x = column * cell_width;
        let screen_y = row * cell_height;
        let body_x = screen_x - left;
        let body_y = screen_y - top;
        if body_x < 0.0
            || body_y < 0.0
            || body_x + total_width > room_width
            || body_y + total_height > room_height
        {
            scale *= 0.97;
            continue;
        }
        let top_y = f64::from(area.row - 1) * cell_height + body_y;
        let s = sx.min(sy);
        let screen_box = Rect {
            x: left,
            y: top,
            width: screen_width,
            height: screen_height,
        };
        let cutout = shape.cutout.map(|cutout| {
            let width = cutout.width * sx;
            (
                cutout.kind,
                Rect {
                    x: left + (screen_width - width) / 2.0,
                    y: top + cutout.top * sy,
                    width,
                    height: cutout.height * sy,
                },
            )
        });
        let home_button = shape.home_button.map(|diameter| {
            (
                left + screen_width / 2.0,
                top + screen_height + bottom / 2.0,
                diameter * s / 2.0,
            )
        });
        return Some(Layout {
            screen: Cells {
                column: column as u16 + area.column,
                row: area.row + row as u16,
                columns,
                rows,
            },
            bezel: Some(Bezel {
                width: total_width as u32,
                height: total_height as u32,
                column: (body_x / cell_width).floor() as u16 + area.column,
                row: (top_y / cell_height).floor() as u16 + 1,
                x: (body_x % cell_width) as u32,
                y: (top_y % cell_height) as u32,
                screen: screen_box,
                screen_corners: shape.screen_corners.map(|r| r * s),
                body_corners: covering(shape.body_corners.map(|r| r * s), left, top, right, bottom),
                band: (shape.band * s).max(1.0),
                cutout,
                home_button,
            }),
        });
    }
    bare()
}

/// The body's corner radii, made small enough that each corner still covers the screen's
/// square corner: the screen is drawn as a rectangle, so whatever of it lies outside the body
/// would show. Insets are given in the corners' order of sides (left, top, right, bottom).
fn covering(corners: [f64; 4], left: f64, top: f64, right: f64, bottom: f64) -> [f64; 4] {
    // A circle of radius r in the corner holds the point (a, b) in from the two sides while
    // r <= a + b + sqrt(2ab); a pixel less keeps the edge's smoothing off the screen.
    let most = |a: f64, b: f64| {
        let (a, b) = ((a - 1.0).max(0.0), (b - 1.0).max(0.0));
        a + b + (2.0 * a * b).sqrt()
    };
    [
        corners[0].min(most(left, top)),
        corners[1].min(most(right, top)),
        corners[2].min(most(right, bottom)),
        corners[3].min(most(left, bottom)),
    ]
}

/// The colours, as the Mac frame's dark palette has them (`DeviceFramePalette`).
const BODY: f64 = 0.02;
const BAND_TOP: f64 = 0.44;
const BAND_BOTTOM: f64 = 0.26;
const HOME_FILL: f64 = 0.05;
const HOME_RING: f64 = 0.32;

/// How far `(x, y)` is outside a rectangle with these corner radii (negative inside).
fn rounded_distance(rect: Rect, corners: [f64; 4], x: f64, y: f64) -> f64 {
    let half_width = rect.width / 2.0;
    let half_height = rect.height / 2.0;
    let dx = x - (rect.x + half_width);
    let dy = y - (rect.y + half_height);
    let radius = match (dx > 0.0, dy > 0.0) {
        (false, false) => corners[0],
        (true, false) => corners[1],
        (true, true) => corners[2],
        (false, true) => corners[3],
    }
    .min(half_width)
    .min(half_height)
    .max(0.0);
    let qx = dx.abs() - half_width + radius;
    let qy = dy.abs() - half_height + radius;
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    outside + qx.max(qy).min(0.0) - radius
}

/// How much of the pixel centred on a point at `distance` from an edge is inside.
fn coverage(distance: f64) -> f64 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// The body as RGBA pixels, row by row: transparent outside it and where the screen shows.
pub fn draw(bezel: &Bezel) -> Vec<u8> {
    let (width, height) = (bezel.width as usize, bezel.height as usize);
    let body = Rect {
        x: 0.0,
        y: 0.0,
        width: bezel.width as f64,
        height: bezel.height as f64,
    };
    let mut pixels = vec![0u8; width * height * 4];
    for row in 0..height {
        let y = row as f64 + 0.5;
        let band_grey = BAND_TOP + (BAND_BOTTOM - BAND_TOP) * (y / body.height);
        for column in 0..width {
            let x = column as f64 + 0.5;
            let outside = rounded_distance(body, bezel.body_corners, x, y);
            let mut alpha = coverage(outside);
            if alpha == 0.0 {
                continue;
            }
            // The band at the edge, then the black glass inside it.
            let in_band = (bezel.band + 0.5 + outside).clamp(0.0, 1.0);
            let mut grey = BODY + (band_grey - BODY) * in_band;
            // The screen shows through its rounded box.
            let screen = coverage(rounded_distance(bezel.screen, bezel.screen_corners, x, y));
            alpha *= 1.0 - screen;
            if let Some((kind, cutout)) = bezel.cutout {
                let corners = match kind {
                    CutoutKind::Island | CutoutKind::PunchHole => [cutout.height / 2.0; 4],
                    CutoutKind::Notch => {
                        let radius = cutout.height * 0.6;
                        [0.0, 0.0, radius, radius]
                    }
                };
                let inside = coverage(rounded_distance(cutout, corners, x, y));
                if inside > 0.0 {
                    grey *= alpha / (alpha + inside * (1.0 - alpha)).max(f64::EPSILON);
                    alpha += inside * (1.0 - alpha);
                }
            }
            if let Some((cx, cy, radius)) = bezel.home_button {
                let distance = (x - cx).hypot(y - cy) - radius;
                let inside = coverage(distance);
                if inside > 0.0 {
                    let ring = (radius * 0.08).max(1.0);
                    let face = if distance > -ring {
                        HOME_RING
                    } else {
                        HOME_FILL
                    };
                    grey += (face - grey) * inside;
                }
            }
            let at = (row * width + column) * 4;
            let level = (grey * 255.0).round() as u8;
            pixels[at..at + 4].copy_from_slice(&[
                level,
                level,
                level,
                (alpha * 255.0).round() as u8,
            ]);
        }
    }
    pixels
}

/// `bytes` as a zlib stream (RFC 1950), as the graphics protocol's `o=z` takes it.
pub fn compress(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    // Writing to a Vec cannot fail.
    let _ = encoder.write_all(bytes);
    encoder.finish().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(rows: u16, columns: u16, width: u16, height: u16) -> Window {
        Window {
            rows,
            columns,
            width,
            height,
        }
    }

    fn phone() -> Device {
        Device {
            platform: Some("iOS".into()),
            kind: Some("simulator".into()),
            model: Some("iPhone 17 Pro".into()),
        }
    }

    fn ipad() -> Device {
        Device {
            platform: Some("iPadOS".into()),
            kind: Some("simulator".into()),
            model: Some("iPad Pro 13-inch (M5)".into()),
        }
    }

    #[test]
    fn devices_get_the_bodies_the_mac_gives_them() {
        assert_eq!(family(&phone(), 402.0, 874.0), Family::PhoneWithIsland);
        let notch = Device {
            model: Some("iPhone 13".into()),
            ..phone()
        };
        assert_eq!(family(&notch, 390.0, 844.0), Family::PhoneWithNotch);
        let se = Device {
            model: Some("iPhone SE (3rd generation)".into()),
            ..phone()
        };
        assert_eq!(family(&se, 375.0, 667.0), Family::PhoneWithHomeButton);
        assert_eq!(family(&ipad(), 1032.0, 1376.0), Family::Tablet);
        let pixel = Device {
            platform: Some("android".into()),
            kind: Some("emulator".into()),
            model: Some("Pixel 9".into()),
        };
        assert_eq!(family(&pixel, 412.0, 915.0), Family::AndroidPhone);
        let fold = Device {
            model: Some("Pixel 9 Pro Fold".into()),
            ..pixel.clone()
        };
        assert_eq!(family(&fold, 411.0, 923.0), Family::AndroidFoldableCover);
        assert_eq!(family(&fold, 884.0, 1000.0), Family::AndroidFoldableInner);
        let duo = Device {
            model: Some("iPhone Duo".into()),
            ..phone()
        };
        assert_eq!(family(&duo, 466.0, 678.0), Family::FoldableCover);
        assert_eq!(family(&duo, 669.0, 900.0), Family::FoldableInner);
        let watch = Device {
            platform: Some("watchOS".into()),
            model: Some("Apple Watch Ultra 3 (49mm)".into()),
            ..phone()
        };
        assert_eq!(family(&watch, 205.0, 251.0), Family::WatchWithActionButton);
        assert_eq!(family(&Device::default(), 402.0, 874.0), Family::Generic);
    }

    #[test]
    fn a_turned_screen_turns_its_body_and_drops_the_cutout() {
        let upright = shape_for(&phone(), 402.0, 874.0);
        assert!(upright.cutout.is_some());
        let turned = shape_for(&phone(), 874.0, 402.0);
        assert_eq!(turned.family, Family::PhoneWithIsland);
        assert_eq!(turned.insets, upright.insets);
        assert_eq!(turned.cutout, None);
        // A Home-button phone's tall top and bottom go to the sides.
        let se = Device {
            model: Some("iPhone SE (3rd generation)".into()),
            ..phone()
        };
        let turned = shape_for(&se, 667.0, 375.0);
        assert!(turned.insets.left > turned.insets.top * 4.0);
        assert_eq!(turned.home_button, None);
    }

    /// The screen's box in window pixels, from its cells.
    fn screen_pixels(layout: &Layout, cell: (u32, u32)) -> (f64, f64, f64, f64) {
        let cells = layout.screen;
        (
            f64::from(u32::from(cells.column - 1) * cell.0),
            f64::from(u32::from(cells.row - 1) * cell.1),
            f64::from(u32::from(cells.columns) * cell.0),
            f64::from(u32::from(cells.rows) * cell.1),
        )
    }

    /// The bezel's hole lands exactly on the screen's box, and the body stays inside the area.
    fn assert_aligned(window: Window, area: Area, layout: &Layout) {
        let cell = cell_size(window).unwrap();
        let bezel = layout.bezel.as_ref().expect("a bezel");
        assert!(bezel.x < cell.0 && bezel.y < cell.1, "{bezel:?}");
        let origin_x = f64::from(u32::from(bezel.column - 1) * cell.0 + bezel.x);
        let origin_y = f64::from(u32::from(bezel.row - 1) * cell.1 + bezel.y);
        let (x, y, width, height) = screen_pixels(layout, cell);
        assert_eq!(origin_x + bezel.screen.x, x);
        assert_eq!(origin_y + bezel.screen.y, y);
        assert_eq!((bezel.screen.width, bezel.screen.height), (width, height));
        assert!(origin_x >= 0.0);
        assert!(origin_y >= f64::from(u32::from(area.row - 1) * cell.1));
        assert!(origin_x + f64::from(bezel.width) <= f64::from(u32::from(window.columns) * cell.0));
        let bottom = f64::from(u32::from(area.row - 1 + area.rows) * cell.1);
        assert!(origin_y + f64::from(bezel.height) <= bottom, "{bezel:?}");
    }

    #[test]
    fn a_phone_sits_in_its_body_with_the_screen_on_whole_cells() {
        // Cells of 10 by 20 pixels; a toolbar row above and the status row below.
        let window = window(50, 200, 2000, 1000);
        let area = Area::across(window, 2, 48);
        let layout = layout(
            window,
            area,
            (201, 437),
            Some((402.0, 874.0)),
            &phone(),
            true,
        )
        .unwrap();
        assert_aligned(window, area, &layout);
        let bezel = layout.bezel.unwrap();
        // The body fills most of the height, and the screen keeps its shape within a cell.
        assert!(bezel.height > 900, "{bezel:?}");
        let shown = bezel.screen.width / bezel.screen.height;
        assert!((shown - 402.0 / 874.0).abs() < 0.02, "{shown}");
        // The Dynamic Island is centred at the top of the screen.
        let (kind, island) = bezel.cutout.unwrap();
        assert_eq!(kind, CutoutKind::Island);
        let centre = island.x + island.width / 2.0;
        assert!((centre - (bezel.screen.x + bezel.screen.width / 2.0)).abs() < 0.01);
        assert!(island.y > bezel.screen.y);
    }

    #[test]
    fn a_tablet_and_a_turned_phone_line_up_too() {
        let window = window(40, 120, 1200, 800);
        let area = Area::across(window, 2, 38);
        let tablet = layout(
            window,
            area,
            (1032, 1376),
            Some((1032.0, 1376.0)),
            &ipad(),
            true,
        )
        .unwrap();
        assert_aligned(window, area, &tablet);
        let turned = layout(
            window,
            area,
            (874, 402),
            Some((874.0, 402.0)),
            &phone(),
            true,
        )
        .unwrap();
        assert_aligned(window, area, &turned);
        let bezel = turned.bezel.unwrap();
        assert!(bezel.width > bezel.height);
        assert_eq!(bezel.cutout, None);
        // Odd cell sizes: 9 by 19 pixels.
        let odd = window_odd();
        let area = Area::across(odd, 1, 30);
        let layout = layout(odd, area, (402, 874), Some((402.0, 874.0)), &phone(), true).unwrap();
        assert_aligned(odd, area, &layout);
    }

    fn window_odd() -> Window {
        window(31, 100, 900, 589)
    }

    #[test]
    fn without_pixel_sizes_or_a_frame_only_the_screen_is_placed() {
        let unknown = window(50, 200, 0, 0);
        let area = Area::across(unknown, 1, 49);
        let bare = layout(unknown, area, (402, 874), None, &phone(), true).unwrap();
        assert_eq!(bare.bezel, None);
        assert_eq!(
            Some(bare.screen),
            super::super::kitty::fit_in(unknown, area, (402, 874))
        );
        let off = layout(
            window(50, 200, 2000, 1000),
            area,
            (402, 874),
            None,
            &phone(),
            false,
        )
        .unwrap();
        assert_eq!(off.bezel, None);
        assert!(
            layout(
                unknown,
                Area::across(unknown, 1, 0),
                (402, 874),
                None,
                &phone(),
                true
            )
            .is_none()
        );
    }

    #[test]
    fn the_body_is_opaque_around_the_screen_and_clear_inside_it() {
        let window = window(50, 200, 2000, 1000);
        let area = Area::across(window, 1, 49);
        let layout = layout(
            window,
            area,
            (402, 874),
            Some((402.0, 874.0)),
            &phone(),
            true,
        )
        .unwrap();
        let bezel = layout.bezel.unwrap();
        let pixels = draw(&bezel);
        assert_eq!(pixels.len(), (bezel.width * bezel.height * 4) as usize);
        let alpha = |x: f64, y: f64| pixels[((y as u32 * bezel.width + x as u32) * 4 + 3) as usize];
        let screen = bezel.screen;
        // The very corner of the image is outside the rounded body.
        assert_eq!(alpha(0.0, 0.0), 0);
        // The middle of the left edge is body.
        assert_eq!(alpha(screen.x / 2.0, f64::from(bezel.height) / 2.0), 255);
        // The middle of the screen shows through.
        assert_eq!(
            alpha(
                screen.x + screen.width / 2.0,
                screen.y + screen.height / 2.0
            ),
            0
        );
        // The screen's square corner is covered, which rounds it.
        assert_eq!(alpha(screen.x + 1.0, screen.y + 1.0), 255);
        // The island is black and opaque.
        let (_, island) = bezel.cutout.unwrap();
        let at = ((island.y + island.height / 2.0) as u32 * bezel.width
            + (island.x + island.width / 2.0) as u32) as usize
            * 4;
        assert_eq!(&pixels[at..at + 4], &[0, 0, 0, 255]);
    }

    #[test]
    fn the_compressed_body_inflates_to_its_pixels() {
        use std::io::Read;
        let pixels: Vec<u8> = (0..40_000u32).map(|n| (n % 7) as u8).collect();
        let compressed = compress(&pixels);
        assert_eq!(&compressed[..1], &[0x78]);
        assert!(compressed.len() < pixels.len() / 4);
        let mut inflated = Vec::new();
        flate2::read::ZlibDecoder::new(compressed.as_slice())
            .read_to_end(&mut inflated)
            .unwrap();
        assert_eq!(inflated, pixels);
    }

    #[test]
    fn a_body_moved_aside_is_the_same_picture_and_a_smaller_one_is_not() {
        let window = window(50, 200, 2000, 1000);
        let at = |column: u16, columns: u16| {
            let area = Area {
                column,
                columns,
                row: 2,
                rows: 48,
            };
            layout(
                window,
                area,
                (201, 437),
                Some((402.0, 874.0)),
                &phone(),
                true,
            )
            .unwrap()
            .bezel
            .unwrap()
        };
        let whole = at(1, 200);
        let beside = at(35, 166);
        assert_ne!(whole.column, beside.column);
        assert!(same_picture(&whole, &beside));
        assert!(!same_picture(&whole, &at(1, 30)));
    }
}
