//! The options menu in a tool window's panel header: a submenu that moves the
//! tool window to another edge or group and reorders it in its stripe, and
//! rows that switch it between docked and overlay and dock, float or detach
//! it.
//! The same rows make the context menu of its stripe button.
use super::model::{self, Link, Model, Window};
use super::{EdgeMode, StripeGroup, ToolEdge, ToolWindowMode, ToolWindowOptionIcons};
use crate::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) struct Options {
    link: Rc<Link>,
    key: String,
    title: Caption,
    /// The edges holding panels, the string table, the title and the option
    /// icons when the menu was built; the menu is built again when one
    /// changes, and after a re-description.
    built: Option<(Vec<ToolEdge>, UiStrings, String, ToolWindowOptionIcons)>,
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

/// Runs a user change from the menu when its permission allows it now.
fn act(
    link: &Link,
    key: &str,
    permission: fn(&Model, &str) -> Permission,
    change: impl FnOnce(&mut Model) -> bool,
) -> Result<(), RuntimeError> {
    let model = link.model();
    let allowed = permission(&model.borrow(), key);
    if !allowed.get()? {
        return Ok(());
    }
    model::check_writable(&model)?;
    let changed = change(&mut model.borrow_mut());
    if changed {
        model::touch(&model)?;
    }
    Ok(())
}

/// Builds the menu's items. Each row's enabled state follows the model
/// through the shared revision and the permission's bindings, so the menu
/// is not rebuilt, and its trigger keeps focus, when the tool window moves.
struct Builder<'a> {
    link: &'a Rc<Link>,
    strings: &'a UiStrings,
    key: &'a str,
    revision: ReadSignal<u64>,
    /// The permission to float, and to detach, as bindings.
    floatable: ReadSignal<bool>,
    detachable: ReadSignal<bool>,
}
impl Builder<'_> {
    /// Whether a state check on the tool window holds, as a binding.
    fn holds(&self, check: fn(&Model, &Window) -> bool) -> Result<ReadSignal<bool>, RuntimeError> {
        let (link, key) = (self.link.clone(), self.key.to_owned());
        self.revision.map(move |_| {
            let model = link.model();
            let model = model.borrow();
            model
                .window(&key)
                .is_some_and(|window| check(&model, window))
        })
    }
    /// Disables `item` unless `check` holds and `permission` allows.
    fn enable(
        &self,
        item: MenuItem,
        permission: &Permission,
        check: fn(&Model, &Window) -> bool,
    ) -> Result<MenuItem, RuntimeError> {
        Ok(self.enable_with(item, permission, check)?.0)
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
        let (link, key) = (self.link.clone(), self.key.to_owned());
        let texts = [vertical, horizontal].map(|role| self.strings.text(role).to_owned());
        self.revision.map(move |_| {
            let model = link.model();
            let model = model.borrow();
            let vertical = model
                .window(&key)
                .is_none_or(|window| window.edge.vertical());
            texts[usize::from(!vertical)].clone()
        })
    }
    /// As [`Self::enable`], also returning the binding the row follows, or
    /// `None` for a row that can never be enabled.
    fn enable_with(
        &self,
        item: MenuItem,
        permission: &Permission,
        check: fn(&Model, &Window) -> bool,
    ) -> Result<(MenuItem, Option<ReadSignal<bool>>), RuntimeError> {
        if permission.fixed() == Some(false) {
            return Ok((item.disabled(), None));
        }
        let holds = self.holds(check)?;
        let enabled = match permission.signal()? {
            Some(permission) => {
                ReadSignal::combine((&holds, &permission), |(holds, allowed)| *holds && *allowed)?
            }
            None => holds,
        };
        Ok((item.enabled(enabled.clone()), Some(enabled)))
    }
}

/// The tool window's position in its group and the group's size.
fn position(model: &Model, window: &Window) -> (usize, usize) {
    let keys = model.group_keys(window.edge, window.group);
    let position = keys.iter().position(|key| key == &window.key).unwrap_or(0);
    (position, keys.len())
}

/// Whether the user may switch from `current` to `target` with the float
/// and detach permissions `float` and `detach`: leaving or entering floating
/// needs the first, leaving or entering a native window the second.
fn may_switch(current: ToolWindowMode, target: ToolWindowMode, float: bool, detach: bool) -> bool {
    let need = |mode| match mode {
        ToolWindowMode::Floating => float,
        ToolWindowMode::Window => detach,
        _ => true,
    };
    current != target && need(current) && need(target)
}

