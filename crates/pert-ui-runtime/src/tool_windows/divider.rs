//! The dividers of an edge: the one between its docked panels and the
//! center and the handle along its overlay panels, which resize those
//! panels across the edge, and the one between the panels of its two
//! groups, which moves their split along the edge.
use super::ToolEdge;
use super::model::{self, DividerKind, GroupSplit, Link};
use crate::*;
use std::{cell::Cell, collections::BTreeSet, rc::Rc};

/// The extents the edge's expanded tool windows had before a resize began,
/// restored when it is cancelled.
struct OriginalExtent {
    key: String,
    extent: Option<f32>,
    restored: Option<(f32, f64)>,
}
/// What a resize began from: the extents, and the edge's split.
struct Original {
    extents: Vec<OriginalExtent>,
    split: Option<GroupSplit>,
}

struct Drag {
    position: f32,
    extent: f32,
    original: Original,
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
    drag: Option<Drag>,
    keys: BTreeSet<KeyCode>,
    key_origin: Option<Original>,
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
            drag: None,
            keys: BTreeSet::new(),
            key_origin: None,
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
    /// Whether the pointer moves this divider sideways.
    fn sideways(&self) -> bool {
        self.edge.vertical() != (self.kind == DividerKind::Split)
    }
    fn original(&self) -> Original {
        let model = self.link.model();
        let model = model.borrow();
        Original {
            extents: model
                .resized_by(self.edge, self.kind)
                .into_iter()
                .map(|window| OriginalExtent {
                    key: window.key.clone(),
                    extent: window.extent,
                    restored: window.restored,
                })
                .collect(),
            split: *model.split.get(self.edge),
        }
    }
    /// The along-axis coordinate of a pointer position in the layout's
    /// space, signed so that larger values grow the panel. The layout's space
    /// rather than the divider's own: the divider moves with the resize, so
    /// its local coordinates would chase the pointer.
    fn growth(&self, cx: &EventContext, position: Point) -> Option<f32> {
        let local = cx.to_local(position)?;
        let origin = cx.position_in_parent()?;
        let (x, y) = (local.x() + origin.x(), local.y() + origin.y());
        Some(match (self.kind, self.edge) {
            // The split grows its start panel, which comes first along the
            // edge.
            (DividerKind::Split, ToolEdge::Left | ToolEdge::Right) => y,
            (DividerKind::Split, ToolEdge::Top | ToolEdge::Bottom) => x,
            (_, ToolEdge::Left) => x,
            (_, ToolEdge::Right) => -x,
            (_, ToolEdge::Top) => y,
            (_, ToolEdge::Bottom) => -y,
        })
    }
    fn resizing(&self) -> bool {
        self.drag.is_some() || self.key_origin.is_some()
    }
    fn set_resizing(&self) {
        let resizing = self.resizing();
        *self
            .link
            .model()
            .borrow_mut()
            .resizing
            .get_mut(self.edge)
            .get_mut(self.kind) = resizing;
    }
    /// Moves the edge's panels to `extent`, or the split's start panel to
    /// that length, kept within the arranged range.
    fn resize_to(&self, cx: &mut EventContext, extent: f32) {
        let model = self.link.model();
        let mut model = model.borrow_mut();
        if self.kind == DividerKind::Split {
            let Some(geometry) = *model.split_geometry.get(self.edge) else {
                return;
            };
            let length = extent.clamp(geometry.minimum, geometry.maximum.max(geometry.minimum));
            if length == geometry.length || geometry.room <= 0.0 {
                return;
            }
            // The same share again changes nothing: the arranged length is
            // the share's, which rounding can keep a fraction off the
            // pointer, and the motion replayed after a layout must settle.
            if let Ok(share) = NormalizedValue::try_from(length / geometry.room)
                && model.split_share(self.edge) != Some(share)
            {
                *model.split.get_mut(self.edge) = Some(GroupSplit {
                    share,
                    restored: None,
                });
                cx.invalidate(Invalidation::Layout);
            }
            return;
        }
        let overlay = self.kind == DividerKind::Overlay;
        let geometry = if overlay {
            *model.overlay_geometry.get(self.edge)
        } else {
            *model.geometry.get(self.edge)
        };
        let Some(geometry) = geometry else {
            return;
        };
        let extent = extent.clamp(geometry.minimum, geometry.maximum.max(geometry.minimum));
        if extent != geometry.extent {
            model.set_extent(self.edge, overlay, extent);
            cx.invalidate(Invalidation::Layout);
        }
    }
    fn current(&self) -> Option<f32> {
        let model = self.link.model();
        let model = model.borrow();
        match self.kind {
            DividerKind::Docked => model.geometry.get(self.edge).map(|g| g.extent),
            DividerKind::Overlay => model.overlay_geometry.get(self.edge).map(|g| g.extent),
            DividerKind::Split => model.split_geometry.get(self.edge).map(|g| g.length),
        }
    }
    fn restore(&mut self, original: Original) {
        let model = self.link.model();
        let mut model = model.borrow_mut();
        if self.kind == DividerKind::Split {
            *model.split.get_mut(self.edge) = original.split;
            return;
        }
        for original in original.extents {
            if let Some(window) = model
                .windows
                .iter_mut()
                .find(|window| window.key == original.key)
            {
                window.extent = original.extent;
                window.restored = original.restored;
            }
        }
    }
    /// Reports the committed extent of each tool window a resize that began
    /// at `original` changed.
    fn report(&self, original: &Original) {
        let model = self.link.model();
        let mut model = model.borrow_mut();
        if self.kind == DividerKind::Split {
            // The share, not where it came from: a split dragged back to
            // a restored share is unchanged.
            if model.split_share(self.edge) != original.split.map(|split| split.share) {
                model.record_split(self.edge, ChangeOrigin::User);
            }
            return;
        }
        for original in &original.extents {
            if model
                .window(&original.key)
                .is_some_and(|window| window.extent != original.extent)
            {
                model.record(
                    &original.key,
                    crate::ToolWindowChangeKind::Geometry,
                    ChangeOrigin::User,
                );
            }
        }
    }
    /// Gives up a resize the application's geometry call ended, keeping
    /// what the model holds now: the call cleared this divider's flag.
    /// Returns whether one was given up.
    fn yielded(&mut self) -> bool {
        if !self.resizing() {
            return false;
        }
        let held = *self
            .link
            .model()
            .borrow()
            .resizing
            .get(self.edge)
            .get(self.kind);
        if held {
            return false;
        }
        self.drag = None;
        self.key_origin = None;
        self.keys.clear();
        true
    }
    fn cancel(&mut self) {
        // A resize the application's call ended has nothing to return: the
        // call's value stays, whichever path ends the gesture here.
        self.yielded();
        if let Some(drag) = self.drag.take() {
            self.restore(drag.original);
        }
        if let Some(original) = self.key_origin.take() {
            self.restore(original);
        }
        self.keys.clear();
        self.set_resizing();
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
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        if self.edge != next.edge || self.kind != next.kind {
            self.cancel();
            self.edge = next.edge;
            self.kind = next.kind;
        }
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
        self.enabled.then_some(if self.sideways() {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::ResizeVertical
        })
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn unmounted(&mut self) {
        self.drag = None;
        self.key_origin = None;
        self.keys.clear();
        self.set_resizing();
        self.give_up_focus();
    }
    fn focus_gained(&mut self, _: &mut EventContext) {
        // An overlay stays open while focus is on its own handle or on the
        // divider between two overlays.
        let model = self.link.model();
        let mut model = model.borrow_mut();
        let overlays = !model.overlays_on(self.edge).is_empty();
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
        if self.yielded() {
            cx.cancel_input();
            cx.request_layout();
        }
        if !self.enabled && self.resizing() {
            self.cancel();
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
                if self.key_origin.is_some() {
                    return Ok(InputOutcome::Handled);
                }
                let (Some(position), Some(extent)) =
                    (self.growth(cx, event.position()), self.current())
                else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.capture_pointer()?;
                self.cancel();
                self.drag = Some(Drag {
                    position,
                    extent,
                    original: self.original(),
                });
                self.set_resizing();
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Move if self.drag.is_some() => {
                if let (Some(drag), Some(position)) =
                    (&self.drag, self.growth(cx, event.position()))
                {
                    let extent = drag.extent + position - drag.position;
                    self.resize_to(cx, extent);
                }
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                if let Some(drag) = self.drag.take() {
                    self.report(&drag.original);
                }
                self.set_resizing();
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
            if !self.resizing() {
                return Ok(InputOutcome::Ignored);
            }
            self.cancel();
            cx.release_pointer();
            cx.invalidate(Invalidation::Layout);
            return Ok(InputOutcome::Handled);
        }
        if !self.enabled || !cx.focused() {
            return Ok(InputOutcome::Ignored);
        }
        if self.drag.is_some() {
            return Ok(InputOutcome::Handled);
        }
        let (control, coarse) = crate::activation::divider_key(control, self.sideways());
        let direction = match (self.kind, self.edge, control) {
            (DividerKind::Split, ToolEdge::Left | ToolEdge::Right, KeyCode::ArrowDown)
            | (DividerKind::Split, ToolEdge::Top | ToolEdge::Bottom, KeyCode::ArrowRight) => 1.0,
            (DividerKind::Split, ToolEdge::Left | ToolEdge::Right, KeyCode::ArrowUp)
            | (DividerKind::Split, ToolEdge::Top | ToolEdge::Bottom, KeyCode::ArrowLeft) => -1.0,
            (DividerKind::Split, ..) => return Ok(InputOutcome::Ignored),
            (_, ToolEdge::Left, KeyCode::ArrowRight)
            | (_, ToolEdge::Right, KeyCode::ArrowLeft)
            | (_, ToolEdge::Top, KeyCode::ArrowDown)
            | (_, ToolEdge::Bottom, KeyCode::ArrowUp) => 1.0,
            (_, ToolEdge::Left, KeyCode::ArrowLeft)
            | (_, ToolEdge::Right, KeyCode::ArrowRight)
            | (_, ToolEdge::Top, KeyCode::ArrowUp)
            | (_, ToolEdge::Bottom, KeyCode::ArrowDown) => -1.0,
            _ => return Ok(InputOutcome::Ignored),
        };
        // A new Control, Alt or Super chord is left to command bindings and to
        // a floating frame's Alt+arrow move; held keys keep resizing.
        if event.transition == KeyTransition::Pressed
            && !self.keys.contains(&event.code)
            && !crate::activation::divider_chord(coarse, keyboard.modifiers())
        {
            return Ok(InputOutcome::Ignored);
        }
        match event.transition {
            KeyTransition::Pressed => {
                if self.key_origin.is_none() {
                    self.key_origin = Some(self.original());
                    self.set_resizing();
                }
                self.keys.insert(event.code);
            }
            KeyTransition::Repeated if !self.keys.contains(&event.code) => {
                return Ok(InputOutcome::Handled);
            }
            KeyTransition::Released | KeyTransition::UnmatchedRelease => {
                self.keys.remove(&event.code);
                if self.keys.is_empty() {
                    if let Some(original) = self.key_origin.take() {
                        self.report(&original);
                    }
                    self.set_resizing();
                }
                return Ok(InputOutcome::Handled);
            }
            _ => {}
        }
        if let Some(extent) = self.current() {
            let step = crate::activation::divider_step(coarse, keyboard.modifiers());
            self.resize_to(cx, extent + direction * step);
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        let resizing = self.resizing();
        self.cancel();
        self.focused = false;
        self.hovered = false;
        cx.release_pointer();
        if resizing {
            cx.invalidate(Invalidation::Layout);
        } else {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = self.size.get();
        let (w, h) = (size.width(), size.height());
        let thickness = p.metric(MetricRole::BorderWidth).min(w.min(h));
        let overlay = self.kind == DividerKind::Overlay;
        let color = p.color(if self.focused {
            ColorRole::FocusRing
        } else if self.resizing() {
            ColorRole::Primary
        } else if self.enabled && self.hovered {
            ColorRole::ResizeHandleHover
        } else if overlay {
            // At rest the handle is the overlay's border.
            ColorRole::PanelBorder
        } else if self.enabled {
            ColorRole::ResizeHandle
        } else {
            ColorRole::Divider
        });
        // The line runs along the divider: centered, or for an overlay's
        // handle flush with the overlay, on the side of its edge.
        let line = if self.sideways() {
            let x = match (overlay, self.edge) {
                (true, ToolEdge::Left) => 0.0,
                (true, ToolEdge::Right) => w - thickness,
                _ => (w - thickness) / 2.0,
            };
            Rect::new(x, 0.0, thickness, h)?
        } else {
            let y = match (overlay, self.edge) {
                (true, ToolEdge::Top) => 0.0,
                (true, ToolEdge::Bottom) => h - thickness,
                _ => (h - thickness) / 2.0,
            };
            Rect::new(0.0, y, w, thickness)?
        };
        p.fill_line(line, color);
        if self.enabled && !overlay && w > 0.0 && h > 0.0 {
            let along = if self.sideways() { h } else { w };
            let length = (p.metric(MetricRole::IconSize) * 1.5).min(along);
            let grip_thickness = (thickness * 3.0).min(w.min(h));
            let grip = if self.sideways() {
                Rect::new(
                    (w - grip_thickness) / 2.0,
                    (h - length) / 2.0,
                    grip_thickness,
                    length,
                )?
            } else {
                Rect::new(
                    (w - length) / 2.0,
                    (h - grip_thickness) / 2.0,
                    length,
                    grip_thickness,
                )?
            };
            p.fill_shape(
                grip,
                Shape::rounded(Length::new(p.metric(MetricRole::CornerRadius))?),
                color,
            )?;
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
                .insert("extent".into(), InspectValue::Number(f64::from(extent)));
        }
        if self.kind == DividerKind::Split {
            // The chosen share of the start group; absent for the equal split.
            let share = self.link.model().borrow().split_share(self.edge);
            if let Some(share) = share {
                details
                    .properties
                    .insert("share".into(), InspectValue::Number(f64::from(share.get())));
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
mod tests {
    use super::*;

    #[test]
    fn restore_remains_busy_until_every_edge_resize_ends() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut layout = crate::ToolWindowLayout::new(Element::new("body", Label::new("Body")));
        let none = || Original {
            extents: Vec::new(),
            split: None,
        };
        let mut left = EdgeDivider::new(layout.link.clone(), ToolEdge::Left, DividerKind::Docked);
        // Any of an edge's dividers keeps a restore busy, also the split.
        let mut bottom =
            EdgeDivider::new(layout.link.clone(), ToolEdge::Bottom, DividerKind::Split);
        left.key_origin = Some(none());
        bottom.drag = Some(Drag {
            position: 0.0,
            extent: 0.0,
            original: none(),
        });
        left.set_resizing();
        bottom.set_resizing();
        let state = ViewState::new("tool-windows")?
            .with(
                "expanded",
                WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new())?,
            )?
            .with(
                "extents",
                WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new())?,
            )?;
        left.cancel();
        assert_eq!(
            layout.restore_workspace_state(&state),
            Err(RestoreRejection::Busy)
        );
        bottom.cancel();
        assert_eq!(
            layout.restore_workspace_state(&state),
            Ok(Invalidation::Layout)
        );
        Ok(())
    }
}
