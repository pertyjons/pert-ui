//! The layout component: its description, arrangement, notifications and
//! workspace capture.
use super::model::{self, Capability, Link, Model, Window};
use super::workspace;
use super::*;
use crate::*;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

type OnChange = Box<dyn FnMut(&mut EventContext, &ToolWindowChange) -> Result<(), RuntimeError>>;

/// Keys the layout uses for its own children; a tool window may not use them.
fn reserved(key: &str) -> bool {
    key == "center"
        || ToolEdge::ALL.iter().any(|edge| {
            ["stripe", "divider", "overlay-divider", "split"]
                .iter()
                .any(|part| key == format!("{part}-{}", edge.name()))
        })
}

/// How an edge's two panels share `cross`, the edge's length, around a
/// divider `divider` thick: the start panel's length, the divider's
/// thickness there, and the range the start panel's length may take. Each
/// panel keeps `PANEL_MINIMUM` while the edge has room for two; a shorter
/// edge is shared equally. `share` is the start panel's share of the room
/// the two have, the equal split when `None`.
fn split_edge(cross: f32, divider: f32, share: Option<f32>) -> (model::SplitGeometry, f32) {
    let thickness = divider.min(cross);
    let room = cross - thickness;
    let (minimum, maximum) = if room < 2.0 * PANEL_MINIMUM {
        (room / 2.0, room / 2.0)
    } else {
        (PANEL_MINIMUM, room - PANEL_MINIMUM)
    };
    let length = (share.unwrap_or(0.5) * room).clamp(minimum, maximum);
    (
        model::SplitGeometry {
            length,
            minimum,
            maximum,
            room,
        },
        thickness,
    )
}

/// Keys a panel uses for its header's children; content may not use them.
fn header_key(key: &str) -> bool {
    matches!(key, "actions" | "options" | "hide")
}

/// The smallest extent a panel is given across its edge while space allows,
/// in logical pixels, as for the edges of a [`RegionLayout`].
const PANEL_MINIMUM: f32 = 64.0;
/// The smallest extent left to the center along each axis while space allows.
const CENTER_MINIMUM: f32 = 64.0;
/// The share of the inner extent a panel takes before the user resizes it,
/// unless its description gives an extent.
const DEFAULT_SHARE: f32 = 0.25;
/// The smallest floating frame width, in logical pixels: wide enough for a
/// header with its buttons.
pub(super) const FLOAT_MINIMUM_WIDTH: f32 = 160.0;
/// The smallest floating frame height, in logical pixels.
pub(super) const FLOAT_MINIMUM_HEIGHT: f32 = 120.0;
/// How much of a floating frame's top-left corner stays inside the layout,
/// as for windows in a [`WindowLayer`].
pub(super) const FLOAT_REACHABLE: f32 = 48.0;
/// How far, right and down, each further default floating frame lies from
/// the one before it, in logical pixels: enough to leave the header of the
/// frame below reachable.
const FLOAT_CASCADE: f32 = 32.0;

/// The frame a floating tool window takes in a layout of `size`: its own
/// frame, kept reachable, or a default one, centered and moved `cascade`
/// steps right and down so default frames do not cover each other.
fn floating_frame(frame: Option<Rect>, size: Size, cascade: u32) -> Result<Rect, RuntimeError> {
    let (w, h) = (size.width(), size.height());
    let (width, height) = match frame {
        Some(frame) => (
            frame.width().max(FLOAT_MINIMUM_WIDTH),
            frame.height().max(FLOAT_MINIMUM_HEIGHT),
        ),
        None => (
            (w * 0.4).max(FLOAT_MINIMUM_WIDTH).min(w.max(0.0)),
            (h * 0.5).max(FLOAT_MINIMUM_HEIGHT).min(h.max(0.0)),
        ),
    };
    let step = FLOAT_CASCADE * cascade as f32;
    let (x, y) = frame.map_or(
        ((w - width) / 2.0 + step, (h - height) / 2.0 + step),
        |frame| (frame.x(), frame.y()),
    );
    let x = x.clamp(0.0, (w - width.min(FLOAT_REACHABLE)).max(0.0));
    let y = y.clamp(0.0, (h - height.min(FLOAT_REACHABLE)).max(0.0));
    Ok(Rect::new(x, y, width, height)?)
}

