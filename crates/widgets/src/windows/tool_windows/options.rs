//! The options menu in a tool window's panel header: a submenu that moves the
//! tool window to another edge or group and reorders it in its stripe, and
//! rows that switch it between docked and overlay and dock, float or detach
//! it.
//! The same rows make the context menu of its stripe button.
use super::model::{self, Capability, Link, Model, Window};
use super::{EdgeMode, StripeGroup, ToolEdge, ToolWindowMode, ToolWindowOptionIcons};
use crate::{shared::adopt::adopt, *};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) struct Options {
    link: Rc<Link>,
    key: String,
    title: Caption,
    /// The title and what else the menu was built from; it is built again when
    /// one changes, and after a re-description.
    built: Option<(String, Shown)>,
    generation: u64,
}
impl Options {
    pub(super) fn new(link: Rc<Link>, key: String, title: TextSource) -> Self {
        Self {
            link,
            key,
            title: Caption::new(title),
            built: None,
            generation: 0,
        }
    }
}

/// Builds the menu's items. Each row's enabled state follows the model
/// through the shared revision and the permission's bindings, so the menu
/// is not rebuilt, and its trigger keeps focus, when the tool window moves.
struct Builder<'a> {
    link: &'a Rc<Link>,
    strings: &'a UiStrings,
    key: &'a str,
    revision: ReadSignal<u64>,
    floatable: ReadSignal<bool>,
    detachable: ReadSignal<bool>,
}
impl Builder<'_> {
    /// What `read` finds in the tool window, as a binding; `None` once it is
    /// gone.
    fn follow<T: Clone + PartialEq + 'static>(
        &self,
        read: impl Fn(&Model, &Window) -> T + 'static,
    ) -> Result<ReadSignal<Option<T>>, RuntimeError> {
        let (link, key) = (self.link.clone(), self.key.to_owned());
        self.revision.map(move |_| {
            let model = link.model();
            let model = model.borrow();
            model.window(&key).map(|window| read(&model, window))
        })
    }
    /// The action of a row: `change`, for the user, when `permission` allows
    /// it then.
    fn action(
        &self,
        permission: impl Fn(&Model, &str) -> Permission + 'static,
        change: impl Fn(&mut Model, &str) -> bool + 'static,
    ) -> impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static {
        let (link, key) = (self.link.clone(), self.key.to_owned());
        move |_| {
            model::act(
                &link.model(),
                |model| permission(model, &key),
                |model| change(model, &key),
            )
            .map(drop)
        }
    }
    /// A row that runs `change` while the user has `capability`, enabled while
    /// `check` holds too. Also returns the binding the row follows, or `None`
    /// for one that can never be enabled.
    fn row(
        &self,
        key: &str,
        label: impl Into<TextSource>,
        capability: Capability,
        check: impl Fn(&Model, &Window) -> bool + 'static,
        change: impl Fn(&mut Model, &str) -> bool + 'static,
    ) -> Result<(MenuItem, Option<ReadSignal<bool>>), RuntimeError> {
        let permission = self.link.model().borrow().permission(self.key, capability);
        let action = self.action(move |model, key| model.permission(key, capability), change);
        let item = MenuItem::new(key, label, action);
        if permission.fixed() == Some(false) {
            return Ok((item.disabled(), None));
        }
        let holds = self.follow(check)?.map(|holds| *holds == Some(true))?;
        let enabled = match permission.signal()? {
            Some(permission) => {
                ReadSignal::combine((&holds, &permission), |(holds, allowed)| *holds && *allowed)?
            }
            None => holds,
        };
        Ok((item.enabled(enabled.clone()), Some(enabled)))
    }
    /// A label that follows the orientation of the tool window's stripe:
    /// `vertical` while it is on the left or right edge, `horizontal` on the
    /// top or bottom one. Bound, so a move to another edge renames the row
    /// without the menu being built again.
    fn oriented(
        &self,
        vertical: StringRole,
        horizontal: StringRole,
    ) -> Result<ReadSignal<String>, RuntimeError> {
        let texts = [vertical, horizontal].map(|role| self.strings.text(role).to_owned());
        self.follow(|_, window| window.edge.vertical())?
            .map(move |vertical| texts[usize::from(*vertical == Some(false))].clone())
    }
    /// A dock, float or open-in-window row: enabled while the tool window is in
    /// another mode and the permissions allow the switch, checked while it is
    /// in this mode.
    fn mode(
        &self,
        target: ToolWindowMode,
        key: &str,
        role: StringRole,
    ) -> Result<MenuItem, RuntimeError> {
        let current = self.follow(|_, window| window.mode)?;
        // Leaving and entering a mode need what the mode does.
        let enabled = ReadSignal::combine(
            (&current, &self.floatable, &self.detachable),
            move |(current, float, detach)| {
                let current = current.unwrap_or(ToolWindowMode::Docked);
                let mut needs = [current, target]
                    .into_iter()
                    .filter_map(ToolWindowMode::capability);
                let has = |capability| match capability {
                    Capability::Detach => *detach,
                    _ => *float,
                };
                current != target && needs.all(has)
            },
        )?;
        let checked = current.map(move |mode| *mode == Some(target))?;
        let action = self.action(
            move |model, key| model.mode_permission(key, target),
            move |model, key| model.set_mode(key, target, ChangeOrigin::User),
        );
        // One of the three presentations is current: an exclusive mark.
        Ok(MenuItem::new(key, self.strings.text(role), action)
            .selected_signal(checked)
            .enabled(enabled))
    }
}

