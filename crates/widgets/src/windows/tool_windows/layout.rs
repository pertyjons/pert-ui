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

/// Shared by construction and the repeated lookups during layout and input.
struct EdgeKeys {
    stripe: &'static str,
    divider: &'static str,
    overlay_divider: &'static str,
    split: &'static str,
}

impl ToolEdge {
    const fn keys(self) -> EdgeKeys {
        macro_rules! keys {
            ($edge:literal) => {
                EdgeKeys {
                    stripe: concat!("stripe-", $edge),
                    divider: concat!("divider-", $edge),
                    overlay_divider: concat!("overlay-divider-", $edge),
                    split: concat!("split-", $edge),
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
}

/// Keys the layout uses for its own children; a tool window may not use them.
fn reserved(key: &str) -> bool {
    key == "center"
        || ToolEdge::ALL.into_iter().any(|edge| {
            let keys = edge.keys();
            [keys.stripe, keys.divider, keys.overlay_divider, keys.split].contains(&key)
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

/// Allocates extents, interactive divider bounds and reserved divider
/// thickness for two opposing docked edges on one axis of post-stripe length
/// `along`.
///
/// Both sides' default quarter-shares are computed against the full `along`.
/// Dividers are reserved strictly from space above the baseline floor
/// `CENTER_MINIMUM.min(center_min)` so dividers never eat into the center floor.
/// Preferred extents yield down to `PANEL_MINIMUM` (via fair water-filling) to
/// protect `center_min`, then the center yields down to the baseline floor
/// before panels shrink below `PANEL_MINIMUM`. While one side is actively
/// resizing, the opposite side's prior arranged extent (`first_frozen` /
/// `second_frozen`) is held fixed so the dragged divider tracks 1:1 without
/// oscillation or moving the opposite panel.
fn allocate_axis(
    along: f32,
    divider: f32,
    center_min: f32,
    first_pref: Option<Option<f32>>,
    second_pref: Option<Option<f32>>,
    first_frozen: Option<f32>,
    second_frozen: Option<f32>,
) -> (
    Option<model::EdgeGeometry>,
    Option<model::EdgeGeometry>,
    f32,
) {
    let baseline = CENTER_MINIMUM.min(center_min);
    let above_baseline = (along - baseline).max(0.0);
    match (first_pref, second_pref) {
        (None, None) => (None, None, 0.0),
        (Some(pref), None) => {
            let used_divider = divider.min(above_baseline);
            let budget_min = (along - used_divider - center_min).max(0.0);
            let budget_base = (along - used_divider - baseline).max(0.0);
            let maximum = budget_min.max(PANEL_MINIMUM.min(budget_base));
            let minimum = PANEL_MINIMUM.min(maximum);
            let preferred = pref.unwrap_or(along * DEFAULT_SHARE);
            let extent = preferred.clamp(minimum, maximum);
            (
                Some(model::EdgeGeometry {
                    extent,
                    minimum,
                    maximum,
                }),
                None,
                used_divider,
            )
        }
        (None, Some(pref)) => {
            let (second, _, used_divider) =
                allocate_axis(along, divider, center_min, Some(pref), None, None, None);
            (None, second, used_divider)
        }
        (Some(pref_a), Some(pref_b)) => {
            let used_divider = divider.min(above_baseline / 2.0);
            let both_dividers = 2.0 * used_divider;
            let budget_min = (along - both_dividers - center_min).max(0.0);
            let budget_base = (along - both_dividers - baseline).max(0.0);
            let total_budget = budget_min.max((2.0 * PANEL_MINIMUM).min(budget_base));
            if total_budget < 2.0 * PANEL_MINIMUM {
                let half = total_budget / 2.0;
                let geom = model::EdgeGeometry {
                    extent: half,
                    minimum: half,
                    maximum: half,
                };
                return (Some(geom), Some(geom), used_divider);
            }
            let max_single = total_budget - PANEL_MINIMUM;
            let want_a = pref_a
                .unwrap_or(along * DEFAULT_SHARE)
                .clamp(PANEL_MINIMUM, max_single);
            let want_b = pref_b
                .unwrap_or(along * DEFAULT_SHARE)
                .clamp(PANEL_MINIMUM, max_single);
            let (extent_a, extent_b) = if let Some(frozen_b) = second_frozen {
                let b = frozen_b.clamp(PANEL_MINIMUM, max_single);
                let a = want_a.clamp(PANEL_MINIMUM, (total_budget - b).max(PANEL_MINIMUM));
                (a, b)
            } else if let Some(frozen_a) = first_frozen {
                let a = frozen_a.clamp(PANEL_MINIMUM, max_single);
                let b = want_b.clamp(PANEL_MINIMUM, (total_budget - a).max(PANEL_MINIMUM));
                (a, b)
            } else if want_a + want_b <= total_budget {
                (want_a, want_b)
            } else {
                // Max-min fair allocation (water-filling): a side asking for at
                // most half of the budget keeps its exact extent (so releasing
                // a drag never jumps), while both over-half sides share equally.
                let half = total_budget / 2.0;
                if want_a <= half {
                    let b = (total_budget - want_a).clamp(PANEL_MINIMUM, max_single);
                    (want_a, b)
                } else if want_b <= half {
                    let a = (total_budget - want_b).clamp(PANEL_MINIMUM, max_single);
                    (a, want_b)
                } else {
                    (half, total_budget - half)
                }
            };
            let max_a = (total_budget - extent_b).max(PANEL_MINIMUM);
            let max_b = (total_budget - extent_a).max(PANEL_MINIMUM);
            (
                Some(model::EdgeGeometry {
                    extent: extent_a,
                    minimum: PANEL_MINIMUM,
                    maximum: max_a,
                }),
                Some(model::EdgeGeometry {
                    extent: extent_b,
                    minimum: PANEL_MINIMUM,
                    maximum: max_b,
                }),
                used_divider,
            )
        }
    }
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
/// optional [`ToolWindow::actions`], an options menu and a hide button, and
/// its content below. A header too narrow for all of them gives them up in a
/// fixed order, so none is drawn over another: the application's actions go
/// first before squeezing the title below a readable width, then the title
/// shortens to an ellipsis and to nothing, then the icon goes, then the
/// options menu; the hide button stays. Only shown controls contribute to the
/// header's height. A control given up is neither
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
/// `group`, `mode`, `expanded`, `overlay` and `detached` values. An optional
/// `extent` is the committed size preference in logical pixels. Use this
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
    top_stripe_content: Option<Element>,
    bottom_stripe_content: Option<Element>,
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
            top_stripe_content: None,
            bottom_stripe_content: None,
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
    pub fn top_stripe_content(mut self, content: Element) -> Self {
        if !*self.declared.get(ToolEdge::Top) {
            *self.model().borrow_mut().edges.get_mut(ToolEdge::Top) = EdgeMode::Stripe;
        }
        self.top_stripe_content = Some(content);
        self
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
    pub fn bottom_stripe_content(mut self, content: Element) -> Self {
        if !*self.declared.get(ToolEdge::Bottom) {
            *self.model().borrow_mut().edges.get_mut(ToolEdge::Bottom) = EdgeMode::Stripe;
        }
        self.bottom_stripe_content = Some(content);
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
        window.incarnation = model.alloc_incarnation();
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
            .find(|(_, content, _)| header_key(content.key()))
        {
            return Err(LayoutError::ReservedKey(content.key().to_owned()));
        }
        if self.top_stripe_content.is_some() && *model.edges.get(ToolEdge::Top) != EdgeMode::Stripe
        {
            return Err(LayoutError::UnavailableEdge);
        }
        if self.bottom_stripe_content.is_some()
            && *model.edges.get(ToolEdge::Bottom) != EdgeMode::Stripe
        {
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
                    window.incarnation = old.incarnation;
                    window.expanded = old.expanded;
                    window.focus_entered = old.focus_entered;
                    window.extent = old.extent;
                    window.preview_extent = old.preview_extent;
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
                    window.preview_floating = old.preview_floating;
                    window.restored_floating = old.restored_floating;
                    window.cascade = old.cascade;
                } else {
                    window.incarnation = model.alloc_incarnation();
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
            model.center_min_width = described.center_min_width;
            model.center_min_height = described.center_min_height;
            model.described_split = described.described_split;
            model.permissions = described.permissions;
            model.option_icons = described.option_icons;
            let incarnations: BTreeMap<String, u64> = model
                .windows
                .iter()
                .map(|window| (window.key.clone(), window.incarnation))
                .collect();
            model.panels.retain(|key, _| incarnations.contains_key(key));
            model
                .detaching
                .retain(|key, (inc, _)| incarnations.get(key) == Some(inc));
            model
                .redocking
                .retain(|key, (inc, _)| incarnations.get(key) == Some(inc));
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
                    key == edge.keys().overlay_divider
                        || key == edge.keys().split && model.expanded_on(edge, true).count() == 2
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
            let share = {
                let model = model.borrow();
                (*model.preview_split.get(edge))
                    .or_else(|| model.split_share(edge))
                    .or(*model.described_split.get(edge))
                    .map(NormalizedValue::get)
            };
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
            if let Some(index) = index_of(cx, edge.keys().split)? {
                let rect = rect(geometry.length, thickness)?;
                cx.place_clipped(index, rect, rect)?;
            }
            Ok(())
        };
        // The split of an edge without a pair is arranged by nothing.
        for edge in ToolEdge::ALL {
            if !model.borrow().has_pair_on(edge) {
                *model.borrow_mut().split_geometry.get_mut(edge) = None;
            }
        }
        let (mut x0, mut y0, mut x1, mut y1) = (0.0f32, 0.0f32, size.width(), size.height());
        // Stripes take the outer edges: left and right at full height first.
        // Children read the model while measuring, so it is not borrowed here.
        for edge in ToolEdge::ALL {
            let Some(index) = index_of(cx, edge.keys().stripe)? else {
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
        // between them. Solve opposing edges on each axis together so neither
        // starves the other and dividers never eat into the center minimum.
        let center_index = index_of(cx, "center")?;
        let child_min = match center_index {
            Some(index) => cx.measurement().limits(index)?.minimum(),
            None => Size::ZERO,
        };
        let (center_min_x, center_min_y) = {
            let model = model.borrow();
            (
                model
                    .center_min_width
                    .map_or(CENTER_MINIMUM, Length::get)
                    .max(child_min.width()),
                model
                    .center_min_height
                    .map_or(CENTER_MINIMUM, Length::get)
                    .max(child_min.height()),
            )
        };
        let open_for = |edge: ToolEdge| -> Vec<(String, Option<f32>)> {
            model
                .borrow()
                .open_on(edge)
                .into_iter()
                .map(|window| {
                    (
                        window.key.clone(),
                        window
                            .preview_extent
                            .or(window.extent)
                            .or(window.described_extent),
                    )
                })
                .collect()
        };
        for (first, second, center_min) in [
            (ToolEdge::Left, ToolEdge::Right, center_min_x),
            (ToolEdge::Top, ToolEdge::Bottom, center_min_y),
        ] {
            let open_first = open_for(first);
            let open_second = open_for(second);
            let (first_frozen, second_frozen) = {
                let model = model.borrow();
                let first_resizing = *model.resizing.get(first).get(model::DividerKind::Docked);
                let second_resizing = *model.resizing.get(second).get(model::DividerKind::Docked);
                (
                    (second_resizing && !first_resizing)
                        .then(|| model.geometry.get(first).map(|g| g.extent))
                        .flatten(),
                    (first_resizing && !second_resizing)
                        .then(|| model.geometry.get(second).map(|g| g.extent))
                        .flatten(),
                )
            };
            let along = if first.vertical() { x1 - x0 } else { y1 - y0 }.max(0.0);
            let (geom_first, geom_second, used_divider) = allocate_axis(
                along,
                divider,
                center_min,
                (!open_first.is_empty()).then(|| open_first[0].1),
                (!open_second.is_empty()).then(|| open_second[0].1),
                first_frozen,
                second_frozen,
            );
            for (edge, open, geom) in [
                (first, open_first, geom_first),
                (second, open_second, geom_second),
            ] {
                let Some(geom) = geom else {
                    *model.borrow_mut().geometry.get_mut(edge) = None;
                    continue;
                };
                *model.borrow_mut().geometry.get_mut(edge) = Some(geom);
                let extent = geom.extent;
                let remaining = if edge.vertical() { x1 - x0 } else { y1 - y0 }.max(0.0);
                let cross = if edge.vertical() { y1 - y0 } else { x1 - x0 }.max(0.0);
                place_panels(cx, &open, edge, cross, &|offset, length| match edge {
                    ToolEdge::Left => Rect::new(x0, y0 + offset, extent, length),
                    ToolEdge::Right => Rect::new(x1 - extent, y0 + offset, extent, length),
                    ToolEdge::Top => Rect::new(x0 + offset, y0, length, extent),
                    ToolEdge::Bottom => Rect::new(x0 + offset, y1 - extent, length, extent),
                })?;
                let rule = used_divider.min((remaining - extent).max(0.0));
                let box_rule = rule.max(divider);
                let (box_rect, clip_rect) = match edge {
                    ToolEdge::Left => (
                        Rect::new(x0 + extent, y0, box_rule, cross)?,
                        Rect::new(x0 + extent, y0, rule, cross)?,
                    ),
                    ToolEdge::Right => (
                        Rect::new((x1 - extent - box_rule).max(0.0), y0, box_rule, cross)?,
                        Rect::new(x1 - extent - rule, y0, rule, cross)?,
                    ),
                    ToolEdge::Top => (
                        Rect::new(x0, y0 + extent, cross, box_rule)?,
                        Rect::new(x0, y0 + extent, cross, rule)?,
                    ),
                    ToolEdge::Bottom => (
                        Rect::new(x0, (y1 - extent - box_rule).max(0.0), cross, box_rule)?,
                        Rect::new(x0, y1 - extent - rule, cross, rule)?,
                    ),
                };
                if let Some(index) = index_of(cx, edge.keys().divider)? {
                    cx.place_clipped(index, box_rect, clip_rect)?;
                }
                match edge {
                    ToolEdge::Left => x0 += extent + rule,
                    ToolEdge::Right => x1 -= extent + rule,
                    ToolEdge::Top => y0 += extent + rule,
                    ToolEdge::Bottom => y1 -= extent + rule,
                }
            }
        }
        if let Some(index) = center_index {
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
                        window
                            .preview_extent
                            .or(window.extent)
                            .or(window.described_extent),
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
            if let Some(index) = index_of(cx, edge.keys().overlay_divider)? {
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
                    window.preview_floating.or(window.floating),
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
        let (change, dirty, return_focus, center, revision, expanded_keys) = {
            let mut model = model.borrow_mut();
            let change = model.deliveries.borrow_mut().pop_front().flatten();
            model.hide_left_overlays();
            model.observer_sync_pending.set(false);
            let return_focus = std::mem::take(&mut model.return_focus);
            if return_focus {
                model.focused_panel = None;
            }
            let expanded_keys = self
                .controller
                .as_ref()
                .and_then(ToolWindowController::observer)
                .map(|_| model.expanded_keys());
            (
                change,
                model.presentation_dirty.replace(false),
                return_focus,
                model.center.clone(),
                model.revision.clone(),
                expanded_keys,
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
        if let (Some(observer), Some(expanded_keys)) = (
            self.controller
                .as_ref()
                .and_then(ToolWindowController::observer),
            expanded_keys,
        ) && let Err(error) = observer.set_changed(expanded_keys)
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
                        "detached".into(),
                        InspectValue::Bool(model.detached.contains_key(&window.key)),
                    ),
                ]);
                if let Some(extent) = window.extent {
                    fields.insert("extent".into(), InspectValue::Number(f64::from(extent)));
                }
                (window.key.clone(), InspectValue::Object(fields))
            })
            .collect();
        details
            .properties
            .insert("panels".into(), InspectValue::Object(panels));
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
        details.properties.insert(
            "center_min_width".into(),
            InspectValue::Number(f64::from(
                model.center_min_width.map_or(CENTER_MINIMUM, Length::get),
            )),
        );
        details.properties.insert(
            "center_min_height".into(),
            InspectValue::Number(f64::from(
                model.center_min_height.map_or(CENTER_MINIMUM, Length::get),
            )),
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
                        edge.keys().divider,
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
                    (edge.keys().overlay_divider, model::DividerKind::Overlay),
                    (edge.keys().split, model::DividerKind::Split),
                ] {
                    children.push(
                        Element::new(
                            part,
                            divider::EdgeDivider::new(self.link.clone(), edge, kind),
                        )
                        .structural(),
                    );
                }
            }
        }
        for edge in ToolEdge::ALL {
            let content = match edge {
                ToolEdge::Top => self.top_stripe_content.take(),
                ToolEdge::Bottom => self.bottom_stripe_content.take(),
                _ => None,
            };
            if !valid || *model.edges.get(edge) == EdgeMode::Stripe {
                children.push(
                    Element::new(
                        edge.keys().stripe,
                        stripe::Stripe::new(self.link.clone(), edge, content),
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
        let wanted: Vec<(String, u64, String, WidgetId, Option<Rect>)> = {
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
                        window.incarnation,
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
        for (key, incarnation, title, panel, frame) in wanted {
            let request = (|| {
                let mut options = NativeWindowOptions::new(title)?;
                if let Some(frame) = frame {
                    options = options.size(Size::new(frame.width(), frame.height())?)?;
                }
                cx.detach_view(&panel, options)
            })();
            match request {
                Ok(receipt) => {
                    model
                        .borrow_mut()
                        .detaching
                        .insert(key, (incarnation, receipt));
                }
                Err(error) => {
                    let mut model = model.borrow_mut();
                    if model
                        .window(&key)
                        .is_some_and(|window| window.incarnation == incarnation)
                    {
                        model.set_mode(&key, ToolWindowMode::Docked, ChangeOrigin::Presentation);
                    }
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
        // If a pending detach completed after the tool window was already
        // docked or collapsed, wake the detached panel to request its return.
        if model
            .detached
            .keys()
            .any(|key| model.must_return(key) && !model.redocking.contains_key(key))
        {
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
        let receipts: Vec<(String, u64, PresentationReceipt)> = model
            .detaching
            .iter()
            .map(|(key, (inc, receipt))| (key.clone(), *inc, receipt.clone()))
            .collect();
        // A return request that failed or was rejected reconciles the model
        // back to reality so the open detached window and model stay aligned.
        let returning: Vec<(String, u64, PresentationReceipt)> = model
            .redocking
            .iter()
            .map(|(key, (inc, receipt))| (key.clone(), *inc, receipt.clone()))
            .collect();
        for (key, incarnation, receipt) in returning {
            if model
                .window(&key)
                .is_none_or(|window| window.incarnation != incarnation)
            {
                model.redocking.remove(&key);
                continue;
            }
            if matches!(
                cx.read(&receipt.status_binding())?,
                PresentationStatus::Failed(_) | PresentationStatus::CloseRejected
            ) {
                model.reconcile_failed_return(&key, incarnation);
            }
        }
        for (key, incarnation, receipt) in receipts {
            if model
                .window(&key)
                .is_none_or(|window| window.incarnation != incarnation)
            {
                model.detaching.remove(&key);
                continue;
            }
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
        let observer = self
            .controller
            .as_ref()
            .and_then(ToolWindowController::observer);
        if let Some(observer) = &observer {
            super::controller::check_same_runtime(&observer.ui_settings(), &cx.ui_settings())?;
            let current = observer.get()?;
            let expanded = model.expanded_keys();
            if current != expanded && !model.observer_sync_pending.get() {
                model.observer_sync_pending.set(true);
                if let Some(notifier) = &model.notifier {
                    model.deliveries.borrow_mut().push_back(None);
                    notifier.request();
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
            if key == edge.keys().stripe {
                return *model.edges.get(edge) == EdgeMode::Stripe;
            }
            if key == edge.keys().divider {
                return *model.edges.get(edge) != EdgeMode::None
                    && model.expanded_on(edge, false).next().is_some();
            }
            if key == edge.keys().overlay_divider {
                return *model.edges.get(edge) != EdgeMode::None
                    && model.expanded_on(edge, true).next().is_some();
            }
            if key == edge.keys().split {
                return *model.edges.get(edge) != EdgeMode::None && model.has_pair_on(edge);
            }
        }
        false
    }
}
