use super::*;

/// Premultiplies one straight channel the way `RasterImage` does.
fn premultiply(straight: u8, alpha: u8) -> u8 {
    srgb_encode(srgb_decode(straight) * (f32::from(alpha) / 255.0))
}

/// The straight-alpha pixels of an encoded image, read back by an
/// independent decoder.
fn decoded(png: &[u8]) -> Vec<u8> {
    let decoder = ::png::Decoder::new(std::io::Cursor::new(png));
    let mut reader = decoder.read_info().expect("a valid PNG header");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a bounded image")];
    let info = reader.next_frame(&mut pixels).expect("a valid image");
    pixels.truncate(info.buffer_size());
    pixels
}

#[test]
fn png_pixels_are_straight_alpha() {
    // A half-covered white written premultiplied in linear light, a clear
    // pixel with leftover color, and an opaque one.
    let half = premultiply(255, 128);
    assert_ne!(half, 255);
    let frame = FrameImage::new(3, 1, vec![half, half, 0, 128, 7, 8, 9, 0, 1, 2, 3, 255]).unwrap();
    let png = frame.encode_png();
    assert_eq!(decoded(&png), [255, 255, 0, 128, 0, 0, 0, 0, 1, 2, 3, 255]);
    // The frame keeps its premultiplied pixels.
    assert_eq!(frame.pixels()[0], half);
}

#[test]
fn premultiplying_the_straight_png_pixel_again_is_within_one_step() {
    for alpha in 1..u8::MAX {
        let coverage = f32::from(alpha) / 255.0;
        for color in 0..=u8::MAX {
            // Only colors that do not exceed their alpha are premultiplied.
            if srgb_decode(color) > coverage {
                break;
            }
            let frame = FrameImage::new(1, 1, vec![color, 0, 0, alpha]).unwrap();
            let straight = decoded(&frame.encode_png())[0];
            let again = premultiply(straight, alpha);
            assert!(
                again.abs_diff(color) <= 1,
                "alpha {alpha}: {color} became {straight}, then {again}"
            );
        }
    }
}

#[test]
fn frames_validate_and_crop() {
    assert_eq!(
        FrameImage::new(0, 4, Vec::new()),
        Err(FrameError::PixelCount {
            width: 0,
            height: 4,
            expected: 0,
            actual: 0,
        })
    );
    assert_eq!(
        FrameImage::new(4, 3, vec![0; 5]),
        Err(FrameError::PixelCount {
            width: 4,
            height: 3,
            expected: 48,
            actual: 5,
        })
    );
    assert_eq!(
        FrameImage::new(4097, 4096, Vec::new()),
        Err(FrameError::Limit(LimitError::FrameSize {
            width: 4097,
            height: 4096
        }))
    );
    // Dimensions whose product overflows are too large, not wrapped.
    assert_eq!(
        FrameImage::new(2_147_529_989, 2_147_437_308, vec![0; 166_832]),
        Err(FrameError::Limit(LimitError::FrameSize {
            width: 2_147_529_989,
            height: 2_147_437_308
        }))
    );
    let pixels: Vec<u8> = (0..4 * 3 * 4).map(|i| i as u8).collect();
    let frame = FrameImage::new(4, 3, pixels.clone()).unwrap();
    let crop = frame.crop(1, 1, 2, 2).unwrap();
    assert_eq!((crop.width(), crop.height()), (2, 2));
    assert_eq!(&crop.pixels()[..8], &pixels[(4 + 1) * 4..(4 + 3) * 4]);
    assert_eq!(&crop.pixels()[8..], &pixels[(8 + 1) * 4..(8 + 3) * 4]);
    assert_eq!(
        frame.crop(3, 0, 2, 1),
        Err(FrameError::CropOutside {
            x: 3,
            y: 0,
            width: 2,
            height: 1,
            frame_width: 4,
            frame_height: 3,
        })
    );
    assert_eq!(frame.crop(0, 0, 0, 1), Err(FrameError::EmptyRegion));
    assert!(matches!(
        frame.crop(u32::MAX, 0, 2, 1),
        Err(FrameError::CropOutside { x: u32::MAX, .. })
    ));
}

#[test]
fn the_frame_budget_is_checked_before_allocation() {
    assert_eq!(FrameImage::required_bytes(0, u32::MAX), Ok(0));
    assert_eq!(
        FrameImage::required_bytes(4096, 4096),
        Ok(FrameImage::MAX_BYTES)
    );
    for (width, height) in [(4097, 4096), (u32::MAX, u32::MAX)] {
        assert_eq!(
            FrameImage::required_bytes(width, height),
            Err(LimitError::FrameSize { width, height })
        );
    }
}
