//! A minimal TrueType font built in memory, for tests that need exact advances.
use pert_ui::FontData;

/// Builds a font of 1000 units per em holding the printable ASCII characters.
/// Every character but the space is a filled box as wide as its `advance`,
/// extended by its `bleed` units on both sides.
pub fn boxes(advance: impl Fn(char) -> u16, bleed: impl Fn(char) -> i16) -> FontData {
    boxes_styled(advance, bleed, 400, 5, false)
}

/// Like [`boxes`], with an explicit `OS/2` table setting `usWeightClass`,
/// `usWidthClass` (`1..=9`, `5` is normal) and the italic `fsSelection` bit.
#[allow(dead_code)]
pub fn boxes_styled(
    advance: impl Fn(char) -> u16,
    bleed: impl Fn(char) -> i16,
    weight: u16,
    width_class: u16,
    italic: bool,
) -> FontData {
    let be = |values: &[i32]| -> Vec<u8> {
        let bytes = |v: &i32| (*v as u16).to_be_bytes();
        values.iter().flat_map(bytes).collect()
    };
    let characters: Vec<char> = (' '..='~').collect();
    let count = characters.len() as i32 + 1;
    // Glyph 0 is an empty .notdef; glyph i + 1 is the i-th character.
    let (mut low, mut high, mut widest) = (0, 0, 500);
    let (mut metrics, mut glyphs, mut offsets) = (be(&[500, 0]), Vec::new(), be(&[0, 0, 0, 0]));
    for &c in &characters {
        let width = i32::from(advance(c));
        let bleed = i32::from(bleed(c));
        widest = widest.max(width);
        metrics.extend(be(&[width, if c == ' ' { 0 } else { -bleed }]));
        if c != ' ' {
            let (left, right) = (-bleed, width + bleed);
            (low, high) = (low.min(left), high.max(right));
            // One contour of four on-curve points with 16-bit deltas.
            glyphs.extend(be(&[1, left, 0, right, 700, 3, 0]));
            glyphs.extend([1; 4]);
            glyphs.extend(be(&[left, 0, right - left, 0, 0, 700, 0, -700]));
        }
        offsets.extend((glyphs.len() as u32).to_be_bytes());
    }
    let mut cmap = be(&[0, 1, 3, 1, 0, 12, 4, 32, 0, 4, 4, 1, 0]);
    cmap.extend(be(&[0x7e, 0xffff, 0, 0x20, 0xffff, 1 - 0x20, 1, 0, 0]));
    // OS/2 version 0 table (78 bytes): carries usWeightClass, usWidthClass and fsSelection.
    let mut os2 = vec![0u8; 78];
    os2[4..6].copy_from_slice(&weight.to_be_bytes());
    os2[6..8].copy_from_slice(&width_class.to_be_bytes());
    let fs_selection: u16 = if italic { 0x0001 } else { 0x0040 };
    os2[62..64].copy_from_slice(&fs_selection.to_be_bytes());
    let mac_style = if italic { 2 } else { 0 } | if weight >= 700 { 1 } else { 0 };
    let tables: [(&[u8; 4], Vec<u8>); 9] = [
        (b"OS/2", os2),
        (b"cmap", cmap),
        (b"glyf", glyphs),
        (
            b"head",
            be(&[
                1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, low, 0, high,
                700, mac_style, 8, 2, 1, 0,
            ]),
        ),
        (
            b"hhea",
            be(&[
                1, 0, 800, -200, 0, widest, low, low, high, 1, 0, 0, 0, 0, 0, 0, 0, count,
            ]),
        ),
        (b"hmtx", metrics),
        (b"loca", offsets),
        (
            b"maxp",
            be(&[1, 0, count, 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]),
        ),
        // Registration needs the table, not any record in it.
        (b"name", be(&[0, 0, 6])),
    ];
    let mut font = be(&[1, 0, tables.len() as i32, 128, 3, 16]);
    let mut body = Vec::new();
    let start = 12 + 16 * tables.len();
    for (tag, data) in tables {
        font.extend(tag);
        font.extend([0; 4]);
        font.extend(((start + body.len()) as u32).to_be_bytes());
        font.extend((data.len() as u32).to_be_bytes());
        body.extend(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    font.extend(body);
    FontData::from_owned(font)
}

/// Builds a minimal TrueType font whose printable ASCII glyphs are closed
/// quadratic-curve contours with slanted edges, producing real anti-aliased
/// fractional coverages (including `1/255` edge pixels) without depending on
/// Noto or OS fonts.
#[allow(dead_code)]
pub fn curved(advance: impl Fn(char) -> u16) -> FontData {
    let be = |values: &[i32]| -> Vec<u8> {
        let bytes = |v: &i32| (*v as u16).to_be_bytes();
        values.iter().flat_map(bytes).collect()
    };
    let characters: Vec<char> = (' '..='~').collect();
    let count = characters.len() as i32 + 1;
    let (mut low_x, mut high_x, mut widest) = (0, 0, 500);
    let (mut metrics, mut glyphs, mut offsets) = (be(&[500, 0]), Vec::new(), be(&[0, 0, 0, 0]));
    for &c in &characters {
        let width = i32::from(advance(c));
        widest = widest.max(width);
        let lsb = if c == ' ' { 0 } else { 20 };
        metrics.extend(be(&[width, lsb]));
        if c != ' ' {
            let left = 20;
            let right = (width - 20).max(left + 120);
            let mid = (left + right) / 2;
            let pts = [
                (left, 0),
                (mid, -50),
                (right, 70),
                (right + 30, 410),
                (mid, 710),
                (left - 20, 350),
            ];
            let xmin = pts.iter().map(|p| p.0).min().unwrap();
            let xmax = pts.iter().map(|p| p.0).max().unwrap();
            let ymin = pts.iter().map(|p| p.1).min().unwrap();
            let ymax = pts.iter().map(|p| p.1).max().unwrap();
            low_x = low_x.min(xmin);
            high_x = high_x.max(xmax);
            // 1 contour, 6 points (alternating on-curve / off-curve quadratic control).
            glyphs.extend(be(&[1, xmin, ymin, xmax, ymax, 5, 0]));
            glyphs.extend([1, 0, 1, 0, 1, 0]);
            let mut prev_x = 0;
            let mut xs = Vec::with_capacity(pts.len());
            for (x, _) in pts {
                xs.push(x - prev_x);
                prev_x = x;
            }
            let mut prev_y = 0;
            let mut ys = Vec::with_capacity(pts.len());
            for (_, y) in pts {
                ys.push(y - prev_y);
                prev_y = y;
            }
            glyphs.extend(be(&xs));
            glyphs.extend(be(&ys));
        }
        offsets.extend((glyphs.len() as u32).to_be_bytes());
    }
    let mut cmap = be(&[0, 1, 3, 1, 0, 12, 4, 32, 0, 4, 4, 1, 0]);
    cmap.extend(be(&[0x7e, 0xffff, 0, 0x20, 0xffff, 1 - 0x20, 1, 0, 0]));
    let mut os2 = vec![0u8; 78];
    os2[4..6].copy_from_slice(&400u16.to_be_bytes());
    os2[6..8].copy_from_slice(&5u16.to_be_bytes());
    os2[62..64].copy_from_slice(&0x0040u16.to_be_bytes());
    let tables: [(&[u8; 4], Vec<u8>); 9] = [
        (b"OS/2", os2),
        (b"cmap", cmap),
        (b"glyf", glyphs),
        (
            b"head",
            be(&[
                1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, low_x, -60,
                high_x, 720, 0, 8, 2, 1, 0,
            ]),
        ),
        (
            b"hhea",
            be(&[
                1, 0, 820, -210, 0, widest, low_x, low_x, high_x, 1, 0, 0, 0, 0, 0, 0, 0, count,
            ]),
        ),
        (b"hmtx", metrics),
        (b"loca", offsets),
        (
            b"maxp",
            be(&[1, 0, count, 6, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]),
        ),
        (b"name", be(&[0, 0, 6])),
    ];
    let mut font = be(&[1, 0, tables.len() as i32, 128, 3, 16]);
    let mut body = Vec::new();
    let start = 12 + 16 * tables.len();
    for (tag, data) in tables {
        font.extend(tag);
        font.extend([0; 4]);
        font.extend(((start + body.len()) as u32).to_be_bytes());
        font.extend((data.len() as u32).to_be_bytes());
        body.extend(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    font.extend(body);
    FontData::from_owned(font)
}