/// `item` with its icon, if the application gives one.
fn with_icon(item: MenuItem, icon: Option<&IconSource>) -> MenuItem {
    match icon {
        Some(icon) => item.leading_icon(icon.clone()),
        None => item,
    }
}

/// The position one place earlier or later in the tool window's group, if
/// there is one.
fn neighbor(model: &Model, window: &Window, earlier: bool) -> Option<usize> {
    let (position, count) = model.place_in_group(window);
    if earlier {
        position.checked_sub(1)
    } else {
        Some(position + 1).filter(|next| *next < count)
    }
}

fn items(builder: &Builder<'_>, shown: &Shown) -> Result<Vec<MenuItem>, RuntimeError> {
    let Shown {
        edges,
        strings,
        icons,
    } = shown;
    // Where the tool window sits: its edge, its stripe group and its place
    // in the group, one section each, in a submenu so the top level stays
    // short enough to show whole.
    let mut items = Vec::new();
    let mut movable: Vec<ReadSignal<bool>> = Vec::new();
    let mut add = |(item, enabled): (MenuItem, Option<ReadSignal<bool>>), items: &mut Vec<_>| {
        movable.extend(enabled);
        items.push(item);
    };
    for edge in edges.iter().copied() {
        let (item, enabled) = builder.row(
            &format!("move-{}", edge.name()),
            strings.text(edge.move_role()),
            Capability::Move,
            move |_, window| window.edge != edge,
            move |model, key| {
                // A row built before a re-description took the edge's
                // panels away moves nothing.
                let group = model.window(key).map(|window| window.group);
                *model.edges.get(edge) != EdgeMode::None
                    && group.is_some_and(|group| {
                        model.move_window(key, edge, group, None, ChangeOrigin::User)
                    })
            },
        )?;
        add((with_icon(item, icons.edge(edge)), enabled), &mut items);
    }
    items.push(MenuItem::separator());
    for (group, vertical, horizontal) in [
        (
            StripeGroup::Start,
            StringRole::ToolWindowGroupTop,
            StringRole::ToolWindowGroupLeft,
        ),
        (
            StripeGroup::End,
            StringRole::ToolWindowGroupBottom,
            StringRole::ToolWindowGroupRight,
        ),
    ] {
        let row = builder.row(
            &format!("group-{}", group.name()),
            builder.oriented(vertical, horizontal)?,
            Capability::Move,
            move |_, window| window.group != group,
            move |model, key| {
                let edge = model.window(key).map(|window| window.edge);
                edge.is_some_and(|edge| {
                    model.move_window(key, edge, group, None, ChangeOrigin::User)
                })
            },
        )?;
        add(row, &mut items);
    }
    items.push(MenuItem::separator());
    for (key, earlier, vertical, horizontal) in [
        (
            "earlier",
            true,
            StringRole::ToolWindowReorderUp,
            StringRole::ToolWindowReorderLeft,
        ),
        (
            "later",
            false,
            StringRole::ToolWindowReorderDown,
            StringRole::ToolWindowReorderRight,
        ),
    ] {
        let row = builder.row(
            key,
            builder.oriented(vertical, horizontal)?,
            Capability::Reorder,
            move |model, window| neighbor(model, window, earlier).is_some(),
            move |model, key| {
                let place = model.window(key).and_then(|window| {
                    let position = neighbor(model, window, earlier)?;
                    Some((window.edge, window.group, position))
                });
                place.is_some_and(|(edge, group, position)| {
                    model.move_window(key, edge, group, Some(position), ChangeOrigin::User)
                })
            },
        )?;
        add(row, &mut items);
    }
    // The submenu row follows its rows: enabled while one of them is, so a
    // revoked permission cannot leave a submenu of disabled rows to open.
    let mut any: Option<ReadSignal<bool>> = None;
    for row in movable {
        any = Some(match any {
            Some(any) => ReadSignal::combine((&any, &row), |(any, row)| *any || *row)?,
            None => row,
        });
    }
    let moves = MenuItem::submenu("move", strings.text(StringRole::ToolWindowMove), items);
    let moves = with_icon(moves, icons.move_submenu.as_ref());
    let (overlay, _) = builder.row(
        "overlay",
        strings.text(StringRole::ToolWindowOverlay),
        Capability::Overlay,
        |_, window| window.mode == ToolWindowMode::Docked,
        |model, key| {
            let overlay = model.window(key).is_some_and(|window| window.overlay);
            model.set_overlay(key, !overlay, ChangeOrigin::User)
        },
    )?;
    let checked = builder.follow(|_, window| window.overlay)?;
    let overlay = overlay.checked_signal(checked.map(|overlay| *overlay == Some(true))?);
    let mut items = vec![
        match any {
            Some(any) => moves.enabled(any),
            None => moves.disabled(),
        },
        MenuItem::separator(),
        with_icon(overlay, icons.overlay.as_ref()),
        MenuItem::separator(),
    ];
    for (mode, key, role) in [
        (ToolWindowMode::Docked, "dock", StringRole::ToolWindowDock),
        (
            ToolWindowMode::Floating,
            "float",
            StringRole::ToolWindowFloat,
        ),
        (
            ToolWindowMode::Window,
            "window",
            StringRole::ToolWindowOpenWindow,
        ),
    ] {
        items.push(with_icon(builder.mode(mode, key, role)?, icons.mode(mode)));
    }
    Ok(items)
}

