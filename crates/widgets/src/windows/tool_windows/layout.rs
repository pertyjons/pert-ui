//! The layout component: its description, arrangement, notifications and
//! workspace capture.
use super::model::{self, Capability, DividerKind, Link, Model, PerEdge, ResizeGeometry, Window};
use super::workspace;
use super::*;
use crate::shared::{axis::Axis, support::child_index};
use crate::windows::frame::reachable;
use crate::*;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

type OnChange = Box<dyn FnMut(&mut EventContext, &ToolWindowChange) -> Result<(), RuntimeError>>;

/// A part the layout has at an edge, besides the panels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EdgePart {
    Stripe,
    Divider(DividerKind),
}

impl ToolEdge {
    /// The key of the child that is `part` of this edge.
    const fn key(self, part: EdgePart) -> &'static str {
        macro_rules! keys {
            ($edge:literal) => {
                match part {
                    EdgePart::Stripe => concat!("stripe-", $edge),
                    EdgePart::Divider(DividerKind::Docked) => concat!("divider-", $edge),
                    EdgePart::Divider(DividerKind::Overlay) => concat!("overlay-divider-", $edge),
                    EdgePart::Divider(DividerKind::Split) => concat!("split-", $edge),
                }
            };
        }
        match self {
            Self::Left => keys!("left"),
            Self::Right => keys!("right"),
            Self::Top => keys!("top"),
            Self::Bottom => keys!("bottom"),
        }
    }
    /// The edge and part a child's key names, if it is one of these.
    fn part(key: &str) -> Option<(Self, EdgePart)> {
        let parts = || {
            DividerKind::ALL
                .map(EdgePart::Divider)
                .into_iter()
                .chain([EdgePart::Stripe])
        };
        Self::ALL
            .into_iter()
            .flat_map(|edge| parts().map(move |part| (edge, part)))
            .find(|(edge, part)| edge.key(*part) == key)
    }
}

/// Keys the layout uses for its own children; a tool window may not use them.
fn reserved(key: &str) -> bool {
    key == "center" || ToolEdge::part(key).is_some()
}

/// Whether the layout shows its child `key` while no tool window is maximized.
fn shows(model: &Model, key: &str) -> bool {
    match (model.window(key), ToolEdge::part(key)) {
        (Some(window), _) => window.expanded,
        (None, Some((edge, EdgePart::Stripe))) => *model.edges.get(edge) == EdgeMode::Stripe,
        (None, Some((edge, EdgePart::Divider(kind)))) => !model.resized_by(edge, kind).is_empty(),
        (None, None) => key == "center",
    }
}

/// What the parts placed so far leave free inside the layout: the start and
/// end of the space along each axis.
#[derive(Clone, Copy)]
struct Free {
    horizontal: (f32, f32),
    vertical: (f32, f32),
}
impl Free {
    fn new(size: Size) -> Self {
        Self {
            horizontal: (0.0, size.width()),
            vertical: (0.0, size.height()),
        }
    }
    fn span(self, axis: Axis) -> (f32, f32) {
        axis.order(self.horizontal, self.vertical).0
    }
    fn extent(self, axis: Axis) -> f32 {
        let (start, end) = self.span(axis);
        (end - start).max(0.0)
    }
    /// The strip along `edge` that lies `offset` from it and is `thickness`
    /// wide.
    fn strip(self, edge: ToolEdge, offset: f32, thickness: f32) -> Result<Rect, GeometryError> {
        let (axis, along) = (edge.axis(), edge.axis().other());
        let (start, end) = self.span(axis);
        let at = if edge.leads() {
            start + offset
        } else {
            (end - offset - thickness).max(0.0)
        };
        axis.rect((at, self.span(along).0), (thickness, self.extent(along)))
    }
    /// Takes what is `thickness` from `edge` away.
    fn take(&mut self, edge: ToolEdge, thickness: f32) {
        let axis = edge.axis();
        let span = match axis {
            Axis::Horizontal => &mut self.horizontal,
            Axis::Vertical => &mut self.vertical,
        };
        if edge.leads() {
            span.0 += thickness;
        } else {
            span.1 -= thickness;
        }
    }
    fn area(self) -> Result<Rect, GeometryError> {
        Rect::new(
            self.horizontal.0,
            self.vertical.0,
            self.extent(Axis::Horizontal),
            self.extent(Axis::Vertical),
        )
    }
}

/// Places the child with `key`, if there is one, in `area`, of which `clip` is
/// in view.
fn place_part(
    cx: &mut ArrangeContext<'_>,
    key: &str,
    area: Rect,
    clip: Rect,
) -> Result<(), RuntimeError> {
    match child_index(cx.measurement(), key)? {
        Some(index) => cx.place_clipped(index, area, clip),
        None => Ok(()),
    }
}

/// How an edge's two panels share `cross`, the edge's length, around a
/// divider `divider` thick: the start panel's length, the divider's
/// thickness there, and the range the start panel's length may take. Each
/// panel keeps `PANEL_MINIMUM` while the edge has room for two; a shorter
/// edge is shared equally. `share` is the start panel's share of the room
/// the two have, the equal split when `None`.
fn split_edge(cross: f32, divider: f32, share: Option<f32>) -> (ResizeGeometry, f32) {
    let thickness = divider.min(cross);
    let room = cross - thickness;
    let (minimum, maximum) = if room < 2.0 * PANEL_MINIMUM {
        (room / 2.0, room / 2.0)
    } else {
        (PANEL_MINIMUM, room - PANEL_MINIMUM)
    };
    let length = (share.unwrap_or(0.5) * room).clamp(minimum, maximum);
    (
        ResizeGeometry {
            extent: length,
            minimum,
            maximum,
            room,
        },
        thickness,
    )
}

