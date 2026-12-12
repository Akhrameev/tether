//! The Kitty graphics protocol and the layout of one frame on a terminal, as bytes and numbers.
//! Nothing here touches a terminal.
//!
//! A frame is one PNG, sent through as it is (`f=100`) under a fixed image and placement id, so
//! the next frame replaces it.

use base64::Engine;

/// The most base64 bytes one escape sequence carries.
pub const CHUNK: usize = 4096;

/// The image id a support query is sent with.
const QUERY_ID: u32 = 31;

/// Asks whether the terminal takes Kitty graphics (a one-pixel image that is checked, not shown),
/// then for its primary device attributes, which every terminal answers: a reply to the second
/// without one to the first means no graphics.
pub const QUERY: &[u8] = b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[c";

/// What the terminal has answered to [`QUERY`] so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Supported,
    Unsupported,
    /// No device attributes reply yet: nothing, part of an answer, or bytes that are no answer.
    Unanswered,
}

/// Reads the replies to [`QUERY`]. The graphics reply counts only when it comes before the
/// device attributes reply.
pub fn answer(reply: &[u8]) -> Answer {
    let Some(attributes) = device_attributes(reply) else {
        return Answer::Unanswered;
    };
    let ok = format!("\x1b_Gi={QUERY_ID};OK\x1b\\");
    if find(&reply[..attributes], ok.as_bytes()).is_some() {
        Answer::Supported
    } else {
        Answer::Unsupported
    }
}

/// Where a whole device attributes reply (`ESC [ ? 6 2 ; 2 2 c`) starts.
fn device_attributes(reply: &[u8]) -> Option<usize> {
    let mut from = 0;
    while let Some(start) = find(&reply[from..], b"\x1b[?").map(|at| from + at) {
        let rest = &reply[start + 3..];
        let end = rest
            .iter()
            .position(|b| !(b.is_ascii_digit() || *b == b';'));
        if end.is_some_and(|end| rest[end] == b'c') {
            return Some(start);
        }
        from = start + 3;
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The width and height a PNG says it has, from its header chunk.
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.get(..8)? != b"\x89PNG\r\n\x1a\n" || png.get(12..16)? != b"IHDR" {
        return None;
    }
    let number = |at: usize| {
        Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?)).filter(|n| *n > 0)
    };
    Some((number(16)?, number(20)?))
}

/// The terminal's size, as `TIOCGWINSZ` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub rows: u16,
    pub columns: u16,
    /// Zero when the terminal does not say.
    pub width: u16,
    /// Zero when the terminal does not say.
    pub height: u16,
}

/// The cells an image covers: the top left one (counted from 1) and how many each way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cells {
    pub column: u16,
    pub row: u16,
    pub columns: u16,
    pub rows: u16,
}

/// The largest box of cells above the status line (the last row) that keeps the image's aspect
/// ratio, centred. `None` when there is no room for it.
pub fn fit(window: Window, image: (u32, u32)) -> Option<Cells> {
    let room = window.rows.checked_sub(1).filter(|rows| *rows > 0)?;
    if window.columns == 0 || image.0 == 0 || image.1 == 0 {
        return None;
    }
    // Without pixel sizes, take a cell to be twice as tall as it is wide.
    let (cell_width, cell_height) = if window.width == 0 || window.height == 0 {
        (1.0, 2.0)
    } else {
        (
            f64::from(window.width) / f64::from(window.columns),
            f64::from(window.height) / f64::from(window.rows),
        )
    };
    let scale = (f64::from(window.columns) * cell_width / f64::from(image.0))
        .min(f64::from(room) * cell_height / f64::from(image.1));
    let cells = |pixels: u32, cell: f64, most: u16| {
        ((f64::from(pixels) * scale / cell).round() as u16).clamp(1, most)
    };
    let columns = cells(image.0, cell_width, window.columns);
    let rows = cells(image.1, cell_height, room);
    Some(Cells {
        column: 1 + (window.columns - columns) / 2,
        row: 1 + (room - rows) / 2,
        columns,
        rows,
    })
}

/// The longest side, in pixels, an image needs to fill the box it is drawn in: the box [`fit`]
/// gives `image` (only its shape counts), or the whole room above the status line when the image
/// is not known yet. `None` when the terminal does not say how big it is in pixels, or there is
/// no room.
pub fn longest_edge(window: Window, image: Option<(u32, u32)>) -> Option<u32> {
    if window.width == 0 || window.height == 0 || window.rows < 2 || window.columns == 0 {
        return None;
    }
    let cell_width = f64::from(window.width) / f64::from(window.columns);
    let cell_height = f64::from(window.height) / f64::from(window.rows);
    let (columns, rows) = match image {
        Some(image) => {
            let cells = fit(window, image)?;
            (cells.columns, cells.rows)
        }
        None => (window.columns, window.rows - 1),
    };
    let width = f64::from(columns) * cell_width;
    let height = f64::from(rows) * cell_height;
    Some(width.max(height).ceil() as u32)
}