/// The options rows of the tool window `key`, the same wherever they are
/// shown: in its panel header's menu and in its stripe button's context menu.
///
/// # Errors
/// Returns the runtime error of deriving a row's bindings.
fn build_items(
    link: &Rc<Link>,
    key: &str,
    cx: &mut UpdateContext,
    shown: &Shown,
) -> Result<Vec<MenuItem>, RuntimeError> {
    let model = link.model();
    let revision = model::revision(&model, cx);
    // Read together with the mode, so a fixed one is a binding too.
    let binding = |capability| -> Result<ReadSignal<bool>, RuntimeError> {
        let permission = model.borrow().permission(key, capability);
        Ok(match permission.signal()? {
            Some(signal) => signal,
            None => cx.signal(permission.fixed() != Some(false)).read_only(),
        })
    };
    let builder = Builder {
        link,
        strings: &shown.strings,
        key,
        revision: revision.read_only(),
        floatable: binding(Capability::Float)?,
        detachable: binding(Capability::Detach)?,
    };
    items(&builder, shown)
}

/// What the options rows are built from besides bindings: another one builds
/// them again.
#[derive(PartialEq)]
struct Shown {
    /// The edges a tool window can be moved to: those holding panels.
    edges: Vec<ToolEdge>,
    strings: UiStrings,
    icons: ToolWindowOptionIcons,
}
impl Shown {
    fn read(cx: &mut UpdateContext, model: &Model) -> Result<Self, RuntimeError> {
        let edges = ToolEdge::ALL.into_iter();
        Ok(Self {
            edges: edges
                .filter(|edge| *model.edges.get(*edge) != EdgeMode::None)
                .collect(),
            strings: cx.strings()?,
            icons: model.option_icons.clone(),
        })
    }
}

