//! Frames, focus rings and shadow colors shared by controls.

use crate::shared::{access::Mode, support::centered};
use crate::*;

pub(crate) fn rounded(radius: f32) -> Result<Shape, DrawError> {
    Ok(Shape::rounded(Length::new(radius)?))
}

/// The corners every control shares.
pub(crate) fn control_shape(metrics: &impl MetricSource) -> Result<Shape, DrawError> {
    rounded(metrics.metric(MetricRole::CornerRadius))
}

/// How thick a line that tells something is drawn, `width` of the theme's
/// border widths: a slider's track, the ring of a choice or the underline of a
/// link. Such a line stays visible in a theme without borders.
pub(crate) fn mark_thickness(metrics: &impl MetricSource, width: f32) -> f32 {
    (metrics.metric(MetricRole::BorderWidth) * width).max(1.0)
}

/// The color of a value's text.
pub(crate) fn text_role(mode: Mode) -> ColorRole {
    if mode.is_available() {
        ColorRole::OnSurface
    } else {
        ColorRole::Muted
    }
}

/// The color of a check box, switch or radio mark. A read-only mark keeps the
/// text's contrast without the accent that invites a click.
pub(crate) fn mark_role(mode: Mode, checked: bool) -> ColorRole {
    match (mode, checked) {
        (Mode::Editable, true) => ColorRole::Primary,
        (Mode::ReadOnly, true) => ColorRole::OnSurface,
        (Mode::Editable | Mode::ReadOnly, false) => ColorRole::Outline,
        (Mode::Unavailable, _) => ColorRole::Muted,
    }
}

/// Where a line of text goes in the area it is clipped to. A line wider than
/// the area starts at its left edge.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LineAlign {
    Left,
    Center,
}

/// Paints a line of text clipped to `area` and centered on its height.
pub(crate) fn paint_line(
    p: &mut Painter,
    text: &TextLayout,
    area: Rect,
    align: LineAlign,
    color: Color,
) -> Result<(), DrawError> {
    if area.is_empty() {
        return Ok(());
    }
    let x = match align {
        LineAlign::Left => 0.0,
        LineAlign::Center => centered(area.width(), text.size().width()),
    };
    let y = centered(area.height(), text.size().height());
    let origin = crate::Point::new(area.x() + x, area.y() + y)?;
    p.with_clip(area, |p| text.paint(p, origin, color))
}
/// The areas of the caption and the chevron in a framed control that opens a
/// list. The chevron keeps the trailing edge at every width, and the caption
/// ends before it.
pub(crate) fn chevron_areas(p: &Painter, chevron: &TextLayout) -> Result<(Rect, Rect), DrawError> {
    let size = p.size();
    let inner = crate::ControlBox::new(p, crate::ControlBoxKind::Framed).content_rect(size)?;
    let (left, right) = (inner.x(), inner.x() + inner.width());
    let start = (right - chevron.size().width()).max(left);
    let end = (start - p.metric(MetricRole::IconGap)).max(left);
    Ok((
        Rect::new(left, 0.0, end - left, size.height())?,
        Rect::new(start, 0.0, right - start, size.height())?,
    ))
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
    let state = crate::ControlState::new()
        .focused(focused)
        .invalid(invalid)
        .hovered(hovered);
    p.with_part(PaintPart::Frame, |p| p.field_frame(rect, state))
}
/// The focus ring on the standard rounded control silhouette.
pub(crate) fn focus_ring(p: &mut Painter, rect: Rect) -> Result<(), DrawError> {
    #[cfg(test)]
    if p.metric(MetricRole::FocusWidth) != 0.0 && faults::fails(p.color(ColorRole::FocusRing)) {
        return Err(DrawError::Scene(crate::SceneError::CoverageTooLarge));
    }
    p.focus_ring(rect, control_shape(p)?)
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
    let shape = control_shape(p)?;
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
    p.with_part(PaintPart::Frame, |p| p.draw_shape(rect, shape, style))?;
    if focus_ring && border.is_some() {
        p.focus_ring(rect, shape)?;
    }
    Ok(Painted {
        background: Some(background),
        foreground: None,
        border,
    })
}

/// Outlines a row or a cell in `role`, unless nothing of it is in view.
pub(crate) fn outline(
    painter: &mut crate::Painter,
    area: Rect,
    role: crate::ColorRole,
) -> Result<(), crate::DrawError> {
    if area.is_empty() {
        return Ok(());
    }
    let width = crate::Length::new(painter.metric(crate::MetricRole::FocusWidth))?;
    painter.stroke_shape(area, crate::Shape::RECTANGLE, width, painter.color(role))
}

/// Outlines the row or cell the keyboard acts on.
///
/// The fill of a focused selection differs from the resting one mostly in hue
/// and cannot tell which of several selected rows is active; one band in the
/// row's text color shows both.
pub(crate) fn active_outline(
    painter: &mut crate::Painter,
    area: Rect,
    selected: bool,
) -> Result<(), crate::DrawError> {
    if selected {
        outline(painter, area, crate::ColorRole::OnSelection)
    } else if area.is_empty() {
        Ok(())
    } else {
        painter.focus_ring(area, crate::Shape::RECTANGLE)
    }
}

/// A shadow's color as a builder holds it: fixed, or following a theme role.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ShadowColor {
    Literal(Color),
    Role(crate::ColorRole),
}

/// A shadow and its color.
pub(crate) type PanelShadow = (crate::Shadow, ShadowColor);

impl ShadowColor {
    /// The color now, reading a role as a paint dependency.
    pub(crate) fn resolve(self, painter: &crate::Painter) -> Color {
        match self {
            Self::Literal(color) => color,
            Self::Role(role) => painter.color(role),
        }
    }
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
