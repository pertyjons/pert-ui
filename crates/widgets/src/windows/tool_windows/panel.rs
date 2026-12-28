//! A tool window's panel: a header with icon, title, application actions and
//! a hide button, and the content below. A floating panel is also its own
//! frame: its header moves it and its corner grip resizes it.
use super::ToolWindowMode;
use super::model::{self, Link, Window};
use crate::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// The header's arranged pieces, in the panel's local coordinates.
#[derive(Clone, Copy, Default)]
struct Header {
    size: Size,
    height: f32,
    title_x: f32,
    /// The room the title has before the header's controls.
    title_width: f32,
    icon: Option<Rect>,
    /// Whether the header had room for the application's actions and for
    /// the options menu.
    actions: bool,
    options: bool,
}

/// A move or resize of a floating panel in progress: the frame it started
/// from and where the pointer was.
#[derive(Clone, Copy)]
struct FloatDrag {
    frame: Rect,
    pointer: Point,
    resize: bool,
}

pub(super) struct Panel {
    link: Rc<Link>,
    drag: Option<FloatDrag>,
    key: String,
    title: Caption,
    icon: Option<IconSource>,
    children: Vec<Element>,
    toggles: Permission,
    focus_within: bool,
    header: Cell<Header>,
    text: RefCell<Option<TextLayout>>,
    /// What the header shows of the title while it shows less of it.
    title_shown: RefCell<Option<String>>,
    /// What of a floating frame the pointer is over: its corner grip
    /// (`true`) or its header (`false`), which a press moves it by.
    hover: Option<bool>,
}
impl Panel {
    /// Builds the panel of `window`. The hide button exists unless the user
    /// may never toggle the tool window.
    ///
    /// # Errors
    /// Returns the error of deriving the hide button's enabled binding.
    pub(super) fn new(
        link: Rc<Link>,
        window: &Window,
        toggles: Permission,
        options: bool,
        content: Element,
        actions: Option<Element>,
    ) -> Result<Self, RuntimeError> {
        // The content comes first, so it is first in Tab order and receives
        // focus when the panel is entered.
        let mut children = vec![content];
        if let Some(actions) = actions {
            children.push(
                Element::new("actions", Container::new(actions).framing_content())
                    .workspace_collision_slot(),
            );
        }
        if options {
            children.push(
                Element::new(
                    "options",
                    super::options::Options::new(
                        link.clone(),
                        window.key.clone(),
                        window.title_source.clone(),
                    ),
                )
                .structural(),
            );
        }
        if toggles.fixed() != Some(false) {
            let hide = HideButton {
                link: link.clone(),
                key: window.key.clone(),
                title: Caption::new(window.title_source.clone()),
                enabled: toggles.signal()?,
                strings: None,
                children: Vec::new(),
            };
            children.push(Element::new("hide", hide).structural());
        }
        Ok(Self {
            link,
            drag: None,
            key: window.key.clone(),
            title: Caption::new(window.title_source.clone()),
            icon: window.icon.clone(),
            children,
            toggles,
            focus_within: false,
            header: Cell::new(Header::default()),
            text: RefCell::new(None),
            title_shown: RefCell::new(None),
            hover: None,
        })
    }
}

/// The hide button, named from the installed string table: it describes its
/// button again when another table is installed or the title changes.
struct HideButton {
    link: Rc<Link>,
    key: String,
    title: Caption,
    enabled: Option<ReadSignal<bool>>,
    /// The table and title the button was last described with.
    strings: Option<(UiStrings, String)>,
    children: Vec<Element>,
}
impl Component for HideButton {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.title.reconcile(next.title);
        self.enabled = next.enabled;
        self.strings = None;
        Some(Invalidation::Layout)
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let strings = cx.strings()?;
        self.title.update_paint(cx)?;
        let described = (strings, self.title.text().to_owned());
        if self.strings.as_ref() == Some(&described) {
            return Ok(());
        }
        let name = described.0.format(UiMessage::ToolWindowHide {
            title: self.title.text(),
        });
        let help = name.clone();
        let (action_link, key) = (self.link.clone(), self.key.clone());
        let mut button =
            Button::icon(Icon::Remove, name, move |cx| hide(&action_link, &key, cx)).frameless();
        if let Some(enabled) = &self.enabled {
            button = button.enabled(enabled.clone());
        }
        // Named by help, as the options trigger beside it is.
        cx.request_children(vec![Element::new(
            "hide-help",
            Tooltip::new(Element::new("hide-button", button), help),
        )]);
        cx.request_layout();
        self.strings = Some(described);
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        if cx.is_empty() {
            return Ok(Size::ZERO);
        }
        cx.measure(0, available)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            cx.place(0, Rect::new(0.0, 0.0, size.width(), size.height())?)?;
        }
        Ok(())
    }
}