/// Draws `png` over `cells`, replacing what was last drawn with the same ids: the cursor is
/// moved there, then the image is transmitted and displayed (`a=T`) without replies (`q=2`) and
/// without moving the cursor (`C=1`). The update is marked as one (mode 2026), so a terminal
/// that knows the mode never shows it half done.
pub fn frame(png: &[u8], image: u32, placement: u32, cells: Cells) -> Vec<u8> {
    let payload = base64::engine::general_purpose::STANDARD.encode(png);
    let mut out = Vec::with_capacity(payload.len() + payload.len() / CHUNK * 16 + 128);
    out.extend_from_slice(b"\x1b[?2026h");
    out.extend_from_slice(format!("\x1b[{};{}H", cells.row, cells.column).as_bytes());
    let chunks: Vec<&[u8]> = if payload.is_empty() {
        vec![b""]
    } else {
        payload.as_bytes().chunks(CHUNK).collect()
    };
    for (index, chunk) in chunks.iter().enumerate() {
        let more = u8::from(index + 1 < chunks.len());
        out.extend_from_slice(b"\x1b_G");
        // Only the first chunk says what the image is; the rest carry on with it.
        if index == 0 {
            out.extend_from_slice(
                format!(
                    "a=T,f=100,i={image},p={placement},q=2,C=1,c={},r={},",
                    cells.columns, cells.rows
                )
                .as_bytes(),
            );
        }
        out.extend_from_slice(format!("m={more};").as_bytes());
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\x1b\\");
    }
    out.extend_from_slice(b"\x1b[?2026l");
    out
}

/// Takes the image off the screen and keeps its data.
pub fn remove_placement(image: u32) -> Vec<u8> {
    format!("\x1b_Ga=d,d=i,i={image},q=2\x1b\\").into_bytes()
}

