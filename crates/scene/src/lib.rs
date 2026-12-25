#![doc = include_str!("../README.md")]
#![doc(test(attr(deny(unused_imports))))]

mod color;
mod display_list;
mod error;
mod frame;
mod gradient;
mod layers;
mod path;
mod primitives;
mod render_limits;
mod resources;
mod shapes;
mod transform;
mod vector_scene;
mod viewport;

pub use color::{Color, HexColorError, OpaqueColor, TranslucentColorError};
pub use display_list::{DisplayList, DisplayListParts, DrawCommand, MaskBlend};
pub use error::{CaptureHost, CaptureRenderError, SceneError};
pub use frame::{FrameError, FrameImage};
pub use gradient::{
    Gradient, GradientError, GradientExtend, GradientGeometry, GradientId, GradientMapping,
    GradientRangePolicy, GradientSpace, GradientStops, PreparedPaint, validate_gradient_stops,
};
pub use layers::{LayerClip, LayerPrepareError, Opacity, OpacityError, PreparedLayer};
pub use path::{
    FillRule, LineCap, LineJoin, Path, PathBuilder, PathElement, PathError, Projection, StrokeStyle,
};
pub use primitives::{GeometryError, Length, Point, Rect, Size, UiZoom};
pub use render_limits::{LimitError, ResourceKind};
pub use resources::{
    ExternalTextureAlpha, ExternalTextureId, ImageId, ImageSampling, MaskId, MaskImage,
    RasterImage, srgb_decode, srgb_encode,
};
pub use shapes::{
    ArcGeometry, Border, Boundary, Corner, CornerKind, CornerPosition, FrameMapping, Inner, Paint,
    PreparedCorner, PreparedShadow, PreparedShape, PreparedStroke, RecordedPaint, Shadow,
    ShadowCaster, ShadowParameters, Shape, ShapeCoverage, ShapeGeometry, ShapeParameters,
    ShapePrepareError, ShapeStyle, StrokeCoverage, StrokePrepareError, StrokeSegment,
    TriangleGeometry,
};
pub use transform::{QuarterTurn, Transform2D, ViewScale, ViewTransform, map_rect};
pub use vector_scene::{VectorGeometry, VectorId, VectorRasterizer, VectorStyle};
pub use viewport::{PhysicalExtent, Viewport};