/// The hide button's action: collapses the tool window when the user may,
/// and returns focus to the center, since focus is in the panel.
fn hide(link: &Link, key: &str, cx: &mut EventContext) -> Result<(), RuntimeError> {
    let model = link.model();
    let permission = model.borrow().toggle_permission(key);
    if !permission.get()? {
        return Ok(());
    }
    model::check_writable(&model)?;
    let center = {
        let mut model = model.borrow_mut();
        model.set_expanded(key, false, ChangeOrigin::User);
        std::mem::take(&mut model.return_focus)
            .then(|| model.center.clone())
            .flatten()
    };
    if let Some(center) = center {
        model.borrow_mut().focused_panel = None;
        cx.request_focus_within(&center)?;
    }
    model::touch(&model)
}

impl Panel {
    fn mode(&self) -> ToolWindowMode {
        self.link
            .model()
            .borrow()
            .window(&self.key)
            .map_or(ToolWindowMode::Docked, |window| window.mode)
    }
    /// Whether the panel is a floating frame the user may move and resize
    /// now.
    fn floating_frame(&self) -> bool {
        let model = self.link.model();
        let model = model.borrow();
        model
            .window(&self.key)
            .is_some_and(|window| window.mode == ToolWindowMode::Floating)
            && model.float_permission(&self.key).get().unwrap_or(false)
    }
    /// The corner grip of a floating frame, in local coordinates.
    fn grip(&self) -> Option<Rect> {
        let header = self.header.get();
        let side = header
            .height
            .min(header.size.width())
            .min(header.size.height())
            / 2.0;
        Rect::new(
            header.size.width() - side,
            header.size.height() - side,
            side,
            side,
        )
        .ok()
    }
    /// Sets the committed floating frame (used for immediate keyboard steps).
    fn set_frame(&self, cx: &mut EventContext, frame: Option<Rect>) -> bool {
        let model = self.link.model();
        let changed = match model
            .borrow_mut()
            .windows
            .iter_mut()
            .find(|window| window.key == self.key)
        {
            Some(window) if window.floating != frame => {
                window.floating = frame;
                window.preview_floating = None;
                window.restored_floating = None;
                true
            }
            _ => false,
        };
        if changed {
            cx.invalidate(Invalidation::Layout);
        }
        changed
    }
    /// Updates the uncommitted floating frame preview during a pointer drag.
    fn set_preview_frame(&self, cx: &mut EventContext, frame: Option<Rect>) -> bool {
        let model = self.link.model();
        let changed = match model
            .borrow_mut()
            .windows
            .iter_mut()
            .find(|window| window.key == self.key)
        {
            Some(window) if window.preview_floating != frame => {
                window.preview_floating = frame;
                true
            }
            _ => false,
        };
        if changed {
            cx.invalidate(Invalidation::Layout);
        }
        changed
    }
    /// Reports the committed floating frame of this tool window.
    fn report_geometry(&self) {
        self.link.model().borrow_mut().record(
            &self.key,
            crate::ToolWindowChangeKind::Geometry,
            ChangeOrigin::User,
        );
    }
    /// Gives up a move or resize the application's frame call ended,
    /// keeping the frame the model holds now: the call removed this panel's
    /// interaction. Returns whether one was given up.
    fn yielded(&mut self) -> bool {
        let given = self.drag.is_some()
            && !self
                .link
                .model()
                .borrow()
                .floating_interactions
                .contains(&self.key);
        if given {
            self.drag = None;
        }
        given
    }
    /// Ends a move or resize, discarding any uncommitted preview.
    fn cancel_drag(&mut self, cx: &mut EventContext) {
        // A move the application's call ended has nothing to return: the
        // call's frame stays, whichever path ends the gesture here.
        if self.yielded() {
            cx.release_pointer();
            return;
        }
        if self.drag.take().is_some() {
            self.link
                .model()
                .borrow_mut()
                .floating_interactions
                .remove(&self.key);
            let _ = self.set_preview_frame(cx, None);
            cx.release_pointer();
        }
    }
}

