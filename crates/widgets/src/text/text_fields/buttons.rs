//! The icon buttons inside a text field's frame.
use crate::shared::chrome::control_shape;
use crate::*;
use std::cell::Cell;

/// One button: where the last arrangement put it, and whether the pointer is
/// over it. It acts on press and is part of the field's own Tab stop.
#[derive(Default)]
pub(super) struct FrameButton {
    pub(super) area: Cell<Option<Rect>>,
    hovered: bool,
}
impl FrameButton {
    pub(super) fn contains(&self, point: Point) -> bool {
        self.area.get().is_some_and(|area| area.contains(point))
    }
    /// Follows a pointer event at the local `point`, absent when the pointer is
    /// outside the field. Returns whether it presses the button.
    ///
    /// A button that is not shown follows it too, so it has its hover when it
    /// is `shown` under a pointer that rests.
    pub(super) fn pointer(
        &mut self,
        cx: &mut EventContext,
        kind: PointerKind,
        point: Option<Point>,
        shown: bool,
    ) -> bool {
        let over = point.is_some_and(|point| self.contains(point));
        if matches!(kind, PointerKind::Move | PointerKind::Leave) {
            let hovered = over && kind == PointerKind::Move;
            if std::mem::replace(&mut self.hovered, hovered) != hovered && shown {
                cx.invalidate(Invalidation::Paint);
            }
        }
        shown && over && kind == PointerKind::Press(PointerButton::Primary)
    }
    pub(super) fn reset(&mut self) {
        self.hovered = false;
    }
    pub(super) fn paint(
        &self,
        p: &mut Painter,
        icon: Icon,
        enabled: bool,
    ) -> Result<(), DrawError> {
        let Some(area) = self.area.get() else {
            return Ok(());
        };
        let role = if !enabled {
            ColorRole::Muted
        } else if self.hovered {
            p.fill_shape(area, control_shape(p)?, p.color(ColorRole::ButtonHover))?;
            ColorRole::OnButton
        } else {
            ColorRole::OnSurface
        };
        p.icon(icon, area, p.color(role))
    }
}
