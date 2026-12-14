//! The stripe of buttons along an edge that expands and collapses the edge's
//! tool windows.
use super::model::{self, Link};
use super::{StripeGroup, ToolEdge};
use crate::*;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

/// The input that armed a button, and which button it armed.
#[derive(Clone, PartialEq)]
enum Armed {
    /// A pointer press: where it was, in window coordinates, and whether the
    /// tool window was expanded then. A click sets the opposite, so an
    /// overlay panel that hid when the press took focus from it stays hidden.
    Pointer {
        key: String,
        incarnation: u64,
        at: Point,
        expanded: bool,
        /// Whether releasing without dragging may still toggle; permanently
        /// cleared if toggle permission is revoked during the press.
        can_toggle: bool,
    },
    Key(KeyCode, String, u64),
}
impl Armed {
    fn key(&self) -> &str {
        match self {
            Self::Pointer { key, .. } | Self::Key(_, key, _) => key,
        }
    }
}

/// What the user may do with one button's tool window, read at update.
#[derive(Clone, Copy, Default)]
struct Rights {
    toggle: bool,
    /// Drag the button: the drag permission and a move or reorder permission.
    drag: bool,
    /// Any options-menu action (move, reorder, overlay, float, detach) is allowed.
    options: bool,
}

/// The drag payload of a stripe button: which layout, by its shared state,
/// and which tool window. Stripes of other layouts reject it. The state is
/// held weakly: it is only compared, and a weak handle cannot be taken for a
/// later layout allocated at the same address.
pub(super) struct ButtonDrag {
    layout: std::rc::Weak<RefCell<model::Model>>,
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
    /// Logical pixels per tick that a drag resting near an edge of an
    /// overflowing stripe scrolls it by: negative towards the start.
    autoscroll: f32,
    reveal_active: Cell<bool>,
    geometry: Option<(Vec<ButtonSpec>, bool)>,
    /// The stripe's name from the installed string table.
    name: String,
    /// Delayed help naming one button: the one under the pointer, or the
    /// current one while the stripe has keyboard focus.
    help: crate::popover::HelpTimer,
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
            autoscroll: 0.0,
            reveal_active: Cell::new(true),
            geometry: None,
            name: UiStrings::english().text(edge.stripe_role()).to_owned(),
            help: crate::popover::HelpTimer::default(),
            help_text: Rc::new(RefCell::new(String::new())),
            help_part: None,
            help_moved: false,
            content,
            menu: Rc::default(),
            menu_shown: false,
        }
    }
    const fn content_workspace_slot(edge: ToolEdge) -> &'static str {
        match edge {
            ToolEdge::Top => "stripe-top",
            ToolEdge::Bottom => "stripe-bottom",
            ToolEdge::Left | ToolEdge::Right => "stripe-content",
        }
    }
    const fn content_slot_key(edge: ToolEdge) -> &'static str {
        match edge {
            ToolEdge::Top => "top-stripe-content",
            ToolEdge::Bottom => "bottom-stripe-content",
            ToolEdge::Left | ToolEdge::Right => "stripe-content",
        }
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
        let (Some(open), Some(generation)) = (
            self.menu.open.borrow().clone(),
            self.menu.generation.borrow().clone(),
        ) else {
            return Ok(InputOutcome::Ignored);
        };
        *self.menu.target.borrow_mut() = Some(key.to_owned());
        generation.set(generation.get()?.wrapping_add(1))?;
        open.set(true)?;
        self.menu.at.set(at);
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
        if self
            .placed
            .borrow()
            .iter()
            .any(|placed| &placed.key == key && placed.named)
        {
            return String::new();
        }
        self.link
            .model()
            .borrow()
            .window(key)
            .map(|window| window.title.clone())
            .unwrap_or_default()
    }
    /// The edge's buttons, start group first, each in description order.
    fn buttons(&self) -> (Vec<ButtonSpec>, bool) {
        let model = self.link.model();
        let model = model.borrow();
        let mut buttons: Vec<ButtonSpec> = model
            .windows
            .iter()
            .filter(|window| window.edge == self.edge)
            .map(|window| ButtonSpec {
                key: window.key.clone(),
                title: window.title.clone(),
                icon: window.icon.clone(),
                group: window.group,
            })
            .collect();
        buttons.sort_by_key(|button| button.group == StripeGroup::End);
        (buttons, model.names)
    }
    fn keys(&self) -> Vec<String> {
        self.buttons()
            .0
            .into_iter()
            .map(|button| button.key)
            .collect()
    }
    fn is_allowed(&self, key: &str) -> bool {
        self.rights.get(key).is_some_and(|rights| rights.toggle)
    }
    fn may_drag(&self, key: &str) -> bool {
        self.rights.get(key).is_some_and(|rights| rights.drag)
    }
    /// How fast a drag at `point` scrolls an overflowing stripe, with the
    /// lists' zone and speed.
    fn autoscroll_at(&self, point: Point) -> f32 {
        let main = if self.edge.vertical() {
            self.size.get().height()
        } else {
            self.size.get().width()
        };
        if self.extent.get() <= main {
            return 0.0;
        }
        let zone = crate::virtual_list::AUTOSCROLL_ZONE.min(main / 3.0);
        if zone <= 0.0 {
            return 0.0;
        }
        let along = self.along(point);
        let depth = if along < zone {
            -(zone - along.max(0.0)) / zone
        } else if along > main - zone {
            (along.min(main) - (main - zone)) / zone
        } else {
            0.0
        };
        depth * crate::virtual_list::AUTOSCROLL_STEP
    }
    /// Starts, retargets or stops the autoscroll for a drag at `speed`.
    fn set_autoscroll(&mut self, cx: &mut EventContext, speed: f32) -> Result<(), RuntimeError> {
        if speed != 0.0 && self.autoscroll == 0.0 {
            cx.set_timer(crate::virtual_list::AUTOSCROLL_INTERVAL)?;
        } else if speed == 0.0 && self.autoscroll != 0.0 {
            cx.cancel_timer();
        }
        self.autoscroll = speed;
        Ok(())
    }
    /// Along the stripe: the coordinate of a point and the span of a rect.
    fn along(&self, point: Point) -> f32 {
        if self.edge.vertical() {
            point.y()
        } else {
            point.x()
        }
    }
    fn span(&self, rect: Rect) -> (f32, f32) {
        if self.edge.vertical() {
            (rect.y(), rect.y() + rect.height())
        } else {
            (rect.x(), rect.x() + rect.width())
        }
    }
    /// Where dropping `dragged` at `point` (local) would put it: the group,
    /// the position among that group's other buttons, and the coordinate
    /// along the stripe where the insertion line goes.
    fn drop_target(&self, dragged: &str, point: Point) -> (StripeGroup, usize, f32) {
        let placed = self.placed.borrow();
        let others: Vec<&Placed> = placed
            .iter()
            .filter(|placed| placed.key != dragged)
            .collect();
        let total = if self.edge.vertical() {
            self.size.get().height()
        } else {
            self.size.get().width()
        };
        let starts: Vec<&&Placed> = others
            .iter()
            .filter(|p| p.group == StripeGroup::Start)
            .collect();
        let ends: Vec<&&Placed> = others
            .iter()
            .filter(|p| p.group == StripeGroup::End)
            .collect();
        let start_end = starts.last().map_or(0.0, |p| self.span(p.rect).1);
        let end_begin = ends.first().map_or(total, |p| self.span(p.rect).0);
        let along = self.along(point);
        let group = if along >= (start_end + end_begin) / 2.0 {
            StripeGroup::End
        } else {
            StripeGroup::Start
        };
        let members = if group == StripeGroup::Start {
            &starts
        } else {
            &ends
        };
        let index = members
            .iter()
            .filter(|p| {
                let (a, b) = self.span(p.rect);
                (a + b) / 2.0 < along
            })
            .count();
        let line = match members.get(index) {
            Some(p) => self.span(p.rect).0,
            None => match members.last() {
                Some(p) => self.span(p.rect).1,
                None if group == StripeGroup::Start => start_end,
                None => end_begin,
            },
        };
        (group, index, line)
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
        if !self.is_allowed(key) {
            return Ok(());
        }
        let model = self.link.model();
        model::check_writable(&model)?;
        let (expanded, panel) = {
            let mut model = model.borrow_mut();
            let expanded = !was.unwrap_or_else(|| model.is_expanded(key));
            model.set_expanded(key, expanded, ChangeOrigin::User);
            (expanded, model.panels.get(key).cloned())
        };
        if expanded && let Some(panel) = panel {
            cx.request_focus_within(&panel)?;
        }
        cx.invalidate(Invalidation::Paint);
        model::touch(&model)
    }
    /// Moves the active button by an arrow, Home or End key.
    fn step(&mut self, cx: &mut EventContext, code: KeyCode) -> bool {
        let keys = self.keys();
        if keys.is_empty() {
            return false;
        }
        let (back, forward) = if self.edge.vertical() {
            (KeyCode::ArrowUp, KeyCode::ArrowDown)
        } else {
            (KeyCode::ArrowLeft, KeyCode::ArrowRight)
        };
        let current = self
            .active
            .as_ref()
            .and_then(|active| keys.iter().position(|key| key == active))
            .unwrap_or(0);
        let next = match code {
            code if code == back => crate::support::wrapping_step(current, keys.len(), false),
            code if code == forward => crate::support::wrapping_step(current, keys.len(), true),
            KeyCode::Home => 0,
            KeyCode::End => keys.len() - 1,
            _ => return false,
        };
        let needs_reveal = self
            .placed
            .borrow()
            .iter()
            .find(|placed| placed.key == keys[next])
            .is_none_or(|placed| {
                let (a, b) = self.span(placed.rect);
                let viewport = if self.edge.vertical() {
                    self.size.get().height()
                } else {
                    self.size.get().width()
                };
                if b - a > viewport {
                    a != 0.0
                } else {
                    a < 0.0 || b > viewport
                }
            });
        if self.active.as_ref() != Some(&keys[next]) || needs_reveal {
            self.active = Some(keys[next].clone());
            self.reveal_active.set(true);
            cx.invalidate(Invalidation::Layout);
        }
        true
    }
    /// Ends a pending press and drop indication. The button under the
    /// pointer stays: cancelled input is not the pointer leaving, which
    /// `hover_changed` and a leave event report, and help dismissed by a
    /// press must not take it for that.
    fn reset_input(&mut self) {
        self.armed = None;
        self.indicator = None;
    }
}

