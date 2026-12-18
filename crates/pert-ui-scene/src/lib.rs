#![doc = include_str!("../README.md")]
#![doc(test(attr(deny(unused_imports))))]

mod display_list;
mod error;
mod frame;
mod geometry;
mod gradient;
mod layers;
mod primitives;
mod render_limits;
mod resources;
mod shapes;
mod transform;
mod vector_scene;

pub use display_list::{
    Color, DisplayList, DisplayListParts, DrawCommand, HexColorError, MaskBlend, MaskId, MaskImage,
    OpaqueColor, PhysicalExtent, Rect, TranslucentColorError, Viewport,
};
pub use error::{CaptureHost, CaptureRenderError, SceneError};
pub use frame::{FrameError, FrameImage};
pub use geometry::{
    FillRule, LineCap, LineJoin, Path, PathBuilder, PathElement, PathError, Projection, StrokeStyle,
};
pub use gradient::{
    Gradient, GradientError, GradientExtend, GradientGeometry, GradientId, GradientMapping,
    GradientRangePolicy, GradientSpace, GradientStops, PreparedPaint, validate_gradient_stops,
};
pub use layers::{LayerClip, Opacity, OpacityError};
pub use primitives::{GeometryError, Length, Point, Size, UiZoom};
pub use render_limits::{LimitError, ResourceKind};
pub use resources::{ImageId, ImageSampling, RasterImage, srgb_decode, srgb_encode};
pub use shapes::{
    ArcGeometry, Border, Boundary, Corner, CornerKind, CornerPosition, FrameMapping, Inner, Paint,
    PreparedCorner, PreparedShadow, PreparedShape, PreparedStroke, RecordedPaint, Shadow,
    ShadowCaster, ShadowParameters, Shape, ShapeCoverage, ShapeGeometry, ShapeParameters,
    ShapePrepareError, ShapeStyle, StrokeCoverage, StrokePrepareError, StrokeSegment,
    TriangleGeometry,
};
pub use transform::{QuarterTurn, Transform2D, ViewScale, ViewTransform, map_rect};
pub use vector_scene::{VectorGeometry, VectorId, VectorRasterizer, VectorStyle};