/// What a stripe asks its context menu to show, shared between the stripe,
/// which opens it from an event, and the menu, which builds its rows in its
/// update and owns the surface.
#[derive(Default)]
pub(super) struct MenuRequest {
    /// The tool window the menu is for.
    target: RefCell<Option<String>>,
    /// Whether the menu is open, which a chosen row, Escape or an outside
    /// press ends, and a number for each opening, so the rows are built for
    /// its target. The stripe creates them in its first update.
    bindings: RefCell<Option<(Signal<bool>, Signal<u64>)>>,
    /// Where the menu opens, in the stripe's coordinates.
    at: Cell<Point>,
    /// The opening that lost its subject: its tool window was removed, left
    /// the stripe or had its last option denied for good. It stays hidden
    /// even if the subject returns.
    lost: Cell<Option<u64>>,
}
impl MenuRequest {
    /// Creates the bindings, so an event can open the menu.
    pub(super) fn prepare(&self, cx: &UpdateContext) {
        self.bindings
            .borrow_mut()
            .get_or_insert_with(|| (cx.signal(false), cx.signal(0)));
    }
    /// Opens the menu for `key` at `at`, in the stripe's coordinates. Returns
    /// whether it could.
    pub(super) fn open(&self, key: &str, at: Point) -> Result<bool, RuntimeError> {
        let Some((open, generation)) = self.bindings.borrow().clone() else {
            return Ok(false);
        };
        self.target.replace(Some(key.to_owned()));
        generation.set(generation.get()?.wrapping_add(1))?;
        open.set(true)?;
        self.at.set(at);
        Ok(true)
    }
    pub(super) fn is_open(&self) -> Result<bool, RuntimeError> {
        let bindings = self.bindings.borrow();
        bindings.as_ref().map_or(Ok(false), |(open, _)| open.get())
    }
    /// Reads whether the menu shows for a button on `edge`, and returns its
    /// binding and opening then. An opening whose tool window is gone, moved to
    /// another edge or lost its last option is over.
    pub(super) fn read(
        &self,
        cx: &mut UpdateContext,
        model: &Rc<RefCell<Model>>,
        edge: ToolEdge,
    ) -> Result<Option<(Signal<bool>, u64)>, RuntimeError> {
        let Some((open, generation)) = self.bindings.borrow().clone() else {
            return Ok(None);
        };
        let generation = cx.read(&generation)?;
        // Only an open menu follows the model, to end with its subject; a
        // closed one costs the stripe nothing when the model changes.
        if !cx.read(&open)? {
            return Ok(None);
        }
        let revision = model::revision(model, cx);
        cx.read(&revision)?;
        let live = self.live(&model.borrow(), edge, generation);
        Ok(live.then_some((open, generation)))
    }
    /// Whether the opening `generation` still has its subject on `edge`,
    /// remembering one that lost it.
    fn live(&self, model: &Model, edge: ToolEdge, generation: u64) -> bool {
        if self.lost.get() == Some(generation) {
            return false;
        }
        let live = self.target.borrow().as_deref().is_some_and(|key| {
            model.window(key).is_some_and(|window| window.edge == edge) && model.has_options(key)
        });
        if !live {
            self.lost.set(Some(generation));
        }
        live
    }
    /// Closes the menu, when it is open.
    ///
    /// # Errors
    /// Returns the runtime error of writing the open state.
    pub(super) fn close(&self) -> Result<(), RuntimeError> {
        if let Some((open, _)) = self.bindings.borrow().as_ref()
            && open.get()?
        {
            open.set(false)?;
        }
        Ok(())
    }
}

