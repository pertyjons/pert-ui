//! The stripe of buttons along an edge that expands and collapses the edge's
//! tool windows.
use super::model::{self, Capability, Link, Model, Window};
use super::{StripeGroup, ToolEdge};
use crate::shared::{
    axis::Axis,
    chrome::{control_shape, focus_ring},
    drag_scroll::DragScroll,
    hover::{resting_point, set_hovered},
    keys::{SetKey, key_result},
    manipulation::edge_step,
    support::centered,
    surface::{HelpTimer, place_help, shared_help_child},
};
use crate::*;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
};

/// A press that armed a button, and which one it armed.
#[derive(Clone)]
struct Armed {
    key: String,
    incarnation: u64,
    by: Press,
}
#[derive(Clone, Copy)]
enum Press {
    Pointer {
        /// Where it was, in window coordinates.
        at: Point,
        /// Whether the tool window was expanded then. A click sets the
        /// opposite, so an overlay panel that hid when the press took focus
        /// from it stays hidden.
        expanded: bool,
        /// Whether releasing without dragging may still toggle; permanently
        /// cleared if toggle permission is revoked during the press.
        can_toggle: bool,
    },
    Key(KeyCode),
}

/// What the user may do with one button's tool window, read at update.
#[derive(Clone, Copy, Default)]
struct Rights {
    toggle: bool,
    /// Drag the button: the drag permission and a move or reorder permission.
    drag: bool,
    /// Any action of the options menu.
    options: bool,
}
impl Rights {
    fn read(
        cx: &mut UpdateContext,
        permissions: Vec<(Capability, Permission)>,
    ) -> Result<Self, RuntimeError> {
        let mut allowed = Vec::with_capacity(permissions.len());
        for (capability, permission) in permissions {
            if permission.read_paint(cx)? {
                allowed.push(capability);
            }
        }
        let has = |capability| allowed.contains(&capability);
        Ok(Self {
            toggle: has(Capability::Toggle),
            drag: has(Capability::Drag) && (has(Capability::Move) || has(Capability::Reorder)),
            options: Capability::OPTIONS.into_iter().any(has),
        })
    }
}

/// The drag payload of a stripe button: which layout, by its shared state,
/// and which tool window. Stripes of other layouts reject it. The state is
/// held weakly: it is only compared, and a weak handle cannot be taken for a
/// later layout allocated at the same address.
pub(super) struct ButtonDrag {
    layout: Weak<RefCell<Model>>,
    key: String,
    incarnation: u64,
}

/// One button as the stripe arranged it, in local coordinates.
struct Placed {
    key: String,
    group: StripeGroup,
    rect: Rect,
    icon: Option<(IconSource, Rect)>,
    name: Option<(TextLayout, Point)>,
    /// Whether the button shows its tool window's whole title, which then
    /// needs no help.
    named: bool,
}

/// The button of the tool window `key` among those placed.
fn find<'a>(placed: &'a [Placed], key: Option<&String>) -> Option<&'a Placed> {
    placed.iter().find(|placed| Some(&placed.key) == key)
}

/// One button's content: the tool window's key, icon and title.
#[derive(Clone, PartialEq)]
struct ButtonSpec {
    key: String,
    title: String,
    icon: Option<IconSource>,
    group: StripeGroup,
}

