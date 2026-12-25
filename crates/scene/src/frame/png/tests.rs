use super::*;

#[test]
fn crc_matches_the_reference_value() {
    let table = crc_table();
    assert_eq!(crc(&table, b"123456789"), 0xCBF4_3926);
}

/// The pixels an independent decoder reads back.
fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = ::png::Decoder::new(std::io::Cursor::new(png));
    let mut reader = decoder.read_info().expect("a valid PNG header");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a bounded image")];
    let info = reader.next_frame(&mut pixels).expect("a valid image");
    assert_eq!(
        (info.color_type, info.bit_depth),
        (::png::ColorType::Rgba, ::png::BitDepth::Eight)
    );
    pixels.truncate(info.buffer_size());
    (info.width, info.height, pixels)
}

/// Deterministic noise, so no filter predicts it well.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x2545_F491_u32;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect()
}

/// A UI-like frame: flat panels, a few edges and rows of glyph-like
/// marks.
fn interface(width: u32, height: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let panel: u8 = if x < width / 4 { 40 } else { 250 };
            let mark = (y % 24 < 12) && (x % 9 < 4) && x > width / 3;
            let value = if mark { 30 } else { panel };
            rgba.extend_from_slice(&[value, value, value.saturating_add(5), 255]);
        }
    }
    rgba
}

#[test]
fn encoded_images_decode_to_the_same_pixels() {
    let cases: Vec<(u32, u32, Vec<u8>)> = vec![
        (1, 1, vec![10, 20, 30, 255]),
        (3, 2, vec![0; 3 * 2 * 4]),
        (7, 5, noise(7 * 5 * 4)),
        // Widths around the four-byte pixel and filter boundaries.
        (1, 9, noise(9 * 4)),
        (2, 3, noise(2 * 3 * 4)),
        (17, 13, noise(17 * 13 * 4)),
        (64, 64, interface(64, 64)),
        // Several deflate blocks' worth of data.
        (900, 300, interface(900, 300)),
        // Translucent and fully transparent pixels.
        (4, 4, (0..64).map(|i| (i * 13) as u8).collect()),
    ];
    for (width, height, rgba) in cases {
        let png = encode(width, height, &rgba);
        assert_eq!(&png[..8], &SIGNATURE);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        assert_eq!(
            decode(&png),
            (width, height, rgba),
            "{width}x{height} round trip"
        );
    }
}

#[test]
fn extreme_aspect_ratios_round_trip() {
    for (width, height) in [(16_384, 1), (1, 16_384), (4096, 3)] {
        let rgba = noise((width * height * 4) as usize);
        let png = encode(width, height, &rgba);
        assert_eq!(decode(&png), (width, height, rgba), "{width}x{height}");
    }
}

// A full 64 MiB frame is slow to compress and decode without
// optimization, so it runs in the release profile, as CI's release
// tests do.
#[cfg(not(debug_assertions))]
#[test]
fn a_frame_at_the_size_limit_round_trips() {
    let side = 4096u32;
    assert_eq!(
        (side * side * 4) as usize,
        super::super::FrameImage::MAX_BYTES
    );
    let mut rgba = interface(side, side);
    // Noise in one band keeps part of the frame incompressible.
    let band = noise(side as usize * 4 * 64);
    rgba[..band.len()].copy_from_slice(&band);
    let png = encode(side, side, &rgba);
    assert_eq!(decode(&png), (side, side, rgba));
}

#[test]
fn the_same_pixels_always_encode_to_the_same_bytes() {
    let rgba = interface(200, 120);
    assert_eq!(encode(200, 120, &rgba), encode(200, 120, &rgba));
}

#[test]
fn every_filter_reverses_exactly() {
    let row = noise(6 * 4);
    let prior = noise(7 * 4)[4..].to_vec();
    for kind in 0..5 {
        let mut out = Vec::new();
        filter(kind, &row, &prior, &mut out);
        assert_eq!(out[0], kind);
        // Undo the filter as a decoder does.
        let mut back = vec![0u8; row.len()];
        for i in 0..row.len() {
            let a = if i >= BPP { back[i - BPP] } else { 0 };
            let b = prior[i];
            let c = if i >= BPP { prior[i - BPP] } else { 0 };
            let predicted = match kind {
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth(a, b, c),
                _ => 0,
            };
            back[i] = out[i + 1].wrapping_add(predicted);
        }
        assert_eq!(back, row, "filter {kind}");
    }
}

#[test]
fn a_window_sized_interface_frame_compresses_well() {
    let (width, height) = (1040u32, 600u32);
    let png = encode(width, height, &interface(width, height));
    let raw = (width * height * 4) as usize;
    // Measured 2026-11-04 at well under 1% of the raw pixels; the
    // bound leaves room for compressor changes.
    assert!(png.len() < raw / 20, "{} bytes of {raw}", png.len());
}
