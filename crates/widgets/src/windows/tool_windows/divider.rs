//! The dividers of an edge: the one between its docked panels and the
//! center and the handle along its overlay panels, which resize those
//! panels across the edge, and the one between the panels of its two
//! groups, which moves their split along the edge.
use super::ToolEdge;
use super::model::{self, DividerKind, Link, ResizeTarget};
use crate::shared::{
    axis::Axis,
    divider::{KeyResize, ResizeKeys, divider_line, divider_role, paint_divider_grip},
    hover::set_hovered,
};
use crate::*;
use std::{cell::Cell, rc::Rc};

/// A resize in progress, by a pointer drag or with held keys.
struct Resize {
    targets: Vec<ResizeTarget>,
    /// Where a drag took hold, as [`EdgeDivider::growth`] measures it, and the
    /// extent it started from.
    drag: Option<(f32, f32)>,
}

pub(super) struct EdgeDivider {
    link: Rc<Link>,
    edge: ToolEdge,
    kind: DividerKind,
    /// Whether this divider set the layout's `handle_focus`; it gives it up
    /// when it loses focus, hides or unmounts.
    owns_focus: bool,
    enabled: bool,
    focused: bool,
    hovered: bool,
    resize: Option<Resize>,
    keys: ResizeKeys,
    size: Cell<Size>,
    /// The divider's name from the installed string table.
    name: String,
}
impl EdgeDivider {
    pub(super) fn new(link: Rc<Link>, edge: ToolEdge, kind: DividerKind) -> Self {
        Self {
            link,
            edge,
            kind,
            owns_focus: false,
            enabled: false,
            focused: false,
            hovered: false,
            resize: None,
            keys: ResizeKeys::default(),
            size: Cell::new(Size::ZERO),
            name: UiStrings::english().text(Self::role(edge, kind)).to_owned(),
        }
    }
    /// The divider's accessibility name: the split has its own, the overlay
    /// handle resizes the edge's tool windows as the docked divider does.
    const fn role(edge: ToolEdge, kind: DividerKind) -> StringRole {
        match kind {
            DividerKind::Docked | DividerKind::Overlay => edge.resize_role(),
            DividerKind::Split => edge.split_role(),
        }
    }
    /// The direction the pointer moves this divider in.
    fn axis(&self) -> Axis {
        match self.kind {
            DividerKind::Docked | DividerKind::Overlay => self.edge.axis(),
            DividerKind::Split => self.edge.axis().other(),
        }
    }
    /// The sign that turns motion toward the end of [`Self::axis`] into growth.
    /// The split grows its start panel, which comes first along the edge.
    fn growing(&self) -> f32 {
        if self.kind == DividerKind::Split || self.edge.leads() {
            1.0
        } else {
            -1.0
        }
    }
    /// Whether a resize in progress still has the tool windows it started on.
    fn on_target(&self) -> bool {
        self.resize.as_ref().is_none_or(|resize| {
            resize.targets
                == self
                    .link
                    .model()
                    .borrow()
                    .resize_targets(self.edge, self.kind)
        })
    }
    /// The along-axis coordinate of a pointer position in the layout's
    /// space, signed so that larger values grow the panel. The layout's space
    /// rather than the divider's own: the divider moves with the resize, so
    /// its local coordinates would chase the pointer.
    fn growth(&self, cx: &EventContext, position: Point) -> Option<f32> {
        let local = cx.to_local(position)?;
        let origin = cx.position_in_parent()?;
        let position = self.axis().coordinate(local) + self.axis().coordinate(origin);
        Some(self.growing() * position)
    }
    fn resizing(&self) -> bool {
        self.resize.is_some()
    }
    fn dragging(&self) -> bool {
        self.resize
            .as_ref()
            .is_some_and(|resize| resize.drag.is_some())
    }
    fn begin(&mut self, drag: Option<(f32, f32)>) {
        let model = self.link.model();
        let mut model = model.borrow_mut();
        self.resize = Some(Resize {
            targets: model.resize_targets(self.edge, self.kind),
            drag,
        });
        *model.resizing.get_mut(self.edge).get_mut(self.kind) = true;
    }
    /// Ends a resize in progress, choosing what it shows when it is
    /// `committed` and its tool windows are still those it started on. Returns
    /// whether there was one.
    fn end(&mut self, committed: bool) -> bool {
        let committed = committed && self.on_target();
        self.keys.clear();
        let Some(Resize { targets, .. }) = self.resize.take() else {
            return false;
        };
        let model = self.link.model();
        let mut model = model.borrow_mut();
        *model.resizing.get_mut(self.edge).get_mut(self.kind) = false;
        if committed {
            model.commit_preview(self.edge, self.kind, &targets);
        } else {
            model.drop_preview(self.edge, self.kind, &targets);
        }
        true
    }
    /// Shows the edge's panels or split at `extent`, or ends the resize when
    /// the tool windows it started on are no longer the ones there.
    fn resize_to(&mut self, cx: &mut EventContext, extent: f32) {
        if !self.on_target() {
            self.end(false);
            cx.release_pointer();
            cx.invalidate(Invalidation::Layout);
            return;
        }
        let model = self.link.model();
        if let Some(resize) = &self.resize
            && model
                .borrow_mut()
                .preview_resize(self.edge, self.kind, &resize.targets, extent)
        {
            cx.invalidate(Invalidation::Layout);
        }
    }
    fn current(&self) -> Option<f32> {
        let model = self.link.model();
        let geometry = *model.borrow().geometry.get(self.edge).get(self.kind);
        geometry.map(|geometry| geometry.extent)
    }
    /// Gives up a resize the application's geometry call ended, keeping what
    /// the model holds now: the call cleared this divider's flag. Returns
    /// whether one was given up.
    fn yielded(&mut self) -> bool {
        if !self.resizing() {
            return false;
        }
        let model = self.link.model();
        let held = *model.borrow().resizing.get(self.edge).get(self.kind);
        !held && self.end(false)
    }
    /// Clears the layout's `handle_focus` this divider set, and asks for a
    /// delivery so an overlay that focus left for its handle hides now if
    /// focus went elsewhere.
    fn give_up_focus(&mut self) {
        if !std::mem::take(&mut self.owns_focus) {
            return;
        }
        let model = self.link.model();
        let mut model = model.borrow_mut();
        if model.handle_focus == Some(self.edge) {
            model.handle_focus = None;
        }
        model.request();
    }
}
impl Component for EdgeDivider {
    fn reconcile(&mut self, _: Self) -> Option<Invalidation> {
        // Its key names its edge and kind, so only the model can differ.
        // The resize permission comes from the shared model, which the
        // layout replaces on redescription without publishing a signal, so
        // this part updates to read it again and to cancel a held resize
        // the new description no longer allows.
        Some(Invalidation::Paint)
    }
    fn focusable(&self) -> bool {
        self.enabled
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        self.enabled.then(|| self.axis().resize_cursor())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        set_hovered(cx, &mut self.hovered, hovered);
    }
    fn unmounted(&mut self) {
        self.end(false);
        self.give_up_focus();
    }
    fn focus_gained(&mut self, _: &mut EventContext) {
        // An overlay stays open while focus is on its own handle or on the
        // divider between two overlays.
        let model = self.link.model();
        let mut model = model.borrow_mut();
        let overlays = !model.open_on(self.edge, true).is_empty();
        if overlays && self.kind != DividerKind::Docked {
            self.owns_focus = true;
            model.handle_focus = Some(self.edge);
        }
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.cancel_input(cx);
        self.give_up_focus();
        Ok(())
    }
    fn visibility_changed(&mut self, visible: bool) {
        // Hiding sends no focus-loss notification.
        if !visible {
            self.give_up_focus();
        }
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.name = cx
            .strings()?
            .text(Self::role(self.edge, self.kind))
            .to_owned();
        let model = self.link.model();
        let permission = model.borrow().resize_permission(self.edge, self.kind);
        let revision = model::revision(&model, cx);
        cx.read(&revision)?;
        self.enabled = permission.read(cx)?;
        let allowed = self.enabled && self.on_target();
        if self.yielded() || !allowed && self.end(false) {
            cx.cancel_input();
            cx.request_layout();
        }
        self.focused = cx.focused() && self.enabled;
        // A divider that stops being focusable loses focus without hearing
        // of it, and one that is not focused holds no overlay open.
        if !self.focused {
            self.give_up_focus();
        }
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let width = cx.metric(MetricRole::ResizeWidth);
        Ok(Size::new(width, width)?)
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.size.set(size);
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.enabled {
            cx.release_pointer();
            return Ok(InputOutcome::Ignored);
        }
        if self.yielded() {
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                if self.resizing() && !self.dragging() {
                    return Ok(InputOutcome::Handled);
                }
                let (Some(position), Some(extent)) =
                    (self.growth(cx, event.position()), self.current())
                else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.capture_pointer()?;
                self.end(false);
                self.begin(Some((position, extent)));
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Move if self.dragging() => {
                let drag = self.resize.as_ref().and_then(|resize| resize.drag);
                if let Some(((start, extent), position)) =
                    drag.zip(self.growth(cx, event.position()))
                {
                    self.resize_to(cx, extent + position - start);
                }
            }
            PointerKind::Release(PointerButton::Primary) if self.dragging() => {
                self.end(true);
                cx.release_pointer();
                cx.invalidate(Invalidation::Paint);
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keyboard.control_key(event);
        if self.yielded() {
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
        }
        if control == KeyCode::Escape {
            if !self.end(false) {
                return Ok(InputOutcome::Ignored);
            }
            cx.release_pointer();
            cx.invalidate(Invalidation::Layout);
            return Ok(InputOutcome::Handled);
        }
        if !self.enabled || !cx.focused() {
            return Ok(InputOutcome::Ignored);
        }
        if self.dragging() {
            return Ok(InputOutcome::Handled);
        }
        match self.keys.key(self.axis(), event, keyboard) {
            KeyResize::Ignored => return Ok(InputOutcome::Ignored),
            KeyResize::Held => {}
            KeyResize::Step(step) => {
                if !self.resizing() {
                    self.begin(None);
                }
                if let Some(extent) = self.current() {
                    self.resize_to(cx, extent + self.growing() * step);
                }
            }
            KeyResize::Ended => {
                self.end(true);
            }
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        cx.invalidate(if self.end(false) {
            Invalidation::Layout
        } else {
            Invalidation::Paint
        });
        self.focused = false;
        cx.release_pointer();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let divider = Rect::from_size(self.size.get());
        let (w, h) = (divider.width(), divider.height());
        let thickness = p.metric(MetricRole::BorderWidth).min(w.min(h));
        let overlay = self.kind == DividerKind::Overlay;
        let rest = if overlay {
            // At rest the handle is the overlay's border.
            ColorRole::PanelBorder
        } else if self.enabled {
            ColorRole::ResizeHandle
        } else {
            ColorRole::Divider
        };
        let hovered = self.enabled && self.hovered;
        let color = p.color(divider_role(self.focused, self.resizing(), hovered, rest));
        // The line runs along the divider: centered, or for an overlay's
        // handle flush with the overlay, on the side of its edge.
        let place = match (overlay, self.edge.leads()) {
            (true, true) => 0.0,
            (true, false) => 1.0,
            (false, _) => 0.5,
        };
        let line = divider_line(self.axis(), divider, thickness, place)?;
        if overlay {
            if self.enabled {
                p.with_part(PaintPart::Handle, |p| p.fill_line(line, color));
            } else {
                p.fill_line(line, color);
            }
            return Ok(());
        }
        // A plain rectangle for docked dividers: the grip is aligned to this
        // line's own pixel phase, matching `SplitPane`.
        p.fill_rect(line, color);
        if self.enabled {
            paint_divider_grip(p, self.axis(), divider, thickness, color)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details
            .properties
            .insert("resizable".into(), InspectValue::Bool(self.enabled));
        if let Some(extent) = self.current() {
            details
                .properties
                .insert("extent".into(), InspectValue::from(extent));
        }
        if self.kind == DividerKind::Split {
            // The chosen or live-preview share of the start group; absent while
            // the described or equal default applies.
            let share = self.link.model().borrow().shown_share(self.edge);
            if let Some(share) = share {
                details
                    .properties
                    .insert("share".into(), InspectValue::from(share.get()));
            }
        }
        details.semantics = Some(
            Semantics::new(SemanticRole::Splitter)
                .name(self.name.as_str())
                .disabled(!self.enabled)
                .enabled_actions([SemanticAction::Resize]),
        );
        details
    }
}

#[cfg(test)]
mod tests;