/// A dock, float or open-in-window row: enabled while the tool window is in
/// another mode and the permissions allow the switch, checked while it is in
/// this mode.
fn mode_item(
    builder: &Builder<'_>,
    target: ToolWindowMode,
    item_key: &str,
    label: &str,
    icon: Option<&IconSource>,
) -> Result<MenuItem, RuntimeError> {
    let (link, key) = (builder.link.clone(), builder.key.to_owned());
    let current = builder.revision.map(move |_| {
        link.model()
            .borrow()
            .window(&key)
            .map_or(ToolWindowMode::Docked, |window| window.mode)
    })?;
    let enabled = ReadSignal::combine(
        (&current, &builder.floatable, &builder.detachable),
        move |(mode, float, detach)| may_switch(*mode, target, *float, *detach),
    )?;
    let checked = current.map(move |mode| *mode == target)?;
    let (action_link, action_key) = (builder.link.clone(), builder.key.to_owned());
    let mut item = MenuItem::new(item_key, label, move |_| {
        let model = action_link.model();
        let allowed = model.borrow().mode_permission(&action_key, target);
        if !allowed.get()? {
            return Ok(());
        }
        model::check_writable(&model)?;
        let changed = model
            .borrow_mut()
            .set_mode(&action_key, target, ChangeOrigin::User);
        if changed {
            model::touch(&model)?;
        }
        Ok(())
    })
    // One of the three presentations is current: an exclusive mark.
    .selected_signal(checked)
    .enabled(enabled);
    if let Some(icon) = icon {
        item = item.leading_icon(icon.clone());
    }
    Ok(item)
}