/// `rect` drawn in by `by` on every side, or `rect` where it is too small.
fn inset(rect: Rect, by: f32) -> Result<Rect, DrawError> {
    let [x, y, width, height] = rect.values();
    if width <= 2.0 * by || height <= 2.0 * by {
        return Ok(rect);
    }
    Ok(Rect::new(
        x + by,
        y + by,
        width - 2.0 * by,
        height - 2.0 * by,
    )?)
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
    vertical: bool,
    button: &ButtonSpec,
    names: bool,
) -> Result<Laid, RuntimeError> {
    let show_name = names || button.icon.is_none();
    let name_width = metrics.control * 3.0;
    // A vertical stripe gives a name a fixed width and cuts it with an
    // ellipsis; a horizontal stripe gives it the room it needs. Both set it
    // in the same style.
    let mut named = show_name;
    let name = show_name
        .then(|| {
            if vertical {
                let fitted = cx.fitted_text(
                    &button.title,
                    name_width,
                    TextStyle::Caption,
                    TextOverflow::Ellipsis,
                )?;
                named = !fitted.is_truncated();
                Ok::<_, RuntimeError>(fitted.into_layout())
            } else {
                cx.text(&button.title, None, TextStyle::Caption)
            }
        })
        .transpose()?;
    let icon_side = metrics.icon.min(metrics.control);
    let has_icon = button.icon.is_some();
    if vertical {
        let name_size = name.as_ref().map_or(Size::ZERO, |text| text.size());
        let width = metrics
            .control
            .max(name_size.width() + 2.0 * metrics.padding_x);
        let icon_height = if has_icon { metrics.control } else { 0.0 };
        let name_height = if name.is_some() {
            name_size.height() + metrics.padding_y
        } else {
            0.0
        };
        let height = (icon_height + name_height).max(metrics.control);
        let icon = has_icon
            .then(|| {
                Rect::new(
                    (width - icon_side) / 2.0,
                    (metrics.control - icon_side) / 2.0,
                    icon_side,
                    icon_side,
                )
            })
            .transpose()?;
        let name = name
            .map(|text| -> Result<_, RuntimeError> {
                let point = Point::new(
                    (width - text.size().width()) / 2.0,
                    if has_icon {
                        icon_height
                    } else {
                        (height - text.size().height()) / 2.0
                    },
                )?;
                Ok((text, point))
            })
            .transpose()?;
        Ok(Laid {
            size: Size::new(width, height)?,
            icon,
            name,
            named,
        })
    } else {
        let name_size = name.as_ref().map_or(Size::ZERO, |text| text.size());
        let icon_width = if has_icon { icon_side } else { 0.0 };
        let between = if has_icon && name.is_some() {
            metrics.gap
        } else {
            0.0
        };
        let content = icon_width + between + name_size.width();
        let width = if name.is_some() {
            content + 2.0 * metrics.padding_x
        } else {
            metrics.control
        };
        let height = metrics.frame.height(name_size.height());
        let start = (width - content) / 2.0;
        let icon = has_icon
            .then(|| Rect::new(start, (height - icon_side) / 2.0, icon_side, icon_side))
            .transpose()?;
        let name = name
            .map(|text| -> Result<_, RuntimeError> {
                let point = Point::new(
                    start + icon_width + between,
                    (height - text.size().height()) / 2.0,
                )?;
                Ok((text, point))
            })
            .transpose()?;
        Ok(Laid {
            size: Size::new(width, height)?,
            icon,
            name,
            named,
        })
    }
}