pub(super) struct Stripe {
    link: Rc<Link>,
    edge: ToolEdge,
    active: Option<String>,
    armed: Option<Armed>,
    hovered: Option<String>,
    focused: bool,
    /// What the user may do with each button's tool window, read at update.
    rights: BTreeMap<String, Rights>,
    /// The button this stripe is dragging.
    dragging: Option<String>,
    /// Whether this stripe set the layout's `stripe_focus`; it gives it up
    /// when it loses focus, hides or unmounts.
    owns_focus: bool,
    /// Where a drop would insert, along the stripe, while a drag accepted
    /// here is over it.
    indicator: Option<f32>,
    placed: RefCell<Vec<Placed>>,
    size: Cell<Size>,
    offset: Cell<f32>,
    extent: Cell<f32>,
    /// Scrolls an overflowing stripe while a drag rests near one of its ends.
    drag_scroll: DragScroll,
    reveal_active: Cell<bool>,
    geometry: Option<(Vec<ButtonSpec>, bool)>,
    /// The stripe's name from the installed string table.
    name: String,
    /// Delayed help naming one button: the one under the pointer, or the
    /// current one while the stripe has keyboard focus.
    help: HelpTimer,
    /// The title the help shows; empty while the button names itself.
    help_text: Rc<RefCell<String>>,
    /// The button the help was last taken for.
    help_part: Option<String>,
    /// Whether the pointer moved to the button it is over, which is then its
    /// own anchor for help after a dismissal.
    help_moved: bool,
    /// Optional application element placed in the free gap of a horizontal stripe.
    content: Option<Element>,
    /// The context menu's request, shared with the menu child.
    menu: Rc<super::options::MenuRequest>,
    /// Whether the context menu is open, as the last update read it.
    menu_shown: bool,
}
impl Stripe {
    pub(super) fn new(link: Rc<Link>, edge: ToolEdge, content: Option<Element>) -> Self {
        Self {
            link,
            edge,
            active: None,
            armed: None,
            hovered: None,
            focused: false,
            rights: BTreeMap::new(),
            dragging: None,
            owns_focus: false,
            indicator: None,
            placed: RefCell::new(Vec::new()),
            size: Cell::new(Size::ZERO),
            offset: Cell::new(0.0),
            extent: Cell::new(0.0),
            drag_scroll: DragScroll::default(),
            reveal_active: Cell::new(true),
            geometry: None,
            name: UiStrings::english().text(edge.stripe_role()).to_owned(),
            help: HelpTimer::default(),
            help_text: Rc::new(RefCell::new(String::new())),
            help_part: None,
            help_moved: false,
            content,
            menu: Rc::default(),
            menu_shown: false,
        }
    }
    /// The direction the stripe runs in.
    fn axis(&self) -> Axis {
        self.edge.axis().other()
    }
    /// The length of the stripe, which its buttons may exceed.
    fn viewport(&self) -> f32 {
        self.axis().along(self.size.get())
    }
    /// Scrolls to `offset`, as far as there are buttons. Returns whether that
    /// moved them.
    fn scroll_to(&self, offset: f32) -> bool {
        let offset = offset.clamp(0.0, (self.extent.get() - self.viewport()).max(0.0));
        let moved = self.offset.replace(offset) != offset;
        if moved {
            self.reveal_active.set(false);
        }
        moved
    }
    /// Opens the context menu of `key`'s button at `at`, in local
    /// coordinates: the options its panel header's menu has. A tool window
    /// the user may never move, reorder or switch has none.
    fn open_menu(
        &mut self,
        cx: &mut EventContext,
        key: &str,
        at: Point,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.link.model().borrow().has_options(key) {
            return Ok(InputOutcome::Ignored);
        }
        if !self.menu.open(key, at)? {
            return Ok(InputOutcome::Ignored);
        }
        self.help.dismiss();
        self.armed = None;
        cx.release_pointer();
        cx.invalidate(Invalidation::Layout);
        Ok(InputOutcome::Handled)
    }
    /// The button help describes: the one under the pointer, or the current
    /// one while the stripe has keyboard focus.
    fn help_button(&self) -> Option<&String> {
        self.hovered
            .as_ref()
            .or(self.active.as_ref().filter(|_| self.focused))
    }
    /// The title help shows for the help button: empty when the button
    /// already shows its whole title, as a label that fits shows no help.
    fn help_subject(&self) -> String {
        let Some(key) = self.help_button() else {
            return String::new();
        };
        if find(&self.placed.borrow(), Some(key)).is_some_and(|placed| placed.named) {
            return String::new();
        }
        self.link
            .model()
            .borrow()
            .window(key)
            .map(|window| window.title.clone())
            .unwrap_or_default()
    }
    /// The edge's buttons, start group first, each in stripe order.
    fn buttons(&self) -> (Vec<ButtonSpec>, bool) {
        let model = self.link.model();
        let model = model.borrow();
        let buttons = model
            .windows_on(self.edge, |_| true)
            .into_iter()
            .map(|window| ButtonSpec {
                key: window.key.clone(),
                title: window.title.clone(),
                icon: window.icon.clone(),
                group: window.group,
            })
            .collect();
        (buttons, model.names)
    }
    fn is_allowed(&self, key: &str) -> bool {
        self.rights.get(key).is_some_and(|rights| rights.toggle)
    }
    fn may_drag(&self, key: &str) -> bool {
        self.rights.get(key).is_some_and(|rights| rights.drag)
    }
    /// The tool window a press armed, while its button is still on this stripe.
    fn armed_window<'a>(&self, model: &'a Model, armed: &Armed) -> Option<&'a Window> {
        model
            .same_window(&armed.key, armed.incarnation)
            .filter(|window| window.edge == self.edge)
    }
    /// Where dropping `dragged` at `point` (local) would put it: the group,
    /// the position among that group's other buttons, and the coordinate
    /// along the stripe where the insertion line goes.
    fn drop_target(&self, dragged: &str, point: Point) -> (StripeGroup, usize, f32) {
        let placed = self.placed.borrow();
        let (axis, along) = (self.axis(), self.axis().coordinate(point));
        let spans = |group| -> Vec<(f32, f32)> {
            placed
                .iter()
                .filter(|placed| placed.key != dragged && placed.group == group)
                .map(|placed| axis.span(placed.rect))
                .map(|(start, length)| (start, start + length))
                .collect()
        };
        let (starts, ends) = (spans(StripeGroup::Start), spans(StripeGroup::End));
        let start_end = starts.last().map_or(0.0, |span| span.1);
        let end_begin = ends.first().map_or(self.viewport(), |span| span.0);
        let (group, members, empty) = if along >= (start_end + end_begin) / 2.0 {
            (StripeGroup::End, ends, end_begin)
        } else {
            (StripeGroup::Start, starts, start_end)
        };
        let index = members
            .iter()
            .filter(|(start, end)| (start + end) / 2.0 < along)
            .count();
        let before = members.get(index).map(|span| span.0);
        let after = members.last().map(|span| span.1);
        (group, index, before.or(after).unwrap_or(empty))
    }
    /// `offset` scrolled so the current one of `buttons`, each with its length,
    /// shows in a `viewport` of that length.
    fn revealed<'a>(
        &self,
        offset: f32,
        viewport: f32,
        buttons: impl Iterator<Item = (&'a String, f32)>,
    ) -> f32 {
        let mut start = 0.0;
        for (key, length) in buttons {
            let end = start + length;
            if self.active.as_ref() != Some(key) {
                start = end;
                continue;
            }
            // A button longer than the viewport reveals its leading edge.
            return if length > viewport || start < offset {
                start
            } else if end > offset + viewport {
                end - viewport
            } else {
                offset
            };
        }
        offset
    }
    fn button_at(&self, point: Point) -> Option<String> {
        if !Rect::from_size(self.size.get()).contains(point) {
            return None;
        }
        self.placed
            .borrow()
            .iter()
            .find(|placed| placed.rect.contains(point))
            .map(|placed| placed.key.clone())
    }
    /// Expands or collapses a button's tool window for the user, to the
    /// opposite of `was` when given and of its current state otherwise;
    /// expanding moves focus into its panel.
    fn activate(
        &mut self,
        cx: &mut EventContext,
        key: &str,
        was: Option<bool>,
    ) -> Result<(), RuntimeError> {
        let mut opened = None;
        model::act(
            &self.link.model(),
            |model| model.permission(key, Capability::Toggle),
            |model| {
                let expanded = !was.unwrap_or_else(|| model.is_expanded(key));
                opened = model.panels.get(key).filter(|_| expanded).cloned();
                model.set_expanded(key, expanded, ChangeOrigin::User)
            },
        )?;
        cx.invalidate(Invalidation::Paint);
        match opened {
            Some(panel) => cx.request_focus_within(&panel),
            None => Ok(()),
        }
    }
    /// Turns the press that `armed` a button into a drag of it.
    fn start_drag(&mut self, cx: &mut EventContext, armed: Armed) -> Result<(), RuntimeError> {
        let model = self.link.model();
        self.armed = None;
        let title = self
            .armed_window(&model.borrow(), &armed)
            .map(|window| window.title.clone());
        let Some(title) = title else {
            cx.release_pointer();
            return Ok(());
        };
        cx.start_drag(
            DragPayload::new(ButtonDrag {
                layout: Rc::downgrade(&model),
                key: armed.key.clone(),
                incarnation: armed.incarnation,
            }),
            DropOperation::Move,
            DragPreview::element(Element::new("tool-window-drag", Label::new(title))),
        )?;
        self.dragging = Some(armed.key);
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    /// Moves the active button by an arrow, Home or End key.
    fn step(&mut self, cx: &mut EventContext, key: SetKey) -> bool {
        let (buttons, _) = self.buttons();
        let current = buttons
            .iter()
            .position(|button| Some(&button.key) == self.active.as_ref());
        let next = key.lead(current.unwrap_or(0), buttons.len(), |_| true);
        let Some(next) = next.map(|next| buttons[next].key.clone()) else {
            return false;
        };
        let shown = find(&self.placed.borrow(), Some(&next)).is_some_and(|placed| {
            let (start, length) = self.axis().span(placed.rect);
            let viewport = self.viewport();
            start == 0.0 || start > 0.0 && start + length <= viewport
        });
        if self.active.as_ref() != Some(&next) || !shown {
            self.active = Some(next);
            self.reveal_active.set(true);
            cx.invalidate(Invalidation::Layout);
        }
        true
    }
}

