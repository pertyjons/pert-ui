//! Analytic shapes, strokes and shadows prepared for per-pixel rendering.

pub(crate) mod prepare;
pub(crate) mod shadow;
pub(crate) mod stroke;

pub use prepare::{
    ArcGeometry, Border, Boundary, Corner, CornerKind, CornerPosition, FrameMapping, Inner, Paint,
    PreparedCorner, PreparedShape, RecordedPaint, Shape, ShapeCoverage, ShapeGeometry,
    ShapeParameters, ShapePrepareError, ShapeStyle, TriangleGeometry,
};
pub(crate) use shadow::coverage::{Derivation, derive};
pub(crate) use shadow::padded_rect;
pub use shadow::{PreparedShadow, Shadow, ShadowCaster, ShadowParameters};
pub use stroke::{PreparedStroke, StrokeCoverage, StrokePrepareError, StrokeSegment};