/// A center for the main content with tool windows docked at its edges, as in
/// IDEs: a stripe of buttons along an edge expands a tool window as a panel at
/// that edge and collapses it again.
///
/// **Every part is optional.** Each edge holds nothing, panels without a
/// stripe, or a stripe with panels ([`EdgeMode`]): a stripe while a tool
/// window is described on it and nothing otherwise, unless [`Self::edge`] sets
/// it. A stripe has a start and an end group ([`StripeGroup`]); each group
/// shows at most one expanded tool window, and expanding another collapses it.
/// When both groups of an edge are expanded they share the edge, equally until
/// the split between them is moved (see **Split** below). Stripe buttons show
/// icons, or icons and names ([`Self::show_names`],
/// [`Self::bind_show_names`]); a tool window without an icon always shows its
/// title.
///
/// **Arrangement.** Stripes take the outer edges, left and right at full
/// height. Inside them, left and right panels span the inner height and top
/// and bottom panels sit between them; the center fills the rest. A panel
/// starts at its description's [`ToolWindow::extent`] or a quarter of the
/// inner extent, never below 64 logical pixels while the center keeps 64. The
/// divider between a panel and the center resizes it: a pointer drag commits
/// on release, arrow keys move it by 8 logical pixels (Shift: 1, the fine
/// step) and PageUp and PageDown by 32 while the divider has focus, and Escape
/// restores the size from before the resize. Control, Alt and Super arrow
/// chords are left to command bindings. A collapsed tool window takes no space
/// and is not presented, but keeps its component state, drafts and scroll
/// positions and its last size, as an unselected tab does.
///
/// **Panels.** A panel has a header with the tool window's icon and title, the
/// optional [`ToolWindow::actions`], an options menu and a hide button, and
/// its content below. A header too narrow for all of them gives them up in a
/// fixed order, so none is drawn over another: the title shortens to an
/// ellipsis and then to nothing, then the icon goes, then the actions, then
/// the options menu; the hide button stays. A control given up is neither
/// shown nor a Tab stop nor a pointer target, and comes back when the panel
/// widens; one that held focus keeps it until the user moves on. The panel's
/// inspection reports, as its text property `header`, which of `icon`,
/// `actions` and `options` are shown, separated by spaces (empty when only the
/// hide button is left); the title's state is its `truncated` and `shown`
/// properties. Escape inside a panel that its content does not handle returns
/// focus to the first focusable component of the center, as does collapsing a
/// tool window that holds focus. A panel in its own native window leaves that
/// Escape unhandled: the center is in another window.
///
/// **Moving.** The options menu's Move submenu moves a tool window to another
/// edge that holds panels, to the other group of its stripe, or one position
/// earlier or later in its group; the submenu's row is disabled while none of
/// its items is enabled. The group and order rows are worded for the stripe
/// the tool window is on, top and bottom and up and down on a left or right
/// edge, left and right on a top or bottom one, and follow it when it moves. A
/// secondary press on a stripe button, or the context-menu key (also
/// Shift+F10) for the stripe's current button, opens the same options as a
/// context menu, so a collapsed tool window can be moved, floated or detached
/// without expanding it; a press on the stripe's empty space opens none, and a
/// tool window whose every capability is denied for good has neither menu. The
/// menu's top level switches the tool window between docked and overlay and
/// marks which of docked, floating and its own window presents it. A stripe
/// button can also be dragged: dropped on a stripe of the same layout it moves
/// there, at the position the insertion line shows; a drop past the middle of
/// the stripe's free space lands in the end group. A drag never leaves its
/// layout, and Escape cancels it. An expanded tool window stays expanded where
/// it lands and collapses the one expanded in its new group.
///
/// **Overlay.** A tool window in overlay mode ([`ToolWindow::overlay`]) slides
/// over the center at its edge instead of taking space from it, and hides when
/// focus leaves it, as a pinned-off tool window in an IDE does. Its inner side
/// is one line in `ColorRole::PanelBorder` that is also its resize handle, the
/// layout's child `overlay-divider-<edge>`: it takes the handle colors on
/// hover, drag and focus, resizes with the pointer and keys as the edge's
/// divider does, under the same resize permission, and focus on it or a resize
/// in progress does not hide the overlay. The overlays expanded on one edge
/// share one extent, as its docked panels do, and may cover the whole center;
/// the handle then lies over the overlay's last pixels.
///
/// **Split.** When both groups of an edge are expanded in the same way, both
/// docked or both overlay, the layout's child `split-<edge>` lies between
/// their panels: a rule that is also a divider moving the split along the
/// edge, with the pointer, and with the arrow keys along the edge and PageUp
/// and PageDown while it has focus, Escape restoring the split from before. It
/// needs the resize permission of both tool windows. Each panel keeps at least
/// 64 logical pixels while the edge has room for two; a shorter edge is shared
/// equally. A docked panel beside an overlay is no pair: each then fills its
/// edge. The split is the edge's: it is kept while a group is collapsed, and
/// reported as [`ToolWindowChange::group_split`] on a
/// [`ToolWindowChangeKind::Geometry`] change of every tool window expanded at
/// that edge, docked or overlay, when the user, the application
/// ([`ToolWindowController::set_group_split`]) or a restore changes it; with
/// none expanded there nothing is reported.
///
/// **Floating.** A tool window in floating mode ([`ToolWindowMode::Floating`])
/// shows its panel as a frame over the whole layout, stacked above the rest,
/// at a frame of its own or a default one at first: centered, and each further
/// default frame shown at the same time one step right and down of the last,
/// so each header stays reachable. A default frame keeps its step while it
/// floats, and is no chosen frame: a workspace does not save it. The frame is
/// painted as a [`FloatingWindow`]'s: rounded, its header in
/// [`PaintRole::FloatingTitle`] and, under the pointer,
/// [`PaintRole::FloatingTitleHover`], with a fill behind the corner grip while
/// the pointer is over it. Its hide button collapses the tool window; it does
/// not close anything. Dragging its header moves it, dragging its corner grip
/// resizes it, and Alt+arrows move it (Alt+Shift+arrows resize it) by eight
/// logical pixels when the content leaves the keys unhandled; a pointer drag
/// commits on release and Escape returns the frame from before it, as for a
/// [`FloatingWindow`]. At least 48 logical pixels of its top-left corner stay
/// inside the layout. The frame is the panel itself, still the layout's child,
/// so the content keeps its state: putting the content into a
/// [`FloatingWindow`] would remount it. Floating tool windows are not
/// exclusive within their stripe group.
///
/// **Own window.** A tool window in window mode ([`ToolWindowMode::Window`])
/// opens its panel in its own native window when it is expanded, through
/// [`EventContext::detach_view`]: the panel moves with its identity and state,
/// and the stripe button still shows it as expanded. Collapsing it (its stripe
/// button, its hide button or the controller) or choosing another mode asks
/// the window to return the panel; the user closing the native window returns
/// it as well and collapses the tool window to its stripe, reported with
/// [`ChangeOrigin::Presentation`], keeping window mode for the next expansion.
/// Closing also works while this layout or its native window is hidden.
/// The panel stays mounted, its containing tab stays inactive and no focus
/// is requested. The hidden layout settles when shown again. An explicit
/// redock still requires a visible destination.
/// A detach the host refuses returns the tool window to docking, also reported
/// with [`ChangeOrigin::Presentation`]. Native window placement and
/// decorations are the platform's.
///
/// A tool window described with [`ToolWindowMode::Window`] and
/// [`ToolWindow::expanded`] opens its own window from the start: once its
/// panel has mounted and updated, the layout requests the detach in the event
/// phase after that flush, as a later expansion would. The request is made
/// once while it is pending or presented; a refusal returns the tool window to
/// docking as above. An application's own description is honored whatever
/// [`ToolWindow::detachable`] says, since that restricts the user, as
/// [`ToolWindowController::set_mode`] is.
///
/// **Stripe buttons.** The buttons of one stripe are equally wide in a
/// vertical stripe and equally tall in a horizontal one, whatever their names.
/// A vertical stripe cuts a long name with an ellipsis. A button that shows no
/// name, or a cut one, is named by delayed help beside it, on hover and for
/// the current button under keyboard focus, with the tooltip help timing,
/// sides and dismissal; a button that shows its whole name has none. The
/// stripe's inspection reports `help_open` and `help_text`. A panel's hide
/// button is named by help the same way. Names on stripes are an application
/// setting: the layout offers no built-in toggle, and the application shows
/// one (such as a menu item) that calls
/// [`ToolWindowController::set_show_names`] or writes the
/// [`Self::bind_show_names`] binding.
///
/// Stripe start/end groups remain anchored while their buttons fit. Overflow
/// uses one clipped, scrollable sequence in start-then-end order; wheel input
/// scrolls along the stripe (horizontal stripes also accept vertical wheel
/// input). Arrow/Home/End navigation reveals the selected button. A button
/// longer than the stripe reveals its leading edge. Scroll endpoints yield to
/// ancestors; scrolling cancels an armed activation without toggling a panel.
/// During a drag, wheel scrolling keeps the drag active so offscreen groups
/// can be reached, and a drag resting within 24 logical pixels of either end
/// of an overflowing stripe scrolls it, as the collections do, until it
/// reaches that end.
///
/// **Keyboard.** Each stripe is one Tab stop: unmodified arrow keys along the
/// stripe move between its buttons, wrapping past either end as tabs and menus
/// do, unmodified Home and End jump to the first and last, and unmodified
/// Enter or Space expands or collapses the button's tool window; modified
/// chords are left to command bindings. Expanding from a stripe moves focus
/// into the panel. Shortcuts such as Alt+1 are the application's: it registers
/// commands that use a [`ToolWindowController`]. Tab order follows the
/// children: the center, the panels in description order, the edges' docked
/// dividers, then each edge's overlay handle and split, then the stripes.
///
/// **Permissions** ([`Permission`]) decide what the user may do, from locked
/// to open: [`Self::resizable`], [`Self::toggles`], [`Self::movable`],
/// [`Self::reorderable`], [`Self::draggable`], [`Self::overlayable`],
/// [`Self::floatable`] and [`Self::detachable`] on the layout combine with the
/// same permissions on each [`ToolWindow`], and the stricter wins. Switching
/// into or out of floating needs the float permission, into or out of a native
/// window the detach permission, and moving or resizing a floating frame the
/// float permission. A drag needs the drag permission and, where it drops, the
/// reorder permission within its own group or the move permission elsewhere; a
/// target it may not drop on shows that nothing can be dropped. A panel has no
/// options menu when moving, reordering and every switch of mode are all
/// denied outright. [`Self::locked`] denies everything, leaving an arrangement
/// the user can only use; the default allows everything, and since permissions
/// only restrict, no builder lifts a restriction. A bound permission is read
/// at each update: revoking resizing during a held resize cancels it and
/// restores the size from before it. Revoking floating during a frame move or
/// resize cancels it and restores its previous preference. Permissions
/// restrict the user only; the application's own changes through a controller,
/// a reveal or a workspace restore still apply.
///
/// **Reveals** ([`Runtime::reveal`], [`EventContext::request_reveal`]) of
/// content inside a collapsed tool window expand it, also through a layout
/// nested in another layout's center or tool window: the reveal opens the path
/// from the outermost layout inwards.
///
/// **Changes** of expansion, placement, mode and geometry are reported to
/// [`Self::on_change`] as a [`ToolWindowChange`] with its
/// [`ToolWindowChangeKind`] and [`ChangeOrigin`]: [`ChangeOrigin::User`] for
/// stripe buttons, hide buttons, the options menu, drags, divider/floating
/// geometry commits and an overlay hiding when focus leaves it,
/// [`ChangeOrigin::Reveal`], [`ChangeOrigin::Restore`],
/// [`ChangeOrigin::Redescription`] when a new description collapses a tool
/// window, [`ChangeOrigin::Presentation`] when a native window closes or a
/// detach fails, and [`ChangeOrigin::Application`] for controller calls.
///
/// **Workspace.** The layout takes part in [`Workspace`] persistence as the
/// `tool-windows` kind with the maps `expanded` (every tool window's flag),
/// `extents` (the sizes the user, the application or a restore set), `edges`
/// and `groups` (every tool window's edge, `left`, `right`, `top` or `bottom`,
/// and group, `start` or `end`), `order` (every tool window's position in the
/// layout's order), `overlay` (every tool window's overlay flag), `modes`
/// (every tool window's mode, `docked`, `floating` or `window`) and `float-x`,
/// `float-y`, `float-width` and `float-height` (the frames the user, the
/// application or a restore gave tool windows), `splits` (by edge name, the
/// start group's share of each edge whose split was chosen, a number from 0 to
/// 1; the field is left out while every split is equal) and, unless names are
/// bound, the flag `names`. A document describes the whole arrangement:
/// `expanded` and `extents` are required, and a tool window they leave out
/// restores collapsed at its described size. The placement fields are
/// optional, so documents captured before they existed still restore; a tool
/// window they leave out returns to its described edge, group, position and
/// mode, and an edge `splits` leaves out returns to the equal split. A restore
/// never opens a native window, since detached native windows wait for a later
/// workspace schema: a tool window the document has expanded in window mode
/// restores collapsed, in window mode, and opens its window when the user
/// expands it. A restore rejects a missing required field, unknown fields,
/// unknown tool window keys, values of the wrong type, unknown edge or group
/// names, an edge whose mode is [`EdgeMode::None`], negative or repeated
/// positions, negative or non-finite extents, unknown mode names, a floating
/// frame missing one of its four numbers or with a size that is not positive,
/// a split named for no edge or outside 0 to 1, and two expanded docked tool
/// windows in one edge group. Restore is busy while a divider is being resized
/// or a floating frame is being moved or resized. [`Self::persist`]`(false)`
/// leaves the layout out.
///
/// **Identity** is the key of each tool window. Describing the layout again
/// (through [`Runtime::reconcile_children`]) with tool windows added, removed
/// or reordered, or with new titles, icons or permissions, keeps the others'
/// expansion, size and content state; [`ToolWindow::expanded`] applies only
/// when a tool window first mounts. A tool window the user, the application or
/// a restore moved keeps its edge and group while that edge still holds
/// panels, and one whose mode was chosen keeps it; until then the
/// description's edge, group, [`ToolWindow::overlay`] and [`ToolWindow::mode`]
/// apply. A floating frame and a detached panel stay as they are. Once the
/// order was changed, tool windows that stay keep the chosen order and new
/// ones take their described place. An invalid description (see Errors) is
/// rejected by [`Runtime::mount_tree`] or [`Runtime::reconcile_children`]
/// before anything changes, through [`Component::check_description`]: the
/// mounted tool windows, including ones it leaves out, their state, stripes,
/// dividers and panels stay. A controller that a new description replaces or
/// leaves out is detached.
///
/// **Nesting.** A layout can sit in another layout's center or tool window.
/// Each owns only its own stripes and tool windows; keys are unique within one
/// layout, and focus returns to the center of the layout that owns the tool
/// window.
///
/// Inspection reports the layout as a [`SemanticRole::Group`], each stripe as
/// a [`SemanticRole::Toolbar`] with one item per button (expanded state,
/// whether the user may toggle it), each panel as a [`SemanticRole::Group`]
/// named by its title, and each divider as a [`SemanticRole::Splitter`].
///
/// # Errors
/// Mounting or reconciling the layout fails, changing nothing, with
/// [`LayoutError::BlankKey`] for a blank tool window key,
/// [`LayoutError::DuplicateKey`] for a key two tool windows share,
/// [`LayoutError::ReservedKey`] for a reserved tool window key (`center`,
/// `stripe-<edge>`, `divider-<edge>`, `overlay-divider-<edge>`,
/// `split-<edge>`) or content keyed `actions`, `options` or `hide`, and
/// [`LayoutError::UnavailableEdge`] for a tool window on an edge
/// [`ToolWindowLayout::edge`] set to [`EdgeMode::None`]. Returns the original
/// signal error, including `ForeignRuntime`, when building combined
/// layout/item permissions fails; the mounted layout is preserved.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::windowing::*;
/// use pert_ui::Viewport;
/// use std::time::Duration;
///
/// let mut ui = Runtime::new();
/// ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
/// let controller = ToolWindowController::new();
/// // The left edge holds a stripe because a tool window is described on it.
/// let layout = ToolWindowLayout::new(Element::new("editor", Label::new("Main content")))
///     .window(
///         ToolWindow::new("files", "Files", Element::new("tree", Label::new("Files")))
///             .icon(Icon::Folder),
///     )
///     .controller(&controller);
/// ui.mount_tree(Element::new("frame", layout))?;
/// ui.flush(Duration::ZERO)?;
/// let shown = |ui: &Runtime, key: &str| ui.inspect().components.iter().any(|c| c.key == key && c.visible);
/// assert!(!shown(&ui, "tree"));
///
/// // An application command opens the tool window.
/// controller.expand("files")?;
/// ui.flush(Duration::ZERO)?;
/// assert!(shown(&ui, "tree"));
/// # Ok::<(), RuntimeError>(())
/// ```
#[must_use]
pub struct ToolWindowLayout {
    pub(super) link: Rc<Link>,
    center: Option<Element>,
    contents: Vec<(String, Element, Option<Element>)>,
    /// The edges [`Self::edge`] set; the others follow the tool windows
    /// described on them.
    declared: model::PerEdge<bool>,
    names_binding: Option<Signal<bool>>,
    persist: bool,
    on_change: Option<OnChange>,
    controller: Option<ToolWindowController>,
    /// The description's validation failure, if any; the update reports it.
    invalid: Option<LayoutError>,
    build_error: Option<RuntimeError>,
}
description_debug!(ToolWindowLayout);
impl ToolWindowLayout {
    /// Creates a layout around `center`, with persistence on, names hidden
    /// and every permission allowed. An edge holds a stripe
    /// ([`EdgeMode::Stripe`]) while a tool window is described on it and
    /// nothing ([`EdgeMode::None`]) otherwise, unless [`Self::edge`] sets
    /// it.
    pub fn new(center: Element) -> Self {
        Self {
            link: Link::new(Model::new()),
            center: Some(center),
            contents: Vec::new(),
            declared: model::PerEdge::default(),
            names_binding: None,
            persist: true,
            on_change: None,
            controller: None,
            invalid: None,
            build_error: None,
        }
    }
    fn model(&self) -> Rc<RefCell<Model>> {
        self.link.model()
    }
    /// Combines `permission` into the layout's permission for `capability`.
    fn restrict(self, capability: Capability, permission: impl Into<Permission>) -> Self {
        self.model()
            .borrow_mut()
            .permissions
            .restrict(capability, permission);
        self
    }
    /// Sets what an edge holds, whatever is described on it. Needed for
    /// panels without a stripe ([`EdgeMode::Panels`]), for an edge that
    /// starts empty and takes tool windows the user or the application moves
    /// there, and to keep an edge when a redescription removes the last
    /// tool window described on it.
    ///
    /// An edge this never set follows the description: it holds a stripe
    /// ([`EdgeMode::Stripe`]) while a tool window is described on it
    /// ([`ToolWindow::edge`]) and nothing otherwise. Such an edge goes away
    /// when a redescription no longer describes a tool window there; a tool
    /// window that was moved there returns to its described edge.
    /// [`EdgeMode::None`] here refuses tool windows described on the edge.
    pub fn edge(mut self, edge: ToolEdge, mode: EdgeMode) -> Self {
        *self.declared.get_mut(edge) = true;
        *self.model().borrow_mut().edges.get_mut(edge) = mode;
        self
    }
    /// Adds a tool window. An edge [`Self::edge`] did not set holds a stripe
    /// for it; one set to [`EdgeMode::None`] rejects the description.
    pub fn window(mut self, window: ToolWindow) -> Self {
        let ToolWindow {
            mut window,
            content,
            actions,
        } = window;
        self.contents.push((window.key.clone(), content, actions));
        let model = self.model();
        let mut model = model.borrow_mut();
        window.described_edge = window.edge;
        window.described_group = window.group;
        window.described_overlay = window.overlay;
        window.described_mode = window.mode;
        window.described_index = model.windows.len();
        if !*self.declared.get(window.edge) {
            *model.edges.get_mut(window.edge) = EdgeMode::Stripe;
        }
        model.windows.push(window);
        drop(model);
        self
    }
    /// Adds tool windows in order; see [`Self::window`].
    pub fn windows(self, windows: impl IntoIterator<Item = ToolWindow>) -> Self {
        windows.into_iter().fold(self, Self::window)
    }
    /// Restricts resizing of every panel: each divider's permission combines
    /// this with the expanded tool windows' [`ToolWindow::resizable`], and the
    /// stricter wins. The default allows.
    pub fn resizable(self, permission: impl Into<Permission>) -> Self {
        self.restrict(Capability::Resize, permission)
    }
    /// Restricts expanding and collapsing by the user for every tool window:
    /// it combines with each [`ToolWindow::toggles`], and the stricter wins.
    /// The default allows.
    pub fn toggles(self, permission: impl Into<Permission>) -> Self {
        self.restrict(Capability::Toggle, permission)
    }
    /// Restricts moving tool windows to another edge or stripe group by the
    /// user: it combines with each [`ToolWindow::movable`], and the stricter
    /// wins. The default allows.
    pub fn movable(self, permission: impl Into<Permission>) -> Self {
        self.restrict(Capability::Move, permission)
    }
    /// Restricts reordering tool windows within their stripe group by the
    /// user: it combines with each [`ToolWindow::reorderable`], and the
    /// stricter wins. The default allows.
    pub fn reorderable(self, permission: impl Into<Permission>) -> Self {
        self.restrict(Capability::Reorder, permission)
    }
    /// Restricts dragging stripe buttons: it combines with each
    /// [`ToolWindow::draggable`], and the stricter wins. The default allows.
    pub fn draggable(self, permission: impl Into<Permission>) -> Self {
        self.restrict(Capability::Drag, permission)
    }
    /// Restricts switching tool windows between docked and overlay by the
    /// user: it combines with each [`ToolWindow::overlayable`], and the
    /// stricter wins. The default allows.
    pub fn overlayable(self, permission: impl Into<Permission>) -> Self {
        self.restrict(Capability::Overlay, permission)
    }
    /// Restricts switching tool windows between docked and floating, and
    /// moving or resizing floating frames, by the user: it combines with
    /// each [`ToolWindow::floatable`], and the stricter wins. The default
    /// allows.
    pub fn floatable(self, permission: impl Into<Permission>) -> Self {
        self.restrict(Capability::Float, permission)
    }
    /// Restricts opening tool windows in their own native windows, and
    /// returning them from there, by the user: it combines with each
    /// [`ToolWindow::detachable`], and the stricter wins. The default allows.
    pub fn detachable(self, permission: impl Into<Permission>) -> Self {
        self.restrict(Capability::Detach, permission)
    }
    /// Denies every user capability: resizing, expanding or collapsing,
    /// moving, reordering, dragging, switching between docked and overlay,
    /// floating and detaching. An arrangement the user can only use; the
    /// application can still change it through a [`ToolWindowController`].
    pub fn locked(self) -> Self {
        self.resizable(false)
            .toggles(false)
            .movable(false)
            .reorderable(false)
            .draggable(false)
            .overlayable(false)
            .floatable(false)
            .detachable(false)
    }
    /// Whether stripe buttons start with names beside their icons. Applies
    /// only when the layout mounts; the user's later choice, through the
    /// application's own toggle, is retained and persisted. The default is
    /// icons only.
    pub fn show_names(self, names: bool) -> Self {
        self.model().borrow_mut().names = names;
        self
    }
    /// Makes whether stripe buttons show names the application's
    /// `Signal<bool>`: the layout shows what it holds, and
    /// [`ToolWindowController::set_show_names`] writes it. Bound names are not
    /// persisted by the layout.
    pub fn bind_show_names(mut self, names: impl Into<Signal<bool>>) -> Self {
        let names: Signal<bool> = names.into();
        self.names_binding = Some(names);
        self
    }
    /// Whether the layout takes part in workspace persistence. The default
    /// is true.
    pub fn persist(mut self, persist: bool) -> Self {
        self.persist = persist;
        self
    }
    /// Reports each expansion, placement, mode and geometry change after it
    /// took effect, with its origin,
    /// from an event phase as [`Component::deliver_notifications`] describes.
    /// A new description replaces the callback; a description without one
    /// discards changes not yet delivered.
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts.md#after-settling).
    ///
    /// The callback runs on the UI thread and may write bindings, which the
    /// same flush then settles. Its error is returned from the flush after
    /// every pending change was delivered; the change itself stays.
    pub fn on_change(
        mut self,
        on_change: impl FnMut(&mut EventContext, &ToolWindowChange) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(on_change));
        self
    }
    /// Lets `controller` expand and collapse this layout's tool windows. One
    /// controller serves one mounted layout at a time.
    pub fn controller(mut self, controller: &ToolWindowController) -> Self {
        self.controller = Some(controller.clone());
        self
    }
    /// Checks the description: unique, non-reserved keys, edges that hold
    /// panels, and content keys free of the header's.
    fn validate(&self) -> Result<(), LayoutError> {
        let model = self.model();
        let model = model.borrow();
        let mut keys = BTreeSet::new();
        for window in &model.windows {
            if window.key.trim().is_empty() {
                return Err(LayoutError::BlankKey);
            }
            if reserved(&window.key) {
                return Err(LayoutError::ReservedKey(window.key.clone()));
            }
            if !keys.insert(window.key.as_str()) {
                return Err(LayoutError::DuplicateKey(window.key.clone()));
            }
            if *model.edges.get(window.edge) == EdgeMode::None {
                return Err(LayoutError::UnavailableEdge);
            }
        }
        if let Some((_, content, _)) = self
            .contents
            .iter()
            .find(|(_, content, _)| header_key(content.key()))
        {
            return Err(LayoutError::ReservedKey(content.key().to_owned()));
        }
        Ok(())
    }
    /// Keeps at most one expanded tool window per edge group, the first in
    /// description order, recording a collapse of a tool window that was
    /// expanded under `origin`.
    fn enforce_groups(model: &mut Model, origin: Option<ChangeOrigin>) {
        let mut seen = BTreeSet::new();
        let collapse: Vec<String> = model
            .windows
            .iter()
            .filter(|window| {
                window.expanded
                    && window.mode == ToolWindowMode::Docked
                    && !seen.insert((window.edge, window.group))
            })
            .map(|window| window.key.clone())
            .collect();
        for key in collapse {
            match origin {
                Some(origin) => {
                    model.set_expanded(&key, false, origin);
                }
                None => {
                    if let Some(window) = model.windows.iter_mut().find(|w| w.key == key) {
                        window.expanded = false;
                    }
                }
            }
        }
    }
}

