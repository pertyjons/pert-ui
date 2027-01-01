//! A tool window's panel: a header with icon, title, application actions and
//! a hide button, and the content below. A floating panel is also its own
//! frame: its header moves it and its corner grip resizes it.
use super::ToolWindowMode;
use super::layout::floating_limits;
use super::model::{self, Capability, Link, Window};
use crate::shared::{
    adopt::adopt,
    caption::report_fit,
    chrome::{LineAlign, paint_line},
    hover::{rested, set_hovered},
    support::{Gaps, centered, child_index, invalidation, rect},
};
use crate::windows::frame::{self, FrameDrag, FrameKey, FramePart};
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
    /// Whether the header had room for the application's actions, for the
    /// options menu and for the maximize button.
    actions: bool,
    options: bool,
    maximize: bool,
}

/// One of the controls at the end of the header, as measured.
struct HeaderControl {
    key: &'static str,
    index: usize,
    size: Size,
    /// Whether it shows anything: application actions that do not take no gap.
    spaced: bool,
}

/// The header's children in the order they lie, whose keys the content may not
/// use. The hide button is at the end.
const HEADER_KEYS: [&str; 4] = ["actions", "options", "maximize", "hide"];
pub(super) fn header_key(key: &str) -> bool {
    HEADER_KEYS.contains(&key)
}

/// The controls of a header, in the order they lie.
struct HeaderControls {
    kept: Vec<HeaderControl>,
    /// Those the header is too narrow for.
    dropped: Vec<HeaderControl>,
}
impl HeaderControls {
    fn measure(cx: &MeasureContext<'_>) -> Result<Self, RuntimeError> {
        let mut kept = Vec::new();
        for key in HEADER_KEYS {
            if let Some(index) = child_index(cx, key)? {
                kept.push(HeaderControl {
                    key,
                    index,
                    size: cx.measure(index, Constraints::default())?,
                    spaced: cx.presence(index)? == Presence::Shown,
                });
            }
        }
        Ok(Self {
            kept,
            dropped: Vec::new(),
        })
    }
    /// The width the kept controls take side by side, and the gap before them
    /// when any of them shows.
    fn room(&self, gap: f32) -> (f32, f32) {
        let mut gaps = Gaps::new(gap);
        let widths = self
            .kept
            .iter()
            .map(|control| gaps.before(control.spaced) + control.size.width());
        let any = self.kept.iter().any(|control| control.spaced);
        (widths.sum(), if any { gap } else { 0.0 })
    }
    fn keeps(&self, key: &str) -> bool {
        self.kept.iter().any(|control| control.key == key)
    }
    /// Gives up the control with `key`, if there is one.
    fn give_up(&mut self, key: &str) {
        if let Some(at) = self.kept.iter().position(|control| control.key == key) {
            self.dropped.push(self.kept.remove(at));
        }
    }
}

