//! Internal helpers shared across built-in widgets.
use pert_ui_runtime::{
    ArrangeContext, Invalidation, LayoutError, MeasureContext, Rect, RuntimeError, SizeLimits,
};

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

/// The gaps between those of a line's items that take part in it.
pub(crate) struct Gaps {
    gap: f32,
    started: bool,
}
impl Gaps {
    pub(crate) fn new(gap: f32) -> Self {
        Self {
            gap,
            started: false,
        }
    }
    /// The gap before the next item: none before the first that takes part,
    /// or before one that does not.
    pub(crate) fn before(&mut self, takes_part: bool) -> f32 {
        if takes_part && std::mem::replace(&mut self.started, true) {
            self.gap
        } else {
            0.0
        }
    }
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

/// The position of the child with `key`, for a component whose parts have keys
/// of their own.
pub(crate) fn child_index(
    cx: &MeasureContext<'_>,
    key: &str,
) -> Result<Option<usize>, RuntimeError> {
    for index in 0..cx.len() {
        if cx.key(index)? == key {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// The limits of a component that is as large as its only child, if it has one.
pub(crate) fn only_child_limits(cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
    if cx.is_empty() {
        Ok(SizeLimits::default())
    } else {
        cx.limits(0)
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