impl Component for ToolWindowLayout {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // An invalid description changes nothing: the mounted tool windows
        // and their state stay, its children never remove a stripe or a
        // divider (see `build`), and the update reports the error until a
        // valid description arrives.
        if let Some(error) = next.invalid {
            self.invalid = Some(error);
            return Some(Invalidation::Layout);
        }
        let described = next.link.model();
        next.link.redirect(self.model());
        let described = std::mem::replace(&mut *described.borrow_mut(), Model::new());
        {
            let model = self.model();
            let mut model = model.borrow_mut();
            let previous = std::mem::take(&mut model.windows);
            let rank = |key: &str| previous.iter().position(|old| old.key == key);
            let mut windows = Vec::with_capacity(described.windows.len());
            for mut window in described.windows {
                if let Some(old) = previous.iter().find(|old| old.key == window.key) {
                    // The same binding keeps the title it read.
                    if window.title_source.same_as(&old.title_source) {
                        window.title.clone_from(&old.title);
                    }
                    window.expanded = old.expanded;
                    window.focus_entered = old.focus_entered;
                    window.extent = old.extent;
                    window.restored = old.restored;
                    // A placement the user, the application or a restore
                    // chose survives while its edge still holds panels.
                    if old.placed && *described.edges.get(old.edge) != EdgeMode::None {
                        window.edge = old.edge;
                        window.group = old.group;
                        window.placed = true;
                    }
                    if old.mode_chosen {
                        window.overlay = old.overlay;
                        window.mode = old.mode;
                        window.mode_chosen = true;
                    }
                    window.floating = old.floating;
                    window.restored_floating = old.restored_floating;
                    window.cascade = old.cascade;
                }
                windows.push(window);
            }
            if model.reordered {
                // Tool windows that stay keep their chosen order among the
                // positions they hold; new ones take their described place.
                let mut staying: Vec<usize> = windows
                    .iter()
                    .enumerate()
                    .filter(|(_, window)| rank(&window.key).is_some())
                    .map(|(position, _)| position)
                    .collect();
                let slots = staying.clone();
                staying.sort_by_key(|position| rank(&windows[*position].key));
                let mut taken: Vec<Option<Window>> = windows.into_iter().map(Some).collect();
                let moved: Vec<Window> = staying
                    .iter()
                    .filter_map(|position| taken[*position].take())
                    .collect();
                for (slot, window) in slots.into_iter().zip(moved) {
                    taken[slot] = Some(window);
                }
                windows = taken.into_iter().flatten().collect();
            }
            model.windows = windows;
            model.edges = described.edges;
            model.permissions = described.permissions;
            let keys: BTreeSet<String> = model
                .windows
                .iter()
                .map(|window| window.key.clone())
                .collect();
            model.panels.retain(|key, _| keys.contains(key));
            Self::enforce_groups(&mut model, Some(ChangeOrigin::Redescription));
            if next.on_change.is_none() {
                for delivery in model.deliveries.borrow_mut().iter_mut() {
                    *delivery = None;
                }
            }
        }
        self.names_binding = next.names_binding;
        self.persist = next.persist;
        self.on_change = next.on_change;
        let attached = next.controller;
        if let Some(previous) = self.controller.take()
            && !attached
                .as_ref()
                .is_some_and(|controller| controller.same_as(&previous))
        {
            previous.detach(&self.link);
        }
        self.controller = attached;
        self.invalid = None;
        self.build_error = None;
        Some(Invalidation::Layout)
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.build_error = None;
        self.invalid = self.validate().err();
        {
            let model = self.model();
            Self::enforce_groups(&mut model.borrow_mut(), None);
        }
        match self.build(self.invalid.is_none()) {
            Ok(children) => children,
            Err(error) => {
                self.build_error = Some(error);
                Vec::new()
            }
        }
    }
    fn check_description(&self) -> Result<(), RuntimeError> {
        // Rejected before anything mounts, unmounts or reconciles, so an
        // invalid description never removes a tool window it fails to list.
        if let Some(error) = &self.build_error {
            Err(error.clone())
        } else if let Some(error) = self.invalid.clone() {
            Err(error.into())
        } else {
            Ok(())
        }
    }
    fn unmounted(&mut self) {
        if let Some(controller) = &self.controller {
            controller.detach(&self.link);
        }
    }
    fn stacks_children(&self) -> bool {
        // Overlays lie over the center and floating frames over everything;
        // a press or focus raises the floating frame it reaches. Without
        // either every child keeps its own area.
        self.model().borrow().windows.iter().any(|window| {
            window.expanded && (window.overlay || window.mode != ToolWindowMode::Docked)
        })
    }
    fn child_stacking_priority(&self, key: &str) -> i32 {
        let model = self.model();
        let model = model.borrow();
        match model.window(key) {
            Some(window) if window.mode != ToolWindowMode::Docked => 3,
            Some(window) if window.overlay => 1,
            Some(_) => 0,
            // An overlay's handle, and the divider between two overlays,
            // lie over the overlays whichever was raised last.
            None => {
                let over = ToolEdge::ALL.into_iter().any(|edge| {
                    key == format!("overlay-divider-{}", edge.name())
                        || key == format!("split-{}", edge.name())
                            && model.overlays_on(edge).len() == 2
                });
                if over { 2 } else { 0 }
            }
        }
    }
    fn accepts_hidden_redock(&self, child: &WidgetId) -> bool {
        self.model().borrow().panels.values().any(|id| id == child)
    }
    fn child_redocked(&mut self, cx: &mut EventContext, child: &WidgetId) {
        let model = self.model();
        let mut model = model.borrow_mut();
        let Some(key) = model
            .panels
            .iter()
            .find(|(_, id)| *id == child)
            .map(|(key, _)| key.clone())
        else {
            return;
        };
        model.detached.remove(&key);
        // A return the panel asked for followed a collapse or a change of
        // mode, already recorded. Any other return, such as the user closing
        // the native window, brings the tool window back to its stripe.
        if model.redocking.remove(&key).is_none()
            && model
                .window(&key)
                .is_some_and(|window| window.expanded && window.mode == ToolWindowMode::Window)
        {
            model.set_expanded(&key, false, ChangeOrigin::Presentation);
        }
        model.request();
        cx.invalidate(Invalidation::Layout);
    }
    fn child_visible(&self, key: &str) -> bool {
        let model = self.model();
        let model = model.borrow();
        if model.window(key).is_none() {
            return self.child_visible_in(&model, key);
        }
        model.window(key).is_some_and(|window| window.expanded)
    }
    fn reveal_child(
        &mut self,
        cx: &mut EventContext,
        key: &str,
    ) -> Result<ChildReveal, RuntimeError> {
        self.reveal(cx, key)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.update_layout(cx)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        if let (Some(width), Some(height)) = (available.width(), available.height()) {
            return Ok(Size::new(width, height)?);
        }
        let mut width: f32 = 0.0;
        let mut height: f32 = 0.0;
        for index in 0..cx.len() {
            let size = cx.measure(
                index,
                Constraints::new(available.width(), available.height())?,
            )?;
            width = width.max(size.width());
            height = height.max(size.height());
        }
        Ok(Size::new(
            available.width().unwrap_or(width),
            available.height().unwrap_or(height),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let divider = cx.measurement().metric(MetricRole::ResizeWidth);
        let index_of =
            |cx: &ArrangeContext<'_>, key: &str| -> Result<Option<usize>, RuntimeError> {
                for index in 0..cx.len() {
                    if cx.measurement().key(index)? == key {
                        return Ok(Some(index));
                    }
                }
                Ok(None)
            };
        let model = self.model();
        // An edge's panels along it: one fills it; two share it around the
        // split divider, which is placed between them.
        let place_panels = |cx: &mut ArrangeContext<'_>,
                            open: &[(String, Option<f32>)],
                            edge: ToolEdge,
                            cross: f32,
                            rect: &dyn Fn(f32, f32) -> Result<Rect, GeometryError>|
         -> Result<(), RuntimeError> {
            if open.len() != 2 {
                for (key, _) in open {
                    if let Some(index) = index_of(cx, key)? {
                        let rect = rect(0.0, cross)?;
                        cx.place_clipped(index, rect, rect)?;
                    }
                }
                return Ok(());
            }
            let share = model.borrow().split_share(edge).map(NormalizedValue::get);
            let (geometry, thickness) = split_edge(cross, divider, share);
            *model.borrow_mut().split_geometry.get_mut(edge) = Some(geometry);
            let spans = [
                (0.0, geometry.length),
                (geometry.length + thickness, geometry.room - geometry.length),
            ];
            for ((key, _), (offset, length)) in open.iter().zip(spans) {
                if let Some(index) = index_of(cx, key)? {
                    let rect = rect(offset, length)?;
                    cx.place_clipped(index, rect, rect)?;
                }
            }
            if let Some(index) = index_of(cx, &format!("split-{}", edge.name()))? {
                let rect = rect(geometry.length, thickness)?;
                cx.place_clipped(index, rect, rect)?;
            }
            Ok(())
        };
        // The split of an edge without a pair is arranged by nothing.
        for edge in ToolEdge::ALL {
            if model.borrow().pair_on(edge).is_none() {
                *model.borrow_mut().split_geometry.get_mut(edge) = None;
            }
        }
        let (mut x0, mut y0, mut x1, mut y1) = (0.0f32, 0.0f32, size.width(), size.height());
        // Stripes take the outer edges: left and right at full height first.
        // Children read the model while measuring, so it is not borrowed here.
        for edge in ToolEdge::ALL {
            let Some(index) = index_of(cx, &format!("stripe-{}", edge.name()))? else {
                continue;
            };
            // A stripe an invalid description kept stays hidden and takes no
            // space.
            if *model.borrow().edges.get(edge) != EdgeMode::Stripe {
                continue;
            }
            let natural = cx.measure(index, Constraints::new(None, None)?)?;
            if edge.vertical() {
                let thickness = natural.width().min((x1 - x0).max(0.0));
                let x = if edge == ToolEdge::Left {
                    x0
                } else {
                    x1 - thickness
                };
                let rect = Rect::new(x, y0, thickness, (y1 - y0).max(0.0))?;
                cx.place_clipped(index, rect, rect)?;
                if edge == ToolEdge::Left {
                    x0 += thickness;
                } else {
                    x1 -= thickness;
                }
            } else {
                let thickness = natural.height().min((y1 - y0).max(0.0));
                let y = if edge == ToolEdge::Top {
                    y0
                } else {
                    y1 - thickness
                };
                let rect = Rect::new(x0, y, (x1 - x0).max(0.0), thickness)?;
                cx.place_clipped(index, rect, rect)?;
                if edge == ToolEdge::Top {
                    y0 += thickness;
                } else {
                    y1 -= thickness;
                }
            }
        }
        // Panels: left and right span the inner height, top and bottom sit
        // between them.
        for edge in ToolEdge::ALL {
            let open: Vec<(String, Option<f32>)> = model
                .borrow()
                .open_on(edge)
                .into_iter()
                .map(|window| {
                    (
                        window.key.clone(),
                        window.extent.or(window.described_extent),
                    )
                })
                .collect();
            if open.is_empty() {
                *model.borrow_mut().geometry.get_mut(edge) = None;
                continue;
            }
            let along = if edge.vertical() { x1 - x0 } else { y1 - y0 }.max(0.0);
            let maximum = (along - divider - CENTER_MINIMUM).max(0.0);
            let minimum = PANEL_MINIMUM.min(maximum);
            let preferred = open[0].1.unwrap_or(along * DEFAULT_SHARE);
            let extent = preferred.clamp(minimum, maximum);
            *model.borrow_mut().geometry.get_mut(edge) = Some(model::EdgeGeometry {
                extent,
                minimum,
                maximum,
            });
            let cross = if edge.vertical() { y1 - y0 } else { x1 - x0 }.max(0.0);
            place_panels(cx, &open, edge, cross, &|offset, length| match edge {
                ToolEdge::Left => Rect::new(x0, y0 + offset, extent, length),
                ToolEdge::Right => Rect::new(x1 - extent, y0 + offset, extent, length),
                ToolEdge::Top => Rect::new(x0 + offset, y0, length, extent),
                ToolEdge::Bottom => Rect::new(x0 + offset, y1 - extent, length, extent),
            })?;
            let rule = divider.min((along - extent).max(0.0));
            let line = match edge {
                ToolEdge::Left => Rect::new(x0 + extent, y0, rule, cross)?,
                ToolEdge::Right => Rect::new(x1 - extent - rule, y0, rule, cross)?,
                ToolEdge::Top => Rect::new(x0, y0 + extent, cross, rule)?,
                ToolEdge::Bottom => Rect::new(x0, y1 - extent - rule, cross, rule)?,
            };
            if let Some(index) = index_of(cx, &format!("divider-{}", edge.name()))? {
                cx.place_clipped(index, line, line)?;
            }
            match edge {
                ToolEdge::Left => x0 += extent + rule,
                ToolEdge::Right => x1 -= extent + rule,
                ToolEdge::Top => y0 += extent + rule,
                ToolEdge::Bottom => y1 -= extent + rule,
            }
        }
        if let Some(index) = index_of(cx, "center")? {
            let rect = Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))?;
            cx.place_clipped(index, rect, rect)?;
        }
        // Overlay panels lie over the center at its side of their edge; they
        // come after the center among the children, so they paint above it.
        for edge in ToolEdge::ALL {
            let open: Vec<(String, Option<f32>)> = model
                .borrow()
                .overlays_on(edge)
                .into_iter()
                .map(|window| {
                    (
                        window.key.clone(),
                        window.extent.or(window.described_extent),
                    )
                })
                .collect();
            if open.is_empty() {
                *model.borrow_mut().overlay_geometry.get_mut(edge) = None;
                continue;
            }
            let along = if edge.vertical() { x1 - x0 } else { y1 - y0 }.max(0.0);
            let cross = if edge.vertical() { y1 - y0 } else { x1 - x0 }.max(0.0);
            // The overlays of an edge share one extent, as its docked panels
            // do, and may cover the whole center.
            let minimum = PANEL_MINIMUM.min(along);
            let extent = open[0]
                .1
                .unwrap_or(along * DEFAULT_SHARE)
                .clamp(minimum, along);
            *model.borrow_mut().overlay_geometry.get_mut(edge) = Some(model::EdgeGeometry {
                extent,
                minimum,
                maximum: along,
            });
            place_panels(cx, &open, edge, cross, &|offset, length| match edge {
                ToolEdge::Left => Rect::new(x0, y0 + offset, extent, length),
                ToolEdge::Right => Rect::new(x1 - extent, y0 + offset, extent, length),
                ToolEdge::Top => Rect::new(x0 + offset, y0, length, extent),
                ToolEdge::Bottom => Rect::new(x0 + offset, y1 - extent, length, extent),
            })?;
            // The handle lies on the center along the overlay's inner side,
            // or over the overlay's last pixels when it covers the center.
            let rule = divider.min(along);
            let start = extent.min(along - rule);
            let line = match edge {
                ToolEdge::Left => Rect::new(x0 + start, y0, rule, cross)?,
                ToolEdge::Right => Rect::new(x1 - start - rule, y0, rule, cross)?,
                ToolEdge::Top => Rect::new(x0, y0 + start, cross, rule)?,
                ToolEdge::Bottom => Rect::new(x0, y1 - start - rule, cross, rule)?,
            };
            if let Some(index) = index_of(cx, &format!("overlay-divider-{}", edge.name()))? {
                cx.place_clipped(index, line, line)?;
            }
        }
        // Floating frames lie over the whole layout. A tool window waiting
        // for its own native window shows there until the window takes it.
        let floating: Vec<(String, Option<Rect>, u32)> = {
            let mut model = model.borrow_mut();
            let model = &mut *model;
            let detached = &model.detached;
            let held = &model.floating_interactions;
            // A default frame takes the lowest cascade step free when it
            // appears and keeps it while it is shown, also through a move
            // or resize in progress, which Escape returns to that step.
            let mut taken = Vec::new();
            for window in &mut model.windows {
                let shown = window.expanded
                    && (window.mode == ToolWindowMode::Floating
                        || (window.mode == ToolWindowMode::Window
                            && !detached.contains_key(&window.key)));
                if !shown || window.floating.is_some() && !held.contains(&window.key) {
                    window.cascade = None;
                }
                taken.extend(window.cascade);
            }
            let mut frames = Vec::new();
            for window in &mut model.windows {
                let shown = window.expanded
                    && (window.mode == ToolWindowMode::Floating
                        || (window.mode == ToolWindowMode::Window
                            && !detached.contains_key(&window.key)));
                if !shown {
                    continue;
                }
                if window.floating.is_none() && window.cascade.is_none() {
                    let step = (0..).find(|step| !taken.contains(step)).unwrap_or(0);
                    taken.push(step);
                    window.cascade = Some(step);
                }
                frames.push((
                    window.key.clone(),
                    window.floating,
                    window.cascade.unwrap_or(0),
                ));
            }
            frames
        };
        for (key, frame, cascade) in floating {
            if let Some(index) = index_of(cx, &key)? {
                let rect = floating_frame(frame, size, cascade)?;
                cx.place(index, rect)?;
            }
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let model = self.model();
        let (change, dirty, return_focus, center, revision) = {
            let mut model = model.borrow_mut();
            let change = model.deliveries.borrow_mut().pop_front().flatten();
            model.hide_left_overlays();
            let return_focus = std::mem::take(&mut model.return_focus);
            if return_focus {
                model.focused_panel = None;
            }
            (
                change,
                model.presentation_dirty.replace(false),
                return_focus,
                model.center.clone(),
                model.revision.clone(),
            )
        };
        let mut result = Ok(());
        if let Err(error) = model.borrow_mut().window_titles.deliver(cx) {
            result = Err(error);
        }
        if let Err(error) = self.request_detachments(cx)
            && result.is_ok()
        {
            result = Err(error);
        }
        if dirty {
            cx.invalidate(Invalidation::Layout);
        }
        if dirty
            && let Some(revision) = revision
            && let Err(error) = revision
                .get()
                .and_then(|value| revision.set(value.wrapping_add(1)))
            && result.is_ok()
        {
            result = Err(error);
        }
        if return_focus
            && let Some(center) = center
            && let Err(error) = cx.request_focus_within(&center)
            && result.is_ok()
        {
            result = Err(error);
        }
        if let (Some(on_change), Some(change)) = (&mut self.on_change, change)
            && let Err(error) = on_change(cx, &change)
            && result.is_ok()
        {
            result = Err(error);
        }
        result
    }
    fn workspace_state(&self) -> Result<Option<ViewState>, WorkspaceError> {
        if !self.persist {
            return Ok(None);
        }
        let model = self.model();
        let model = model.borrow();
        let expanded = WorkspaceValue::map(
            model
                .windows
                .iter()
                .map(|window| (window.key.clone(), WorkspaceValue::flag(window.expanded))),
        )?;
        let mut extents = Vec::new();
        for window in &model.windows {
            if let Some(extent) = window.extent {
                let number = match window.restored {
                    Some((value, document)) if value == extent => document,
                    _ => f64::from(extent),
                };
                extents.push((window.key.clone(), WorkspaceValue::number(number)?));
            }
        }
        let edges = WorkspaceValue::map(
            model
                .windows
                .iter()
                .map(|window| {
                    Ok((
                        window.key.clone(),
                        WorkspaceValue::text(window.edge.name())?,
                    ))
                })
                .collect::<Result<Vec<_>, WorkspaceError>>()?,
        )?;
        let groups = WorkspaceValue::map(
            model
                .windows
                .iter()
                .map(|window| {
                    Ok((
                        window.key.clone(),
                        WorkspaceValue::text(window.group.name())?,
                    ))
                })
                .collect::<Result<Vec<_>, WorkspaceError>>()?,
        )?;
        let order =
            WorkspaceValue::map(model.windows.iter().enumerate().map(|(position, window)| {
                (
                    window.key.clone(),
                    WorkspaceValue::integer(i64::try_from(position).unwrap_or(i64::MAX)),
                )
            }))?;
        let overlay = WorkspaceValue::map(
            model
                .windows
                .iter()
                .map(|window| (window.key.clone(), WorkspaceValue::flag(window.overlay))),
        )?;
        let modes = WorkspaceValue::map(
            model
                .windows
                .iter()
                .map(|window| {
                    Ok((
                        window.key.clone(),
                        WorkspaceValue::text(window.mode.name())?,
                    ))
                })
                .collect::<Result<Vec<_>, WorkspaceError>>()?,
        )?;
        let mut frames: [Vec<(String, WorkspaceValue)>; 4] = Default::default();
        for window in &model.windows {
            let Some(frame) = window.floating else {
                continue;
            };
            let numbers = match window.restored_floating {
                Some((restored, numbers)) if restored == frame => numbers,
                _ => frame.values().map(f64::from),
            };
            for (list, number) in frames.iter_mut().zip(numbers) {
                list.push((window.key.clone(), WorkspaceValue::number(number)?));
            }
        }
        let [float_x, float_y, float_width, float_height] = frames;
        let mut state = ViewState::new("tool-windows")?
            .with("expanded", expanded)?
            .with("extents", WorkspaceValue::map(extents)?)?
            .with("edges", edges)?
            .with("groups", groups)?
            .with("order", order)?
            .with("overlay", overlay)?
            .with("modes", modes)?
            .with("float-x", WorkspaceValue::map(float_x)?)?
            .with("float-y", WorkspaceValue::map(float_y)?)?
            .with("float-width", WorkspaceValue::map(float_width)?)?
            .with("float-height", WorkspaceValue::map(float_height)?)?;
        if self.names_binding.is_none() {
            state = state.with("names", WorkspaceValue::flag(model.names))?;
        }
        // Only the edges whose split was chosen; a document without the
        // field restores the equal split everywhere.
        let mut splits = Vec::new();
        for edge in ToolEdge::ALL {
            // An edge a re-description emptied keeps its split for when it
            // holds panels again, and writes none a restore would reject.
            if *model.edges.get(edge) == EdgeMode::None {
                continue;
            }
            if let Some(split) = model.split.get(edge) {
                let number = split
                    .restored
                    .unwrap_or_else(|| f64::from(split.share.get()));
                splits.push((edge.name().to_owned(), WorkspaceValue::number(number)?));
            }
        }
        if !splits.is_empty() {
            state = state.with("splits", WorkspaceValue::map(splits)?)?;
        }
        Ok(Some(state))
    }
    fn restore_workspace_state(
        &mut self,
        state: &ViewState,
    ) -> Result<Invalidation, RestoreRejection> {
        let model = self.model();
        let mut model = model.borrow_mut();
        let mut document = workspace::parse(state, &model)?;
        workspace::validate(&mut document, &model)?;
        workspace::apply(document, &mut model, self.names_binding.is_some());
        Ok(Invalidation::Layout)
    }
    fn inspect(&self) -> ComponentDetails {
        let model = self.model();
        let model = model.borrow();
        let mut details = ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Group)),
            ..ComponentDetails::default()
        };
        let expanded: Vec<&str> = model
            .windows
            .iter()
            .filter(|window| window.expanded)
            .map(|window| window.key.as_str())
            .collect();
        details
            .properties
            .insert("expanded".into(), InspectValue::Text(expanded.join(",")));
        let overlay: Vec<&str> = model
            .windows
            .iter()
            .filter(|window| window.overlay)
            .map(|window| window.key.as_str())
            .collect();
        details
            .properties
            .insert("overlay".into(), InspectValue::Text(overlay.join(",")));
        let modes: Vec<String> = model
            .windows
            .iter()
            .filter(|window| window.mode != ToolWindowMode::Docked)
            .map(|window| format!("{}:{}", window.key, window.mode.name()))
            .collect();
        details
            .properties
            .insert("modes".into(), InspectValue::Text(modes.join(",")));
        let detached: Vec<&str> = model.detached.keys().map(String::as_str).collect();
        details
            .properties
            .insert("detached".into(), InspectValue::Text(detached.join(",")));
        let placement: Vec<String> = model
            .windows
            .iter()
            .map(|window| {
                format!(
                    "{}:{}:{}",
                    window.key,
                    window.edge.name(),
                    window.group.name()
                )
            })
            .collect();
        details
            .properties
            .insert("placement".into(), InspectValue::Text(placement.join(",")));
        details
            .properties
            .insert("names".into(), InspectValue::Bool(model.names));
        details
            .properties
            .insert("persist".into(), InspectValue::Bool(self.persist));
        details
    }
}
impl ToolWindowLayout {
    /// Builds the description's children: the center, a panel per tool
    /// window, a divider per edge that holds panels and a stripe per edge
    /// that has one. An invalid description gets a stripe and a divider on
    /// every edge, which its update leaves hidden, so re-describing a layout
    /// with it removes none that the mounted layout shows.
    ///
    /// # Errors
    /// Returns the error of building a panel's hide button binding.
    fn build(&mut self, valid: bool) -> Result<Vec<Element>, RuntimeError> {
        let model = self.model();
        let model = model.borrow();
        let mut children = Vec::new();
        if let Some(center) = self.center.take() {
            children.push(Element::new("center", Container::new(center)).structural());
        }
        let mut built = BTreeSet::new();
        for (key, content, actions) in std::mem::take(&mut self.contents) {
            // An invalid key fails the update; skipping its panel keeps the
            // mount from failing first on a duplicate sibling key.
            if key.trim().is_empty()
                || reserved(&key)
                || header_key(content.key())
                || !built.insert(key.clone())
            {
                continue;
            }
            let Some(window) = model.window(&key) else {
                continue;
            };
            // The options menu exists unless the user may never move,
            // reorder or switch the tool window.
            let options = model.has_options(&key);
            let panel = panel::Panel::new(
                self.link.clone(),
                window,
                model.toggle_permission(&key),
                options,
                content,
                actions,
            )?;
            children.push(Element::new(key, panel));
        }
        for edge in ToolEdge::ALL {
            if !valid || *model.edges.get(edge) != EdgeMode::None {
                children.push(
                    Element::new(
                        format!("divider-{}", edge.name()),
                        divider::EdgeDivider::new(
                            self.link.clone(),
                            edge,
                            model::DividerKind::Docked,
                        ),
                    )
                    .structural(),
                );
            }
        }
        // After the docked dividers, so those keep their place among the
        // children whatever an edge shows.
        for edge in ToolEdge::ALL {
            if !valid || *model.edges.get(edge) != EdgeMode::None {
                for (part, kind) in [
                    ("overlay-divider", model::DividerKind::Overlay),
                    ("split", model::DividerKind::Split),
                ] {
                    children.push(
                        Element::new(
                            format!("{part}-{}", edge.name()),
                            divider::EdgeDivider::new(self.link.clone(), edge, kind),
                        )
                        .structural(),
                    );
                }
            }
        }
        for edge in ToolEdge::ALL {
            if !valid || *model.edges.get(edge) == EdgeMode::Stripe {
                children.push(
                    Element::new(
                        format!("stripe-{}", edge.name()),
                        stripe::Stripe::new(self.link.clone(), edge),
                    )
                    .structural(),
                );
            }
        }
        Ok(children)
    }
    /// Asks the runtime to present each expanded tool window in window mode
    /// that has no native window yet, from the layout's delivery. A request
    /// the runtime refuses returns the tool window to docking.
    ///
    /// # Errors
    /// Returns the runtime's refusal of the request, such as
    /// [`RuntimeError::WindowRequestFull`], after docking the tool window.
    fn request_detachments(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let model = self.model();
        let wanted: Vec<(String, String, WidgetId, Option<Rect>)> = {
            let model = model.borrow();
            model
                .windows
                .iter()
                .filter(|window| {
                    window.expanded
                        && window.mode == ToolWindowMode::Window
                        && !model.detached.contains_key(&window.key)
                        && !model.detaching.contains_key(&window.key)
                })
                .filter_map(|window| {
                    let panel = model.panels.get(&window.key)?.clone();
                    Some((
                        window.key.clone(),
                        window.title.clone(),
                        panel,
                        window.floating,
                    ))
                })
                .collect()
        };
        if !wanted.is_empty() {
            model.borrow_mut().home = Some(cx.native_window());
        }
        let mut result = Ok(());
        for (key, title, panel, frame) in wanted {
            let request = (|| {
                let mut options = NativeWindowOptions::new(title)?;
                if let Some(frame) = frame {
                    options = options.size(Size::new(frame.width(), frame.height())?)?;
                }
                cx.detach_view(&panel, options)
            })();
            match request {
                Ok(receipt) => {
                    model.borrow_mut().detaching.insert(key, receipt);
                }
                Err(error) => {
                    model.borrow_mut().set_mode(
                        &key,
                        ToolWindowMode::Docked,
                        ChangeOrigin::Presentation,
                    );
                    if result.is_ok() {
                        result = Err(error);
                    }
                }
            }
        }
        result
    }
    fn reveal(&mut self, cx: &mut EventContext, key: &str) -> Result<ChildReveal, RuntimeError> {
        let model = self.model();
        let mut model = model.borrow_mut();
        if model.window(key).is_none() {
            return Ok(if self.child_visible_in(&model, key) {
                ChildReveal::AlreadyVisible
            } else {
                ChildReveal::Refused
            });
        }
        if model.is_expanded(key) {
            return Ok(ChildReveal::AlreadyVisible);
        }
        model.set_expanded(key, true, ChangeOrigin::Reveal);
        cx.invalidate(Invalidation::Layout);
        Ok(ChildReveal::Changed)
    }
    fn update_layout(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if let Some(error) = self.invalid.clone() {
            return Err(error.into());
        }
        let names = match &self.names_binding {
            Some(binding) => Some(cx.read(binding)?),
            None => None,
        };
        let model = self.model();
        let revision = model::revision(&model, cx);
        cx.read(&revision)?;
        // Every title, for the names the layout itself gives, such as a
        // native window's title when a tool window detaches.
        model::read_titles(&model, cx, |_| true)?;
        let mut model = model.borrow_mut();
        if model.notifier.is_none() {
            model.notifier = Some(cx.notifier());
        }
        model.started = true;
        model.names_binding = self.names_binding.clone();
        if let Some(names) = names
            && model.names != names
        {
            // The stripes follow at the delivery, which marks the model changed.
            model.names = names;
            model.request();
        }
        // The center and the panels also register themselves as they update,
        // since children requested here mount after this update.
        let mut detached = BTreeMap::new();
        for child in cx.children() {
            if child.key() == "center" {
                model.center = Some(child.id().clone());
            } else if model.window(child.key()).is_some() {
                model
                    .panels
                    .insert(child.key().to_owned(), child.id().clone());
                if let Some(window) = child.detached_window() {
                    detached.insert(child.key().to_owned(), window);
                }
            }
        }
        model.detached = detached;
        // A detached panel's window follows its tool window's title.
        let views: Vec<_> = model
            .detached
            .iter()
            .filter_map(|(key, window)| {
                Some((
                    key.clone(),
                    window.clone(),
                    model.window(key)?.title.clone(),
                ))
            })
            .collect();
        if model.window_titles.update(cx, views)? {
            model.request();
        }
        // A detach request that failed returns the tool window to docking; one
        // presented is now among the detached children.
        let receipts: Vec<(String, PresentationReceipt)> = model
            .detaching
            .iter()
            .map(|(key, receipt)| (key.clone(), receipt.clone()))
            .collect();
        // A return request that failed is asked again at the next delivery.
        let returning: Vec<(String, PresentationReceipt)> = model
            .redocking
            .iter()
            .map(|(key, receipt)| (key.clone(), receipt.clone()))
            .collect();
        for (key, receipt) in returning {
            if matches!(
                cx.read(&receipt.status_binding())?,
                PresentationStatus::Failed(_) | PresentationStatus::CloseRejected
            ) {
                model.redocking.remove(&key);
                model.request();
            }
        }
        for (key, receipt) in receipts {
            let status = cx.read(&receipt.status_binding())?;
            match status {
                PresentationStatus::Pending => {}
                PresentationStatus::Presented(_) => {
                    model.detaching.remove(&key);
                }
                _ => {
                    model.detaching.remove(&key);
                    if !model.detached.contains_key(&key) {
                        model.set_mode(&key, ToolWindowMode::Docked, ChangeOrigin::Presentation);
                    }
                }
            }
        }
        drop(model);
        if let Some(controller) = &self.controller {
            controller.attach(&self.link);
        }
        cx.request_layout();
        Ok(())
    }
}
impl ToolWindowLayout {
    /// Whether a child that is not a tool window's panel shows: the center
    /// always, a stripe while its edge has one, a divider while its edge
    /// holds an expanded docked panel. Anything else, such as a panel an
    /// invalid description added, stays hidden.
    fn child_visible_in(&self, model: &Model, key: &str) -> bool {
        if key == "center" {
            return true;
        }
        for edge in ToolEdge::ALL {
            if key == format!("stripe-{}", edge.name()) {
                return *model.edges.get(edge) == EdgeMode::Stripe;
            }
            if key == format!("divider-{}", edge.name()) {
                return *model.edges.get(edge) != EdgeMode::None && !model.open_on(edge).is_empty();
            }
            if key == format!("overlay-divider-{}", edge.name()) {
                return *model.edges.get(edge) != EdgeMode::None
                    && !model.overlays_on(edge).is_empty();
            }
            if key == format!("split-{}", edge.name()) {
                return *model.edges.get(edge) != EdgeMode::None && model.pair_on(edge).is_some();
            }
        }
        false
    }
}
