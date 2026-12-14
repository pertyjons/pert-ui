//! Raster image format recognition and decoding behind the `images` and
//! per-format features.

use pert_ui::images::{self, ImageError, ImageFormat};

#[cfg(feature = "png")]
const RGBA_PNG: &[u8] = include_bytes!("../fixtures/rgba.png");
const OPAQUE: [(&str, &[u8], ImageFormat); 7] = [
    (
        "gif",
        include_bytes!("../fixtures/opaque.gif"),
        ImageFormat::Gif,
    ),
    (
        "webp",
        include_bytes!("../fixtures/opaque.webp"),
        ImageFormat::WebP,
    ),
    (
        "bmp",
        include_bytes!("../fixtures/opaque.bmp"),
        ImageFormat::Bmp,
    ),
    (
        "ico",
        include_bytes!("../fixtures/opaque.ico"),
        ImageFormat::Ico,
    ),
    (
        "tiff",
        include_bytes!("../fixtures/opaque.tiff"),
        ImageFormat::Tiff,
    ),
    (
        "ppm",
        include_bytes!("../fixtures/opaque.ppm"),
        ImageFormat::Pnm,
    ),
    (
        "qoi",
        include_bytes!("../fixtures/opaque.qoi"),
        ImageFormat::Qoi,
    ),
];

#[test]
fn every_format_is_recognized_and_decodes_exactly_when_enabled() {
    let expected = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
        [255, 255, 255, 255],
        [0, 0, 0, 255],
    ]
    .concat();
    for (name, bytes, format) in OPAQUE {
        assert_eq!(ImageFormat::guess(bytes), Some(format), "{name}");
        match images::decode(bytes) {
            Ok(image) => {
                assert!(format.is_enabled(), "{name}");
                assert_eq!((image.width(), image.height()), (3, 2), "{name}");
                assert_eq!(image.pixels(), expected, "{name}");
            }
            Err(ImageError::FormatDisabled(disabled)) => {
                assert!(!format.is_enabled(), "{name}");
                assert_eq!(disabled, format);
            }
            Err(error) => panic!("{name}: {error}"),
        }
    }
    assert_eq!(
        ImageFormat::enabled().count(),
        ImageFormat::ALL.iter().filter(|f| f.is_enabled()).count()
    );
}

#[test]
fn unknown_content_is_reported_as_such() {
    assert!(matches!(
        images::decode(b"not an image"),
        Err(ImageError::UnknownFormat)
    ));
    assert!(matches!(
        images::decode(&[]),
        Err(ImageError::UnknownFormat)
    ));
}

#[cfg(feature = "png")]
#[test]
fn png_alpha_is_premultiplied_in_linear_light() {
    let image = images::decode(RGBA_PNG).unwrap();
    assert_eq!((image.width(), image.height()), (3, 2));
    let pixels = image.pixels();
    assert_eq!(pixels[..4], [255, 0, 0, 255]);
    assert_eq!(
        pixels[12..16],
        [0, 0, 0, 0],
        "a transparent pixel loses its color"
    );
    // White at alpha 128 is linear 0.502, which encodes to 188.
    assert_eq!(pixels[16..20], [188, 188, 188, 128]);
}

#[cfg(feature = "png")]
#[test]
fn an_oversized_header_is_rejected_before_decoding() {
    let bytes = include_bytes!("../fixtures/huge-header.png");
    assert!(matches!(
        images::decode(bytes),
        Err(ImageError::TooLarge {
            width: 60000,
            height: 60000
        })
    ));
}

#[cfg(feature = "png")]
#[test]
fn damaged_data_and_missing_files_are_distinct_errors() {
    assert!(matches!(
        images::decode(&RGBA_PNG[..40]),
        Err(ImageError::Malformed(_))
    ));
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    assert_eq!(images::load(fixtures.join("rgba.png")).unwrap().width(), 3);
    let missing = fixtures.join("missing.png");
    match images::load(&missing) {
        Err(ImageError::Io { path, source }) => {
            assert_eq!(path, missing);
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
        }
        other => panic!("expected an I/O error, got {other:?}"),
    }
    let error = images::load(&missing).unwrap_err();
    assert!(error.to_string().contains(&missing.display().to_string()));
    assert!(std::error::Error::source(&error).is_some());
}

#[cfg(feature = "pnm")]
#[test]
fn a_declared_zero_dimension_is_malformed_not_too_large() {
    for header in [&b"P5\n0 0\n255\n"[..], b"P5\n0 4\n255\n", b"P5\n4 0\n255\n"] {
        assert!(
            matches!(images::decode(header), Err(ImageError::Malformed(_))),
            "{:?}",
            std::str::from_utf8(header),
        );
    }
}

#[test]
fn every_format_is_listed_once_with_its_own_feature() {
    let formats: std::collections::HashSet<_> = ImageFormat::ALL.iter().collect();
    assert_eq!(formats.len(), ImageFormat::ALL.len());
    let features: std::collections::HashSet<_> = ImageFormat::ALL
        .iter()
        .map(|format| format.feature())
        .collect();
    assert_eq!(features.len(), ImageFormat::ALL.len());
}

#[cfg(feature = "jpeg")]
#[test]
fn jpeg_decodes_and_applies_its_exif_orientation() {
    let gray = images::decode(include_bytes!("../fixtures/gray.jpg")).unwrap();
    assert_eq!((gray.width(), gray.height()), (8, 8));
    assert!(
        gray.pixels()
            .iter()
            .step_by(4)
            .all(|v| v.abs_diff(128) <= 3)
    );
    // Stored 4x2 with orientation 6, which is displayed rotated to 2x4.
    let rotated = images::decode(include_bytes!("../fixtures/orientation-6.jpg")).unwrap();
    assert_eq!((rotated.width(), rotated.height()), (2, 4));
}

#[cfg(not(feature = "jpeg"))]
#[test]
fn a_disabled_format_names_its_feature() {
    let error = images::decode(include_bytes!("../fixtures/gray.jpg")).unwrap_err();
    assert!(matches!(
        error,
        ImageError::FormatDisabled(ImageFormat::Jpeg)
    ));
    assert_eq!(
        error.to_string(),
        "decoding JPEG is disabled; enable the pert-ui `jpeg` feature"
    );
}