impl Component for Panel {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let changed = self.icon != next.icon;
        let changed = self.title.reconcile(next.title) | changed;
        self.icon = next.icon;
        self.toggles = next.toggles;
        // The floating permission comes from the shared model, which the
        // layout replaces on redescription without publishing a signal, so
        // the panel always updates to read it again and to cancel a held
        // frame move the new description no longer allows.
        Some(if changed {
            Invalidation::Layout
        } else {
            Invalidation::Paint
        })
    }
    fn unmounted(&mut self) {
        let model = self.link.model();
        let mut model = model.borrow_mut();
        model.floating_interactions.remove(&self.key);
        if let Some(window) = model
            .windows
            .iter_mut()
            .find(|window| window.key == self.key)
        {
            window.preview_floating = None;
        }
        model.panel_notifiers.remove(&self.key);
        model.panel_pending.borrow_mut().remove(&self.key);
        model.panels.remove(&self.key);
        self.drag = None;
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if self.title.update(cx)? {
            cx.request_layout();
        }
        let model = self.link.model();
        let revision = model::revision(&model, cx);
        cx.read(&revision)?;
        let permission = model.borrow().float_permission(&self.key);
        let floatable = permission.read(cx)?;
        if self.yielded() {
            cx.cancel_input();
        }
        // Observe an in-flight return receipt from the detached panel's own
        // visible update so a failed or rejected return reconciles the model
        // even when the owning layout is hidden.
        let redock_receipt = model
            .borrow()
            .redocking
            .get(&self.key)
            .map(|(inc, receipt)| (*inc, receipt.clone()));
        if let Some((incarnation, receipt)) = redock_receipt
            && matches!(
                cx.read(&receipt.status_binding())?,
                PresentationStatus::Failed(_) | PresentationStatus::CloseRejected
            )
        {
            model
                .borrow_mut()
                .reconcile_failed_return(&self.key, incarnation);
        }
        let mut model = model.borrow_mut();
        model.panels.insert(self.key.clone(), cx.id());
        model
            .panel_notifiers
            .entry(self.key.clone())
            .or_insert_with(|| cx.notifier());
        // A tool window described expanded in window mode, as one mounts
        // with `ToolWindowMode::Window` and `expanded(true)`, asks its layout
        // for a delivery, which requests the detach in the event phase once
        // this panel is registered. The layout's detaching and detached
        // records keep it from being asked again while it is pending or
        // presented; a later dock and expansion asks anew.
        let wants_window = model
            .window(&self.key)
            .is_some_and(|window| window.expanded && window.mode == super::ToolWindowMode::Window)
            && !model.detached.contains_key(&self.key)
            && !model.detaching.contains_key(&self.key);
        let wants_return = model.must_return(&self.key) && !model.redocking.contains_key(&self.key);
        if wants_window || wants_return {
            model.request();
        }
        drop(model);
        // A frame the user can no longer move or resize shows no hover.
        if self.mode() != ToolWindowMode::Floating || !floatable {
            self.hover = None;
        }
        // A floating move or resize ends when the panel stops floating.
        if (self.mode() != ToolWindowMode::Floating || !floatable) && self.drag.take().is_some() {
            let current = self.link.model();
            let mut model = current.borrow_mut();
            model.floating_interactions.remove(&self.key);
            if let Some(window) = model
                .windows
                .iter_mut()
                .find(|window| window.key == self.key)
            {
                window.preview_floating = None;
            }
            drop(model);
            cx.request_layout();
            cx.cancel_input();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        // A detached panel returns from its own window, whose event context
        // this is, when its tool window collapsed or left window mode.
        let model = self.link.model();
        let incarnation = {
            let model = model.borrow();
            (model.must_return(&self.key) && !model.redocking.contains_key(&self.key))
                .then(|| model.window(&self.key).map(|window| window.incarnation))
                .flatten()
        };
        model.borrow().panel_pending.borrow_mut().remove(&self.key);
        if let Some(incarnation) = incarnation {
            match cx.redock_window() {
                Ok(receipt) => {
                    model
                        .borrow_mut()
                        .redocking
                        .insert(self.key.clone(), (incarnation, receipt));
                    // Touch the shared revision so this detached panel's own
                    // `update` subscribes to `receipt.status_binding()` even
                    // while the owning layout is hidden.
                    model::touch(&model)?;
                }
                Err(error) => {
                    // Queue saturation or refusal leaves the native window open:
                    // reconcile the model back to reality so the user or
                    // application can retry cleanly once space is available.
                    model
                        .borrow_mut()
                        .reconcile_failed_return(&self.key, incarnation);
                    model::touch(&model)?;
                    return Err(error);
                }
            }
        }
        Ok(())
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        if !self.floating_frame() {
            return None;
        }
        if self.drag.is_some_and(|drag| drag.resize)
            || self.grip().is_some_and(|grip| grip.contains(point))
        {
            Some(CursorIcon::ResizeDiagonal)
        } else if self.drag.is_some() || point.y() < self.header.get().height {
            Some(CursorIcon::Move)
        } else {
            None
        }
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.yielded() {
            cx.release_pointer();
        }
        if self.drag.is_some() && !self.floating_frame() {
            self.cancel_drag(cx);
            return Ok(InputOutcome::Handled);
        }
        if matches!(event.kind(), PointerKind::Move | PointerKind::Leave) {
            let local = cx.to_local(event.position());
            let hover = match local {
                Some(local)
                    if event.kind() == PointerKind::Move
                        && !event.is_outside()
                        && self.floating_frame() =>
                {
                    // Within the frame only: a captured resize reports
                    // points outside it.
                    let header = self.header.get();
                    let bar = (0.0..header.size.width()).contains(&local.x())
                        && (0.0..header.height).contains(&local.y());
                    if self.grip().is_some_and(|grip| grip.contains(local)) {
                        Some(true)
                    } else if bar {
                        Some(false)
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if self.hover != hover {
                self.hover = hover;
                cx.invalidate(Invalidation::Paint);
            }
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if self.drag.is_none() && !event.is_outside() && self.floating_frame() =>
            {
                let Some(local) = cx.to_local(event.position()) else {
                    return Ok(InputOutcome::Ignored);
                };
                let resize = self.grip().is_some_and(|grip| grip.contains(local));
                if !resize && local.y() >= self.header.get().height {
                    return Ok(InputOutcome::Ignored);
                }
                let (Some(origin), Some(size)) = (cx.position_in_parent(), cx.size()) else {
                    return Ok(InputOutcome::Ignored);
                };
                let frame = Rect::new(origin.x(), origin.y(), size.width(), size.height())?;
                cx.capture_pointer()?;
                // Focus moves into the frame, as a press on a floating
                // window's title focuses it, so Escape reaches the panel.
                if !self.focus_within {
                    cx.request_focus_within(&cx.id())?;
                }
                self.link
                    .model()
                    .borrow_mut()
                    .floating_interactions
                    .insert(self.key.clone());
                self.drag = Some(FloatDrag {
                    frame,
                    pointer: event.position(),
                    resize,
                });
                Ok(InputOutcome::Handled)
            }
            PointerKind::Move if self.drag.is_some() => {
                let Some(drag) = self.drag else {
                    return Ok(InputOutcome::Ignored);
                };
                let moved = cx.to_local_delta(Point::new(
                    (f64::from(event.position().x()) - f64::from(drag.pointer.x())) as f32,
                    (f64::from(event.position().y()) - f64::from(drag.pointer.y())) as f32,
                )?);
                let [x, y, width, height] = drag.frame.values();
                let frame = if drag.resize {
                    Rect::new(
                        x,
                        y,
                        (width + moved.x()).max(super::FLOAT_MINIMUM_WIDTH),
                        (height + moved.y()).max(super::FLOAT_MINIMUM_HEIGHT),
                    )?
                } else {
                    let (nx, ny) = clamp_floating_origin(
                        f64::from(x) + f64::from(moved.x()),
                        f64::from(y) + f64::from(moved.y()),
                        width,
                        height,
                        cx.parent_size(),
                    );
                    Rect::new(nx, ny, width, height)?
                };
                let _ = self.set_preview_frame(cx, Some(frame));
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                self.drag = None;
                let changed = {
                    let model = self.link.model();
                    let mut model = model.borrow_mut();
                    model.floating_interactions.remove(&self.key);
                    model
                        .windows
                        .iter_mut()
                        .find(|window| window.key == self.key)
                        .and_then(|window| {
                            let preview = window.preview_floating.take()?;
                            if window.floating != Some(preview) {
                                window.floating = Some(preview);
                                window.restored_floating = None;
                                Some(true)
                            } else {
                                Some(false)
                            }
                        })
                        .unwrap_or(false)
                };
                cx.release_pointer();
                if changed {
                    self.report_geometry();
                }
                Ok(InputOutcome::Handled)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.cancel_drag(cx);
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.hover.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn visibility_changed(&mut self, visible: bool) {
        // Hiding sends no focus-within notification, so a hidden panel gives
        // up its focus ownership here; a later collapse of it must not move
        // focus that is elsewhere.
        if !visible {
            self.hover = None;
            self.focus_within = false;
            let model = self.link.model();
            let mut model = model.borrow_mut();
            if model.focused_panel.as_deref() == Some(self.key.as_str()) {
                model.focused_panel = None;
            }
        }
    }
    fn focus_within_changed(
        &mut self,
        cx: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        if self.focus_within != within {
            self.focus_within = within;
            cx.invalidate(Invalidation::Paint);
        }
        let model = self.link.model();
        let mut model = model.borrow_mut();
        if within {
            model.focused_panel = Some(self.key.clone());
            if let Some(window) = model.windows.iter_mut().find(|w| w.key == self.key) {
                window.focus_entered = true;
            }
        } else {
            if model.focused_panel.as_deref() == Some(self.key.as_str()) {
                model.focused_panel = None;
            }
            // An overlay panel hides at the next delivery when focus is in
            // neither it nor a stripe; focus is already elsewhere, so it does
            // not return to the center.
            model.request();
        }
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let control = cx.metric(MetricRole::ControlHeight);
        let mut width: f32 = 0.0;
        let mut height: f32 = control;
        for index in 0..cx.len() {
            let is_chrome = matches!(cx.key(index)?, "actions" | "options" | "hide");
            let constraints = Constraints::new(available.width(), None)?
                .with_stretched_width(!is_chrome && available.width().is_some());
            let size = cx.measure(index, constraints)?;
            width = width.max(size.width());
            if !is_chrome {
                height += size.height();
            }
        }
        Ok(Size::new(
            available.width().unwrap_or(width),
            available.height().unwrap_or(height),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let m = cx.measurement();
        let control = m.metric(MetricRole::ControlHeight);
        let padding_x = m.metric(MetricRole::ControlPaddingX);
        let padding_y = m.metric(MetricRole::ControlPaddingY);
        let icon = m.metric(MetricRole::IconSize);
        let gap = m.metric(MetricRole::IconGap);
        let mut trailing = Vec::new();
        let mut content = None;
        for index in 0..m.len() {
            match m.key(index)? {
                "actions" | "options" | "hide" => trailing.push(index),
                _ => content = Some(index),
            }
        }
        // The hide button sits at the end, the actions before it.
        trailing.sort_by_key(|index| m.key(*index).map(|key| key == "hide").unwrap_or(false));
        let sizes: Vec<Size> = trailing
            .iter()
            .map(|index| m.measure(*index, Constraints::new(None, None)?))
            .collect::<Result<_, _>>()?;
        // Application actions that show nothing now take no gap.
        let spaced: Vec<bool> = trailing
            .iter()
            .map(|index| Ok(m.presence(*index)? == Presence::Shown))
            .collect::<Result<_, RuntimeError>>()?;
        let any_spaced = |shown: &[bool]| {
            shown
                .iter()
                .zip(&spaced)
                .any(|(shown, spaced)| *shown && *spaced)
        };
        // A header too narrow for all of its parts gives them up in a fixed
        // order, so none is drawn over another: application actions go first
        // before squeezing the title below a readable width, then the title
        // shortens to an ellipsis and to nothing, then the icon goes, then the
        // options menu; the hide button stays.
        let natural_title = if self.title.text().is_empty() {
            0.0
        } else {
            m.text(self.title.text(), None, TextStyle::Body)?
                .size()
                .width()
        };
        let readable_title = natural_title.min(2.0 * control);
        // The room the shown controls take: their widths and the gaps between
        // them, without the gap that separates them from the title or icon.
        let span = |shown: &[bool]| -> f32 {
            let widths = sizes
                .iter()
                .zip(shown)
                .filter(|(_, shown)| **shown)
                .map(|(size, _)| size.width());
            let count = shown
                .iter()
                .zip(&spaced)
                .filter(|(shown, spaced)| **shown && **spaced)
                .count();
            widths.sum::<f32>() + gap * count.saturating_sub(1) as f32
        };
        // The gap before the controls, when there are any.
        let lead_gap = |shown: &[bool]| if any_spaced(shown) { gap } else { 0.0 };
        let mut shown = vec![true; trailing.len()];
        let has_icon = self.icon.is_some();
        let icon_span = if has_icon { icon + gap } else { 0.0 };
        // Drop application actions first if keeping them would squeeze out the
        // icon or the readable title minimum (or overflow the header).
        let needs_for_actions = if readable_title > 0.0 {
            2.0 * padding_x + icon_span + readable_title + lead_gap(&shown) + span(&shown)
        } else if has_icon {
            2.0 * padding_x + icon + lead_gap(&shown) + span(&shown)
        } else {
            2.0 * padding_x + span(&shown)
        };
        if needs_for_actions > size.width() {
            for (position, index) in trailing.iter().enumerate() {
                if m.key(*index)? == "actions" {
                    shown[position] = false;
                }
            }
        }
        // Drop options if the remaining controls still do not fit.
        if 2.0 * padding_x + span(&shown) > size.width() {
            for (position, index) in trailing.iter().enumerate() {
                if m.key(*index)? == "options" {
                    shown[position] = false;
                }
            }
        }
        let part_present = |part: &str| -> Result<bool, RuntimeError> {
            for index in &trailing {
                if m.key(*index)? == part {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        let part_shown = |part: &str| -> Result<bool, RuntimeError> {
            for (position, index) in trailing.iter().enumerate() {
                if m.key(*index)? == part {
                    return Ok(shown[position]);
                }
            }
            Ok(false)
        };
        let options_present = part_present("options")?;
        let (actions_shown, options_shown) = (part_shown("actions")?, part_shown("options")?);
        let options_ok = !options_present || options_shown;
        // Recompute icon visibility after actions/options drop so narrow panels
        // with wide actions still keep their icon and title.
        let show_icon = options_ok
            && has_icon
            && 2.0 * padding_x + icon + lead_gap(&shown) + span(&shown) <= size.width();
        let lead = padding_x + if show_icon { icon + gap } else { 0.0 };
        let title_width = if options_ok && (!has_icon || show_icon) {
            (size.width() - lead - padding_x - span(&shown) - lead_gap(&shown)).max(0.0)
        } else {
            0.0
        };
        // A title too long for its room ends in an ellipsis; one with no room
        // at all is not shown, rather than drawn under the controls.
        let fitted = m.fitted_text(
            self.title.text(),
            title_width,
            TextStyle::Body,
            TextOverflow::Ellipsis,
        )?;
        // With no room at all nothing is shown, which loses text only when
        // there is a title to lose.
        let shown_title = if title_width > 0.0 {
            fitted.shown().map(str::to_owned)
        } else {
            (!self.title.text().is_empty()).then(String::new)
        };
        self.title_shown.replace(shown_title);
        let text = fitted.into_layout();
        // Only shown controls contribute to header height, so a tall clipped
        // action does not inflate a narrow panel's header.
        let height = sizes
            .iter()
            .zip(&shown)
            .filter(|(_, visible)| **visible)
            .map(|(size, _)| size.height())
            .fold(
                control.max(text.size().height() + 2.0 * padding_y),
                f32::max,
            )
            .min(size.height());
        let mut x = size.width() - padding_x.min(size.width());
        let parts = trailing.iter().zip(&sizes).zip(&shown).zip(&spaced);
        for (((index, measured), shown), spaced) in parts.rev() {
            let y = ((height - measured.height()) / 2.0).max(0.0);
            if !shown {
                // A part given up keeps its measured box with nothing of it
                // visible: a visible child must be placed, an empty box
                // would be an empty hit area, and a control clipped away
                // entirely is no Tab stop and takes no pointer.
                let rect = Rect::new(0.0, y, measured.width(), measured.height())?;
                cx.place_clipped(*index, rect, Rect::new(0.0, y, 0.0, 0.0)?)?;
                continue;
            }
            x -= measured.width();
            let rect = Rect::new(x, y, measured.width(), measured.height().min(height))?;
            let start = x.max(0.0);
            let end = (x + measured.width()).clamp(start, size.width());
            let clip = Rect::new(start, y, end - start, measured.height().min(height))?;
            cx.place_clipped(*index, rect, clip)?;
            if *spaced {
                x -= gap;
            }
        }
        // A floating frame keeps a strip below the content for its corner
        // grip, so the grip is never covered.
        let grip = if self.mode() == ToolWindowMode::Floating {
            height / 2.0
        } else {
            0.0
        };
        if let Some(index) = content {
            let rect = Rect::new(
                0.0,
                height,
                size.width(),
                (size.height() - height - grip).max(0.0),
            )?;
            cx.place_clipped(index, rect, rect)?;
        }
        let side = icon.min(height);
        self.header.set(Header {
            size,
            height,
            title_x: lead,
            title_width,
            icon: show_icon
                .then(|| Rect::new(padding_x, (height - side) / 2.0, side, side))
                .transpose()?,
            actions: actions_shown,
            options: options_shown,
        });
        *self.text.borrow_mut() = Some(text);
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let header = self.header.get();
        let [w, h] = [header.size.width(), header.size.height()];
        // A floating frame is painted as a floating window is: rounded,
        // its header in the floating title paints, with the hover paint
        // while the pointer is where a press moves it.
        let floating = self.mode() == ToolWindowMode::Floating;
        let bar = Rect::new(0.0, 0.0, w, header.height)?;
        if floating {
            let radius = Length::new(p.metric(MetricRole::CornerRadius))?;
            p.shadow_shape(
                Rect::new(0.0, 0.0, w, h)?,
                Shape::rounded(radius),
                crate::shared::surface::DIALOG_SHADOW,
                p.color(ColorRole::Shadow),
            );
            p.fill_shape(
                Rect::new(0.0, 0.0, w, h)?,
                Shape::rounded(radius),
                p.color(ColorRole::Surface),
            )?;
            if let Some(paint) = p.resolve_paint(crate::PaintRole::FloatingTitle, bar) {
                p.fill_shape(bar, Shape::rounded_top(radius), paint)?;
            }
            if self.hover == Some(false)
                && let Some(paint) = p.resolve_paint(crate::PaintRole::FloatingTitleHover, bar)
            {
                p.fill_shape(bar, Shape::rounded_top(radius), paint)?;
            }
            if self.hover == Some(true)
                && let Some(grip) = self.grip()
            {
                p.fill_shape(
                    grip,
                    Shape::rounded(radius),
                    p.color(ColorRole::ResizeHandleHover),
                )?;
            }
            p.clip_children_shape(
                crate::LayerClip::new(Rect::new(0.0, 0.0, w, h)?, Shape::rounded(radius))
                    .with_inset(Length::new(p.metric(MetricRole::BorderWidth))?),
            );
        } else {
            p.fill_rect(Rect::new(0.0, 0.0, w, h)?, p.color(ColorRole::Surface));
            p.fill_rect(
                bar,
                p.color(if self.focus_within {
                    ColorRole::SurfaceHover
                } else {
                    ColorRole::SurfaceContainer
                }),
            );
        }
        let line = p.metric(MetricRole::BorderWidth).min(header.height);
        p.fill_line(
            Rect::new(0.0, header.height - line, w, line)?,
            p.color(ColorRole::Divider),
        );
        let content = if !floating && self.focus_within {
            ColorRole::OnSurface
        } else {
            ColorRole::OnSurfaceContainer
        };
        if let (Some(icon), Some(rect)) = (&self.icon, header.icon) {
            p.icon(icon.clone(), rect, p.color(content))?;
        }
        if let Some(text) = self.text.borrow().as_ref()
            && header.title_width > 0.0
        {
            let room = Rect::new(header.title_x, 0.0, header.title_width, header.height)?;
            p.with_clip(room, |p| {
                text.paint(
                    p,
                    crate::Point::new(
                        header.title_x,
                        ((header.height - text.size().height()) / 2.0).max(0.0),
                    )?,
                    p.color(content),
                )
            })?;
        }
        Ok(())
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        if self.mode() != ToolWindowMode::Floating {
            return Ok(());
        }
        // Over the content, so its square corners do not cut the border.
        let header = self.header.get();
        p.stroke_shape(
            Rect::new(0.0, 0.0, header.size.width(), header.size.height())?,
            Shape::rounded(Length::new(p.metric(MetricRole::CornerRadius))?),
            Length::new(p.metric(MetricRole::BorderWidth))?,
            p.color(if self.focus_within {
                ColorRole::Primary
            } else {
                ColorRole::PanelBorder
            }),
        )?;
        if self.floating_frame()
            && let Some(grip) = self.grip()
        {
            crate::windows::resize_grip::paint_corner_triangle(p, grip)?;
        }
        Ok(())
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
        }
        if control == KeyCode::Escape
            && event.transition == KeyTransition::Pressed
            && self.drag.is_some()
        {
            self.cancel_drag(cx);
            return Ok(InputOutcome::Handled);
        }
        // Alt+arrows move a floating frame by eight logical pixels, and
        // Alt+Shift+arrows resize it, as for a floating window, when the
        // content leaves the keys unhandled.
        let chord_modifiers = keyboard.chord_modifiers(event);
        if self.drag.is_none()
            && chord_modifiers.alt
            // Only Alt, optionally with Shift to resize; other chords belong
            // to command bindings.
            && !chord_modifiers.control
            && !chord_modifiers.super_key
            && matches!(
                event.transition,
                KeyTransition::Pressed | KeyTransition::Repeated
            )
            && self.floating_frame()
        {
            let delta = match control {
                KeyCode::ArrowLeft => Some((-8.0, 0.0)),
                KeyCode::ArrowRight => Some((8.0, 0.0)),
                KeyCode::ArrowUp => Some((0.0, -8.0)),
                KeyCode::ArrowDown => Some((0.0, 8.0)),
                _ => None,
            };
            if let (Some((dx, dy)), Some(origin), Some(size)) =
                (delta, cx.position_in_parent(), cx.size())
            {
                let frame = if chord_modifiers.shift {
                    Rect::new(
                        origin.x(),
                        origin.y(),
                        (size.width() + dx).max(super::FLOAT_MINIMUM_WIDTH),
                        (size.height() + dy).max(super::FLOAT_MINIMUM_HEIGHT),
                    )?
                } else {
                    let (nx, ny) = clamp_floating_origin(
                        f64::from(origin.x()) + f64::from(dx),
                        f64::from(origin.y()) + f64::from(dy),
                        size.width(),
                        size.height(),
                        cx.parent_size(),
                    );
                    Rect::new(nx, ny, size.width(), size.height())?
                };
                // Each key step commits, as for a floating window.
                if self.set_frame(cx, Some(frame)) {
                    self.report_geometry();
                }
                return Ok(InputOutcome::Handled);
            }
        }
        if control != KeyCode::Escape || event.transition != KeyTransition::Pressed {
            return Ok(InputOutcome::Ignored);
        }
        // A panel in its own native window has no center beside it: the key
        // is left to that window, and no focus moves in the layout's window.
        // The layout learns of a committed detach at its own next update;
        // until then the window receiving the key tells.
        let away = {
            let model = self.link.model();
            let model = model.borrow();
            model.detached.contains_key(&self.key)
                || model.detaching.contains_key(&self.key)
                    && model
                        .home
                        .as_ref()
                        .is_some_and(|home| *home != cx.native_window())
        };
        if away {
            return Ok(InputOutcome::Ignored);
        }
        let center = self.link.model().borrow().center.clone();
        match center {
            Some(center) => {
                cx.request_focus_within(&center)?;
                Ok(InputOutcome::Handled)
            }
            None => Ok(InputOutcome::Ignored),
        }
    }
    fn inspect(&self) -> ComponentDetails {
        let allowed = self.toggles.get().unwrap_or(false);
        let mut semantics = Semantics::new(SemanticRole::Group)
            .name(self.title.text())
            .actions(allowed.then_some(SemanticAction::Collapse));
        semantics.expanded = Some(true);
        let mut details = ComponentDetails {
            semantics: Some(semantics),
            ..ComponentDetails::default()
        };
        details
            .properties
            .insert("tool-window".into(), InspectValue::Text(self.key.clone()));
        details
            .properties
            .insert("active".into(), InspectValue::Bool(self.focus_within));
        // The parts a narrow header had room for, in the order it gives
        // them up; the hide button, when the panel has one, always shows.
        let header = self.header.get();
        let parts: Vec<&str> = [
            ("icon", header.icon.is_some()),
            ("actions", header.actions),
            ("options", header.options),
        ]
        .into_iter()
        .filter_map(|(part, shown)| shown.then_some(part))
        .collect();
        details
            .properties
            .insert("header".into(), InspectValue::Text(parts.join(" ")));
        // Like a label's: whether the header shows less than the title, and
        // what it shows then (nothing when there is no room at all).
        let shown = self.title_shown.borrow();
        details
            .properties
            .insert("truncated".into(), InspectValue::Bool(shown.is_some()));
        if let Some(shown) = shown.as_ref() {
            details
                .properties
                .insert("shown".into(), InspectValue::Text(shown.clone()));
        }
        let (overlay, mode) = self
            .link
            .model()
            .borrow()
            .window(&self.key)
            .map_or((false, ToolWindowMode::Docked), |window| {
                (window.overlay, window.mode)
            });
        details
            .properties
            .insert("overlay".into(), InspectValue::Bool(overlay));
        details
            .properties
            .insert("mode".into(), InspectValue::Text(mode.name().to_owned()));
        if overlay || mode != ToolWindowMode::Docked {
            // An overlay panel lies over the center, and a floating frame over
            // the whole layout, on purpose.
            details.validation.overlap = OverlapPolicy::Allow;
        }
        if self.floating_frame()
            && let Some(semantics) = details.semantics.as_mut()
        {
            semantics.actions.push(SemanticAction::Move);
            semantics.actions.push(SemanticAction::Resize);
        }
        details
    }
}

/// Clamps a floating tool-window origin so at least `FLOAT_REACHABLE` logical
/// pixels remain reachable inside `parent`, matching `WindowFrame`.
fn clamp_floating_origin(
    x: f64,
    y: f64,
    width: f32,
    height: f32,
    parent: Option<Size>,
) -> (f32, f32) {
    let Some(parent) = parent else {
        return (x as f32, y as f32);
    };
    let max_x = f64::from((parent.width() - width.min(super::FLOAT_REACHABLE)).max(0.0));
    let max_y = f64::from((parent.height() - height.min(super::FLOAT_REACHABLE)).max(0.0));
    (x.clamp(0.0, max_x) as f32, y.clamp(0.0, max_y) as f32)
}