pub(super) struct Panel {
    link: Rc<Link>,
    drag: Option<FrameDrag>,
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
    /// What of a floating frame the pointer is over.
    hover: Option<FramePart>,
}
impl Panel {
    /// Builds the panel of `window`. The hide button exists unless the user
    /// may never toggle the tool window, and the maximize button unless they
    /// may never maximize it.
    ///
    /// # Errors
    /// Returns the error of deriving a button's enabled binding.
    pub(super) fn new(
        link: Rc<Link>,
        window: &Window,
        toggles: Permission,
        maximize: Permission,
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
        for (key, action, permission) in [
            ("maximize", HeaderAction::Maximize, &maximize),
            ("hide", HeaderAction::Hide, &toggles),
        ] {
            if permission.fixed() == Some(false) {
                continue;
            }
            let button = HeaderButton {
                link: link.clone(),
                key: window.key.clone(),
                title: Caption::new(window.title_source.clone()),
                action,
                enabled: permission.signal()?,
                described: None,
            };
            children.push(Element::new(key, button).structural());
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

/// What a button of the header does.
#[derive(Clone, Copy)]
enum HeaderAction {
    /// Lets the tool window fill the layout, or returns it from there.
    Maximize,
    /// Collapses the tool window.
    Hide,
}

/// A button at the end of the header, named from the installed string table: it
/// describes its button again when another table is installed, the title changes
/// or the tool window is maximized or restored.
struct HeaderButton {
    link: Rc<Link>,
    key: String,
    title: Caption,
    action: HeaderAction,
    enabled: Option<ReadSignal<bool>>,
    /// The table and title the button was last described with, and whether the
    /// tool window was maximized.
    described: Option<(UiStrings, String, bool)>,
}
impl Component for HeaderButton {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.title.reconcile(next.title);
        self.enabled = next.enabled;
        self.described = None;
        Some(Invalidation::Layout)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let strings = cx.strings()?;
        self.title.update_paint(cx)?;
        let maximized = match self.action {
            HeaderAction::Maximize => {
                let model = self.link.model();
                let revision = model::revision(&model, cx);
                cx.read(&revision)?;
                model.borrow().is_maximized(&self.key)
            }
            HeaderAction::Hide => false,
        };
        let described = (strings, self.title.text().to_owned(), maximized);
        if self.described.as_ref() == Some(&described) {
            return Ok(());
        }
        let title = self.title.text();
        let (icon, message) = match self.action {
            HeaderAction::Hide => (Icon::Remove, UiMessage::ToolWindowHide { title }),
            HeaderAction::Maximize if maximized => {
                (Icon::Restore, UiMessage::ToolWindowRestore { title })
            }
            HeaderAction::Maximize => (Icon::Maximize, UiMessage::ToolWindowMaximize { title }),
        };
        let name = described.0.format(message);
        let help = name.clone();
        let (link, key, action) = (self.link.clone(), self.key.clone(), self.action);
        let mut button = Button::icon(icon, name, move |cx| match action {
            HeaderAction::Maximize => maximize(&link, &key),
            HeaderAction::Hide => hide(&link, &key, cx),
        })
        .frameless();
        // The way back is always open.
        if let Some(enabled) = &self.enabled
            && !maximized
        {
            button = button.enabled(enabled.clone());
        }
        let [help_key, button_key] = match self.action {
            HeaderAction::Maximize => ["maximize-help", "maximize-button"],
            HeaderAction::Hide => ["hide-help", "hide-button"],
        };
        // Named by help, as the options trigger beside it is.
        cx.request_children(vec![Element::new(
            help_key,
            Tooltip::new(Element::new(button_key, button), help),
        )]);
        cx.request_layout();
        self.described = Some(described);
        Ok(())
    }
}

/// The maximize button's action: maximizes the tool window when the user may, or
/// restores it.
fn maximize(link: &Link, key: &str) -> Result<(), RuntimeError> {
    let model = link.model();
    let maximized = model.borrow().is_maximized(key);
    model::act(
        &model,
        |model| {
            if maximized {
                Permission::allowed()
            } else {
                model.permission(key, Capability::Maximize)
            }
        },
        |model| model.set_maximized(key, !maximized, ChangeOrigin::User),
    )
    .map(drop)
}

/// The hide button's action: collapses the tool window when the user may,
/// and returns focus to the center, since focus is in the panel.
fn hide(link: &Link, key: &str, cx: &mut EventContext) -> Result<(), RuntimeError> {
    let model = link.model();
    let hidden = model::act(
        &model,
        |model| model.permission(key, Capability::Toggle),
        |model| model.set_expanded(key, false, ChangeOrigin::User),
    )?;
    let center = hidden.then(|| model.borrow_mut().take_return_focus());
    match center.flatten() {
        Some(center) => cx.request_focus_within(&center),
        None => Ok(()),
    }
}

impl Panel {
    /// Whether the panel is presented as a floating frame.
    fn floats(&self) -> bool {
        self.link.model().borrow().floats(&self.key)
    }
    /// Whether the panel is a floating frame the user may move and resize
    /// now.
    fn floating_frame(&self) -> bool {
        let model = self.link.model();
        let model = model.borrow();
        model.floats(&self.key)
            && model
                .permission(&self.key, Capability::Float)
                .get()
                .unwrap_or(false)
    }
    /// What a press at `point`, in local coordinates, takes hold of while the
    /// panel is a floating frame.
    fn part_at(&self, point: Point) -> Option<FramePart> {
        let header = self.header.get();
        if self.grip().is_some_and(|grip| grip.contains(point)) {
            Some(FramePart::Grip)
        } else {
            let bar = rect(0.0, 0.0, header.size.width(), header.height).ok()?;
            bar.contains(point).then_some(FramePart::Title)
        }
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
            self.link.model().borrow_mut().release_frame(&self.key);
            cx.release_pointer();
            cx.invalidate(Invalidation::Layout);
        }
    }
}

impl Component for Panel {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let layout = adopt(&mut self.icon, next.icon) | self.title.reconcile(next.title);
        self.toggles = next.toggles;
        // The floating permission comes from the shared model, which the
        // layout replaces on redescription without publishing a signal, so
        // the panel always updates to read it again and to cancel a held
        // frame move the new description no longer allows.
        invalidation(layout, true)
    }
    fn unmounted(&mut self) {
        let model = self.link.model();
        let mut model = model.borrow_mut();
        model.release_frame(&self.key);
        model.panel_notifiers.remove(&self.key);
        model.panel_pending.remove(&self.key);
        model.panels.remove(&self.key);
        self.drag = None;
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn child_visible(&self, key: &str) -> bool {
        // A native window is maximized by its own controls.
        key != "maximize" || self.link.model().borrow().can_maximize(&self.key)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if self.title.update(cx)? {
            cx.request_layout();
        }
        let model = self.link.model();
        let revision = model::revision(&model, cx);
        cx.read(&revision)?;
        let permission = model.borrow().permission(&self.key, Capability::Float);
        let floatable = permission.read(cx)?;
        if self.yielded() {
            cx.cancel_input();
        }
        // Observe an in-flight return receipt from the detached panel's own
        // visible update so a failed or rejected return reconciles the model
        // even when the owning layout is hidden.
        let receipt = model.borrow().redocking.get(&self.key).cloned();
        if let Some(receipt) = receipt
            && model::refused(&cx.read(&receipt.status_binding())?)
        {
            model.borrow_mut().stay_detached(&self.key);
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
        let window = model.window(&self.key);
        if window.is_some_and(|window| model.wants_window(window)) || model.wants_return(&self.key)
        {
            model.request();
        }
        // A frame the user can no longer move or resize shows no hover, and a
        // move or resize of it ends.
        if !(model.floats(&self.key) && floatable) {
            self.hover = None;
            if self.drag.take().is_some() {
                model.release_frame(&self.key);
                cx.request_layout();
                cx.cancel_input();
            }
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        // A detached panel returns from its own window, whose event context
        // this is, when its tool window collapsed or left window mode.
        let model = self.link.model();
        let wants_return = {
            let mut model = model.borrow_mut();
            model.panel_pending.remove(&self.key);
            model.wants_return(&self.key)
        };
        if !wants_return {
            return Ok(());
        }
        let result = cx.redock_window().map(|receipt| {
            let mut model = model.borrow_mut();
            model.redocking.insert(self.key.clone(), receipt);
        });
        // Queue saturation or refusal leaves the native window open: reconcile
        // the model back to reality so the user or application can retry
        // cleanly once space is available.
        if result.is_err() {
            model.borrow_mut().stay_detached(&self.key);
        }
        // The shared revision makes this detached panel's own `update` follow
        // the receipt even while the owning layout is hidden.
        model::touch(&model)?;
        result
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        if !self.floating_frame() {
            return None;
        }
        let held = self.drag.map(|drag| drag.part);
        held.or_else(|| self.part_at(point)).map(FramePart::cursor)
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
        if let Some(rest) = rested(cx, event) {
            // Within the frame only: a captured resize reports points outside
            // it.
            let rest = rest.filter(|_| self.floating_frame());
            let part = rest.and_then(|point| self.part_at(point));
            set_hovered(cx, &mut self.hover, part);
        }
        match (event.kind(), self.drag) {
            (PointerKind::Press(PointerButton::Primary), None)
                if !event.is_outside() && self.floating_frame() =>
            {
                let local = cx.to_local(event.position());
                let Some(part) = local.and_then(|local| self.part_at(local)) else {
                    return Ok(InputOutcome::Ignored);
                };
                // Focus moves into the frame, as a press on a floating
                // window's title focuses it, so Escape reaches the panel.
                if !self.focus_within {
                    cx.request_focus_within(&cx.id())?;
                }
                let Some(drag) = FrameDrag::begin(cx, event, part)? else {
                    return Ok(InputOutcome::Ignored);
                };
                let model = self.link.model();
                let mut model = model.borrow_mut();
                model.floating_interactions.insert(self.key.clone());
                self.drag = Some(drag);
            }
            (PointerKind::Move, Some(drag)) => {
                let frame = drag.follow(cx, event, floating_limits()?)?;
                let model = self.link.model();
                if model.borrow_mut().preview_frame(&self.key, frame) {
                    cx.invalidate(Invalidation::Layout);
                }
            }
            (PointerKind::Release(PointerButton::Primary), Some(_)) => {
                self.drag = None;
                cx.release_pointer();
                let model = self.link.model();
                let mut model = model.borrow_mut();
                let window = model.window(&self.key);
                match window.and_then(|window| window.preview_floating) {
                    Some(frame) => model.commit_frame(&self.key, frame),
                    None => model.release_frame(&self.key),
                };
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.cancel_drag(cx);
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            set_hovered(cx, &mut self.hover, None);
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
            model.focused_panel.take_if(|key| *key == self.key);
        }
    }
    fn focus_within_changed(
        &mut self,
        cx: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        if adopt(&mut self.focus_within, within) {
            cx.invalidate(Invalidation::Paint);
        }
        let model = self.link.model();
        let mut model = model.borrow_mut();
        if within {
            model.focused_panel = Some(self.key.clone());
            if let Some(window) = model.window_mut(&self.key) {
                window.focus_entered = true;
            }
        } else {
            model.focused_panel.take_if(|key| *key == self.key);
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
            let is_chrome = header_key(cx.key(index)?);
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
        let mut controls = HeaderControls::measure(m)?;
        // A header too narrow for all of its parts gives them up in a fixed
        // order, so none is drawn over another: application actions go first
        // before squeezing the title below a readable width, then the title
        // shortens to an ellipsis and to nothing, then the icon goes, then the
        // options menu, then the maximize button; the hide button stays.
        let title = self.title.text();
        let readable_title = if title.is_empty() {
            0.0
        } else {
            let (natural, _) = crate::shared::caption::natural_plain(m, title, TextStyle::Body)?;
            natural.size().width().min(2.0 * control)
        };
        let has_icon = self.icon.is_some();
        // Drop application actions first if keeping them would squeeze out the
        // icon or the readable title minimum (or overflow the header).
        let inner = size.width() - 2.0 * padding_x;
        let (room, before) = controls.room(gap);
        let beside = match (readable_title > 0.0, has_icon) {
            (true, true) => icon + gap + readable_title + before,
            (true, false) => readable_title + before,
            (false, true) => icon + before,
            (false, false) => 0.0,
        };
        if beside + room > inner {
            controls.give_up("actions");
        }
        // Drop the others only while the remaining controls still do not fit.
        for key in ["options", "maximize"] {
            if controls.room(gap).0 > inner {
                controls.give_up(key);
            }
        }
        // The icon and the title went before these, and stay away.
        let lead_ok = controls
            .dropped
            .iter()
            .all(|control| control.key == "actions");
        // Decide the icon after the controls so narrow panels with wide actions
        // still keep their icon and title.
        let (room, before) = controls.room(gap);
        let show_icon = lead_ok && has_icon && icon + before + room <= inner;
        let lead = padding_x + if show_icon { icon + gap } else { 0.0 };
        let title_width = if lead_ok && (!has_icon || show_icon) {
            (size.width() - lead - padding_x - room - before).max(0.0)
        } else {
            0.0
        };
        // A title too long for its room ends in an ellipsis; one with no room
        // at all is not shown, rather than drawn under the controls.
        let fitted = m.fitted_text(title, title_width, TextStyle::Body, TextOverflow::Ellipsis)?;
        // With no room at all nothing is shown, which loses text only when
        // there is a title to lose.
        let shown_title = if title_width > 0.0 {
            fitted.shown().map(str::to_owned)
        } else {
            (!title.is_empty()).then(String::new)
        };
        self.title_shown.replace(shown_title);
        let text = fitted.into_layout();
        // Only shown controls contribute to header height, so a tall clipped
        // action does not inflate a narrow panel's header.
        let height = controls
            .kept
            .iter()
            .map(|control| control.size.height())
            .fold(
                control.max(text.size().height() + 2.0 * padding_y),
                f32::max,
            )
            .min(size.height());
        for control in &controls.dropped {
            // A part given up keeps its measured box with nothing of it
            // visible: a visible child must be placed, an empty box
            // would be an empty hit area, and a control clipped away
            // entirely is no Tab stop and takes no pointer.
            let y = centered(height, control.size.height());
            let area = rect(0.0, y, control.size.width(), control.size.height())?;
            cx.place_clipped(control.index, area, rect(0.0, y, 0.0, 0.0)?)?;
        }
        let mut x = size.width() - padding_x.min(size.width());
        for control in controls.kept.iter().rev() {
            let y = centered(height, control.size.height());
            let tall = control.size.height().min(height);
            x -= control.size.width();
            let area = rect(x, y, control.size.width(), tall)?;
            let clip = area.intersection(rect(0.0, y, size.width(), tall)?);
            cx.place_clipped(control.index, area, clip)?;
            if control.spaced {
                x -= gap;
            }
        }
        // A floating frame keeps a strip below the content for its corner
        // grip, so the grip is never covered.
        let grip = if self.floats() { height / 2.0 } else { 0.0 };
        // The content is the child that is no part of the header, which the
        // application can hide or take out.
        for index in 0..cx.len() {
            if header_key(cx.measurement().key(index)?) {
                continue;
            }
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
            actions: controls.keeps("actions"),
            options: controls.keeps("options"),
            maximize: controls.keeps("maximize"),
        });
        *self.text.borrow_mut() = Some(text);
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let header = self.header.get();
        let [w, h] = [header.size.width(), header.size.height()];
        // A floating frame is painted as a floating window is, with the
        // hover paint while the pointer is where a press moves it.
        let floating = self.floats();
        let bar = Rect::new(0.0, 0.0, w, header.height)?;
        if floating {
            frame::paint_frame(p, header.size, header.height, None)?;
            match (self.hover, self.grip()) {
                (Some(FramePart::Grip), Some(grip)) => frame::paint_grip_hover(p, grip)?,
                (Some(FramePart::Title), _) => {
                    if let Some(paint) = p.resolve_paint(PaintRole::FloatingTitleHover, bar) {
                        let radius = Length::new(p.metric(MetricRole::CornerRadius))?;
                        p.with_part(PaintPart::Frame, |p| {
                            p.fill_shape(bar, Shape::rounded_top(radius), paint)
                        })?;
                    }
                }
                _ => {}
            }
        } else {
            let panel = Rect::new(0.0, 0.0, w, h)?;
            let header_role = if self.focus_within {
                ColorRole::SurfaceHover
            } else {
                ColorRole::SurfaceContainer
            };
            p.with_part(PaintPart::Frame, |p| {
                p.fill_rect(panel, p.color(ColorRole::Surface));
                p.fill_rect(bar, p.color(header_role));
            });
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
        if let Some(text) = self.text.borrow().as_ref() {
            let room = Rect::new(header.title_x, 0.0, header.title_width, header.height)?;
            paint_line(p, text, room, LineAlign::Left, p.color(content))?;
        }
        Ok(())
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        if !self.floats() {
            return Ok(());
        }
        frame::paint_border(p, self.header.get().size, self.focus_within)?;
        if self.floating_frame()
            && let Some(grip) = self.grip()
        {
            frame::paint_corner_triangle(p, grip)?;
        }
        Ok(())
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let escape = keyboard.control_key(event) == KeyCode::Escape
            && event.transition == KeyTransition::Pressed;
        if self.yielded() {
            cx.release_pointer();
        }
        if escape && self.drag.is_some() {
            self.cancel_drag(cx);
            return Ok(InputOutcome::Handled);
        }
        // Alt+arrows move a floating frame, and Alt+Shift+arrows resize it, as
        // for a floating window, when the content leaves the keys unhandled.
        // Each step commits.
        if self.drag.is_none()
            && let Some(step) = FrameKey::of(keyboard, event).filter(|_| self.floating_frame())
            && let Some(frame) = step.lead(cx, floating_limits()?)?
        {
            let model = self.link.model();
            if model.borrow_mut().commit_frame(&self.key, frame) {
                cx.invalidate(Invalidation::Layout);
            }
            return Ok(InputOutcome::Handled);
        }
        if !escape {
            return Ok(InputOutcome::Ignored);
        }
        // A panel in its own native window has no center beside it, and a
        // maximized one hides it: the key is left to the window, and no focus
        // moves in the layout's window.
        let model = self.link.model();
        let alone = {
            let model = model.borrow();
            model.is_away(&self.key, &cx.native_window()) || model.is_maximized(&self.key)
        };
        if alone {
            return Ok(InputOutcome::Ignored);
        }
        let Some(center) = model.borrow().center.clone() else {
            return Ok(InputOutcome::Ignored);
        };
        cx.request_focus_within(&center)?;
        Ok(InputOutcome::Handled)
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
            ("maximize", header.maximize),
        ]
        .into_iter()
        .filter_map(|(part, shown)| shown.then_some(part))
        .collect();
        details
            .properties
            .insert("header".into(), InspectValue::Text(parts.join(" ")));
        // Like a label's: whether the header shows less than the title, and
        // what it shows then (nothing when there is no room at all).
        report_fit(self.title_shown.borrow().as_deref(), &mut details);
        let model = self.link.model();
        let model = model.borrow();
        let (overlay, mode) = model
            .window(&self.key)
            .map_or((false, ToolWindowMode::Docked), |window| {
                (window.overlay, window.mode)
            });
        details
            .properties
            .insert("overlay".into(), InspectValue::Bool(overlay));
        details.properties.insert(
            "maximized".into(),
            InspectValue::Bool(model.is_maximized(&self.key)),
        );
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
