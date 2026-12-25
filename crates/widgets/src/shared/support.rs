//! Internal helpers shared across built-in widgets.
use pert_ui_runtime::{ReadSignal, Rect, RuntimeError};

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

/// Whether two optional read bindings refer to the same underlying signal or
/// derived computation.
pub(crate) fn same_optional<T>(a: &Option<ReadSignal<T>>, b: &Option<ReadSignal<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.same_source(b),
        _ => false,
    }
}

/// Unicode hard line-break characters rejected in single-line file names.
pub(crate) const HARD_BREAKS: [char; 7] = [
    '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
];