/// What the panels docked at one edge ask for: an extent, or `None` for the
/// default share, and the one they are held at while the opposite edge is
/// resized.
#[derive(Clone, Copy)]
struct Demand {
    extent: Option<f32>,
    held: Option<f32>,
}

/// Allocates extents, interactive divider bounds and reserved divider
/// thickness for the docked panels of two opposing edges on one axis of
/// post-stripe length `along`. An edge without panels has no demand.
///
/// Default quarter-shares are computed against the full `along`. Dividers are
/// reserved strictly from space above the baseline floor
/// `CENTER_MINIMUM.min(center_min)` so dividers never eat into the center floor.
/// Preferred extents yield down to `PANEL_MINIMUM` (via fair water-filling) to
/// protect `center_min`, then the center yields down to the baseline floor
/// before panels shrink below `PANEL_MINIMUM`. While one side is actively
/// resizing, the opposite side is held at its prior arranged extent, so the
/// dragged divider tracks 1:1 without oscillation or moving the opposite panel.
fn allocate_axis(
    along: f32,
    divider: f32,
    center_min: f32,
    demands: [Option<Demand>; 2],
) -> ([Option<ResizeGeometry>; 2], f32) {
    let sides = demands.iter().flatten().count() as f32;
    if sides == 0.0 {
        return ([None; 2], 0.0);
    }
    let baseline = CENTER_MINIMUM.min(center_min);
    let divider = divider.min((along - baseline).max(0.0) / sides);
    let beside = |center: f32| (along - sides * divider - center).max(0.0);
    let budget = beside(center_min).max((sides * PANEL_MINIMUM).min(beside(baseline)));
    // Without room for the minimum of every side, they share equally.
    let minimum = PANEL_MINIMUM.min(budget / sides);
    let maximum = budget - minimum * (sides - 1.0);
    let wanted = demands.map(|demand| {
        demand.map_or(0.0, |demand| {
            demand
                .held
                .or(demand.extent)
                .unwrap_or(along * DEFAULT_SHARE)
                .clamp(minimum, maximum)
        })
    });
    let held = |side: usize| demands[side].is_some_and(|demand| demand.held.is_some());
    let extent = |side: usize| {
        let other = 1 - side;
        if held(side) {
            return wanted[side];
        }
        // Max-min fair allocation (water-filling): a side asking for at most
        // half of the budget keeps its exact extent (so releasing a drag never
        // jumps), while two asking for more share equally.
        let left = budget - wanted[other];
        let fair = if held(other) {
            left
        } else {
            left.max(budget / 2.0)
        };
        wanted[side].min(fair.max(minimum))
    };
    let extents = [extent(0), extent(1)];
    let geometry = |side: usize| {
        demands[side].map(|_| ResizeGeometry {
            extent: extents[side],
            minimum,
            maximum: (budget - extents[1 - side]).max(minimum),
            room: along,
        })
    };
    ([geometry(0), geometry(1)], divider)
}

/// The smallest extent a panel is given across its edge while space allows,
/// in logical pixels, as for the edges of a [`RegionLayout`].
const PANEL_MINIMUM: f32 = 64.0;
/// The default smallest extent left to the center along each axis while space
/// allows, unless [`ToolWindowLayout::center_min_width`],
/// [`ToolWindowLayout::center_min_height`] or the center child's hard minimum
/// asks for more.
const CENTER_MINIMUM: f32 = 64.0;
/// The share of the inner extent a panel takes before the user resizes it,
/// unless its description gives an extent.
const DEFAULT_SHARE: f32 = 0.25;
/// The smallest floating frame, in logical pixels: wide enough for a header
/// with its buttons.
const FLOAT_MINIMUM: (f32, f32) = (160.0, 120.0);
/// How far, right and down, each further default floating frame lies from
/// the one before it, in logical pixels: enough to leave the header of the
/// frame below reachable.
const FLOAT_CASCADE: f32 = 32.0;

/// The sizes the user can give a floating frame.
pub(super) fn floating_limits() -> Result<SizeLimits, RuntimeError> {
    let minimum = Size::new(FLOAT_MINIMUM.0, FLOAT_MINIMUM.1)?;
    Ok(SizeLimits::at_least(minimum))
}

