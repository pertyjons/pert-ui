//! Feature-gated capture tests: PNG round-trips (`png`) and error
//! serialization (`serde`).

use pert_ui::*;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[cfg(feature = "png")]
fn frame(width: u32, height: u32) -> FrameImage {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 255]);
        }
    }
    FrameImage::new(width, height, rgba).unwrap()
}

#[cfg(feature = "png")]
#[test]
fn the_png_decodes_to_the_same_pixels() -> TestResult {
    let image = frame(37, 5);
    let decoded = pert_ui::images::decode(&image.encode_png())?;
    assert_eq!((decoded.width(), decoded.height()), (37, 5));
    // Opaque pixels premultiply to themselves.
    assert_eq!(decoded.pixels(), image.pixels());
    Ok(())
}

#[cfg(feature = "png")]
#[test]
fn a_translucent_png_decodes_to_the_same_premultiplied_pixels() -> TestResult {
    // Straight colors at several coverages, premultiplied as the renderer
    // stores them.
    let straight = vec![
        255, 255, 255, 128, 200, 40, 10, 64, 30, 90, 250, 1, 5, 6, 7, 0,
    ];
    let premultiplied = RasterImage::from_srgba8(4, 1, straight)?;
    let image = FrameImage::new(4, 1, premultiplied.pixels().to_vec())?;
    let decoded = pert_ui::images::decode(&image.encode_png())?;
    for (back, original) in decoded.pixels().iter().zip(image.pixels()) {
        assert!(back.abs_diff(*original) <= 1, "{back} vs {original}");
    }
    Ok(())
}

#[cfg(feature = "serde")]
#[test]
fn capture_serde_preserves_portable_outcomes_and_rejects_rust_causes() -> TestResult {
    for (error, wire) in [
        (CaptureError::Unsupported, "\"Unsupported\""),
        (
            CaptureError::Backend("lost".into()),
            "{\"Backend\":\"lost\"}",
        ),
        (
            CaptureError::Limit(LimitError::FrameSize {
                width: 5000,
                height: 4000,
            }),
            "{\"Limit\":{\"FrameSize\":{\"width\":5000,\"height\":4000}}}",
        ),
    ] {
        assert_eq!(serde_json::to_string(&error)?, wire);
        assert_eq!(serde_json::from_str::<CaptureError>(wire)?, error);
    }
    for error in [
        CaptureError::Runtime(RuntimeError::BorrowConflict),
        CaptureError::Drawing(DrawError::PendingUpdates),
        CaptureError::Runtime(ApplicationError::from("offline").into()),
    ] {
        assert!(serde_json::to_string(&error).is_err());
    }
    for wire in [
        "{\"Runtime\":\"BorrowConflict\"}",
        "{\"Drawing\":\"PendingUpdates\"}",
    ] {
        assert!(serde_json::from_str::<CaptureError>(wire).is_err());
    }
    Ok(())
}