/// `rect` drawn in by `by` on every side, or `rect` where it is too small.
fn inset(rect: Rect, by: f32) -> Result<Rect, DrawError> {
    if rect.width() <= 2.0 * by || rect.height() <= 2.0 * by {
        return Ok(rect);
    }
    Ok(rect.inset(Length::new(by)?))
}

/// Places a horizontal stripe's own content at `x` in the `room` between its
/// groups. Without room it keeps its measured box, with nothing of it visible in
/// either direction.
fn place_content(
    cx: &mut ArrangeContext<'_>,
    index: usize,
    (x, room): (f32, f32),
    across: f32,
) -> Result<(), RuntimeError> {
    let offered = (room > 0.0).then_some(room);
    let natural = cx.measure(index, Constraints::new(offered, Some(across))?)?;
    let width = offered.unwrap_or(natural.width());
    let height = if offered.is_some() && natural.height() <= 0.0 {
        across
    } else {
        natural.height().min(across)
    };
    let area = Rect::new(x, centered(across, height), width, height)?;
    let tall = if offered.is_some() { across } else { 0.0 };
    cx.place_clipped(index, area, Rect::new(x, 0.0, room, tall)?)
}

/// Theme measurements a button uses.
#[derive(Clone, Copy)]
struct Metrics {
    frame: crate::ControlBox,
    control: f32,
    padding_x: f32,
    padding_y: f32,
    icon: f32,
    gap: f32,
}
impl Metrics {
    fn read(cx: &MeasureContext<'_>) -> Self {
        Self {
            frame: crate::ControlBox::new(cx, crate::ControlBoxKind::Framed),
            control: cx.metric(MetricRole::ControlHeight),
            padding_x: cx.metric(MetricRole::ControlPaddingX),
            padding_y: cx.metric(MetricRole::ControlPaddingY),
            icon: cx.metric(MetricRole::IconSize),
            gap: cx.metric(MetricRole::IconGap),
        }
    }
}

/// A button's size and content placement relative to its own origin.
struct Laid {
    size: Size,
    icon: Option<Rect>,
    name: Option<(TextLayout, Point)>,
    /// Whether the whole title is shown.
    named: bool,
}