/// A stripe's context menu: the options rows of the button it was opened
/// on, in the panel every menu surface uses. It covers its stripe without
/// taking the pointer and owns the panel as a context-menu surface, apart
/// from the stripe's help, so a dismissal of one is never taken for the
/// other's.
pub(super) struct ContextOptions {
    link: Rc<Link>,
    edge: ToolEdge,
    request: Rc<MenuRequest>,
    /// The opening the rows were last built for, and from what.
    built: Option<(u64, Shown)>,
    /// Whether the panel is shown, as the last update decided.
    shown: bool,
}
impl ContextOptions {
    pub(super) fn new(link: Rc<Link>, edge: ToolEdge, request: Rc<MenuRequest>) -> Self {
        Self {
            link,
            edge,
            request,
            built: None,
            shown: false,
        }
    }
}
impl Component for ContextOptions {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // A new description may change permissions and edges: build again.
        // The stripe keeps its request across it.
        self.edge = next.edge;
        self.built = None;
        Some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let model = self.link.model();
        let opening = self.request.read(cx, &model, self.edge)?;
        if adopt(&mut self.shown, opening.is_some()) {
            cx.request_layout();
        }
        let Some((open, generation)) = opening else {
            return Ok(());
        };
        let Some(key) = self.request.target.borrow().clone() else {
            return Ok(());
        };
        let built = (generation, Shown::read(cx, &model.borrow())?);
        if self.built.as_ref() == Some(&built) {
            return Ok(());
        }
        let rows = build_items(&self.link, &key, cx, &built.1)?;
        let chain = crate::overlays::menu::MenuChain::closing(
            &crate::overlays::option_list::Slot::new(open.clone()),
        );
        let panel = crate::overlays::menu::menu_panel(&open, rows, chain)?;
        cx.request_children(vec![Element::new(format!("panel-{generation}"), panel)]);
        cx.request_layout();
        self.built = Some(built);
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::ZERO)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            let panel = cx.measure(0, Constraints::new(None, None)?)?;
            let at = self.request.at.get();
            cx.place(0, Rect::new(at.x(), at.y(), panel.width(), panel.height())?)?;
        }
        Ok(())
    }
    fn hit_test(&self, _: Point) -> bool {
        false
    }
    fn child_visible(&self, _: &str) -> bool {
        self.shown
    }
    fn child_surface(&self, _: &str) -> Option<SurfaceKind> {
        Some(SurfaceKind::ContextMenu)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.shown = false;
        self.request.close()
    }
    fn visibility_changed(&mut self, visible: bool) {
        if !visible {
            self.shown = false;
        }
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.validation.overlap = OverlapPolicy::Allow;
        details
    }
}

impl Component for Options {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // A new description may change titles and permissions: build again.
        self.title.reconcile(next.title);
        self.built = None;
        Some(Invalidation::Layout)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let model = self.link.model();
        let revision = model::revision(&model, cx);
        cx.read(&revision)?;
        let shown = Shown::read(cx, &model.borrow())?;
        self.title.update_paint(cx)?;
        let built = (self.title.text().to_owned(), shown);
        if self.built.as_ref() == Some(&built) {
            return Ok(());
        }
        let rows = build_items(&self.link, &self.key, cx, &built.1)?;
        let menu = Menu::icon(
            cx,
            Icon::MoreVertical,
            built.1.strings.format(UiMessage::ToolWindowOptions {
                title: self.title.text(),
            }),
            rows,
        )?;
        self.generation = self.generation.wrapping_add(1);
        cx.request_children(vec![Element::new(
            format!("menu-{}", self.generation),
            menu,
        )]);
        // The header arranges around this component's size, which the menu
        // trigger now gives it.
        cx.request_layout();
        self.built = Some(built);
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
        cx.measure(0, Constraints::new(None, available.height())?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            let rect = Rect::new(0.0, 0.0, size.width(), size.height())?;
            cx.place_clipped(0, rect, rect)?;
        }
        Ok(())
    }
}
