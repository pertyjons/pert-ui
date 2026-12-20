//! Shared framing for the examples that draw through Painter directly.
use pert_ui::{Color, Gradient, Shadow, component::*};

pub(super) fn backdrop(
    p: &mut Painter,
    area: Rect,
    fill: Gradient,
    shadow: Shadow,
) -> Result<(), DrawError> {
    p.shadow_shape(
        area,
        Shape::RECTANGLE,
        shadow,
        Color::from_srgb8(4, 10, 25, 115),
    );
    p.fill_rect(area, fill);
    p.stroke_shape(
        area,
        Shape::RECTANGLE,
        Length::from(1),
        Color::from_srgb8(118, 148, 181, 190),
    )
}
