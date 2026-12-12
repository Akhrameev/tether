//! The outline of what a tab of the inspector points at (an accessibility finding, the element
//! being read), drawn over the mirror: a small image of its own, clear inside its borders, laid
//! above the screen's picture, which is not sent again. It needs the terminal to say its size in
//! pixels; where it does not, the tab's text gives the frame.

use super::kitty::Spot;
use super::zoom::View;

/// The most frames outlined at once.
const MOST_FRAMES: usize = 200;
/// The colour of the borders, with a lighter edge inside to stand out on the same colour.
const BORDER: [u8; 4] = [0, 122, 255, 255];
const EDGE: [u8; 4] = [255, 255, 255, 200];

/// What to outline, in the screen's points.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// The screen's size when the frames were read.
    pub screen: (f64, f64),
    /// Left, top, width and height of each.
    pub frames: Vec<[f64; 4]>,
}

/// An outline as an image and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marks {
    pub spot: Spot,
    pub size: (u32, u32),
    /// The borders' boxes in the image: left, top, width, height.
    boxes: Vec<[u32; 4]>,
    thickness: u32,
}

/// Where `outline` falls on the screen shown by `view`, whose image is `image` pixels, in a
/// terminal with cells of `cell` pixels. `None` when none of it is shown, or the screen has
/// turned since the frames were read.
pub fn marks(outline: &Outline, view: &View, image: (u32, u32), cell: (u32, u32)) -> Option<Marks> {
    let (width, height) = outline.screen;
    let cells = view.shown?;
    let (left, top, part_width, part_height) = view.part;
    if width <= 0.0
        || height <= 0.0
        || part_width <= 0.0
        || part_height <= 0.0
        || (width > height) != (image.0 > image.1)
    {
        return None;
    }
    let shown = (
        f64::from(u32::from(cells.columns) * cell.0),
        f64::from(u32::from(cells.rows) * cell.1),
    );
    // A span of the screen, in the pixels of the cells shown, cut to them.
    let span = |from: f64, length: f64, of: f64, part: (f64, f64), pixels: f64| {
        let at = |point: f64| ((point / of - part.0) / part.1 * pixels).round();
        let start = at(from).clamp(0.0, pixels) as u32;
        let end = at(from + length).clamp(0.0, pixels) as u32;
        (end > start).then_some((start, end))
    };
    let spans: Vec<((u32, u32), (u32, u32))> = outline
        .frames
        .iter()
        .take(MOST_FRAMES)
        .filter_map(|&[x, y, w, h]| {
            Some((
                span(x, w, width, (left, part_width), shown.0)?,
                span(y, h, height, (top, part_height), shown.1)?,
            ))
        })
        .collect();
    let from = (
        spans.iter().map(|s| s.0.0).min()?,
        spans.iter().map(|s| s.1.0).min()?,
    );
    let to = (
        spans.iter().map(|s| s.0.1).max()?,
        spans.iter().map(|s| s.1.1).max()?,
    );
    Some(Marks {
        spot: Spot {
            column: cells.column + (from.0 / cell.0) as u16,
            row: cells.row + (from.1 / cell.1) as u16,
            x: from.0 % cell.0,
            y: from.1 % cell.1,
        },
        size: (to.0 - from.0, to.1 - from.1),
        boxes: spans
            .iter()
            .map(|&((x0, x1), (y0, y1))| [x0 - from.0, y0 - from.1, x1 - x0, y1 - y0])
            .collect(),
        thickness: (cell.1 / 8).max(2),
    })
}

/// The image of `marks`: RGBA, clear but for the borders.
pub fn draw(marks: &Marks) -> Vec<u8> {
    let (width, height) = (marks.size.0 as usize, marks.size.1 as usize);
    let mut pixels = vec![0; width * height * 4];
    let mut fill = |x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 4]| {
        for y in y0..y1 {
            let row = y as usize * width * 4;
            for x in x0..x1 {
                let at = row + x as usize * 4;
                pixels[at..at + 4].copy_from_slice(&colour);
            }
        }
    };
    for &[x, y, w, h] in &marks.boxes {
        // A ring `deep` pixels in from the box's edge, `thick` pixels wide.
        let mut ring = |deep: u32, thick: u32, colour: [u8; 4]| {
            if w <= deep * 2 || h <= deep * 2 {
                return;
            }
            let (x0, y0, x1, y1) = (x + deep, y + deep, x + w - deep, y + h - deep);
            fill(x0, y0, x1, (y0 + thick).min(y1), colour);
            fill(x0, y1.saturating_sub(thick).max(y0), x1, y1, colour);
            fill(x0, y0, (x0 + thick).min(x1), y1, colour);
            fill(x1.saturating_sub(thick).max(x0), y0, x1, y1, colour);
        };
        ring(0, marks.thickness, BORDER);
        ring(marks.thickness, 1, EDGE);
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::super::kitty::Cells;
    use super::*;

    fn view(part: (f64, f64, f64, f64)) -> View {
        View {
            whole: (11, 3, 20, 20),
            shown: Some(Cells {
                column: 11,
                row: 3,
                columns: 20,
                rows: 20,
            }),
            part,
        }
    }

    #[test]
    fn a_frame_is_placed_over_its_part_of_the_screen() {
        let outline = Outline {
            screen: (400.0, 800.0),
            frames: vec![[100.0, 200.0, 200.0, 100.0]],
        };
        // Cells of 10×20 pixels: the screen is 200×400 pixels.
        let whole = marks(&outline, &view((0.0, 0.0, 1.0, 1.0)), (400, 800), (10, 20)).unwrap();
        assert_eq!(
            whole.spot,
            Spot {
                column: 16,
                row: 8,
                x: 0,
                y: 0
            }
        );
        assert_eq!(whole.size, (100, 50));
        // Zoomed to the lower half, the frame is above what shows.
        assert_eq!(
            marks(&outline, &view((0.0, 0.5, 1.0, 0.5)), (400, 800), (10, 20)),
            None
        );
        // Zoomed to the top left quarter, it is cut at the edge.
        let cut = marks(&outline, &view((0.0, 0.0, 0.5, 0.5)), (400, 800), (10, 20)).unwrap();
        assert_eq!((cut.spot.column, cut.spot.row), (21, 13));
        assert_eq!(cut.size, (100, 100));
        // The screen turned since: nothing is outlined.
        assert_eq!(
            marks(&outline, &view((0.0, 0.0, 1.0, 1.0)), (800, 400), (10, 20)),
            None
        );
    }

    #[test]
    fn the_image_is_clear_inside_the_borders() {
        let marks = Marks {
            spot: Spot {
                column: 1,
                row: 1,
                x: 0,
                y: 0,
            },
            size: (20, 10),
            boxes: vec![[0, 0, 20, 10], [2, 2, 1, 1]],
            thickness: 2,
        };
        let pixels = draw(&marks);
        assert_eq!(pixels.len(), 20 * 10 * 4);
        let at = |x: usize, y: usize| &pixels[(y * 20 + x) * 4..(y * 20 + x) * 4 + 4];
        assert_eq!(at(0, 0), BORDER);
        assert_eq!(at(19, 9), BORDER);
        assert_eq!(at(10, 2), EDGE);
        assert_eq!(at(10, 5), [0, 0, 0, 0]);
    }
}