/// The frame a floating tool window takes in a layout of `size`: its own
/// frame, kept reachable, or a default one, centered and moved `cascade`
/// steps right and down so default frames do not cover each other.
fn floating_frame(frame: Option<Rect>, size: Size, cascade: u32) -> Result<Rect, RuntimeError> {
    let (w, h) = (size.width(), size.height());
    let (width, height) = match frame {
        Some(frame) => (
            frame.width().max(FLOAT_MINIMUM.0),
            frame.height().max(FLOAT_MINIMUM.1),
        ),
        None => (
            (w * 0.4).max(FLOAT_MINIMUM.0).min(w),
            (h * 0.5).max(FLOAT_MINIMUM.1).min(h),
        ),
    };
    let step = FLOAT_CASCADE * cascade as f32;
    let origin = frame.map_or(
        ((w - width) / 2.0 + step, (h - height) / 2.0 + step),
        |frame| (frame.x(), frame.y()),
    );
    let (x, y) = reachable(origin, Size::new(width, height)?, Some(size));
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
/// When both groups of an edge are expanded they share the edge, according to
/// [`Self::group_split`] (equally by default) until the split between them is
/// moved (see **Split** below). Stripe buttons show
/// icons, or icons and names ([`Self::show_names`],
/// [`Self::bind_show_names`]); a tool window without an icon always shows its
/// title.
///
/// **Arrangement.** Stripes take the outer edges, left and right at full
/// height. Inside them, left and right panels span the inner height and top
/// and bottom panels sit between them; the center fills the rest. A panel
/// starts at its description's [`ToolWindow::extent`] or a quarter of the
/// post-stripe axis length, never below 64 logical pixels while the center
/// keeps its minimum (64 logical pixels by default, or the larger of
/// [`Self::center_min_width`] / [`Self::center_min_height`] and the center
/// child's hard minimum). Temporary viewport constraints clamp arranged extents
/// without overwriting preferred sizes, so growing the viewport restores them;
/// an active divider drag or keyboard resize while constrained commits the
/// clamped extent. The divider between a panel and the center resizes it: a
/// pointer drag commits on release, arrow keys move it by 8 logical pixels
/// (Shift: 1, the fine step) and PageUp and PageDown by 32 while the divider
/// has focus, and Escape restores the size from before the resize. Control,
/// Alt and Super arrow chords are left to command bindings. A collapsed tool
/// window takes no space and is not presented, but keeps its component state,
/// drafts and scroll positions and its last size, as an unselected tab does.
///
/// **Panels.** A panel has a header with the tool window's icon and title, the
/// optional [`ToolWindow::actions`], an options menu, a maximize button when it
/// is [`ToolWindow::maximizable`] and a hide button, and its content below. A
/// header too narrow for all of them gives them up in a fixed order, so none is
/// drawn over another: the application's actions go first before squeezing the
/// title below a readable width, then the title shortens to an ellipsis and to
/// nothing, then the icon goes, then the options menu, then the maximize
/// button; the hide button stays. Only shown controls contribute to the
/// header's height. A control given up is neither shown nor a Tab stop nor a
/// pointer target, and comes back when the panel widens; one that held focus
/// keeps it until the user moves on. The panel's inspection reports, as its
/// text property `header`, which of `icon`, `actions`, `options` and `maximize`
/// are shown, separated by spaces (empty when only the hide button is left);
/// the title's state is its `truncated` and `shown` properties. Escape inside a
/// panel that its content does not handle returns focus to the first focusable
/// component of the center, as does collapsing a tool window that holds focus.
/// A panel in its own native window leaves that Escape unhandled: the center is
/// in another window.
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
/// Closing and returning (via collapse, mode change or explicit redock) also
/// work while this layout or its native window is hidden. The panel stays
/// mounted, its containing tab stays inactive and no focus is requested. The
/// hidden layout settles when shown again.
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
/// **Maximizing.** A tool window described with [`ToolWindow::maximizable`] has a
/// button beside its options menu that lets it fill the whole layout, stripes
/// included, and then returns it. What is outside the layout, such as a menu bar
/// above it, stays visible. A maximized panel looks like a docked one, also when
/// it floats, and cannot be moved or resized until it is back at its place and
/// size. It is the same component, so its content keeps its state; a scroll
/// position near the end of the content can move, as when a panel grows.
///
/// Everything else in the layout is hidden meanwhile, not only covered: it keeps
/// its state but is not laid out, updated or painted, is no Tab stop, and its
/// live widgets drain nothing, as in a collapsed tool window. That includes a
/// dialog or a toast inside the center, so mount those around the layout.
/// Panels in their own native windows are not affected. Escape is left to the
/// application, since nothing beside the panel can take the focus.
///
/// One tool window is maximized at a time. That ends with the button, when the tool
/// window is collapsed, when any tool window of the layout is expanded, when an
/// expanded one is moved or changes mode, when something hidden is revealed, and
/// with a workspace restore. A workspace does not store it. A tool window in
/// window mode has no use for the button and does not show it.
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
/// **Keyboard.** Each stripe's button group is one Tab stop (followed by any
/// focusable descendants inside [`Self::top_stripe_content`] or
/// [`Self::bottom_stripe_content`]): unmodified arrow keys along the stripe
/// move between its buttons, wrapping past either end as tabs and menus do,
/// unmodified Home and End jump to the first and last, and unmodified Enter or
/// Space expands or collapses the button's tool window; modified chords are
/// left to command bindings. Expanding from a stripe moves focus into the
/// panel. Shortcuts such as Alt+1 are the application's: it registers commands
/// that use a [`ToolWindowController`]. Tab order follows the children: the
/// center, the panels in description order, the edges' docked dividers, then
/// each edge's overlay handle and split, then the stripes (each button group
/// followed by its inline content).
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
/// only restrict, no builder lifts a restriction. Maximizing is the exception:
/// it is denied until [`ToolWindow::maximizable`] allows it, and the last call
/// of that applies. A bound permission is read at each update: revoking resizing
/// during a held resize cancels it and restores the size from before it.
/// Revoking floating during a frame move or resize cancels it and restores its
/// previous preference. Permissions restrict the user only; the application's
/// own changes through a controller, a reveal or a workspace restore still apply.
///
/// **Reveals** ([`Runtime::reveal`], [`EventContext::request_reveal`]) of
/// content inside a collapsed tool window expand it, also through a layout
/// nested in another layout's center or tool window: the reveal opens the path
/// from the outermost layout inwards.
///
/// **Changes** of expansion, placement, mode, maximization and geometry are
/// reported to [`Self::on_change`] as a [`ToolWindowChange`] with its
/// [`ToolWindowChangeKind`] and [`ChangeOrigin`]: [`ChangeOrigin::User`] for
/// stripe buttons, hide and maximize buttons, the options menu, drags,
/// divider/floating geometry commits and an overlay hiding when focus leaves it,
/// [`ChangeOrigin::Reveal`], [`ChangeOrigin::Restore`],
/// [`ChangeOrigin::Redescription`] when a new description collapses a tool
/// window or ends a maximization, [`ChangeOrigin::Presentation`] when a native window closes or a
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
/// start group's share of each edge whose split was explicitly chosen, a
/// number from 0 to 1; unchosen edges — including those using a described
/// [`Self::group_split`] default — are left out, while an explicitly chosen
/// `0.5` is persisted) and, unless names are bound, the flag `names`. A document describes the whole arrangement:
/// `expanded` and `extents` are required, and a tool window they leave out
/// restores collapsed at its described size. The placement fields are
/// optional, so documents captured before they existed still restore; a tool
/// window they leave out returns to its described edge, group, position and
/// mode, and an edge `splits` leaves out returns to its described default
/// ([`Self::group_split`], or equal when undescribed). A restore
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
/// The `panels` inspection property maps each exact tool key to its `edge`,
/// `group`, `mode`, `expanded`, `overlay`, `maximized` and `detached` values. An
/// optional `extent` is the committed size preference in logical pixels. Use this
/// object for tooling. The `expanded`, `overlay`, `modes`, `detached` and
/// `placement` text summaries are for display only and do not escape
/// commas or colons in keys.
///
/// # Errors
/// Mounting or reconciling the layout fails, changing nothing, with
/// [`LayoutError::BlankKey`] for a blank tool window key,
/// [`LayoutError::DuplicateKey`] for a key two tool windows share,
/// [`LayoutError::ReservedKey`] for a reserved tool window key (`center`,
/// `stripe-<edge>`, `divider-<edge>`, `overlay-divider-<edge>`,
/// `split-<edge>`) or content keyed `actions`, `options`, `maximize` or `hide`,
/// and [`LayoutError::UnavailableEdge`] for a tool window on an edge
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
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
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
    stripe_content: PerEdge<Option<Element>>,
    declared: PerEdge<bool>,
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
            stripe_content: PerEdge::default(),
            declared: PerEdge::default(),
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
    /// Gives `edge` a stripe, unless [`Self::edge`] set what it holds.
    fn stripe_by_default(&self, edge: ToolEdge) {
        if !*self.declared.get(edge) {
            *self.model().borrow_mut().edges.get_mut(edge) = EdgeMode::Stripe;
        }
    }
    fn stripe_content(mut self, edge: ToolEdge, content: Element) -> Self {
        self.stripe_by_default(edge);
        *self.stripe_content.get_mut(edge) = Some(content);
        self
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
    /// Sets the default share of `edge` given to its start group's panel when
    /// both groups are expanded there, before the user, the application or a
    /// workspace restore chooses one.
    ///
    /// Defaults to an equal split (`0.5`). Once chosen via the split divider,
    /// [`ToolWindowController::set_group_split`] or workspace restore, that
    /// chosen share takes precedence across redescription until
    /// [`ToolWindowController::reset_group_split`] clears it back to this
    /// default. Setting a split on an edge whose mode is [`EdgeMode::None`]
    /// is inert and does not enable the edge. Same-key redescription replaces
    /// the default.
    pub fn group_split(self, edge: ToolEdge, share: NormalizedValue) -> Self {
        *self.model().borrow_mut().described_split.get_mut(edge) = Some(share);
        self
    }
    /// Sets the minimum width, in logical pixels, reserved for the center when
    /// clamping left and right docked panels.
    ///
    /// Defaults to 64 logical pixels. Arrangement respects the larger of this
    /// width and the center child's hard minimum width; preferred panel extents
    /// yield down to 64 logical pixels to keep it, and temporary viewport
    /// constraints never overwrite stored panel preferences. Overlays and
    /// floating frames are unaffected. Same-key redescription replaces the
    /// minimum.
    pub fn center_min_width(self, width: Length) -> Self {
        self.model().borrow_mut().center_min_width = Some(width);
        self
    }
    /// Sets the minimum height, in logical pixels, reserved for the center when
    /// clamping top and bottom docked panels.
    ///
    /// Defaults to 64 logical pixels. Arrangement respects the larger of this
    /// height and the center child's hard minimum height; preferred panel
    /// extents yield down to 64 logical pixels to keep it, and temporary
    /// viewport constraints never overwrite stored panel preferences. Overlays
    /// and floating frames are unaffected. Same-key redescription replaces the
    /// minimum.
    pub fn center_min_height(self, height: Length) -> Self {
        self.model().borrow_mut().center_min_height = Some(height);
        self
    }
    /// Places an application element inside the top horizontal stripe, in the
    /// gap between its start and end button groups.
    ///
    /// If the top edge's mode was not explicitly set with [`Self::edge`], this
    /// enables [`EdgeMode::Stripe`] on it (keeping the stripe visible even when
    /// no tool window is placed there, which also makes the top edge an
    /// available move destination). Rejects the description with
    /// [`LayoutError::UnavailableEdge`] if the top edge is explicitly set to
    /// [`EdgeMode::None`] or [`EdgeMode::Panels`].
    ///
    /// Stripe height stays governed by button metrics; when buttons overflow
    /// the stripe, the content is clipped away while buttons scroll normally.
    /// Focus inside this content does not keep overlay panels open. Any
    /// persistable descendants are addressed under the layout's reserved
    /// `stripe-top` workspace segment. Same-key redescription replaces or
    /// removes the content.
    pub fn top_stripe_content(self, content: Element) -> Self {
        self.stripe_content(ToolEdge::Top, content)
    }
    /// Places an application element inside the bottom horizontal stripe, in
    /// the gap between its start and end button groups (for example, a status
    /// readout beside global bottom tool buttons).
    ///
    /// If the bottom edge's mode was not explicitly set with [`Self::edge`],
    /// this enables [`EdgeMode::Stripe`] on it. Rejects the description with
    /// [`LayoutError::UnavailableEdge`] if the bottom edge is explicitly set to
    /// [`EdgeMode::None`] or [`EdgeMode::Panels`].
    ///
    /// Stripe height stays governed by button metrics; when buttons overflow
    /// the stripe, the content is clipped away while buttons scroll normally.
    /// Focus inside this content does not keep overlay panels open. Any
    /// persistable descendants are addressed under the layout's reserved
    /// `stripe-bottom` workspace segment. Same-key redescription replaces or
    /// removes the content.
    pub fn bottom_stripe_content(self, content: Element) -> Self {
        self.stripe_content(ToolEdge::Bottom, content)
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
        self.stripe_by_default(window.edge);
        let model = self.model();
        let mut model = model.borrow_mut();
        window.described = window.arrangement();
        window.described_index = model.windows.len();
        window.incarnation = model.alloc_incarnation();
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
    /// floating, detaching and maximizing. An arrangement the user can only use;
    /// the application can still change it through a [`ToolWindowController`].
    pub fn locked(self) -> Self {
        Capability::ALL
            .into_iter()
            .fold(self, |layout, capability| {
                layout.restrict(capability, false)
            })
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
    /// Reports each expansion, placement, mode, maximization and geometry change
    /// after it took effect, with its origin, from an event phase as
    /// [`Component::deliver_notifications`] describes. A new description
    /// replaces the callback; a description without one discards changes
    /// not yet delivered.
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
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
    /// Sets optional leading icons for the built-in rows of each panel's
    /// options menu and each stripe's context menu.
    ///
    /// Repeated calls replace the previous icon set; omitting this builder
    /// shows text-only built-in menu rows. Re-describing the layout with a
    /// different icon set updates both menus without resetting tool window
    /// state.
    pub fn option_icons(self, icons: ToolWindowOptionIcons) -> Self {
        self.model().borrow_mut().option_icons = icons;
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
            .find(|(_, content, _)| panel::header_key(content.key()))
        {
            return Err(LayoutError::ReservedKey(content.key().to_owned()));
        }
        let stray = |edge| {
            self.stripe_content.get(edge).is_some() && *model.edges.get(edge) != EdgeMode::Stripe
        };
        if ToolEdge::ALL.into_iter().any(stray) {
            return Err(LayoutError::UnavailableEdge);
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
            .filter(|window| window.is_at_edge() && !seen.insert((window.edge, window.group)))
            .map(|window| window.key.clone())
            .collect();
        for key in collapse {
            match origin {
                Some(origin) => {
                    model.set_expanded(&key, false, origin);
                }
                None => {
                    if let Some(window) = model.window_mut(&key) {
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
            // The maximized tool window, when it has the button.
            let offered = model
                .maximized
                .clone()
                .filter(|key| model.offers_maximize(key));
            let previous = std::mem::take(&mut model.windows);
            let order: Vec<String> = previous.iter().map(|old| old.key.clone()).collect();
            let rank = |key: &str| order.iter().position(|old| old == key);
            let mut windows = Vec::with_capacity(described.windows.len());
            let mut staying = previous;
            for mut window in described.windows {
                match staying.iter().position(|old| old.key == window.key) {
                    Some(old) => {
                        let mut old = staying.swap_remove(old);
                        old.describe(window, &described.edges);
                        windows.push(old);
                    }
                    None => {
                        window.incarnation = model.alloc_incarnation();
                        windows.push(window);
                    }
                }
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
                let mut taken: Vec<Option<_>> = windows.into_iter().map(Some).collect();
                let moved: Vec<_> = staying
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
            model.center_min_width = described.center_min_width;
            model.center_min_height = described.center_min_height;
            model.described_split = described.described_split;
            model.permissions = described.permissions;
            model.option_icons = described.option_icons;
            // A maximized tool window that is gone or in window mode now, or
            // whose button the description took away, fills the layout no more.
            let withdrawn = offered.is_some_and(|key| !model.offers_maximize(&key));
            let unable = model
                .maximized
                .as_deref()
                .is_some_and(|key| !model.can_maximize(key));
            if withdrawn || unable {
                model.end_maximized(ChangeOrigin::Redescription);
            }
            // A removed tool window leaves nothing for one that later has its
            // key.
            let keys: BTreeSet<String> = model.windows.iter().map(|w| w.key.clone()).collect();
            model.panels.retain(|key, _| keys.contains(key));
            model.detaching.retain(|key, _| keys.contains(key));
            model.redocking.retain(|key, _| keys.contains(key));
            Self::enforce_groups(&mut model, Some(ChangeOrigin::Redescription));
            if next.on_change.is_none() {
                model.deliveries.forget();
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
            // The frame of one waiting for its native window lies over it.
            Some(_) if model.is_maximized(key) => 0,
            Some(window) if window.mode != ToolWindowMode::Docked => 3,
            Some(window) if window.overlay => 1,
            Some(_) => 0,
            // An overlay's handle, and the divider between two overlays,
            // lie over the overlays whichever was raised last.
            None => match ToolEdge::part(key) {
                Some((_, EdgePart::Divider(DividerKind::Overlay))) => 2,
                Some((edge, EdgePart::Divider(DividerKind::Split)))
                    if model.open_on(edge, true).len() == 2 =>
                {
                    2
                }
                _ => 0,
            },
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
        // Everything behind a maximized tool window is hidden, not only
        // covered: it takes no focus or pointer and does no work. A panel in its
        // own native window, or on its way there, is not behind it.
        match &model.maximized {
            Some(maximized) => {
                key == maximized
                    || model.detached.contains_key(key)
                    || model.window(key).is_some_and(|window| {
                        window.expanded && window.mode == ToolWindowMode::Window
                    })
            }
            None => shows(&model, key),
        }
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
                Constraints::new(available.width(), available.height())?
                    .with_stretched_width(available.width().is_some()),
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
        let model = self.model();
        // The split of an edge without a pair is arranged by nothing.
        for edge in ToolEdge::ALL {
            let mut model = model.borrow_mut();
            if model.pair_on(edge).is_none() {
                *model.geometry.get_mut(edge).get_mut(DividerKind::Split) = None;
            }
        }
        // A maximized tool window is all that shows, but for one on its way to
        // its own native window.
        let maximized = model.borrow().maximized.clone();
        if let Some(key) = maximized {
            let area = Free::new(size).area()?;
            place_part(cx, &key, area, area)?;
            return self.place_frames(cx, size);
        }
        let mut free = Free::new(size);
        // Stripes take the outer edges: left and right at full height first.
        // Children read the model while measuring, so it is not borrowed here.
        for edge in ToolEdge::ALL {
            let key = edge.key(EdgePart::Stripe);
            // A stripe an invalid description kept stays hidden and takes no
            // space.
            if *model.borrow().edges.get(edge) != EdgeMode::Stripe {
                continue;
            }
            if let Some(index) = child_index(cx.measurement(), key)? {
                let natural = cx.measure(index, Constraints::default())?;
                let thickness = edge.axis().along(natural).min(free.extent(edge.axis()));
                let area = free.strip(edge, 0.0, thickness)?;
                cx.place_clipped(index, area, area)?;
                free.take(edge, thickness);
            }
        }
        // Panels: left and right span the inner height, top and bottom sit
        // between them. Solve opposing edges on each axis together so neither
        // starves the other and dividers never eat into the center minimum.
        let center_child = match child_index(cx.measurement(), "center")? {
            Some(index) => cx.measurement().limits(index)?.minimum(),
            None => Size::ZERO,
        };
        for edges in [
            [ToolEdge::Left, ToolEdge::Right],
            [ToolEdge::Top, ToolEdge::Bottom],
        ] {
            let axis = edges[0].axis();
            let (demands, center_min) = {
                let model = model.borrow();
                let described = axis
                    .order(model.center_min_width, model.center_min_height)
                    .0;
                let resizing = edges.map(|edge| *model.resizing.get(edge).get(DividerKind::Docked));
                let demand = |edge: ToolEdge, other_resizes: bool| {
                    let geometry = *model.geometry.get(edge).get(DividerKind::Docked);
                    model.open_on(edge, false).first().map(|window| Demand {
                        extent: window.wanted_extent(),
                        held: geometry
                            .filter(|_| other_resizes)
                            .map(|geometry| geometry.extent),
                    })
                };
                (
                    [
                        demand(edges[0], resizing[1] && !resizing[0]),
                        demand(edges[1], resizing[0] && !resizing[1]),
                    ],
                    described
                        .map_or(CENTER_MINIMUM, Length::get)
                        .max(axis.along(center_child)),
                )
            };
            let (geometry, rule) = allocate_axis(free.extent(axis), divider, center_min, demands);
            for (edge, geometry) in edges.into_iter().zip(geometry) {
                let kind = DividerKind::Docked;
                *model.borrow_mut().geometry.get_mut(edge).get_mut(kind) = geometry;
                let Some(ResizeGeometry { extent, .. }) = geometry else {
                    continue;
                };
                self.place_panels(cx, edge, false, free.strip(edge, 0.0, extent)?, divider)?;
                let rule = rule.min((free.extent(axis) - extent).max(0.0));
                // The divider keeps its width and is cut where it has less room.
                let whole = free.strip(edge, extent, rule.max(divider))?;
                let shown = free.strip(edge, extent, rule)?;
                place_part(cx, edge.key(EdgePart::Divider(kind)), whole, shown)?;
                free.take(edge, extent + rule);
            }
        }
        let center = free.area()?;
        place_part(cx, "center", center, center)?;
        // Overlay panels lie over the center at its side of their edge; they
        // come after the center among the children, so they paint above it.
        for edge in ToolEdge::ALL {
            let kind = DividerKind::Overlay;
            let along = free.extent(edge.axis());
            let geometry = {
                let mut model = model.borrow_mut();
                // The overlays of an edge share one extent, as its docked
                // panels do, and may cover the whole center.
                let geometry = model.open_on(edge, true).first().map(|window| {
                    let minimum = PANEL_MINIMUM.min(along);
                    let wanted = window.wanted_extent().unwrap_or(along * DEFAULT_SHARE);
                    ResizeGeometry {
                        extent: wanted.clamp(minimum, along),
                        minimum,
                        maximum: along,
                        room: along,
                    }
                });
                *model.geometry.get_mut(edge).get_mut(kind) = geometry;
                geometry
            };
            let Some(ResizeGeometry { extent, .. }) = geometry else {
                continue;
            };
            self.place_panels(cx, edge, true, free.strip(edge, 0.0, extent)?, divider)?;
            // The handle lies on the center along the overlay's inner side,
            // or over the overlay's last pixels when it covers the center.
            let rule = divider.min(along);
            let line = free.strip(edge, extent.min(along - rule), rule)?;
            place_part(cx, edge.key(EdgePart::Divider(kind)), line, line)?;
        }
        // Floating frames lie over the whole layout.
        self.place_frames(cx, size)
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let model = self.model();
        let observer = self
            .controller
            .as_ref()
            .and_then(ToolWindowController::observer);
        let (change, dirty, center, revision, expanded) = {
            let mut model = model.borrow_mut();
            let change = model.deliveries.take();
            model.hide_left_overlays();
            (
                change,
                std::mem::take(&mut model.presentation_dirty),
                model.take_return_focus(),
                model.revision.clone(),
                observer.is_some().then(|| model.expanded_keys()),
            )
        };
        // Every part is delivered whatever another one refuses; the first
        // error is the one reported.
        let mut result = model.borrow_mut().window_titles.deliver(cx);
        result = result.and(self.request_detachments(cx));
        if dirty {
            cx.invalidate(Invalidation::Layout);
            if let Some(revision) = revision {
                let next = revision.get().map(|value| value.wrapping_add(1));
                result = result.and(next.and_then(|value| revision.set(value)));
            }
        }
        if let (Some(observer), Some(expanded)) = (observer, expanded) {
            result = result.and(observer.set_changed(expanded).map(drop));
        }
        if let Some(center) = center {
            result = result.and(cx.request_focus_within(&center));
        }
        if let (Some(on_change), Some(change)) = (&mut self.on_change, change) {
            result = result.and(on_change(cx, &change));
        }
        result
    }
    fn workspace_state(&self) -> Result<Option<ViewState>, WorkspaceError> {
        if !self.persist {
            return Ok(None);
        }
        let model = self.model();
        let model = model.borrow();
        // One value of every tool window, by its key.
        let every = |value: fn(&Window) -> Result<WorkspaceValue, WorkspaceError>| {
            let entries = model
                .windows
                .iter()
                .map(|window| Ok((window.key.clone(), value(window)?)));
            WorkspaceValue::map(entries.collect::<Result<Vec<_>, WorkspaceError>>()?)
        };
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
        let order = (0..)
            .zip(&model.windows)
            .map(|(position, window)| (window.key.clone(), WorkspaceValue::integer(position)));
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
            .with("expanded", every(|w| Ok(WorkspaceValue::flag(w.expanded)))?)?
            .with("extents", WorkspaceValue::map(extents)?)?
            .with("edges", every(|w| WorkspaceValue::text(w.edge.name()))?)?
            .with("groups", every(|w| WorkspaceValue::text(w.group.name()))?)?
            .with("order", WorkspaceValue::map(order)?)?
            .with("overlay", every(|w| Ok(WorkspaceValue::flag(w.overlay)))?)?
            .with("modes", every(|w| WorkspaceValue::text(w.mode.name()))?)?
            .with("float-x", WorkspaceValue::map(float_x)?)?
            .with("float-y", WorkspaceValue::map(float_y)?)?
            .with("float-width", WorkspaceValue::map(float_width)?)?
            .with("float-height", WorkspaceValue::map(float_height)?)?;
        if self.names_binding.is_none() {
            state = state.with("names", WorkspaceValue::flag(model.names))?;
        }
        // Only the edges whose split was chosen; a document without the
        // field restores each edge's described default (equal when undescribed).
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
        let panels = model
            .windows
            .iter()
            .map(|window| {
                let mut fields = BTreeMap::from([
                    ("edge".into(), InspectValue::Text(window.edge.name().into())),
                    (
                        "group".into(),
                        InspectValue::Text(window.group.name().into()),
                    ),
                    ("mode".into(), InspectValue::Text(window.mode.name().into())),
                    ("expanded".into(), InspectValue::Bool(window.expanded)),
                    ("overlay".into(), InspectValue::Bool(window.overlay)),
                    (
                        "maximized".into(),
                        InspectValue::Bool(model.is_maximized(&window.key)),
                    ),
                    (
                        "detached".into(),
                        InspectValue::Bool(model.detached.contains_key(&window.key)),
                    ),
                ]);
                if let Some(extent) = window.extent {
                    fields.insert("extent".into(), InspectValue::from(extent));
                }
                (window.key.clone(), InspectValue::Object(fields))
            })
            .collect();
        // Those of the tool windows that are `shown`, as one line of text.
        let list = |shown: fn(&Window) -> bool, text: fn(&Window) -> String| {
            let windows = model.windows.iter().filter(|window| shown(window));
            InspectValue::Text(windows.map(text).collect::<Vec<_>>().join(","))
        };
        let detached: Vec<&str> = model.detached.keys().map(String::as_str).collect();
        details.properties.extend([
            ("panels".into(), InspectValue::Object(panels)),
            ("expanded".into(), list(|w| w.expanded, |w| w.key.clone())),
            ("overlay".into(), list(|w| w.overlay, |w| w.key.clone())),
            (
                "modes".into(),
                list(
                    |w| w.mode != ToolWindowMode::Docked,
                    |w| format!("{}:{}", w.key, w.mode.name()),
                ),
            ),
            ("detached".into(), InspectValue::Text(detached.join(","))),
            (
                "placement".into(),
                list(
                    |_| true,
                    |w| format!("{}:{}:{}", w.key, w.edge.name(), w.group.name()),
                ),
            ),
            ("names".into(), InspectValue::Bool(model.names)),
            ("persist".into(), InspectValue::Bool(self.persist)),
        ]);
        details.properties.insert(
            "center_min_width".into(),
            InspectValue::from(model.center_min_width.map_or(CENTER_MINIMUM, Length::get)),
        );
        details.properties.insert(
            "center_min_height".into(),
            InspectValue::from(model.center_min_height.map_or(CENTER_MINIMUM, Length::get)),
        );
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
                || panel::header_key(content.key())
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
                model.permission(&key, Capability::Toggle),
                model.permission(&key, Capability::Maximize),
                options,
                content,
                actions,
            )?;
            children.push(Element::new(key, panel));
        }
        // The edges a tool window can be at. The docked dividers come first,
        // so they keep their place among the children whatever an edge shows.
        let edges = || {
            let edges = ToolEdge::ALL.into_iter();
            edges.filter(|edge| !valid || *model.edges.get(*edge) != EdgeMode::None)
        };
        let mut dividers = Vec::new();
        dividers.extend(edges().map(|edge| (edge, DividerKind::Docked)));
        dividers.extend(
            edges().flat_map(|edge| {
                [DividerKind::Overlay, DividerKind::Split].map(|kind| (edge, kind))
            }),
        );
        children.extend(dividers.into_iter().map(|(edge, kind)| {
            let divider = divider::EdgeDivider::new(self.link.clone(), edge, kind);
            Element::new(edge.key(EdgePart::Divider(kind)), divider).structural()
        }));
        for edge in ToolEdge::ALL {
            let content = self.stripe_content.get_mut(edge).take();
            if !valid || *model.edges.get(edge) == EdgeMode::Stripe {
                let stripe = stripe::Stripe::new(self.link.clone(), edge, content);
                children.push(Element::new(edge.key(EdgePart::Stripe), stripe).structural());
            }
        }
        Ok(children)
    }
    /// Places the floating frames that show, over the whole layout.
    fn place_frames(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let model = self.model();
        let frames = model.borrow_mut().floating_frames();
        for (key, frame, cascade) in frames {
            if model.borrow().is_maximized(&key) || !self.child_visible(&key) {
                continue;
            }
            if let Some(index) = child_index(cx.measurement(), &key)? {
                cx.place(index, floating_frame(frame, size, cascade)?)?;
            }
        }
        Ok(())
    }
    /// Places the panels expanded in one layer of an edge in `strip`: one fills
    /// it, and two share its length around the split divider between them.
    fn place_panels(
        &self,
        cx: &mut ArrangeContext<'_>,
        edge: ToolEdge,
        overlay: bool,
        strip: Rect,
        divider: f32,
    ) -> Result<(), RuntimeError> {
        let model = self.model();
        let open: Vec<String> = {
            let model = model.borrow();
            let open = model.open_on(edge, overlay);
            open.iter().map(|window| window.key.clone()).collect()
        };
        let [first, second] = open.as_slice() else {
            return open
                .iter()
                .try_for_each(|key| place_part(cx, key, strip, strip));
        };
        let along = edge.axis().other();
        let ((start, length), (at, extent)) = (along.span(strip), edge.axis().span(strip));
        let (geometry, thickness) = {
            let mut model = model.borrow_mut();
            let share = model.shown_share(edge).or(*model.described_split.get(edge));
            let split = split_edge(length, divider, share.map(NormalizedValue::get));
            *model.geometry.get_mut(edge).get_mut(DividerKind::Split) = Some(split.0);
            split
        };
        let boundary = geometry.extent;
        let split = edge.key(EdgePart::Divider(DividerKind::Split));
        for (key, offset, length) in [
            (first.as_str(), 0.0, boundary),
            (second, boundary + thickness, geometry.room - boundary),
            (split, boundary, thickness),
        ] {
            let area = along.rect((start + offset, at), (length, extent))?;
            place_part(cx, key, area, area)?;
        }
        Ok(())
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
                .filter(|window| model.wants_window(window))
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
                    let mut model = model.borrow_mut();
                    model.set_mode(&key, ToolWindowMode::Docked, ChangeOrigin::Presentation);
                    result = result.and(Err(error));
                }
            }
        }
        result
    }
    fn reveal(&mut self, cx: &mut EventContext, key: &str) -> Result<ChildReveal, RuntimeError> {
        let shared = self.model();
        let mut model = shared.borrow_mut();
        if model.window(key).is_none_or(|window| window.expanded) {
            if !shows(&model, key) {
                return Ok(ChildReveal::Refused);
            }
            if model.maximized.is_none() || model.is_maximized(key) {
                return Ok(ChildReveal::AlreadyVisible);
            }
            // Only the maximized tool window hides it.
            model.end_maximized(ChangeOrigin::Reveal);
        } else {
            model.set_expanded(key, true, ChangeOrigin::Reveal);
        }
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
        model.deliveries.connect(|| cx.notifier());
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
        // If a pending detach completed after the tool window was already
        // docked or collapsed, wake the detached panel to request its return.
        if model.detached.keys().any(|key| model.wants_return(key)) {
            model.request();
        }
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
        let requested = |receipts: &BTreeMap<String, PresentationReceipt>| {
            let receipts = receipts.iter();
            let requested = receipts.map(|(key, receipt)| (key.clone(), receipt.status_binding()));
            requested.collect::<Vec<_>>()
        };
        let detaching = requested(&model.detaching);
        // A return request that failed or was rejected reconciles the model
        // back to reality so the open detached window and model stay aligned.
        for (key, status) in requested(&model.redocking) {
            if model::refused(&cx.read(&status)?) {
                model.stay_detached(&key);
            }
        }
        for (key, status) in detaching {
            let status = cx.read(&status)?;
            if status == PresentationStatus::Pending {
                continue;
            }
            model.detaching.remove(&key);
            if !matches!(status, PresentationStatus::Presented(_))
                && !model.detached.contains_key(&key)
            {
                model.set_mode(&key, ToolWindowMode::Docked, ChangeOrigin::Presentation);
            }
        }
        let observer = self
            .controller
            .as_ref()
            .and_then(ToolWindowController::observer);
        if let Some(observer) = &observer {
            super::controller::check_same_runtime(&observer.ui_settings(), &cx.ui_settings())?;
            if observer.get()? != model.expanded_keys() {
                model.deliveries.request();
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