/// Takes the image off the screen and frees it.
pub fn delete_image(image: u32) -> Vec<u8> {
    format!("\x1b_Ga=d,d=I,i={image},q=2\x1b\\").into_bytes()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A PNG header saying `width` by `height`, padded to `length` bytes. Not a picture: only
    /// its size is read.
    pub fn png(width: u32, height: u32, length: usize) -> Vec<u8> {
        let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        data.extend_from_slice(&width.to_be_bytes());
        data.extend_from_slice(&height.to_be_bytes());
        data.resize(length.max(data.len()), 0);
        data
    }

    /// The control keys and payload of each graphics sequence in `bytes`.
    fn sequences(bytes: &[u8]) -> Vec<(String, String)> {
        let text = std::str::from_utf8(bytes).unwrap();
        text.split("\x1b_G")
            .skip(1)
            .map(|rest| {
                let (body, _) = rest.split_once("\x1b\\").expect("a terminated sequence");
                let (keys, payload) = body.split_once(';').unwrap_or((body, ""));
                (keys.to_owned(), payload.to_owned())
            })
            .collect()
    }

    const CELLS: Cells = Cells {
        column: 3,
        row: 2,
        columns: 20,
        rows: 10,
    };

    #[test]
    fn a_small_frame_is_one_chunk_at_its_cell() {
        let out = frame(b"hello", 7, 1, CELLS);
        assert_eq!(
            out,
            b"\x1b[?2026h\x1b[2;3H\x1b_Ga=T,f=100,i=7,p=1,q=2,C=1,c=20,r=10,m=0;aGVsbG8=\x1b\\\x1b[?2026l"
        );
    }

    #[test]
    fn payloads_are_cut_at_the_chunk_size() {
        // 3072 bytes are exactly 4096 base64 characters.
        let exact = sequences(&frame(&vec![1; 3072], 7, 1, CELLS));
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].1.len(), CHUNK);
        assert!(exact[0].0.ends_with(",m=0"));

        // Base64 comes in fours, so the first length past 4096 is 4100.
        let over = sequences(&frame(&vec![1; 3073], 7, 1, CELLS));
        assert_eq!(
            over.iter().map(|(_, p)| p.len()).collect::<Vec<_>>(),
            [CHUNK, 4]
        );
        assert_eq!(over[0].0, "a=T,f=100,i=7,p=1,q=2,C=1,c=20,r=10,m=1");
        assert_eq!(over[1].0, "m=0");

        let three = sequences(&frame(&vec![1; 3072 * 2 + 1], 7, 1, CELLS));
        assert_eq!(
            three.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>()[1..],
            ["m=1", "m=0"]
        );
        let joined: String = three.iter().map(|(_, p)| p.as_str()).collect();
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(joined)
                .unwrap(),
            vec![1; 3072 * 2 + 1]
        );

        let empty = sequences(&frame(b"", 7, 1, CELLS));
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].1, "");
        assert!(empty[0].0.ends_with(",m=0"));
    }

    fn window(rows: u16, columns: u16, width: u16, height: u16) -> Window {
        Window {
            rows,
            columns,
            width,
            height,
        }
    }

    #[test]
    fn a_tall_phone_fills_the_height_of_a_wide_terminal() {
        // Cells of 10 by 20 pixels; 49 rows above the status line are 980 pixels.
        let cells = fit(window(50, 200, 2000, 1000), (402, 874)).unwrap();
        assert_eq!(
            cells,
            Cells {
                column: 78,
                row: 1,
                columns: 45,
                rows: 49
            }
        );
        let shown = f64::from(cells.columns * 10) / f64::from(cells.rows * 20);
        assert!((shown - 402.0 / 874.0).abs() < 0.01, "{shown}");
    }

    #[test]
    fn a_tablet_fills_the_width_of_a_narrow_terminal() {
        let cells = fit(window(60, 60, 600, 1200), (1032, 1376)).unwrap();
        assert_eq!(
            cells,
            Cells {
                column: 1,
                row: 10,
                columns: 60,
                rows: 40
            }
        );
    }

    #[test]
    fn without_pixel_sizes_a_cell_is_twice_as_tall_as_wide() {
        let unknown = fit(window(50, 200, 0, 0), (402, 874)).unwrap();
        assert_eq!(unknown, fit(window(50, 200, 200, 100), (402, 874)).unwrap());
        assert_eq!((unknown.columns, unknown.rows), (45, 49));
    }

    #[test]
    fn a_terminal_without_room_shows_no_image() {
        assert_eq!(fit(window(1, 80, 0, 0), (402, 874)), None);
        assert_eq!(fit(window(24, 0, 0, 0), (402, 874)), None);
        assert_eq!(fit(window(24, 80, 0, 0), (0, 874)), None);
        // A sliver still shows one cell each way at least.
        let cells = fit(window(2, 1, 0, 0), (402, 874)).unwrap();
        assert_eq!((cells.columns, cells.rows), (1, 1));
    }

    #[test]
    fn the_longest_edge_is_the_box_the_image_is_drawn_in() {
        // Cells of 10 by 20 pixels: a phone fills 49 rows, 980 pixels, of a wide terminal.
        let wide = window(50, 200, 2000, 1000);
        assert_eq!(longest_edge(wide, Some((402, 874))), Some(980));
        // Only the shape counts: the same phone at native resolution needs the same box.
        assert_eq!(longest_edge(wide, Some((1206, 2622))), Some(980));
        // Turned, it fills the width of a narrow one.
        assert_eq!(
            longest_edge(window(60, 60, 600, 1200), Some((874, 402))),
            Some(600)
        );
        // Before the first frame, the whole room above the status line.
        assert_eq!(longest_edge(wide, None), Some(2000));
        assert_eq!(longest_edge(window(50, 20, 200, 1000), None), Some(980));
        // A terminal that gives no pixel size, or no room, asks for no limit.
        assert_eq!(longest_edge(window(50, 200, 0, 0), Some((402, 874))), None);
        assert_eq!(longest_edge(window(1, 80, 800, 20), Some((402, 874))), None);
    }

    #[test]
    fn the_png_header_gives_the_size() {
        assert_eq!(png_size(&png(402, 874, 0)), Some((402, 874)));
        assert_eq!(png_size(&png(402, 874, 0)[..23]), None);
        assert_eq!(png_size(&png(0, 874, 0)), None);
        assert_eq!(png_size(b"\xff\xd8\xff\xe0 a jpeg, not a png at all"), None);
        assert_eq!(png_size(b""), None);
    }

    #[test]
    fn replies_to_the_query_are_told_apart() {
        let ok = b"\x1b_Gi=31;OK\x1b\\\x1b[?62;22c";
        assert_eq!(answer(ok), Answer::Supported);
        assert_eq!(answer(b"\x1b[?62;22c"), Answer::Unsupported);
        assert_eq!(
            answer(b"\x1b_Gi=31;ENOTSUPPORTED:no\x1b\\\x1b[?1;2c"),
            Answer::Unsupported
        );
        // Too late: the graphics reply must come first.
        assert_eq!(answer(b"\x1b[?62c\x1b_Gi=31;OK\x1b\\"), Answer::Unsupported);
        // Another image's reply is not an answer to this query.
        assert_eq!(answer(b"\x1b_Gi=3;OK\x1b\\\x1b[?62c"), Answer::Unsupported);
        // Keys typed meanwhile do not change the answer.
        assert_eq!(
            answer(b"q\x1b[A\x1b_Gi=31;OK\x1b\\\x1b[?62c"),
            Answer::Supported
        );
        for garbage in [
            b"".as_slice(),
            b"hello\r\n",
            b"\x1b_Gi=31;OK\x1b\\",
            b"\x1b[?62;2",
            b"\x1b[?25h",
            b"\xff\xfe\x00",
        ] {
            assert_eq!(answer(garbage), Answer::Unanswered, "{garbage:?}");
        }
    }
}
