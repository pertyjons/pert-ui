use super::{ImageError, backend, fits_raster};
use image::error::{LimitError, LimitErrorKind};

#[test]
fn a_decoder_limit_is_reported_as_the_allocation_bound_not_malformed_data() {
    let limit =
        image::ImageError::Limits(LimitError::from_kind(LimitErrorKind::InsufficientMemory));
    assert!(matches!(backend(limit), ImageError::AllocationLimit));
    let truncated = image::ImageError::IoError(std::io::ErrorKind::UnexpectedEof.into());
    assert!(matches!(backend(truncated), ImageError::Malformed(_)));
}

#[test]
fn maximal_declared_dimensions_are_too_large_without_overflow() {
    assert!(!fits_raster(u32::MAX, u32::MAX));
    assert!(!fits_raster(u32::MAX, 1));
    let side = 1 << 12;
    assert!(fits_raster(side, side));
    assert!(!fits_raster(side, side + 1));
}
