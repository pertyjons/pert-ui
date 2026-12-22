//! Frames, focus rings and shadow colors shared by controls.

use crate::Color;
use crate::*;

pub(crate) fn rounded(radius: f32) -> Result<Shape, DrawError> {
    Ok(Shape::rounded(Length::new(radius)?))
}
/// Shared editable-field frame: a Surface fill, or SurfaceHover on an enabled
/// hovered field, with a rounded outline: the border width in Outline at rest,
/// the focus ring when focused, and the focus width in Error when
/// invalid, which takes precedence.
pub(crate) fn field_frame(
    p: &mut Painter,
    rect: Rect,
    focused: bool,
    invalid: bool,
    hovered: bool,
) -> Result<(), DrawError> {
    p.field_frame(
        rect,
        crate::ControlState::new()
            .focused(focused)
            .invalid(invalid)
            .hovered(hovered),
    )
}
/// The focus ring on the standard rounded control silhouette.
pub(crate) fn focus_ring(p: &mut Painter, rect: Rect) -> Result<(), DrawError> {
    #[cfg(test)]
    if p.metric(MetricRole::FocusWidth) != 0.0 && faults::fails(p.color(ColorRole::FocusRing)) {
        return Err(DrawError::Scene(crate::SceneError::CoverageTooLarge));
    }
    p.focus_ring(rect, rounded(p.metric(MetricRole::CornerRadius))?)
}

/// Fault injection for the crate's own tests: a focus-ring stroke in the chosen
/// color fails, so a test can show what a component keeps when a paint
/// operation after its frame fails. Not compiled outside tests.
#[cfg(test)]
pub(crate) mod faults {
    use std::cell::Cell;

    thread_local! {
        static FAILING_STROKE: Cell<Option<[f32; 4]>> = const { Cell::new(None) };
    }

    #[must_use = "strokes fail only while the guard lives"]
    pub(crate) fn fail_strokes_in(color: crate::Color) -> FailingStrokes {
        FAILING_STROKE.with(|cell| cell.set(Some(color.channels())));
        FailingStrokes(())
    }

    #[derive(Debug)]
    pub(crate) struct FailingStrokes(());

    impl Drop for FailingStrokes {
        fn drop(&mut self) {
            FAILING_STROKE.with(|cell| cell.set(None));
        }
    }

    pub(crate) fn fails(color: crate::Color) -> bool {
        FAILING_STROKE.with(|cell| cell.get() == Some(color.channels()))
    }
}

/// The paints one frame of a control used, each absent when not painted.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Painted {
    pub(crate) background: Option<crate::Paint>,
    pub(crate) foreground: Option<Color>,
    pub(crate) border: Option<(f32, Color)>,
}

impl Painted {
    /// Reports the paints in a box model, replacing what it held.
    pub(crate) fn report(painted: Option<&Self>, box_model: &mut BoxModelInspection) {
        let empty = Self::default();
        let painted = painted.unwrap_or(&empty);
        box_model.background = painted.background.as_ref().map(Into::into);
        box_model.foreground = painted.foreground.map(Color::channels);
        box_model.border = painted.border.map(|(width, color)| BorderInspection {
            width,
            paint: color.into(),
        });
    }
}

/// Paints a control's state-specific frame. Inactive controls keep their inward
/// outline even when the theme supplies a custom fill. Button and the
/// Select and MultiSelect anchors share it, so their disabled treatment
/// cannot drift apart.
///
/// With `focus_ring`, the focus ring is drawn on the frame as well, for a
/// control that draws nothing between the two: its single stroke as the border
/// of the same command when the frame has no outline, the whole ring over the
/// outline otherwise. The ring is not part of the reported border.
pub(crate) fn control_frame(
    p: &mut Painter,
    rect: Rect,
    role: crate::PaintRole,
    focus_ring: bool,
) -> Result<Painted, DrawError> {
    let shape = Shape::rounded(Length::new(p.metric(MetricRole::CornerRadius))?);
    let Some(background) = p.resolve_paint(role, rect) else {
        return Ok(Painted::default());
    };
    // A zero border width paints no outline, so none is reported.
    let width = p.metric(MetricRole::BorderWidth);
    let border = (matches!(
        role,
        crate::PaintRole::ButtonFrameDisabled
            | crate::PaintRole::SelectFrameDisabled
            | crate::PaintRole::MultiSelectFrameDisabled
    ) && width > 0.0)
        .then(|| (width, p.color(ColorRole::Outline)));
    // Fill and outline are one silhouette, so no fill shows outside the
    // border's curve.
    let mut style = ShapeStyle::fill(background.clone());
    if let Some((width, color)) = border {
        style = style.with_border(Length::new(width)?, color);
    } else if focus_ring {
        style = style.with_border(
            Length::new(p.metric(MetricRole::FocusWidth))?,
            p.color(ColorRole::FocusRing),
        );
    }
    p.draw_shape(rect, shape, style)?;
    if focus_ring && border.is_some() {
        p.focus_ring(rect, shape)?;
    }
    Ok(Painted {
        background: Some(background),
        foreground: None,
        border,
    })
}

/// A shadow's color as a builder holds it: fixed, or following a theme role.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ShadowColor {
    Literal(Color),
    Role(crate::ColorRole),
}

impl ShadowColor {
    /// The color now, reading a role as a paint dependency.
    pub(crate) fn resolve(self, painter: &crate::Painter) -> Color {
        match self {
            Self::Literal(color) => color,
            Self::Role(role) => painter.color(role),
        }
    }
}