fn lay_out(
    cx: &MeasureContext<'_>,
    metrics: Metrics,
    axis: Axis,
    button: &ButtonSpec,
    names: bool,
) -> Result<Laid, RuntimeError> {
    let has_icon = button.icon.is_some();
    let shows_name = names || !has_icon;
    // A vertical stripe gives a name a fixed width and cuts it with an
    // ellipsis; a horizontal stripe gives it the room it needs. Both set it
    // in the same style.
    let mut named = shows_name;
    let mut text = None;
    if shows_name {
        let (title, style) = (&button.title, TextStyle::Caption);
        let (layout, shortened) = if axis == Axis::Vertical {
            let width = metrics.control * 3.0;
            let fitted = cx.fitted_text(title, width, style, TextOverflow::Ellipsis)?;
            let shortened = fitted.is_truncated();
            (fitted.into_layout(), shortened)
        } else {
            crate::shared::caption::natural_plain(cx, title, style)?
        };
        named = !shortened;
        text = Some(layout);
    }
    let name = text.as_ref().map_or(Size::ZERO, TextLayout::size);
    let Metrics {
        control,
        padding_x,
        padding_y,
        ..
    } = metrics;
    let side = metrics.icon.min(control);
    // The icon stands over the name, or before it.
    let (size, icon, name) = match axis {
        Axis::Vertical => {
            let above = if has_icon { control } else { 0.0 };
            let below = if shows_name {
                name.height() + padding_y
            } else {
                0.0
            };
            let width = control.max(name.width() + 2.0 * padding_x);
            let height = (above + below).max(control);
            let top = if has_icon {
                above
            } else {
                (height - name.height()) / 2.0
            };
            (
                Size::new(width, height)?,
                ((width - side) / 2.0, (control - side) / 2.0),
                ((width - name.width()) / 2.0, top),
            )
        }
        Axis::Horizontal => {
            let before = match (has_icon, shows_name) {
                (true, true) => side + metrics.gap,
                (true, false) => side,
                (false, _) => 0.0,
            };
            let content = before + name.width();
            let width = if shows_name {
                content + 2.0 * padding_x
            } else {
                control
            };
            let height = metrics.frame.height(name.height());
            let start = (width - content) / 2.0;
            (
                Size::new(width, height)?,
                (start, (height - side) / 2.0),
                (start + before, (height - name.height()) / 2.0),
            )
        }
    };
    Ok(Laid {
        size,
        icon: has_icon
            .then(|| Rect::new(icon.0, icon.1, side, side))
            .transpose()?,
        name: match text {
            Some(text) => Some((text, Point::new(name.0, name.1)?)),
            None => None,
        },
        named,
    })
}

impl Stripe {
    /// Names the button under the pointer, or the current one under keyboard
    /// focus, by help; each button is its own anchor. A press, a drag and the open
    /// context menu show none.
    fn update_help(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let idle = self.dragging.is_none() && self.armed.is_none() && !self.menu_shown;
        let part = self.help_button().cloned();
        let subject = self.help_subject();
        let other_part = part != self.help_part;
        if *self.help_text.borrow() != subject || other_part {
            *self.help_text.borrow_mut() = subject;
            // A press or drag in progress shows no help, whichever button
            // it passes.
            if idle && other_part && self.hovered.is_some() && self.help_moved {
                self.help.retarget();
            } else {
                self.help.restart();
            }
            // The help anchors to the button it names.
            cx.request_layout();
        }
        self.help_moved = false;
        self.help_part = part;
        let hovered = self.hovered.is_some();
        if !idle {
            // As a press on any help anchor: no help until the pointer and
            // focus have left.
            self.help.dismiss();
        }
        if !idle || self.help_text.borrow().is_empty() {
            // Nothing to show: no deadline is scheduled.
            self.help.update_silent(hovered, self.focused);
            Ok(())
        } else {
            self.help.update(cx, hovered, self.focused)
        }
    }
    /// Tells the layout that one of its stripes holds focus.
    fn take_focus(&mut self) {
        self.owns_focus = true;
        self.link.model().borrow_mut().stripe_focus = true;
    }
    /// Clears the layout's `stripe_focus` this stripe set, and asks for a
    /// delivery so an overlay panel focus left for the stripe hides now if
    /// focus went elsewhere.
    fn give_up_focus(&mut self) {
        if !std::mem::take(&mut self.owns_focus) {
            return;
        }
        let model = self.link.model();
        let mut model = model.borrow_mut();
        model.stripe_focus = false;
        model.request();
    }
}

