//! Internal helpers shared across built-in widgets.
use pert_ui_runtime::{ArrangeContext, Invalidation, LayoutError, Rect, RuntimeError};

/// Creates a validated rectangle, converting any geometry error into [`RuntimeError`].
pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> Result<Rect, RuntimeError> {
    Ok(Rect::new(x, y, w, h)?)
}

/// Text-only targets keep the full clearance even with a single outline.
/// This keeps glyphs, wrapping and pointer targets stable across focus states.
pub(crate) fn text_focus_inset(cx: &impl crate::MetricSource) -> f32 {
    let width = cx.metric(crate::MetricRole::FocusWidth);
    if width > 0. {
        width + 2. * crate::Painter::FOCUS_CONTRAST_WIDTH
    } else {
        0.
    }
}

/// Centers an inner extent inside an outer extent, clamped at zero.
pub(crate) fn centered(outer: f32, inner: f32) -> f32 {
    ((outer - inner) / 2.0).max(0.0)
}

/// Unicode hard line-break characters rejected in single-line file names.
pub(crate) const HARD_BREAKS: [char; 7] = [
    '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
];

/// Refuses children: a control that draws itself has none to place.
pub(crate) fn leaf(cx: &ArrangeContext<'_>) -> Result<(), RuntimeError> {
    if cx.is_empty() {
        Ok(())
    } else {
        Err(LayoutError::InvalidChild.into())
    }
}

/// What a new description needs, from whether it changed the control's size
/// or only its look.
pub(crate) fn invalidation(layout: bool, paint: bool) -> Option<Invalidation> {
    if layout {
        Some(Invalidation::Layout)
    } else {
        paint.then_some(Invalidation::Paint)
    }
}
