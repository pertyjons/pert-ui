use crate::{CaptureError, ShapePrepareError};

#[test]
fn a_capture_keeps_the_cause_of_a_shape_the_renderer_refused() {
    for cause in [
        ShapePrepareError::OutOfRange,
        ShapePrepareError::BorderNotAllowed,
    ] {
        let error = super::capture_render_error(super::presenter::RenderError::Shape(cause));
        assert!(matches!(error, CaptureError::Shape(kept) if kept == cause));
    }
}