impl Component for Stripe {
    fn reconcile(&mut self, _: Self) -> Option<Invalidation> {
        // The buttons come from the shared model, which the layout updates.
        // An armed press stays; `update` cancels it if the button disappeared
        // or lost permission.
        Some(Invalidation::Layout)
    }
    fn take_children(&mut self) -> Vec<Element> {
        let mut children = vec![
            shared_help_child(self.help_text.clone()),
            Element::new(
                "menu",
                super::options::ContextOptions::new(
                    self.link.clone(),
                    self.edge,
                    self.menu.clone(),
                ),
            )
            .structural(),
        ];
        if let Some(content) = self.content.take() {
            // The stripe itself stays `.structural()` (so layouts without
            // stripe content never claim a workspace segment), while this
            // mounted wrapper contributes the reserved `stripe-top` /
            // `stripe-bottom` slot segment only when content is present.
            let edge = self.edge.name();
            let key = format!("{edge}-stripe-content");
            children
                .push(Element::new(key, Container::new(content)).slot(format!("stripe-{edge}")));
        }
        children
    }
    fn child_visible(&self, key: &str) -> bool {
        // The menu child is always there; it shows its own surface.
        key != "help" || self.help.shown() && !self.help_text.borrow().is_empty()
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        // The stripe's only surface is its help; the menu child owns the
        // context menu and hears of its own dismissals.
        self.help.dismiss();
        Ok(())
    }
    fn focusable(&self) -> bool {
        self.rights
            .values()
            .any(|rights| rights.toggle || rights.options)
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        self.button_at(point).map(|_| CursorIcon::Default)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            set_hovered(cx, &mut self.hovered, None);
        }
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.name = cx.strings()?.text(self.edge.stripe_role()).to_owned();
        let model = self.link.model();
        let edge = self.edge;
        // The buttons compare their titles below, which relayouts on change.
        model::read_titles(&model, cx, |window| window.edge == edge)?;
        let permissions: Vec<_> = {
            let model = model.borrow();
            let needed = |key: &str| {
                [Capability::Toggle, Capability::Drag]
                    .into_iter()
                    .chain(Capability::OPTIONS)
                    .map(|capability| (capability, model.permission(key, capability)))
                    .collect()
            };
            let windows = model.windows_on(edge, |_| true).into_iter();
            windows
                .map(|window| (window.key.clone(), needed(&window.key)))
                .collect()
        };
        let revision = model::revision(&model, cx);
        cx.read_paint(&revision)?;
        self.rights.clear();
        for (key, permissions) in permissions {
            self.rights.insert(key, Rights::read(cx, permissions)?);
        }
        let geometry = self.buttons();
        let listed = |key: &String| geometry.0.iter().any(|button| &button.key == key);
        self.hovered = self.hovered.take().filter(listed);
        let old_active = self.active.clone();
        if !self.active.as_ref().is_some_and(listed) {
            self.active = geometry.0.first().map(|button| button.key.clone());
        }
        let geometry_changed = self.geometry.as_ref() != Some(&geometry);
        self.geometry = Some(geometry);
        if let Some(mut armed) = self.armed.take() {
            let rights = self.rights.get(&armed.key).copied().unwrap_or_default();
            let held = match &mut armed.by {
                Press::Pointer { can_toggle, .. } => {
                    *can_toggle &= rights.toggle;
                    *can_toggle || rights.drag
                }
                Press::Key(_) => rights.toggle,
            };
            if held && self.armed_window(&model.borrow(), &armed).is_some() {
                self.armed = Some(armed);
            } else {
                cx.cancel_input();
            }
        }
        self.focused = cx.focused();
        if geometry_changed || self.active != old_active {
            self.reveal_active.set(true);
            cx.request_layout();
        }
        // The context menu's bindings exist from the first update, so an
        // event can open it; reading them hides it again once a row, Escape
        // or an outside press closed it.
        self.menu.prepare(cx);
        self.menu_shown = self.menu.read(cx, &model, edge)?.is_some();
        self.update_help(cx)
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let metrics = Metrics::read(cx);
        let axis = self.axis();
        let (buttons, names) = self.buttons();
        let (mut along, mut across): (f32, f32) = (0.0, metrics.control);
        for button in &buttons {
            let laid = lay_out(cx, metrics, axis, button, names)?;
            along += axis.along(laid.size);
            across = across.max(axis.across(laid.size));
        }
        Ok(axis.size(along, across)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let m = cx.measurement();
        let metrics = Metrics::read(m);
        let axis = self.axis();
        let (buttons, names) = self.buttons();
        let mut placed = Vec::with_capacity(buttons.len());
        let laid: Vec<Laid> = buttons
            .iter()
            .map(|button| lay_out(m, metrics, axis, button, names))
            .collect::<Result<_, _>>()?;
        let (across, total) = (axis.across(size), axis.along(size));
        let length = |laid: &Laid| axis.along(laid.size);
        let extent: f32 = laid.iter().map(length).sum();
        let overflow = (extent - total).max(0.0);
        self.extent.set(extent);
        let mut scroll = self.offset.get().clamp(0.0, overflow);
        if (self.reveal_active.replace(false) || self.focused && size != self.size.get())
            && overflow > 0.0
        {
            let keys = buttons.iter().map(|button| &button.key);
            scroll = self.revealed(scroll, total, keys.zip(laid.iter().map(length)));
        }
        self.offset.set(scroll.clamp(0.0, overflow));
        let ends: f32 = buttons
            .iter()
            .zip(&laid)
            .filter(|(button, _)| button.group == StripeGroup::End)
            .map(|(_, laid)| length(laid))
            .sum();
        let mut start = 0.0f32;
        let mut end = if overflow > 0.0 {
            extent - ends
        } else {
            total - ends
        };
        for (button, laid) in buttons.into_iter().zip(laid) {
            let length = length(&laid);
            let next = match button.group {
                StripeGroup::Start => &mut start,
                StripeGroup::End => &mut end,
            };
            let offset = *next - self.offset.get();
            *next += length;
            // Every button spans the stripe, so the buttons of one stripe
            // are equally wide whatever their names, with the content
            // centered in it.
            let breadth = across.max(axis.across(laid.size));
            let rect = axis.rect((offset, 0.0), (length, breadth))?;
            let (dx, dy) = axis.order(offset, (breadth - axis.across(laid.size)) / 2.0);
            placed.push(Placed {
                icon: match (button.icon, laid.icon) {
                    (Some(icon), Some(area)) => Some((icon, area.offset(dx, dy)?)),
                    _ => None,
                },
                name: match laid.name {
                    Some((text, point)) => Some((text, point.offset(dx, dy)?)),
                    None => None,
                },
                named: laid.named,
                group: button.group,
                key: button.key,
                rect,
            });
        }
        // Help anchors to the button it names, as far as the stripe shows it.
        let anchor = find(&placed, self.help_part.as_ref())
            .map(|placed| placed.rect.intersection(Rect::from_size(size)));
        if let Some(anchor) = anchor.filter(|anchor| !anchor.is_empty()) {
            cx.set_help_anchor(anchor);
        }
        // Whether the help button shows its whole name decides whether it
        // has help, which the update decided from the previous arrangement.
        let named =
            |placed: &[Placed]| find(placed, self.help_part.as_ref()).map(|placed| placed.named);
        if named(&placed) != named(&self.placed.borrow()) {
            cx.request_update();
        }
        *self.placed.borrow_mut() = placed;
        self.size.set(size);
        // The menu child covers the stripe, so its surface opens at a point
        // in the stripe's coordinates. Horizontal stripe content fills the
        // remaining gap between start and end groups (clipped away on overflow).
        let beside = |used: f32| {
            if used > 0.0 {
                metrics.gap
            } else {
                metrics.padding_x
            }
        };
        let content_x = start + beside(start);
        let room = if axis == Axis::Vertical || overflow > 0.0 || across <= 0.0 {
            0.0
        } else {
            (total - content_x - ends - beside(ends)).max(0.0)
        };
        for index in 0..cx.len() {
            match cx.measurement().key(index)? {
                "help" => place_help(cx, index, size)?,
                "menu" => cx.place(index, Rect::from_size(size))?,
                _ => place_content(cx, index, (content_x, room), across)?,
            }
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = self.size.get();
        p.with_part(PaintPart::Frame, |p| {
            p.fill_rect(Rect::from_size(size), p.color(ColorRole::Background));
        });
        // A rule along the side towards the panels.
        let line = p.metric(MetricRole::BorderWidth);
        let (axis, across) = (self.axis(), self.axis().across(size));
        let side = if self.edge.leads() {
            (across - line).max(0.0)
        } else {
            0.0
        };
        let rule = axis.rect((0.0, side), (axis.along(size), line))?;
        p.fill_line(rule, p.color(ColorRole::Divider));
        let shape = control_shape(p)?;
        let model = self.link.model();
        for placed in self.placed.borrow().iter() {
            if placed.rect.intersection(Rect::from_size(size)).is_empty() {
                continue;
            }
            let expanded = model.borrow().is_expanded(&placed.key);
            let allowed = self.is_allowed(&placed.key);
            let armed = self
                .armed
                .as_ref()
                .is_some_and(|armed| armed.key == placed.key)
                || self.dragging.as_ref() == Some(&placed.key);
            // The fills keep inside the button's cell, so the stripe's rule
            // stays visible and neighbouring buttons, also those of the
            // stripe this one meets at a corner, stay apart.
            let face = inset(placed.rect, p.metric(MetricRole::FocusWidth))?;
            let raised = armed || self.hovered.as_ref() == Some(&placed.key);
            let fill = if expanded {
                Some(ColorRole::TabSelected)
            } else {
                (allowed && raised).then_some(ColorRole::SurfaceHover)
            };
            if let Some(fill) = fill {
                p.with_part(PaintPart::Frame, |p| {
                    p.fill_shape(face, shape, p.color(fill))
                })?;
            }
            let color = p.color(if !allowed {
                ColorRole::Muted
            } else if expanded {
                // The foreground paired with the TabSelected fill.
                ColorRole::OnTab
            } else {
                ColorRole::OnSurface
            });
            if let Some((icon, rect)) = &placed.icon {
                p.icon(icon.clone(), *rect, color)?;
            }
            if let Some((text, point)) = &placed.name {
                text.paint(p, *point, color)?;
            }
            if self.focused && self.active.as_ref() == Some(&placed.key) {
                focus_ring(p, face)?;
            }
        }
        Ok(())
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        // Painted above stripe content so inline widgets cannot obscure the
        // drop insertion line during a stripe button drag.
        if let Some(along) = self.indicator {
            let width = p.metric(MetricRole::FocusWidth);
            let start = (along - width / 2.0).max(0.0);
            let across = self.axis().across(self.size.get());
            let line = self.axis().rect((start, 0.0), (width, across))?;
            p.fill_rect(line, p.color(ColorRole::Primary));
        }
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if let PointerKind::Scroll(delta) = event.kind() {
            let delta = if self.axis() == Axis::Vertical || delta.x() == 0.0 {
                delta.y()
            } else {
                delta.x()
            };
            if !self.scroll_to(self.offset.get() + delta) {
                return Ok(InputOutcome::Ignored);
            }
            self.armed = None;
            self.indicator = None;
            if self.dragging.is_none() {
                cx.release_pointer();
            }
            cx.invalidate(Invalidation::Layout);
            return Ok(InputOutcome::Handled);
        }
        let rest = resting_point(cx).filter(|_| event.kind() != PointerKind::Leave);
        let over = rest.and_then(|point| self.button_at(point));
        if over != self.hovered {
            self.hovered = over.clone();
            // A refresh after layout is not the pointer moving.
            self.help_moved |= event.kind() == PointerKind::Move && !event.is_refresh();
            cx.invalidate(Invalidation::Paint);
        }
        match event.kind() {
            // A secondary press on a button opens its options; on the
            // stripe's empty space it opens nothing.
            PointerKind::Press(PointerButton::Secondary) => {
                let Some((key, at)) = over.zip(rest) else {
                    return Ok(InputOutcome::Ignored);
                };
                self.open_menu(cx, &key, at)
            }
            PointerKind::Press(PointerButton::Primary) => {
                let Some(key) = over.filter(|key| self.is_allowed(key) || self.may_drag(key))
                else {
                    return Ok(InputOutcome::Ignored);
                };
                if self.armed.is_some() || self.dragging.is_some() {
                    return Ok(InputOutcome::Handled);
                }
                let can_toggle = self.is_allowed(&key);
                let press = |window: &Window| Armed {
                    key: key.clone(),
                    incarnation: window.incarnation,
                    by: Press::Pointer {
                        at: event.position(),
                        expanded: window.expanded,
                        can_toggle,
                    },
                };
                let Some(armed) = self.link.model().borrow().window(&key).map(press) else {
                    return Ok(InputOutcome::Handled);
                };
                cx.capture_pointer()?;
                self.armed = Some(armed);
                if can_toggle {
                    // Pointer dispatch already focused the stripe. Explicit
                    // focus would scroll its entire bounds into view.
                    self.active = Some(key);
                }
                cx.invalidate(Invalidation::Paint);
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(PointerButton::Primary) => {
                let Some(armed) = self.armed.clone() else {
                    return Ok(InputOutcome::Ignored);
                };
                let Press::Pointer {
                    expanded,
                    can_toggle,
                    ..
                } = armed.by
                else {
                    return Ok(InputOutcome::Ignored);
                };
                self.armed = None;
                cx.release_pointer();
                cx.invalidate(Invalidation::Paint);
                let same = self
                    .armed_window(&self.link.model().borrow(), &armed)
                    .is_some();
                if same && can_toggle && over.as_ref() == Some(&armed.key) {
                    self.activate(cx, &armed.key, Some(expanded))?;
                }
                Ok(InputOutcome::Handled)
            }
            PointerKind::Move => {
                let Some(armed) = self.armed.clone() else {
                    return Ok(InputOutcome::Ignored);
                };
                let Press::Pointer { at, .. } = armed.by else {
                    return Ok(InputOutcome::Ignored);
                };
                if self.may_drag(&armed.key) && event.position().distance(at) >= DRAG_THRESHOLD {
                    self.start_drag(cx, armed)?;
                }
                Ok(InputOutcome::Handled)
            }
            PointerKind::Leave if self.armed.is_some() => Ok(InputOutcome::Handled),
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn drag_event(
        &mut self,
        cx: &mut EventContext,
        event: &DragEvent<'_>,
    ) -> Result<DropResponse, RuntimeError> {
        let model = self.link.model();
        let Some(drag) = event
            .payload()
            .downcast_ref::<ButtonDrag>()
            .filter(|drag| Weak::ptr_eq(&drag.layout, &Rc::downgrade(&model)))
        else {
            return Ok(DropResponse::Rejected);
        };
        if event.phase() == DragPhase::Leave || event.role() == DragRole::Observer {
            set_hovered(cx, &mut self.indicator, None);
            self.drag_scroll.stop(cx);
            return Ok(DropResponse::Rejected);
        }
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(DropResponse::Rejected);
        };
        // Resting near an edge of an overflowing stripe scrolls it, as the
        // lists do, so a button can be dropped beyond the shown part.
        let viewport = self.viewport();
        let speed = if event.phase() == DragPhase::Drop || self.extent.get() <= viewport {
            0.0
        } else {
            edge_step(self.axis().coordinate(point), viewport)
        };
        self.drag_scroll.aim(cx, speed)?;
        let (group, index, line) = self.drop_target(&drag.key, point);
        // Within its own group a drop reorders; anywhere else it moves. The
        // drag permission is checked again, so revoking it during a drag
        // forbids the drop.
        let permission = {
            let model = model.borrow();
            let Some(window) = model.same_window(&drag.key, drag.incarnation) else {
                return Ok(DropResponse::Rejected);
            };
            let placement = if window.edge == self.edge && window.group == group {
                Capability::Reorder
            } else {
                Capability::Move
            };
            model
                .permission(&drag.key, Capability::Drag)
                .and(model.permission(&drag.key, placement))
        };
        if !permission.get()? {
            set_hovered(cx, &mut self.indicator, None);
            return Ok(DropResponse::Forbidden);
        }
        if event.phase() == DragPhase::Drop {
            set_hovered(cx, &mut self.indicator, None);
            model::change(&model, |model| {
                let (edge, index) = (self.edge, Some(index));
                Ok(model.move_window(&drag.key, edge, group, index, ChangeOrigin::User))
            })?;
        } else {
            set_hovered(cx, &mut self.indicator, Some(line));
        }
        Ok(DropResponse::Accepted(DropOperation::Move))
    }
    fn drag_finished(&mut self, cx: &mut EventContext, _: DragOutcome) -> Result<(), RuntimeError> {
        self.dragging = None;
        self.indicator = None;
        self.drag_scroll.stop(cx);
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let Some(step) = self.drag_scroll.due(cx.drag_active()) else {
            return Ok(());
        };
        // The buttons move under a still pointer; the runtime resolves the drag
        // again after this layout and the insertion line follows.
        if self.scroll_to(self.offset.get() + step) {
            cx.invalidate(Invalidation::Layout);
            self.drag_scroll.repeat(cx, step)?;
        }
        Ok(())
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if !cx.focused() {
            return Ok(InputOutcome::Ignored);
        }
        if matches!(control, KeyCode::Enter | KeyCode::Space)
            && key_result(control, self.armed.is_some(), cx.modifiers()) == InputOutcome::Ignored
        {
            return Ok(InputOutcome::Ignored);
        }
        // The context-menu key opens the current button's options, at the
        // button.
        if event.transition == KeyTransition::Pressed && event.requests_context_menu(cx.modifiers())
        {
            let target = self.active.clone().and_then(|key| {
                let placed = self.placed.borrow();
                let rect = find(&placed, Some(&key))?.rect;
                Some((key, rect.center()))
            });
            return match target {
                Some((key, at)) => self.open_menu(cx, &key, at),
                None => Ok(InputOutcome::Ignored),
            };
        }
        match control {
            KeyCode::Escape => {
                if self.armed.take().is_some() {
                    cx.release_pointer();
                    cx.invalidate(Invalidation::Paint);
                    Ok(InputOutcome::Handled)
                } else {
                    Ok(InputOutcome::Ignored)
                }
            }
            KeyCode::Enter | KeyCode::Space => match event.transition {
                KeyTransition::Pressed if self.armed.is_none() => {
                    let model = self.link.model();
                    let model = model.borrow();
                    let active = self.active.as_deref().filter(|key| self.is_allowed(key));
                    if let Some(window) = active.and_then(|key| model.window(key)) {
                        self.armed = Some(Armed {
                            key: window.key.clone(),
                            incarnation: window.incarnation,
                            by: Press::Key(event.code),
                        });
                        cx.invalidate(Invalidation::Paint);
                    }
                    Ok(InputOutcome::Handled)
                }
                KeyTransition::Released => {
                    let held = |armed: &mut Armed| matches!(armed.by, Press::Key(code) if code == event.code);
                    if let Some(armed) = self.armed.take_if(held) {
                        cx.invalidate(Invalidation::Paint);
                        let model = self.link.model();
                        let same = self.armed_window(&model.borrow(), &armed).is_some();
                        if same {
                            self.activate(cx, &armed.key, None)?;
                        }
                    }
                    Ok(InputOutcome::Handled)
                }
                _ => Ok(InputOutcome::Handled),
            },
            // Modified navigation chords are left to command bindings.
            _ => match SetKey::of(&[self.axis()], keys, event) {
                Some(key)
                    if event.transition.is_down() && self.armed.is_none() && self.step(cx, key) =>
                {
                    Ok(InputOutcome::Handled)
                }
                _ => Ok(InputOutcome::Ignored),
            },
        }
    }
    fn input_reset(&mut self) {
        // Ends a pending press and drop indication. The button under the
        // pointer stays: cancelled input is not the pointer leaving, which
        // `hover_changed` and a leave event report, and help dismissed by a
        // press must not take it for that.
        self.armed = None;
        self.indicator = None;
    }
    fn focus_gained(&mut self, _: &mut EventContext) {
        self.focused = true;
        self.take_focus();
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.focused = false;
        self.help.focus_left();
        self.cancel_input(cx);
        // Focus that moved into the stripe's own context menu has not left
        // the stripe; `focus_within_changed` tells when it has.
        if !self.menu.is_open()? {
            self.give_up_focus();
        }
        Ok(())
    }
    fn focus_within_changed(
        &mut self,
        _: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        // Only focus on the stripe's own buttons or open context menu keeps
        // overlays open; focus inside inline stripe content dismisses them.
        if within && (self.focused || self.menu.is_open()?) {
            self.take_focus();
        } else {
            self.give_up_focus();
        }
        Ok(())
    }
    fn visibility_changed(&mut self, visible: bool) {
        // Hiding and unmounting send no focus-loss notification.
        if !visible {
            self.give_up_focus();
        }
    }
    fn unmounted(&mut self) {
        self.give_up_focus();
    }
    fn inspect(&self) -> ComponentDetails {
        let model = self.link.model();
        let model = model.borrow();
        // Each button's rectangle as the last arrangement placed it, scrolled
        // with the stripe, which painting and hit testing use; a button
        // scrolled out of view is clipped away by inspection.
        let placed = self.placed.borrow();
        let items = self
            .buttons()
            .0
            .into_iter()
            .map(|ButtonSpec { key, title, .. }| {
                let expanded = model.is_expanded(&key);
                let allowed = self.is_allowed(&key);
                let item = SemanticItem::new(title)
                    .selected(self.active.as_ref() == Some(&key))
                    .disabled(!allowed)
                    .expanded(expanded);
                let item = match find(&placed, Some(&key)) {
                    Some(placed) => item.local_bounds(placed.rect),
                    None => item,
                };
                if allowed {
                    item.action(if expanded {
                        SemanticAction::Collapse
                    } else {
                        SemanticAction::Expand
                    })
                } else {
                    item
                }
            })
            .collect::<Vec<_>>();
        let has_help = if placed.is_empty() {
            !model.names
                && items
                    .iter()
                    .any(|item| item.name.as_deref().is_some_and(|n| !n.trim().is_empty()))
        } else {
            placed.iter().any(|button| {
                !button.named
                    && model
                        .window(&button.key)
                        .is_some_and(|window| !window.title.trim().is_empty())
            })
        };
        let mut details = ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Toolbar)
                    .name(self.name.as_str())
                    .items(items)
                    .provides_help(has_help),
            ),
            ..ComponentDetails::default()
        };
        details
            .properties
            .insert("names".into(), InspectValue::Bool(model.names));
        details.properties.insert(
            "scroll_offset".into(),
            InspectValue::from(self.offset.get()),
        );
        details.properties.insert(
            "help_open".into(),
            InspectValue::Bool(self.child_visible("help")),
        );
        details.properties.insert(
            "help_text".into(),
            InspectValue::Text(self.help_text.borrow().clone()),
        );
        details
    }
}