impl Stripe {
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
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The buttons come from the shared model, which the layout updates.
        // Keep an armed press across same-edge redescription; `update` cancels
        // it if the button disappeared or lost permission.
        if self.edge != next.edge {
            self.reset_input();
            self.edge = next.edge;
        }
        Some(Invalidation::Layout)
    }
    fn take_children(&mut self) -> Vec<Element> {
        let mut children = vec![
            crate::inline_controls::shared_help_child(self.help_text.clone()),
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
            children.push(
                Element::new(Self::content_slot_key(self.edge), Container::new(content))
                    .slot(Self::content_workspace_slot(self.edge)),
            );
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
        if !hovered && self.hovered.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.name = cx.strings()?.text(self.edge.stripe_role()).to_owned();
        let model = self.link.model();
        let edge = self.edge;
        // The buttons compare their titles below, which relayouts on change.
        model::read_titles(&model, cx, |window| window.edge == edge)?;
        type Permissions = (
            String,
            Permission,
            Permission,
            Permission,
            Permission,
            Permission,
            Permission,
            Permission,
        );
        let permissions: Vec<Permissions> = {
            let model = model.borrow();
            model
                .windows
                .iter()
                .filter(|window| window.edge == self.edge)
                .map(|window| {
                    let key = &window.key;
                    (
                        key.clone(),
                        model.toggle_permission(key),
                        model.drag_permission(key),
                        model.move_permission(key),
                        model.reorder_permission(key),
                        model.overlay_permission(key),
                        model.float_permission(key),
                        model.detach_permission(key),
                    )
                })
                .collect()
        };
        let revision = model::revision(&model, cx);
        cx.read_paint(&revision)?;
        self.rights.clear();
        for (key, toggle, drag, movable, reorderable, overlayable, floatable, detachable) in
            permissions
        {
            let toggle = toggle.read_paint(cx)?;
            let drag = drag.read_paint(cx)?;
            let movable = movable.read_paint(cx)?;
            let reorderable = reorderable.read_paint(cx)?;
            let overlayable = overlayable.read_paint(cx)?;
            let floatable = floatable.read_paint(cx)?;
            let detachable = detachable.read_paint(cx)?;
            self.rights.insert(
                key,
                Rights {
                    toggle,
                    drag: drag && (movable || reorderable),
                    options: movable || reorderable || overlayable || floatable || detachable,
                },
            );
        }
        let geometry = self.buttons();
        let geometry_changed = self.geometry.as_ref() != Some(&geometry);
        self.geometry = Some(geometry);
        let keys = self.keys();
        if self
            .hovered
            .as_ref()
            .is_some_and(|hovered| !keys.contains(hovered))
        {
            self.hovered = None;
        }
        let old_active = self.active.clone();
        if !self
            .active
            .as_ref()
            .is_some_and(|active| keys.contains(active))
        {
            self.active = keys.first().cloned();
        }
        let mut cancel_armed = false;
        let armed_matches = |key: &str, incarnation: u64| {
            model
                .borrow()
                .window(key)
                .is_some_and(|window| window.incarnation == incarnation && window.edge == self.edge)
        };
        match &mut self.armed {
            Some(Armed::Pointer {
                key,
                incarnation,
                can_toggle,
                ..
            }) => {
                if !armed_matches(key, *incarnation) {
                    cancel_armed = true;
                } else {
                    let rights = self.rights.get(key.as_str()).copied().unwrap_or_default();
                    if !rights.toggle {
                        *can_toggle = false;
                    }
                    if !*can_toggle && !rights.drag {
                        cancel_armed = true;
                    }
                }
            }
            Some(Armed::Key(_, key, incarnation))
                if !armed_matches(key, *incarnation)
                    || !self
                        .rights
                        .get(key.as_str())
                        .is_some_and(|rights| rights.toggle) =>
            {
                cancel_armed = true;
            }
            Some(Armed::Key(..)) | None => {}
        }
        if cancel_armed {
            self.armed = None;
            cx.cancel_input();
        }
        let focused = cx.focused();
        if geometry_changed || self.active != old_active {
            self.reveal_active.set(true);
            cx.request_layout();
        }
        self.focused = focused;
        // The context menu's bindings exist from the first update, so an
        // event can open it; reading `open` hides it again once a row,
        // Escape or an outside press closed it.
        if self.menu.open.borrow().is_none() {
            *self.menu.open.borrow_mut() = Some(cx.signal(false));
            *self.menu.generation.borrow_mut() = Some(cx.signal(0));
        }
        let (open, generation) = (
            self.menu.open.borrow().clone(),
            self.menu.generation.borrow().clone(),
        );
        self.menu_shown = match (open, generation) {
            (Some(open), Some(generation)) => {
                // An opening whose tool window is gone, moved to another
                // stripe or lost its last option is over.
                let generation = cx.read(&generation)?;
                if cx.read(&open)? {
                    let revision = model::revision(&model, cx);
                    cx.read(&revision)?;
                    self.menu.live(&model.borrow(), self.edge, generation)
                } else {
                    false
                }
            }
            _ => false,
        };
        // Help names the button under the pointer, or the current one under
        // keyboard focus; each button is its own anchor. A drag shows none.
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
            self.help.update_silent(hovered, focused);
            Ok(())
        } else {
            self.help.update(cx, hovered, focused)
        }
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let metrics = Metrics::read(cx);
        let vertical = self.edge.vertical();
        let (buttons, names) = self.buttons();
        let (mut along, mut across): (f32, f32) = (0.0, metrics.control);
        for button in &buttons {
            let laid = lay_out(cx, metrics, vertical, button, names)?;
            if vertical {
                along += laid.size.height();
                across = across.max(laid.size.width());
            } else {
                along += laid.size.width();
                across = across.max(laid.size.height());
            }
        }
        Ok(if vertical {
            Size::new(across, along)?
        } else {
            Size::new(along, across)?
        })
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let m = cx.measurement();
        let metrics = Metrics::read(m);
        let vertical = self.edge.vertical();
        let (buttons, names) = self.buttons();
        let mut placed = Vec::with_capacity(buttons.len());
        let laid: Vec<Laid> = buttons
            .iter()
            .map(|button| lay_out(m, metrics, vertical, button, names))
            .collect::<Result<_, _>>()?;
        let (across, total) = if vertical {
            (size.width(), size.height())
        } else {
            (size.height(), size.width())
        };
        let length = |laid: &Laid| {
            if vertical {
                laid.size.height()
            } else {
                laid.size.width()
            }
        };
        let extent: f32 = laid.iter().map(length).sum();
        let overflow = (extent - total).max(0.0);
        self.extent.set(extent);
        let mut scroll = self.offset.get().clamp(0.0, overflow);
        if (self.reveal_active.replace(false) || self.focused && size != self.size.get())
            && overflow > 0.0
        {
            let mut at = 0.0;
            for (button, laid) in buttons.iter().zip(&laid) {
                let end = at + length(laid);
                if self.active.as_ref() == Some(&button.key) {
                    // A button longer than the viewport reveals its leading edge.
                    if length(laid) > total || at < scroll {
                        scroll = at;
                    } else if end > scroll + total {
                        scroll = end - total;
                    }
                    break;
                }
                at = end;
            }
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
            let length = if vertical {
                laid.size.height()
            } else {
                laid.size.width()
            };
            let offset = if button.group == StripeGroup::End {
                let offset = end;
                end += length;
                offset
            } else {
                let offset = start;
                start += length;
                offset
            };
            let offset = offset - self.offset.get();
            // Every button spans the stripe, so the buttons of one stripe
            // are equally wide whatever their names, with the content
            // centered in it.
            let (rect, dx, dy) = if vertical {
                let width = across.max(laid.size.width());
                (
                    Rect::new(0.0, offset, width, laid.size.height())?,
                    (width - laid.size.width()) / 2.0,
                    offset,
                )
            } else {
                let height = across.max(laid.size.height());
                (
                    Rect::new(offset, 0.0, laid.size.width(), height)?,
                    offset,
                    (height - laid.size.height()) / 2.0,
                )
            };
            let shift = |r: Rect| -> Result<Rect, RuntimeError> {
                let [rx, ry, rw, rh] = r.values();
                Ok(Rect::new(rx + dx, ry + dy, rw, rh)?)
            };
            placed.push(Placed {
                icon: match (button.icon, laid.icon) {
                    (Some(icon), Some(r)) => Some((icon, shift(r)?)),
                    _ => None,
                },
                name: laid
                    .name
                    .map(|(text, point)| -> Result<_, RuntimeError> {
                        Ok((text, Point::new(point.x() + dx, point.y() + dy)?))
                    })
                    .transpose()?,
                named: laid.named,
                group: button.group,
                key: button.key,
                rect,
            });
        }
        // Help anchors to the button it names, as far as the stripe shows it.
        let anchor = self.help_part.as_ref().and_then(|key| {
            placed
                .iter()
                .find(|placed| &placed.key == key)
                .map(|placed| placed.rect.intersection(Rect::from_size(size)))
        });
        if let Some(anchor) = anchor.filter(|anchor| !anchor.is_empty()) {
            cx.set_help_anchor(anchor);
        }
        // Whether the help button shows its whole name decides whether it
        // has help, which the update decided from the previous arrangement.
        let named = |placed: &[Placed]| {
            self.help_part.as_ref().and_then(|key| {
                placed
                    .iter()
                    .find(|placed| &placed.key == key)
                    .map(|placed| placed.named)
            })
        };
        if named(&placed) != named(&self.placed.borrow()) {
            cx.request_update();
        }
        *self.placed.borrow_mut() = placed;
        self.size.set(size);
        // Help: only its size counts, the runtime moves it to its side.
        // The menu child covers the stripe, so its surface opens at a point
        // in the stripe's coordinates. Horizontal stripe content fills the
        // remaining gap between start and end groups (clipped away on overflow).
        let left_gap = if start > 0.0 {
            metrics.gap
        } else {
            metrics.padding_x
        };
        let right_gap = if ends > 0.0 {
            metrics.gap
        } else {
            metrics.padding_x
        };
        let content_x = start + left_gap;
        let content_w = if vertical || overflow > 0.0 {
            0.0
        } else {
            (total - content_x - ends - right_gap).max(0.0)
        };
        for index in 0..cx.len() {
            match cx.measurement().key(index)? {
                "help" => {
                    let help = crate::popover::measure_help(cx, index)?;
                    cx.place(
                        index,
                        Rect::new(0.0, size.height(), help.width(), help.height())?,
                    )?;
                }
                "menu" => {
                    cx.place(index, Rect::new(0.0, 0.0, size.width(), size.height())?)?;
                }
                _ => {
                    if content_w > 0.0 && across > 0.0 {
                        let measured =
                            cx.measure(index, Constraints::new(Some(content_w), Some(across))?)?;
                        let content_h = if measured.height() > 0.0 {
                            measured.height().min(across)
                        } else {
                            across
                        };
                        let content_y = ((across - content_h) / 2.0).max(0.0);
                        let rect = Rect::new(content_x, content_y, content_w, content_h)?;
                        let clip = Rect::new(content_x, 0.0, content_w, across)?;
                        cx.place_clipped(index, rect, clip)?;
                    } else {
                        let natural = cx.measure(index, Constraints::new(None, Some(across))?)?;
                        let box_rect = Rect::new(
                            content_x,
                            0.0,
                            natural.width(),
                            natural.height().min(across),
                        )?;
                        cx.place_clipped(index, box_rect, Rect::new(content_x, 0.0, 0.0, 0.0)?)?;
                    }
                }
            }
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = self.size.get();
        p.fill_rect(
            Rect::new(0.0, 0.0, size.width(), size.height())?,
            p.color(ColorRole::Background),
        );
        let line = p.metric(MetricRole::BorderWidth);
        let rule = match self.edge {
            ToolEdge::Left => Rect::new((size.width() - line).max(0.0), 0.0, line, size.height())?,
            ToolEdge::Right => Rect::new(0.0, 0.0, line, size.height())?,
            ToolEdge::Top => Rect::new(0.0, (size.height() - line).max(0.0), size.width(), line)?,
            ToolEdge::Bottom => Rect::new(0.0, 0.0, size.width(), line)?,
        };
        p.fill_line(rule, p.color(ColorRole::Divider));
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
                .is_some_and(|armed| armed.key() == placed.key)
                || self.dragging.as_ref() == Some(&placed.key);
            let radius = Length::new(p.metric(MetricRole::CornerRadius))?;
            // The fills keep inside the button's cell, so the stripe's rule
            // stays visible and neighbouring buttons, also those of the
            // stripe this one meets at a corner, stay apart.
            let face = inset(placed.rect, p.metric(MetricRole::FocusWidth))?;
            if expanded {
                p.fill_shape(
                    face,
                    Shape::rounded(radius),
                    p.color(ColorRole::TabSelected),
                )?;
            } else if allowed && (armed || self.hovered.as_ref() == Some(&placed.key)) {
                p.fill_shape(
                    face,
                    Shape::rounded(radius),
                    p.color(ColorRole::SurfaceHover),
                )?;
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
                p.focus_ring(face, Shape::rounded(radius))?;
            }
        }
        Ok(())
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        // Painted above stripe content so inline widgets cannot obscure the
        // drop insertion line during a stripe button drag.
        if let Some(along) = self.indicator {
            let size = self.size.get();
            let width = p.metric(MetricRole::FocusWidth);
            let line = if self.edge.vertical() {
                Rect::new(0.0, (along - width / 2.0).max(0.0), size.width(), width)?
            } else {
                Rect::new((along - width / 2.0).max(0.0), 0.0, width, size.height())?
            };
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
            let delta = if self.edge.vertical() || delta.x() == 0.0 {
                delta.y()
            } else {
                delta.x()
            };
            let viewport = if self.edge.vertical() {
                self.size.get().height()
            } else {
                self.size.get().width()
            };
            let next =
                (self.offset.get() + delta).clamp(0.0, (self.extent.get() - viewport).max(0.0));
            if next == self.offset.get() {
                return Ok(InputOutcome::Ignored);
            }
            self.offset.set(next);
            self.reveal_active.set(false);
            self.armed = None;
            self.indicator = None;
            if self.dragging.is_none() {
                cx.release_pointer();
            }
            cx.invalidate(Invalidation::Layout);
            return Ok(InputOutcome::Handled);
        }
        let over = (event.kind() != PointerKind::Leave && cx.pointer_inside())
            .then(|| cx.to_local(event.position()))
            .flatten()
            .and_then(|point| self.button_at(point));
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
                let (Some(key), Some(at)) = (over, cx.to_local(event.position())) else {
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
                cx.capture_pointer()?;
                if self.is_allowed(&key) {
                    cx.request_focus();
                    self.active = Some(key.clone());
                }
                let can_toggle = self.is_allowed(&key);
                let (expanded, incarnation) = {
                    let model = self.link.model();
                    let borrowed = model.borrow();
                    let Some(window) = borrowed.window(&key) else {
                        cx.release_pointer();
                        return Ok(InputOutcome::Handled);
                    };
                    (window.expanded, window.incarnation)
                };
                self.armed = Some(Armed::Pointer {
                    key,
                    incarnation,
                    at: event.position(),
                    expanded,
                    can_toggle,
                });
                cx.invalidate(Invalidation::Paint);
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(PointerButton::Primary) => {
                let Some(Armed::Pointer {
                    key,
                    incarnation,
                    expanded,
                    can_toggle,
                    ..
                }) = self.armed.clone()
                else {
                    return Ok(InputOutcome::Ignored);
                };
                self.armed = None;
                cx.release_pointer();
                cx.invalidate(Invalidation::Paint);
                let same = self
                    .link
                    .model()
                    .borrow()
                    .window(&key)
                    .is_some_and(|w| w.incarnation == incarnation);
                if same && can_toggle && over.as_ref() == Some(&key) {
                    self.activate(cx, &key, Some(expanded))?;
                }
                Ok(InputOutcome::Handled)
            }
            PointerKind::Move => {
                let Some(Armed::Pointer {
                    key,
                    incarnation,
                    at,
                    ..
                }) = self.armed.clone()
                else {
                    return Ok(InputOutcome::Ignored);
                };
                let (dx, dy) = (event.position().x() - at.x(), event.position().y() - at.y());
                if self.may_drag(&key) && dx.hypot(dy) > DRAG_THRESHOLD {
                    let (layout, title) = {
                        let model = self.link.model();
                        let borrowed = model.borrow();
                        let Some(window) = borrowed
                            .window(&key)
                            .filter(|w| w.incarnation == incarnation)
                        else {
                            self.armed = None;
                            cx.release_pointer();
                            return Ok(InputOutcome::Handled);
                        };
                        (Rc::downgrade(&model), window.title.clone())
                    };
                    cx.start_drag(
                        DragPayload::new(ButtonDrag {
                            layout,
                            key: key.clone(),
                            incarnation,
                        }),
                        DropOperation::Move,
                        DragPreview::element(Element::new("tool-window-drag", Label::new(title))),
                    )?;
                    self.armed = None;
                    self.dragging = Some(key);
                    cx.invalidate(Invalidation::Paint);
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
            .filter(|drag| std::rc::Weak::ptr_eq(&drag.layout, &Rc::downgrade(&model)))
        else {
            return Ok(DropResponse::Rejected);
        };
        if event.phase() == DragPhase::Leave || event.role() == DragRole::Observer {
            if self.indicator.take().is_some() {
                cx.invalidate(Invalidation::Paint);
            }
            self.set_autoscroll(cx, 0.0)?;
            return Ok(DropResponse::Rejected);
        }
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(DropResponse::Rejected);
        };
        // Resting near an edge of an overflowing stripe scrolls it, as the
        // lists do, so a button can be dropped beyond the shown part.
        let speed = if event.phase() == DragPhase::Drop {
            0.0
        } else {
            self.autoscroll_at(point)
        };
        self.set_autoscroll(cx, speed)?;
        let (group, index, line) = self.drop_target(&drag.key, point);
        // Within its own group a drop reorders; anywhere else it moves. The
        // drag permission is checked again, so revoking it during a drag
        // forbids the drop.
        let permission = {
            let model = model.borrow();
            let Some(window) = model
                .window(&drag.key)
                .filter(|window| window.incarnation == drag.incarnation)
            else {
                return Ok(DropResponse::Rejected);
            };
            let placement = if window.edge == self.edge && window.group == group {
                model.reorder_permission(&drag.key)
            } else {
                model.move_permission(&drag.key)
            };
            model.drag_permission(&drag.key).and(placement)
        };
        if !permission.get()? {
            if self.indicator.take().is_some() {
                cx.invalidate(Invalidation::Paint);
            }
            return Ok(DropResponse::Forbidden);
        }
        if event.phase() == DragPhase::Drop {
            self.indicator = None;
            cx.invalidate(Invalidation::Paint);
            model::check_writable(&model)?;
            let changed = model.borrow_mut().move_window(
                &drag.key,
                self.edge,
                group,
                Some(index),
                ChangeOrigin::User,
            );
            if changed {
                model::touch(&model)?;
            }
            return Ok(DropResponse::Accepted(DropOperation::Move));
        }
        if self.indicator != Some(line) {
            self.indicator = Some(line);
            cx.invalidate(Invalidation::Paint);
        }
        Ok(DropResponse::Accepted(DropOperation::Move))
    }
    fn drag_finished(&mut self, cx: &mut EventContext, _: DragOutcome) -> Result<(), RuntimeError> {
        self.dragging = None;
        self.indicator = None;
        self.set_autoscroll(cx, 0.0)?;
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if self.autoscroll == 0.0 || !cx.drag_active() {
            self.autoscroll = 0.0;
            return Ok(());
        }
        let viewport = if self.edge.vertical() {
            self.size.get().height()
        } else {
            self.size.get().width()
        };
        let next = (self.offset.get() + self.autoscroll)
            .clamp(0.0, (self.extent.get() - viewport).max(0.0));
        if next == self.offset.get() {
            self.autoscroll = 0.0;
            return Ok(());
        }
        // The buttons move under a still pointer; the runtime resolves the drag
        // again after this layout and the insertion line follows.
        self.offset.set(next);
        self.reveal_active.set(false);
        cx.invalidate(Invalidation::Layout);
        cx.set_timer(crate::virtual_list::AUTOSCROLL_INTERVAL)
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
            && crate::support::key_result(control, self.armed.is_some(), cx.modifiers())
                == InputOutcome::Ignored
        {
            return Ok(InputOutcome::Ignored);
        }
        // The context-menu key opens the current button's options, at the
        // button.
        if event.transition == KeyTransition::Pressed && event.requests_context_menu(cx.modifiers())
        {
            let target = self.active.clone().and_then(|key| {
                let placed = self.placed.borrow();
                let rect = placed.iter().find(|placed| placed.key == key)?.rect;
                let at = Point::new(
                    rect.x() + rect.width() / 2.0,
                    rect.y() + rect.height() / 2.0,
                )
                .ok()?;
                Some((key, at))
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
                    if let Some(key) = self.active.clone().filter(|key| self.is_allowed(key))
                        && let Some(incarnation) = self
                            .link
                            .model()
                            .borrow()
                            .window(&key)
                            .map(|window| window.incarnation)
                    {
                        self.armed = Some(Armed::Key(event.code, key, incarnation));
                        cx.invalidate(Invalidation::Paint);
                    }
                    Ok(InputOutcome::Handled)
                }
                KeyTransition::Released => {
                    if let Some(Armed::Key(code, key, incarnation)) = self.armed.clone()
                        && code == event.code
                    {
                        self.armed = None;
                        cx.invalidate(Invalidation::Paint);
                        let same = self
                            .link
                            .model()
                            .borrow()
                            .window(&key)
                            .is_some_and(|w| w.incarnation == incarnation);
                        if same {
                            self.activate(cx, &key, None)?;
                        }
                    }
                    Ok(InputOutcome::Handled)
                }
                _ => Ok(InputOutcome::Handled),
            },
            code if matches!(
                event.transition,
                KeyTransition::Pressed | KeyTransition::Repeated
            ) && self.armed.is_none()
                // Modified navigation chords are left to command bindings.
                && keys.chord_modifiers(event) == Modifiers::default()
                && self.step(cx, code) =>
            {
                Ok(InputOutcome::Handled)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn input_reset(&mut self) {
        self.reset_input();
    }
    fn focus_gained(&mut self, _: &mut EventContext) {
        self.focused = true;
        self.owns_focus = true;
        self.link.model().borrow_mut().stripe_focus = true;
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.focused = false;
        self.help.focus_left();
        self.cancel_input(cx);
        // Focus that moved into the stripe's own context menu has not left
        // the stripe; `focus_within_changed` tells when it has.
        let menu = match self.menu.open.borrow().as_ref() {
            Some(open) => open.get()?,
            None => false,
        };
        if !menu {
            self.give_up_focus();
        }
        Ok(())
    }
    fn focus_within_changed(
        &mut self,
        _: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        let menu = match self.menu.open.borrow().as_ref() {
            Some(open) => open.get()?,
            None => false,
        };
        // Only focus on the stripe's own buttons or open context menu keeps
        // overlays open; focus inside inline stripe content dismisses them.
        if within && (self.focused || menu) {
            self.owns_focus = true;
            self.link.model().borrow_mut().stripe_focus = true;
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
            .buttons_with(&model)
            .into_iter()
            .map(|(key, title)| {
                let expanded = model.is_expanded(&key);
                let allowed = self.is_allowed(&key);
                let item = SemanticItem::new(title)
                    .selected(self.active.as_ref() == Some(&key))
                    .disabled(!allowed)
                    .expanded(expanded);
                let item = match placed.iter().find(|placed| placed.key == key) {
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
        let mut details = ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Toolbar)
                    .name(self.name.as_str())
                    .items(items),
            ),
            ..ComponentDetails::default()
        };
        details
            .properties
            .insert("names".into(), InspectValue::Bool(model.names));
        details.properties.insert(
            "scroll_offset".into(),
            InspectValue::Number(f64::from(self.offset.get())),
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
impl Stripe {
    fn buttons_with(&self, model: &model::Model) -> Vec<(String, String)> {
        let mut buttons: Vec<&model::Window> = model
            .windows
            .iter()
            .filter(|window| window.edge == self.edge)
            .collect();
        buttons.sort_by_key(|window| window.group == StripeGroup::End);
        buttons
            .into_iter()
            .map(|window| (window.key.clone(), window.title.clone()))
            .collect()
    }
}