fn items(
    builder: &Builder<'_>,
    edges: &[ToolEdge],
    strings: &UiStrings,
) -> Result<Vec<MenuItem>, RuntimeError> {
    let (link, key) = (builder.link, builder.key);
    let (movable, reorderable, overlayable, option_icons) = {
        let model = link.model();
        let model = model.borrow();
        (
            model.move_permission(key),
            model.reorder_permission(key),
            model.overlay_permission(key),
            model.option_icons.clone(),
        )
    };
    // Where the tool window sits: its edge, its stripe group and its place
    // in the group, one section each, in a submenu so the top level stays
    // short enough to show whole.
    let mut items = Vec::new();
    let mut movable_rows: Vec<ReadSignal<bool>> = Vec::new();
    for edge in edges.iter().copied() {
        let (action_link, action_key) = (link.clone(), key.to_owned());
        let mut item = MenuItem::new(
            format!("move-{}", edge.name()),
            builder.strings.text(edge.move_role()),
            move |_| {
                act(&action_link, &action_key, Model::move_permission, |model| {
                    // A row built before a re-description took the edge's
                    // panels away moves nothing.
                    if *model.edges.get(edge) == EdgeMode::None {
                        return false;
                    }
                    let group = model
                        .window(&action_key)
                        .map_or(StripeGroup::Start, |w| w.group);
                    model.move_window(&action_key, edge, group, None, ChangeOrigin::User)
                })
            },
        );
        if let Some(icon) = option_icons.edge(edge) {
            item = item.leading_icon(icon.clone());
        }
        let check: fn(&Model, &Window) -> bool = match edge {
            ToolEdge::Left => |_, window| window.edge != ToolEdge::Left,
            ToolEdge::Right => |_, window| window.edge != ToolEdge::Right,
            ToolEdge::Top => |_, window| window.edge != ToolEdge::Top,
            ToolEdge::Bottom => |_, window| window.edge != ToolEdge::Bottom,
        };
        let (item, enabled) = builder.enable_with(item, &movable, check)?;
        movable_rows.extend(enabled);
        items.push(item);
    }
    items.push(MenuItem::separator());
    for group in [StripeGroup::Start, StripeGroup::End] {
        let (action_link, action_key) = (link.clone(), key.to_owned());
        let item = MenuItem::new(
            format!("group-{}", group.name()),
            match group {
                StripeGroup::Start => builder.oriented(
                    StringRole::ToolWindowGroupTop,
                    StringRole::ToolWindowGroupLeft,
                )?,
                StripeGroup::End => builder.oriented(
                    StringRole::ToolWindowGroupBottom,
                    StringRole::ToolWindowGroupRight,
                )?,
            },
            move |_| {
                act(&action_link, &action_key, Model::move_permission, |model| {
                    let edge = model.window(&action_key).map_or(ToolEdge::Left, |w| w.edge);
                    model.move_window(&action_key, edge, group, None, ChangeOrigin::User)
                })
            },
        );
        let check: fn(&Model, &Window) -> bool = match group {
            StripeGroup::Start => |_, window| window.group != StripeGroup::Start,
            StripeGroup::End => |_, window| window.group != StripeGroup::End,
        };
        let (item, enabled) = builder.enable_with(item, &movable, check)?;
        movable_rows.extend(enabled);
        items.push(item);
    }
    items.push(MenuItem::separator());
    for (item_key, label, earlier) in [
        (
            "earlier",
            builder.oriented(
                StringRole::ToolWindowReorderUp,
                StringRole::ToolWindowReorderLeft,
            )?,
            true,
        ),
        (
            "later",
            builder.oriented(
                StringRole::ToolWindowReorderDown,
                StringRole::ToolWindowReorderRight,
            )?,
            false,
        ),
    ] {
        let (action_link, action_key) = (link.clone(), key.to_owned());
        let item = MenuItem::new(item_key, label, move |_| {
            act(
                &action_link,
                &action_key,
                Model::reorder_permission,
                |model| {
                    let Some(window) = model.window(&action_key) else {
                        return false;
                    };
                    let (edge, group) = (window.edge, window.group);
                    let (position, count) = position(model, window);
                    let target = if earlier {
                        position.checked_sub(1)
                    } else {
                        (position + 1 < count).then_some(position + 1)
                    };
                    target.is_some_and(|target| {
                        model.move_window(
                            &action_key,
                            edge,
                            group,
                            Some(target),
                            ChangeOrigin::User,
                        )
                    })
                },
            )
        });
        let check: fn(&Model, &Window) -> bool = if earlier {
            |model, window| position(model, window).0 > 0
        } else {
            |model, window| {
                let (position, count) = position(model, window);
                position + 1 < count
            }
        };
        let (item, enabled) = builder.enable_with(item, &reorderable, check)?;
        movable_rows.extend(enabled);
        items.push(item);
    }
    // The submenu row follows its rows: enabled while one of them is, so a
    // revoked permission cannot leave a submenu of disabled rows to open.
    let mut any: Option<ReadSignal<bool>> = None;
    for row in movable_rows {
        any = Some(match any {
            Some(any) => ReadSignal::combine((&any, &row), |(any, row)| *any || *row)?,
            None => row,
        });
    }
    let mut moves = MenuItem::submenu("move", strings.text(StringRole::ToolWindowMove), items);
    if let Some(icon) = option_icons.move_submenu.as_ref() {
        moves = moves.leading_icon(icon.clone());
    }
    let mut items = vec![match any {
        Some(any) => moves.enabled(any),
        None => moves.disabled(),
    }];
    items.push(MenuItem::separator());
    let (action_link, action_key) = (link.clone(), key.to_owned());
    let mut mode = MenuItem::new(
        "overlay",
        builder.strings.text(StringRole::ToolWindowOverlay),
        move |_| {
            act(
                &action_link,
                &action_key,
                Model::overlay_permission,
                |model| {
                    let overlay = model.window(&action_key).is_some_and(|w| w.overlay);
                    model.set_overlay(&action_key, !overlay, ChangeOrigin::User)
                },
            )
        },
    )
    .checked_signal(builder.holds(|_, window| window.overlay)?);
    if let Some(icon) = option_icons.overlay.as_ref() {
        mode = mode.leading_icon(icon.clone());
    }
    items.push(builder.enable(mode, &overlayable, |_, window| {
        window.mode == ToolWindowMode::Docked
    })?);
    items.push(MenuItem::separator());
    for (target, item_key, role) in [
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
        items.push(mode_item(
            builder,
            target,
            item_key,
            strings.text(role),
            option_icons.mode(target),
        )?);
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
    edges: &[ToolEdge],
    strings: &UiStrings,
) -> Result<Vec<MenuItem>, RuntimeError> {
    let model = link.model();
    let revision = model::revision(&model, cx);
    let (floatable, detachable) = {
        let model = model.borrow();
        (model.float_permission(key), model.detach_permission(key))
    };
    let binding = |permission: Permission| -> Result<ReadSignal<bool>, RuntimeError> {
        Ok(match permission.signal()? {
            Some(signal) => signal,
            None => cx.signal(permission.fixed() != Some(false)).read_only(),
        })
    };
    let builder = Builder {
        link,
        strings,
        key,
        revision: revision.read_only(),
        floatable: binding(floatable)?,
        detachable: binding(detachable)?,
    };
    items(&builder, edges, strings)
}

/// The edges a tool window can be moved to: those holding panels.
fn panel_edges(model: &Model) -> Vec<ToolEdge> {
    ToolEdge::ALL
        .into_iter()
        .filter(|edge| *model.edges.get(*edge) != EdgeMode::None)
        .collect()
}

/// What a stripe asks its context menu to show, shared between the stripe,
/// which opens it from an event, and the menu, which builds its rows in its
/// update and owns the surface. The stripe creates both bindings in its
/// first update.
#[derive(Default)]
pub(super) struct MenuRequest {
    /// The tool window the menu is for.
    pub(super) target: RefCell<Option<String>>,
    /// Whether the menu is open; a chosen row, Escape or an outside press
    /// closes it.
    pub(super) open: RefCell<Option<Signal<bool>>>,
    /// Incremented for each opening, so the rows are built for its target.
    pub(super) generation: RefCell<Option<Signal<u64>>>,
    /// Where the menu opens, in the stripe's coordinates.
    pub(super) at: Cell<Point>,
    /// The opening that lost its subject: its tool window was removed, left
    /// the stripe or had its last option denied for good. It stays hidden
    /// even if the subject returns.
    lost: Cell<Option<u64>>,
}
impl MenuRequest {
    /// Whether the opening `generation` still has its subject on `edge`,
    /// remembering one that lost it.
    pub(super) fn live(&self, model: &Model, edge: ToolEdge, generation: u64) -> bool {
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
        if let Some(open) = self.open.borrow().as_ref()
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
    /// What the rows were last built for: the opening, the edges holding
    /// panels, the strings and the option icons.
    built: Option<(u64, Vec<ToolEdge>, UiStrings, ToolWindowOptionIcons)>,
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
        let (Some(generation), Some(open)) = (
            self.request.generation.borrow().clone(),
            self.request.open.borrow().clone(),
        ) else {
            return Ok(());
        };
        let generation = cx.read(&generation)?;
        let model = self.link.model();
        // Only an open menu follows the model, to end with its subject; a
        // closed one costs the stripe nothing when the model changes.
        let open_now = cx.read(&open)?;
        if open_now {
            let revision = model::revision(&model, cx);
            cx.read(&revision)?;
        }
        let shown = open_now && self.request.live(&model.borrow(), self.edge, generation);
        if shown != self.shown {
            self.shown = shown;
            cx.request_layout();
        }
        if !shown {
            return Ok(());
        }
        let Some(key) = self.request.target.borrow().clone() else {
            return Ok(());
        };
        let (edges, option_icons) = {
            let model = model.borrow();
            (panel_edges(&model), model.option_icons.clone())
        };
        let strings = cx.strings()?;
        let built = (generation, edges, strings, option_icons);
        if self.built.as_ref() == Some(&built) {
            return Ok(());
        }
        let rows = build_items(&self.link, &key, cx, &built.1, &built.2)?;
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
        let (edges, option_icons) = {
            let model = model.borrow();
            (panel_edges(&model), model.option_icons.clone())
        };
        let strings = cx.strings()?;
        self.title.update_paint(cx)?;
        let built = (
            edges.clone(),
            strings.clone(),
            self.title.text().to_owned(),
            option_icons,
        );
        if self.built.as_ref() == Some(&built) {
            return Ok(());
        }
        let rows = build_items(&self.link, &self.key, cx, &edges, &strings)?;
        let menu = Menu::icon(
            cx,
            Icon::MoreVertical,
            strings.format(UiMessage::ToolWindowOptions {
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
