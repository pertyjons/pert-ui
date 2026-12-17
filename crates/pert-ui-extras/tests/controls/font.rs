//! A minimal TrueType font built in memory, for tests that need exact advances.
//! The facade's tests keep the same builder, without kerning, in
//! `tests/support`: each published package carries its own tests, so neither can use the other's.
use pert_ui::FontData;

/// Builds a font of 1000 units per em holding the printable ASCII characters.
/// Every character but the space is a filled box as wide as its `advance`,
/// extended by its `bleed` units on both sides.
pub fn boxes(advance: impl Fn(char) -> u16, bleed: impl Fn(char) -> i16) -> FontData {
    kerned(advance, bleed, &[])
}

/// Like [`boxes`], with units added between the listed pairs, which must be in
/// character order.
pub fn kerned(
    advance: impl Fn(char) -> u16,
    bleed: impl Fn(char) -> i16,
    kerning: &[(char, char, i16)],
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
    // One horizontal subtable, with the fields a binary search starts from.
    let pairs = kerning.len() as i32;
    let steps = pairs.checked_ilog2().unwrap_or(0) as i32;
    let range = if pairs == 0 { 0 } else { 6 << steps };
    let mut kern = be(&[
        0,
        1,
        0,
        14 + 6 * pairs,
        1,
        pairs,
        range,
        steps,
        6 * pairs - range,
    ]);
    for &(left, right, value) in kerning {
        let glyph = |c: char| c as i32 - ' ' as i32 + 1;
        kern.extend(be(&[glyph(left), glyph(right), value.into()]));
    }
    let tables: [(&[u8; 4], Vec<u8>); 9] = [
        (b"cmap", cmap),
        (b"glyf", glyphs),
        (
            b"head",
            be(&[
                1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, low, 0, high,
                700, 0, 8, 2, 1, 0,
            ]),
        ),
        (
            b"hhea",
            be(&[
                1, 0, 800, -200, 0, widest, low, low, high, 1, 0, 0, 0, 0, 0, 0, 0, count,
            ]),
        ),
        (b"hmtx", metrics),
        (b"kern", kern),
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
