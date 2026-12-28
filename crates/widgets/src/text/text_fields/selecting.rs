//! Selecting text with the pointer.
use crate::*;

/// The presses that select in one text: the first places the caret, or
/// extends the selection with Shift, the second selects a word and the third
/// everything.
#[derive(Debug, Default)]
pub(crate) struct PressSelection {
    series: ClickCounter,
}
impl PressSelection {
    /// The selection a primary press at `point` in `layout` makes of
    /// `current`. The word boundaries of `secret` text are not shown, so its
    /// second press selects everything.
    pub(crate) fn press(
        &mut self,
        cx: &EventContext,
        e: PointerEvent,
        layout: &TextLayout,
        point: Point,
        current: TextSelection,
        secret: bool,
    ) -> TextSelection {
        self.series
            .press(cx.now(), e.position(), PointerButton::Primary);
        match self.series.count() % 3 {
            2 if !secret => TextSelection::word_at_point(layout, point),
            0 | 2 => TextSelection::snapped(layout, 0, usize::MAX),
            _ => current.at_point(layout, point, extension(cx.modifiers().shift)),
        }
    }
    /// The selection a drag to `point` makes of `current`; everything stays
    /// selected.
    pub(crate) fn drag(
        &self,
        layout: &TextLayout,
        point: Point,
        current: TextSelection,
    ) -> TextSelection {
        if self.series.count().is_multiple_of(3) {
            current
        } else {
            current.at_point(layout, point, SelectionExtension::Extend)
        }
    }
    /// Makes the next press the first of a series.
    pub(crate) fn reset(&mut self) {
        self.series.reset();
    }
}

/// Whether a movement extends the selection, as with Shift, or moves the caret.
pub(crate) fn extension(extends: bool) -> SelectionExtension {
    if extends {
        SelectionExtension::Extend
    } else {
        SelectionExtension::Collapse
    }
}

/// A selection as inspection reports it, `anchor..focus` in bytes.
pub(crate) fn inspected(selection: TextSelection) -> InspectValue {
    InspectValue::Text(format!(
        "{}..{}",
        selection.anchor_byte(),
        selection.focus_byte()
    ))
}
