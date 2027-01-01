//! A list or grid that mounts only the items near its viewport.

mod behavior;
mod controller;
mod drop;
mod find;
mod row_height;

use crate::{
    ArrangeContext, ChangeOrigin, ColorRole, DrawError, DropOperation, DropOperations,
    EventContext, Invalidation, KeyCode, LayoutError, ListDrop, ListDropPosition, ListSelection,
    MeasureContext, Orientation, Painter, Permission, Point, ReadSignal, Rect, RevealAlignment,
    RuntimeError, SemanticRole, Size, UpdateContext, VirtualAxis,
    collections::{list_drag::OnReorder, list_selection::Gesture, list_source::ListSource},
    shared::{
        access::Access,
        axis::Axis,
        change_queue::ChangeQueue,
        drag_scroll::DragScroll,
        scrollbar::{self, ScrollbarGeometry},
        thumb_drag::ThumbDrag,
    },
};
use behavior::{Revealing, Unserved};
pub use controller::{ListController, ListFollow, ListScroll};
use controller::{Notice, ScrollState};
pub use drop::{ListDropMark, ListDropPlacement, ListDropPoint};
use find::Find;
pub use row_height::RowHeight;
use std::{
    cell::{Cell, Ref, RefCell},
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

// A composite collection supplies the cross-axis hit test and selection.
// The list owns row geometry, keyboard navigation, capture and edge scrolling.
pub(crate) trait RangeInteraction {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError>;
    fn select(&self, index: usize, x: Option<f32>, extend: bool) -> Result<bool, RuntimeError>;
    fn across_step(&self, x: f32) -> f32;
    fn scroll_across(&self, delta: f32) -> Result<bool, RuntimeError>;
    fn paint(&self, painter: &mut Painter, index: usize, slot: Rect) -> Result<(), DrawError>;
}

struct RangeDrag {
    origin: Point,
    /// Where the pointer is once it has moved far enough to extend the range.
    pointer: Option<Point>,
}

impl core::fmt::Debug for ListSource {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ListSource")
            .field("len", &self.len())
            .finish()
    }
}

/// How an estimated list widens its range until it covers the view.
#[derive(Clone, Copy, Debug, Default)]
struct Search {
    misses: usize,
    extra: usize,
}
impl Search {
    /// Misses that an ordinary correction of the estimate may take.
    const PATIENCE: usize = 2;
    const FIRST: usize = 4;

    fn missed(self) -> Self {
        let misses = self.misses.saturating_add(1);
        let extra = if misses > Self::PATIENCE {
            self.extra.saturating_mul(2).max(Self::FIRST)
        } else {
            0
        };
        Self { misses, extra }
    }
}

/// A list or grid that mounts only the items near its viewport, plus a bounded
/// overscan, and keeps the logical extent of every item.
///
/// It is vertical and single-lane by default, with a fixed item extent from
/// [`VirtualList::new`] or measured items from [`VirtualList::estimated`];
/// [`VirtualList::lanes`] and [`VirtualList::orientation`] make it a grid or
/// horizontal.
///
/// # A bounded extent
///
/// The list mounts the rows inside the extent it is allocated, so it needs a
/// bounded height (or width, along a horizontal axis). Measured without a
/// bound, it asks for its whole content extent, and a parent that grants it
/// mounts every row. A window or detached view root, a [`SplitPane`](crate::SplitPane)
/// pane, a [`Container`](crate::Container) or [`CollectionFilter`](crate::CollectionFilter)
/// with a bounded allocation, a [`Tab::fixed`](crate::Tab::fixed) tab, a
/// [`RegionLayout::fixed`](crate::RegionLayout::fixed) region, a
/// [`View::fixed`](crate::View::fixed) view, a grown child of a bounded
/// [`Column`](crate::Column), which shrinks to what its siblings leave, and a
/// grown child of a bounded [`Row`](crate::Row), along a horizontal axis,
/// bound it. The default [`Tab::new`](crate::Tab::new) and
/// [`RegionLayout`](crate::RegionLayout) content and a
/// [`ScrollArea`](crate::ScrollArea) do not, since they scroll their content at
/// its natural size. A bounded [`Row`](crate::Row) bounds a vertical list's
/// height, which it offers to every child, and a grown horizontal list's
/// width, which gives up what its siblings need; an ungrown horizontal list
/// keeps its natural width, its whole content. In debug builds validation reports a list of at least 100 rows that
/// was given its whole extent while less than half of it is visible, as
/// [`ValidationCode::UnboundedCollection`](crate::ValidationCode::UnboundedCollection).
///
/// The list is its own scroll viewport: it scrolls by wheel, by the keyboard
/// when focused (arrows, Page Up/Down, Home, End) and by its overlay scrollbar,
/// and it honors the [`Component::reveal`](crate::Component::reveal) contract, so `Runtime::focus` and
/// keyboard traversal scroll a mounted row into view. Rows that are not mounted
/// take part in neither; application code reaches them through a
/// [`ListController`], which scrolls to a key and mounts it.
///
/// A row that has keyboard focus or captures the pointer stays mounted while it
/// is outside the mounted range, so focus, IME composition and a gesture in
/// progress survive scrolling away; it is unmounted at the list's next update
/// once neither holds, which a focus move triggers by itself. Rows
/// keep their identity across scrolling: a row that stays in range keeps its
/// component and state, and one that leaves and returns is built again from
/// [`ListItems::build`](crate::ListItems::build).
///
/// The list's children are its mounted rows, which
/// [`Runtime::children`](crate::Runtime::children) lists in index order: the
/// visible lines and the overscan, with a row pinned by focus or a pointer
/// gesture and the [`keep_mounted`](Self::keep_mounted) row included wherever
/// they are. A test lists them with their keys through
/// [`Driver::address_children`](crate::testing::Driver::address_children).
///
/// [`VirtualList::lanes`] makes it a grid: items fill lanes in order, each line
/// holds that many items, and every item gets an equal share of the cross extent.
/// [`VirtualList::orientation`] makes it scroll along x instead, with the same
/// rules and a horizontal scrollbar; a wheel with only a vertical axis scrolls it
/// too. The window arithmetic is the public [`VirtualAxis`].
///
/// Without a selection the list is a scrolling viewport: unmodified arrows,
/// Page Up/Down, Home and End scroll, and it takes focus only while it overflows. Attaching a
/// [`ListSelection`] with [`VirtualList::selection`] makes the list one Tab stop
/// that navigates by item position, which crosses items that are not mounted:
/// arrows move the active item by one item or one line, Home/End go to the ends,
/// Page Up/Down move by the viewport's whole lines, and the list scrolls the
/// active item into view and mounts it. An active item the application sets is
/// shown the same way, and one the source does not have yet is shown when it
/// arrives, unless the list is scrolled before that. In
/// [`SelectionMode::Single`](crate::SelectionMode::Single) the selection follows
/// the active item; in [`SelectionMode::Multiple`](crate::SelectionMode::Multiple)
/// Space toggles it, Shift extends a range from the anchor and Control moves
/// without selecting. Navigation chords with Super, or with Alt other than
/// [reordering](VirtualList::reorderable), are left to command bindings. A primary press on an item that the item's own content did
/// not handle makes it active and selects it with the same modifiers, Control
/// toggling. Enter runs [`VirtualList::on_activate`]. Selected items get a
/// fill beneath their content: [`ColorRole::SelectionFocused`] while the list
/// has focus and [`ColorRole::Selection`] otherwise. While the list has focus,
/// an active item that is not selected gets the [`ColorRole::FocusRing`] ring.
/// A selected one gets one [`ColorRole::OnSelection`] band of
/// [`MetricRole::FocusWidth`](crate::MetricRole::FocusWidth) over its fill. An interactive row uses SurfaceHover
/// beneath its content while hovered, with selection taking precedence.
/// Interactive content inside an item keeps its own input, hover feedback and
/// Tab stop. With one lane the arrows across the
/// axis are left unhandled, so an owner such as a tree can give them a meaning.
///
/// Each item is placed in its lane's share of the cross extent, along the axis
/// where its line starts in the list's [`VirtualAxis`], and the content extent
/// is the axis's. With a fixed extent every line is that long, an item's own
/// measurement does not change its slot, and an item whose minimum is longer is
/// clipped to it. Each mounted item is placed with
/// [`ArrangeContext::place_fixed_slot`], so it is measured across its slot
/// (one more measurement request per item and arrangement, answered from the
/// item's retained results while its slot is unchanged; a measurement error
/// fails the layout as any measurement's does), and development validation
/// reports an item longer than its line as
/// [`ValidationCode::ExceedsFixedHeight`](crate::ValidationCode::ExceedsFixedHeight),
/// or [`ExceedsFixedWidth`](crate::ValidationCode::ExceedsFixedWidth) along
/// a horizontal axis. With [`VirtualList::estimated`] each mounted line is as
/// long as its longest item. Positions along the axis are kept in `f64`, so a
/// collection far longer than `f32` holds to the pixel still places every item
/// exactly. Mounting and unmounting happen through
/// [`UpdateContext::request_children`] after the list has seen its allocation,
/// so the first frame after a resize or a scroll may run one extra update wave
/// inside the same flush; nothing is scheduled once the range settles.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, Label, ListItems, ListSource, RowItem, Runtime, VirtualList};
///
/// struct Numbers(usize);
/// impl ListItems for Numbers {
///     fn len(&self) -> usize {
///         self.0
///     }
///     fn key(&self, index: usize) -> Option<String> {
///         (index < self.0).then(|| format!("n-{index}"))
///     }
///     fn build(&self, index: usize) -> Option<RowItem> {
///         (index < self.0).then(|| Label::new(format!("Row {index}")).into())
///     }
///     fn index_of(&self, key: &str) -> Option<usize> {
///         key.strip_prefix("n-")?.parse().ok().filter(|index| *index < self.0)
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(pert_ui::Viewport::new(300.0, 200.0, 1.0)?)?;
/// let items = ui.signal(ListSource::new(Numbers(100_000)));
/// let list = ui.mount_tree(Element::new(
///     "list",
///     VirtualList::new(items.read_only(), 24.0)?,
/// ))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// // Only the rows near the 200-pixel viewport are mounted, not 100,000.
/// assert!(ui.children(&list)?.len() < 40);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Describing a mounted list again keeps its retained state and structure:
/// the source binding, axis, lanes, overscan, controller, selection,
/// [`active_outline`](Self::active_outline),
/// [`item_tab_stops`](Self::item_tab_stops) and
/// [`keep_mounted`](Self::keep_mounted), which describe the rows it holds.
/// Change rows through the source binding and the controller, or give the
/// list a new key to replace them. Its callbacks, its permission and
/// [`report_items`](Self::report_items) follow
/// the new description, including their removal:
/// [`on_row_press`](Self::on_row_press), [`on_activate`](Self::on_activate), [`on_text_input`](Self::on_text_input),
/// [`find_by_typing`](Self::find_by_typing),
/// [`on_selection_change`](Self::on_selection_change),
/// [`reorderable`](Self::reorderable), [`placement`](Self::placement),
/// [`reorder_permission`](Self::reorder_permission) and
/// [`drag_operations`](Self::drag_operations). A description without
/// `reorderable`, or with a fixed denial, cancels an armed or active reorder at
/// the update the re-description schedules, as revoking the permission does,
/// and a removed `on_selection_change` discards the changes it has not yet
/// delivered.
#[must_use]
pub struct VirtualList {
    pub(crate) ranges: Option<Box<dyn RangeInteraction>>,
    range_drag: Option<RangeDrag>,
    items: ReadSignal<ListSource>,
    /// What the axis's line extent follows.
    row: RowHeight,
    /// Interior-mutable because arrangement records measured extents.
    axis: RefCell<VirtualAxis>,
    /// What the list scrolls along.
    direction: Axis,
    overscan: usize,
    /// Lines mounted beyond `overscan` on each side while an estimated window
    /// is being found, and the arrangements in a row that missed it.
    search: Cell<Search>,
    controller: Option<ListController>,
    selection: Option<ListSelection>,
    activate: Option<RowHandler>,
    row_press: Option<RowHandler>,
    on_selection: Option<OnSelection>,
    /// An owner's switch for observing the selection, for a callback it
    /// installs before it knows whether its own user asks for changes.
    observe_gate: Option<Rc<SelectionGate>>,
    /// The gate's removal count as this list last applied it.
    gate_removals: u64,
    /// The callbacks forward to an owner, which adopts a re-description of
    /// them itself, so a re-description of this list keeps them.
    owned_callbacks: bool,
    /// The selection as last reported, or as first seen; `None` before the
    /// first update with a callback.
    selection_seen: Option<(Option<String>, Rc<BTreeSet<String>>)>,
    notices: RefCell<ChangeQueue<Notice>>,
    scroll_state: Option<ScrollState>,
    outline: bool,
    /// A column marks the active item instead of the outline while it is set.
    marked_by: Option<ReadSignal<Option<String>>>,
    /// Whether an owner's scrollbar crosses this list's at the far end, so
    /// the thumb stops a lane short of the corner.
    crossing: Option<Rc<dyn Fn() -> bool>>,
    /// Whether interactive content inside items takes part in Tab traversal.
    item_stops: bool,
    /// The key of an item kept mounted outside the range ([`Self::keep_mounted`]).
    keep: Option<ReadSignal<Option<String>>>,
    on_text: Option<OnText>,
    find: Find,
    snapshot: Option<ListSource>,
    /// Whether row construction completed for the retained source snapshot.
    rows_current: bool,
    /// The role [`Self::report_items`] reports in place of `List`, with one
    /// item per row; `None` reports no items.
    report: Option<SemanticRole>,
    /// Where each placed row was, by key: the visible part of its slot, in
    /// the list's own coordinates, as the last arrangement placed it. Kept
    /// whether or not the list reports items, so the opt-in needs no
    /// invalidation; see `item_bounds` for when a record is used.
    placed: RefCell<HashMap<String, Rect>>,
    /// The source was replaced and the rows requested for it are not yet the
    /// children the runtime adopted, so the adopted rows may still show the
    /// previous source and get no records.
    replacement_pending: Cell<bool>,
    /// The scroll offset along the axis. `f64`, like the axis's positions, so
    /// that a long collection keeps every row distinct and a small scroll moves.
    offset: Cell<f64>,
    viewport: Cell<Size>,
    bar_extents: Cell<scrollbar::ScrollbarMetrics>,
    /// The items requested at the last update, in order: `(index, key)`.
    mounted: Vec<(usize, String)>,
    range: (usize, usize),
    reveal_seen: Unserved,
    revealing: Revealing,
    // Recompute a jump's placement once layout knows the viewport and line size.
    placement: Cell<Option<Placement>>,
    /// Layout gave the rows another height since the last update.
    extent_changed: Cell<bool>,
    thumb: ThumbDrag,
    focused: bool,
    active: Option<String>,
    active_index: Option<usize>,
    /// The active item was set before the source had it, and is shown when it
    /// arrives unless the list is scrolled first.
    active_awaited: Cell<bool>,
    /// The selection's keys, shared with it: an update reads them without
    /// copying, and only mounted keys are looked up when painting.
    selected: Rc<BTreeSet<String>>,
    markers: Option<Rc<HashMap<String, ColorRole>>>,
    reorder: Option<OnReorder>,
    reorder_access: Access,
    reordering: bool,
    drag_operations: DropOperations,
    /// A primary press on an item that may still become a drag.
    armed: Option<Armed>,
    /// How a drop over the list is shown: the insertion line or the item it
    /// would go into.
    mark: Option<ListDropMark>,
    /// An owner's rule for where a drop goes, in place of item boundaries.
    placer: Option<Placer>,
    /// Logical pixels along and across the list scrolled on each tick while a
    /// drag rests near an edge.
    drag_scroll: DragScroll<(f32, f32)>,
    /// Local pointer position, so scrolling changes which row is highlighted
    /// even when the pointer does not move.
    hovered_point: Option<Point>,
}
description_debug!(VirtualList);

pub(crate) type RowHandler = Box<dyn FnMut(&mut EventContext, &str) -> Result<(), RuntimeError>>;
type OnText = Box<dyn FnMut(&mut EventContext, &str) -> Result<(), RuntimeError>>;
type OnSelection =
    Box<dyn FnMut(&mut EventContext, &crate::ListSelectionChange) -> Result<(), RuntimeError>>;
/// Where layout puts a navigation's target once its line is measured.
#[derive(Clone, Copy)]
struct Placement {
    index: usize,
    alignment: RevealAlignment,
    origin: ChangeOrigin,
}
impl Placement {
    /// The smallest scroll that shows the item at `index`.
    const fn nearest(index: usize, origin: ChangeOrigin) -> Self {
        Self {
            index,
            alignment: RevealAlignment::Nearest,
            origin,
        }
    }
}

/// A placement rule: the dragged keys and the pointer in, where a drop goes
/// out, or `None` where the rule forbids one.
type Placer = Box<dyn Fn(&[String], &ListDropPoint) -> Option<ListDropPlacement>>;

/// An owner's switch for a selection callback it forwards through its list
/// ([`VirtualList::on_selection_change_gated`]).
#[derive(Debug, Default)]
pub(crate) struct SelectionGate {
    /// Whether the owner has a callback, so the list observes its selection.
    observe: Cell<bool>,
    /// How often the owner's callback was removed: a list that sees the count
    /// change discards the changes it has not delivered, as a removed
    /// callback of its own does.
    removals: Cell<u64>,
}

impl SelectionGate {
    /// Records whether the owner now has a callback; losing one counts as a
    /// removal.
    pub(crate) fn set(&self, observe: bool) {
        if self.observe.replace(observe) && !observe {
            self.removals.set(self.removals.get().wrapping_add(1));
        }
    }
}

struct Armed {
    /// Window position of the press; the threshold describes the hand.
    origin: Point,
    /// The pressed item's key. The source may be replaced before the press
    /// becomes a drag or a release, so its position is resolved again then.
    key: String,
    /// The press landed on an already selected item, so narrowing the selection
    /// waits for a release that did not become a drag.
    deferred: bool,
}

impl VirtualList {
    /// The lines mounted before and after the visible ones by default.
    pub const DEFAULT_OVERSCAN: usize = 4;

    /// Creates a vertical single-lane list over a binding of rows with one
    /// row height: a fixed number of logical pixels, or a theme measurement
    /// the rows follow (see [`RowHeight`]).
    ///
    /// `items` is a binding of a [`ListSource`], not the [`ListItems`](crate::ListItems) value:
    /// wrap the rows with [`ListSource::new`] in a signal and pass the signal,
    /// or pass a derived binding such as
    /// [`ListFilter::items`](crate::ListFilter::items).
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`](crate::GeometryError::NonFinite)
    /// for a row height that is not finite,
    /// [`GeometryError::Negative`](crate::GeometryError::Negative) for a
    /// negative one and [`GeometryError::Empty`](crate::GeometryError::Empty)
    /// for zero.
    pub fn new(
        items: impl Into<ReadSignal<ListSource>>,
        row_height: impl Into<RowHeight>,
    ) -> Result<Self, crate::GeometryError> {
        let items: ReadSignal<ListSource> = items.into();
        let row = row_height.into();
        Ok(Self::over(items, VirtualAxis::new(row.initial())?, row))
    }

    /// Creates a vertical single-lane list whose rows have their own heights.
    ///
    /// Each row is `estimate` tall until it is mounted; the list then measures it
    /// at the width of its lane and records the result in its
    /// [`VirtualAxis`], so the content extent and the scrollbar become exact for
    /// every row that has been seen and stay an estimate for the rest. A row
    /// measured above the viewport corrects the offset by its difference, which
    /// keeps what is on screen where it was while scrolling upwards. A line of a
    /// grid is as tall as its tallest item. Replacing the source forgets every
    /// measurement, since a position may then hold another row. Measuring adds
    /// one measurement per mounted row to each arrangement, and changed heights
    /// may cost more update waves inside the same flush. Rows much shorter than
    /// the estimate take several, in which up to about three times the rows in view
    /// are mounted for a moment, so an estimate near the real heights is
    /// cheapest.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`](crate::GeometryError::NonFinite)
    /// for an estimate that is not finite,
    /// [`GeometryError::Negative`](crate::GeometryError::Negative) for a
    /// negative one and [`GeometryError::Empty`](crate::GeometryError::Empty)
    /// for zero.
    pub fn estimated(
        items: impl Into<ReadSignal<ListSource>>,
        estimate: impl Into<RowHeight>,
    ) -> Result<Self, crate::GeometryError> {
        let items: ReadSignal<ListSource> = items.into();
        let row = estimate.into();
        Ok(Self::over(
            items,
            VirtualAxis::estimated(row.initial())?,
            row,
        ))
    }

    /// Gives the axis the row height of the current theme. Only a height
    /// that follows a theme measurement can change.
    fn follow_row_height(&self, cx: &MeasureContext<'_>) -> Result<(), RuntimeError> {
        if matches!(self.row, RowHeight::Metric(_)) {
            let height = self.row.resolve(cx);
            let anchored = self
                .axis
                .borrow_mut()
                .set_item_extent(height, self.offset.get())?;
            if let Some(offset) = anchored {
                // The row at the top of the viewport stays there; a pending
                // reveal is aimed again at the next update.
                self.offset.set(offset);
                self.extent_changed.set(true);
            }
        }
        Ok(())
    }

    fn over(items: ReadSignal<ListSource>, axis: VirtualAxis, row: RowHeight) -> Self {
        Self {
            items,
            row,
            axis: RefCell::new(axis),
            direction: Axis::Vertical,
            overscan: Self::DEFAULT_OVERSCAN,
            search: Cell::default(),
            controller: None,
            selection: None,
            on_selection: None,
            observe_gate: None,
            gate_removals: 0,
            owned_callbacks: false,
            selection_seen: None,
            notices: RefCell::default(),
            scroll_state: None,
            activate: None,
            row_press: None,
            ranges: None,
            range_drag: None,
            outline: true,
            marked_by: None,
            crossing: None,
            item_stops: true,
            keep: None,
            on_text: None,
            find: Find::default(),
            snapshot: None,
            rows_current: false,
            report: None,
            placed: RefCell::new(HashMap::new()),
            replacement_pending: Cell::new(false),
            offset: Cell::new(0.0),
            viewport: Cell::new(Size::ZERO),
            bar_extents: Cell::new(scrollbar::ScrollbarMetrics::STANDARD),
            mounted: Vec::new(),
            range: (0, 0),
            reveal_seen: Unserved::default(),
            revealing: Revealing::default(),
            placement: Cell::new(None),
            extent_changed: Cell::new(false),
            thumb: ThumbDrag::default(),
            focused: false,
            active: None,
            active_index: None,
            active_awaited: Cell::new(false),
            selected: Rc::default(),
            markers: None,
            reorder: None,
            reorder_access: Access::default(),
            reordering: false,
            drag_operations: DropOperations::MOVE,
            armed: None,
            mark: None,
            placer: None,
            hovered_point: None,
            drag_scroll: DragScroll::default(),
        }
    }

    /// Sets how many lines beyond the visible ones stay mounted on each side, so
    /// small scrolls reuse items instead of mounting. Zero is allowed.
    pub fn overscan(mut self, lines: usize) -> Self {
        self.overscan = lines;
        self
    }

    /// Sets how many items share a line, which makes the list a grid. The item
    /// extent given to [`VirtualList::new`] stays each line's extent along the
    /// scrolling axis, and each item gets an equal share of the cross extent.
    ///
    /// # Errors
    /// Returns [`LayoutError::NoLanes`] for zero lanes.
    pub fn lanes(mut self, lanes: usize) -> Result<Self, LayoutError> {
        self.axis = RefCell::new(self.axis.into_inner().with_lanes(lanes)?);
        Ok(self)
    }

    /// Selects the scrolling axis; vertical is the default. Horizontally, the
    /// extent given to [`VirtualList::new`] is each item's width.
    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.direction = orientation.into();
        self
    }

    /// Attaches a controller whose reveal requests this list serves.
    ///
    /// The list serves requests made from here on. A request made earlier,
    /// which another list with the same controller may already have served,
    /// is not replayed, so a list rebuilt with a long-lived controller opens
    /// where it starts rather than at an old target.
    pub fn controller(mut self, controller: ListController) -> Self {
        // A controller whose runtime is gone has nothing to replay either.
        self.reveal_seen = Unserved {
            seen: controller
                .reveal
                .get()
                .ok()
                .flatten()
                .map_or(0, |request| request.serial),
            source: Some(controller.reveal.clone()),
        };
        self.scroll_state = Some(ScrollState::default());
        self.controller = Some(controller);
        self
    }

    /// Attaches application-owned navigation and selection state, which makes the
    /// list one Tab stop that navigates by item; see the type documentation.
    pub fn selection(mut self, selection: ListSelection) -> Self {
        self.selection = Some(selection);
        self
    }

    /// Whether an active item that is not selected gets the list's outline
    /// while it has focus, and a selected one its band; true by default. An owner that always
    /// marks the active item itself turns it off.
    pub fn active_outline(mut self, outline: bool) -> Self {
        self.outline = outline;
        self
    }

    /// Leaves the active item's mark to the owner while `column` holds one, as
    /// a table does for its active cell.
    pub(crate) fn outline_without(mut self, column: ReadSignal<Option<String>>) -> Self {
        self.marked_by = Some(column);
        self
    }

    /// Reserves the far end of the scrollbar's track while `crossing` returns
    /// true, for an owner whose own bar crosses there, as a table's
    /// horizontal bar does.
    pub(crate) fn crossing_bar(mut self, crossing: impl Fn() -> bool + 'static) -> Self {
        self.crossing = Some(Rc::new(crossing));
        self
    }

    /// Whether interactive content inside items, such as a checkbox in a
    /// row, is a stop of Tab traversal; true by default. With false the
    /// items' content leaves traversal through
    /// [`Component::descendant_tab_stops`](crate::Component::descendant_tab_stops), so Tab moves past the list in one
    /// step; pointer presses and explicit focus still reach the content. The
    /// list keeps its own focusability: with a selection it is one stop while
    /// it has items, without one only while it overflows. An owner that turns
    /// this off gives keyboard users another way to reach the content.
    pub fn item_tab_stops(mut self, stops: bool) -> Self {
        self.item_stops = stops;
        self
    }

    /// Reports the rows as [`Semantics::items`](crate::Semantics::items) of the list, which inspection
    /// then describes with `role` in place of [`SemanticRole::List`]; by
    /// default the list reports no items and lets its mounted rows describe
    /// themselves.
    ///
    /// The list reports one item per row of the source it adopted, in index
    /// order, each described by [`ListItems::semantic_item`](crate::ListItems::semantic_item). Its value and
    /// actions are unchanged. An item whose row is placed in view gets the
    /// visible part of that row's slot as its
    /// [`local_bounds`](crate::SemanticItem::local_bounds), so
    /// [`Driver::click_item`](crate::testing::Driver::click_item) can click it
    /// and a test can find its row by name; a composite exposes the list as
    /// a part ([`Element::expose_part`](crate::Element::expose_part)) and names it with
    /// [`Element::with_label`](crate::Element::with_label), as the built-in pickers do. Rows outside the
    /// mounted range, rows kept mounted out of view by focus, a gesture or
    /// [`Self::keep_mounted`], and a row scrolled or clipped entirely out of
    /// view have no rectangle; a partly visible row reports its visible part.
    ///
    /// A rectangle is where the last successful arrangement placed the row
    /// with that key, never recomputed from the live scroll offset: a scroll
    /// moves the items at the layout it requests, as it moves the rows'
    /// border boxes. The list keeps a record per placed row and forgets:
    ///
    /// - every record when its source is replaced, so a reordered, inserted
    ///   or removed row has no rectangle until the next arrangement;
    /// - the record of a row whose key leaves the requested rows or enters
    ///   them, so a newly mounted row, or one that left and came back, never
    ///   inherits an earlier rectangle;
    /// - every rectangle while building its rows has not completed for the
    ///   adopted source ([`ListItems::build`](crate::ListItems::build) returned `None`).
    ///
    /// Only rows the runtime actually adopted as children are placed. When
    /// the runtime rejects the rows the list requested, such as a row
    /// description with a duplicate child key, the previous rows stay mounted
    /// and the surviving rows keep their rectangles; a requested row that
    /// was not adopted has none, and after a replaced source none has one.
    /// At its next layout the list hides the rows it no longer wants and
    /// requests its rows again, also when the wanted rows did not change, so
    /// once the rows can be admitted it recovers without a new source. After a
    /// failed layout that arranged the list the runtime reports no item
    /// bounds until a layout succeeds.
    ///
    /// Inspection asks the source for every row's item and key, so its cost
    /// grows with the source, also for content search, which finds the items'
    /// names as [`ContentField::Item`](crate::ContentField::Item) hits on the
    /// list. It reads only what the list and the source retained: it builds
    /// no rows, lays nothing out and schedules nothing, while it does build
    /// the item list it reports.
    ///
    /// Each description of the list replaces the setting or removes it, also
    /// for a list whose owner adopts its callbacks; the change publishes
    /// nothing and needs no update, since the records are kept either way.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// use std::{cell::Cell, rc::Rc};
    ///
    /// struct Colors(Rc<Cell<usize>>);
    /// impl ListItems for Colors {
    ///     fn len(&self) -> usize { 2 }
    ///     fn key(&self, index: usize) -> Option<String> {
    ///         ["red", "blue"].get(index).map(|key| (*key).to_owned())
    ///     }
    ///     fn build(&self, index: usize) -> Option<RowItem> {
    ///         let chosen = self.0.clone();
    ///         let name = self.key(index)?;
    ///         Some(Button::new(name, move |_| { chosen.set(index); Ok(()) }).into())
    ///     }
    ///     fn semantic_item(&self, index: usize) -> Option<SemanticItem> {
    ///         Some(SemanticItem::new(self.key(index)?).action(SemanticAction::Activate))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(200.0, 200.0, 1.0)?)?;
    /// let chosen = Rc::new(Cell::new(0));
    /// let items = ui.signal(ListSource::new(Colors(chosen.clone())));
    /// let root = ui.mount_tree(Column::new([
    ///     Element::new("colors", VirtualList::new(&items, 32.0)?.report_items(SemanticRole::ListBox))
    ///         .with_label("Colors")
    ///         .expose_part("options"),
    /// ]).key("root"))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// let options = driver.exposed_part(&root, "options")?;
    /// assert_eq!(driver.semantics(&options)?.name.as_deref(), Some("Colors"));
    /// driver.click_item(&options, 1)?;
    /// assert_eq!(chosen.get(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn report_items(mut self, role: SemanticRole) -> Self {
        self.report = Some(role);
        self
    }

    /// Keeps the item whose key `key` holds mounted while the source holds
    /// it, as the list keeps an item that holds focus or a pointer gesture:
    /// scrolled out of the range it stays mounted, unrevealed and unpainted.
    /// `None` keeps nothing extra. An owner that hosts state in one item, such
    /// as a table cell's editor that must outlive focus, sets it for as long
    /// as that state lives. The list reads the signal in its update, so a
    /// change applies at the next flush; an item the source no longer holds
    /// is unmounted. Set at construction; describing the list again keeps the
    /// first signal.
    pub fn keep_mounted(mut self, key: ReadSignal<Option<String>>) -> Self {
        self.keep = Some(key);
        self
    }

    /// Calls `handler` with committed text (typed characters, or an IME's
    /// committed composition) delivered while the list itself holds focus;
    /// text never reaches it while an item's content is focused. The list
    /// has no text input state, so an IME composes nothing over it. A table
    /// begins a cell edit from typed text this way. The handler runs in the
    /// event phase; its error propagates from the text input call. Describing
    /// the list again replaces or removes the handler.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_text_input(
        mut self,
        handler: impl FnMut(&mut EventContext, &str) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.on_text = Some(Box::new(handler));
        self
    }

    /// Whether typing finds a row: text typed while the list itself has focus
    /// makes the next row whose [`ListItems::text`](crate::ListItems::text)
    /// starts with it active, ignoring case, as an arrow key would. Off by
    /// default; the last call wins, and describing the list again replaces it.
    ///
    /// The search goes on from the active row and continues from the first row
    /// past the last. A character within a second of the one before extends
    /// what is searched for, and the same character again and again steps
    /// through the rows it starts. Another navigation key, a press on a row, lost
    /// focus and a new source without the active row end the search. When no
    /// row starts with the text, the active one stays.
    ///
    /// Space selects as usual until a search is running and is then part of it,
    /// so that `new f` finds `New folder`. A command bound to a character without
    /// modifiers still gets its key, which then types nothing.
    ///
    /// It needs a [`Self::selection`], and rows with text: a row whose source
    /// offers none is never found. Each character asks the source for texts
    /// until one matches, at worst every row's. An [`Self::on_text_input`]
    /// handler takes the text instead.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::Viewport;
    /// use std::time::Duration;
    /// struct Fruit;
    /// impl ListItems for Fruit {
    ///     fn len(&self) -> usize { 3 }
    ///     fn key(&self, index: usize) -> Option<String> { self.text(index) }
    ///     fn text(&self, index: usize) -> Option<String> {
    ///         ["Apple", "Pear", "Plum"].get(index).map(|name| (*name).to_owned())
    ///     }
    ///     fn build(&self, index: usize) -> Option<RowItem> {
    ///         Some(Label::new(self.text(index)?).into())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(200.0, 200.0, 1.0)?)?;
    /// let selection = ListSelection::new(&ui, SelectionMode::Single);
    /// let list = VirtualList::new(&ui.signal(ListSource::new(Fruit)), 24.0)?
    ///     .selection(selection.clone())
    ///     .find_by_typing(true);
    /// let id = ui.mount_tree(list.key("fruit"))?;
    /// ui.flush(Duration::ZERO)?;
    /// ui.focus(&id)?;
    /// ui.text_input("p")?;
    /// assert_eq!(selection.active().get()?.as_deref(), Some("Pear"));
    /// ui.text_input("l")?;
    /// assert_eq!(selection.active().get()?.as_deref(), Some("Plum"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn find_by_typing(mut self, find: bool) -> Self {
        self.find.offered = find;
        self
    }

    /// Reports every change of the list's [`ListSelection`] after it took
    /// effect, with its [`ChangeOrigin`](crate::ChangeOrigin), so an
    /// application can follow the user's choice, for example to show the
    /// chosen item in a detail view.
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
    ///
    /// The list observes its selection when it updates. A change it sees is
    /// reported with the origin of the latest write: [`ChangeOrigin::User`](crate::ChangeOrigin::User)
    /// for a click or key on this list or another collection sharing the
    /// selection, and [`ChangeOrigin::Application`](crate::ChangeOrigin::Application)
    /// for a write through the [`ListSelection`] methods or a controller,
    /// including a [`CollectionFilter`](crate::CollectionFilter) moving the
    /// active item off a row its new query hides. Writes made
    /// between two updates of the list arrive as one change, carrying the
    /// origin of the last of them. The selection the list first sees is not a
    /// change, and a list that is hidden reports a change made meanwhile when
    /// it is shown and updates again. Without a selection nothing is reported.
    ///
    /// Unlike [`Tabs::on_select`](crate::Tabs::on_select), which reports each
    /// settled tab change, this reports the bound selection as the list
    /// observes it at its update, so the coalescing above is part of its
    /// meaning. Changes are delivered in an event phase after the update and
    /// layout waves of the flush have settled, one call per change, oldest
    /// first, and an input entry point settles its flush before it returns,
    /// as for every component notification. The callback may write
    /// bindings; an error does not undo the change, and the first error is
    /// returned from the flush. Describing the list again replaces the
    /// callback, which receives the changes not yet delivered, or removes it,
    /// which discards them; a callback installed by a re-description reports
    /// changes from the selection it first sees.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::{KeyAction, Viewport};
    /// use std::time::Duration;
    /// struct Fruit;
    /// impl ListItems for Fruit {
    ///     fn len(&self) -> usize { 3 }
    ///     fn key(&self, index: usize) -> Option<String> {
    ///         ["apple", "pear", "plum"].get(index).map(|key| (*key).to_owned())
    ///     }
    ///     fn build(&self, index: usize) -> Option<RowItem> {
    ///         Some(Label::new(self.key(index)?).into())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(200.0, 200.0, 1.0)?)?;
    /// let items = ui.signal(ListSource::new(Fruit));
    /// let selection = ListSelection::new(&ui, SelectionMode::Single);
    /// let shown = ui.signal(None::<String>);
    /// let detail = shown.clone();
    /// let list = VirtualList::new(&items, 24.0)?
    ///     .selection(selection.clone())
    ///     .on_selection_change(move |_, change| detail.set(change.active.clone()));
    /// let id = ui.mount_tree(list.key("fruit"))?;
    /// ui.flush(Duration::ZERO)?;
    /// ui.focus(&id)?;
    /// ui.key_input(KeyCode::ArrowDown, KeyAction::Press)?;
    /// ui.key_input(KeyCode::ArrowDown, KeyAction::Release)?;
    /// assert_eq!(shown.get()?.as_deref(), Some("apple"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_selection_change(
        mut self,
        on_change: impl FnMut(
            &mut EventContext,
            &crate::ListSelectionChange,
        ) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        self.on_selection = Some(Box::new(on_change));
        self
    }

    /// Like [`Self::on_selection_change`] for an owner that installs the
    /// callback at construction: changes are observed only while `gate` is
    /// set, so an owner without a user callback costs nothing.
    pub(crate) fn on_selection_change_gated(
        mut self,
        gate: Rc<SelectionGate>,
        on_change: impl FnMut(
            &mut EventContext,
            &crate::ListSelectionChange,
        ) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        self.gate_removals = gate.removals.get();
        self.observe_gate = Some(gate);
        self.on_selection_change(on_change)
    }
    /// Marks the callbacks as an owner's forwarding ones: the owner adopts a
    /// re-description of them, so describing this list again keeps them.
    pub(crate) fn owned_callbacks(mut self) -> Self {
        self.owned_callbacks = true;
        self
    }
    /// Whether this list observes its selection for a callback.
    fn observes_selection(&self) -> bool {
        self.on_selection.is_some()
            && self
                .observe_gate
                .as_ref()
                .is_none_or(|gate| gate.observe.get())
    }
    /// Forgets the changes not yet delivered, for a removed callback. The next
    /// observation is a first one again.
    fn discard_selection_changes(&mut self) {
        self.notices
            .get_mut()
            .forget_if(|notice| matches!(notice, Notice::Selection(_)));
        self.selection_seen = None;
    }
    /// Applies a removal of an owner's callback that the gate records.
    fn apply_gate(&mut self) {
        let Some(removals) = self.observe_gate.as_ref().map(|gate| gate.removals.get()) else {
            return;
        };
        if removals != self.gate_removals {
            self.gate_removals = removals;
            self.discard_selection_changes();
        }
    }

    /// Records a change of the observed selection for
    /// [`Self::on_selection_change`]; the first observation is not a change.
    fn observe_selection(&mut self, active: Option<String>) {
        if !self.observes_selection() {
            return;
        }
        let Some(selection) = &self.selection else {
            return;
        };
        let selected = self.selected.clone();
        let Some((previous_active, previous_selected)) = self.selection_seen.take() else {
            self.selection_seen = Some((active, selected));
            return;
        };
        if previous_active != active
            || !(Rc::ptr_eq(&previous_selected, &selected) || previous_selected == selected)
        {
            self.notices
                .get_mut()
                .record(Notice::Selection(crate::ListSelectionChange {
                    previous_active,
                    active: active.clone(),
                    previous_selected,
                    selected: selected.clone(),
                    origin: selection.last_origin(),
                }));
        }
        self.selection_seen = Some((active, selected));
    }

    /// Reports the stable item key on every primary press reaching a row,
    /// even without a selection model or when the selection stays unchanged.
    /// This includes modified presses and both presses of a double-click.
    /// A child that handles the press, the scrollbar and empty space are excluded.
    /// Runs during input after any immediate selection write, before settled
    /// selection notifications. A reorder can still start and selection may
    /// be deferred to release. Cancellation does not retract the press.
    /// Errors propagate without undoing selection. Enter uses [`Self::on_activate`].
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{DataSource, Element, Label, Runtime, VirtualList};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let rows = DataSource::new([(7, "Oak"), (2, "Ash")])
    ///     .list_rows(|row| row.0.to_string(), |row| Label::new(row.1));
    /// let last = ui.signal(String::new());
    /// let list = VirtualList::new(ui.signal(rows).read_only(), 24.0)?
    ///     .on_row_press(move |_, key| last.set(key.to_owned()));
    /// ui.mount_tree(Element::new("trees", list))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_row_press(
        mut self,
        press: impl FnMut(&mut EventContext, &str) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.row_press = Some(Box::new(press));
        self
    }

    /// Runs when Enter is pressed on the active item of a list with a selection.
    /// The callback receives the item's key and may write bindings; failures
    /// propagate through input routing. This is keyboard activation; selecting
    /// a row with a pointer does not call it. Use [`Self::on_row_press`] to
    /// act immediately while retaining list selection and focus behavior.
    /// For activation on release, build the row as a [`crate::Button`] whose callback performs the action, and use
    /// this callback for Enter on the list. A Button row can run even when the
    /// row is already selected; selection-change notifications are not an
    /// activation callback.
    /// A Button row keeps focus unless its callback transfers it. To continue
    /// list arrows and Enter from the clicked row, set the active selection and
    /// request focus for the list; see the facade's
    /// [focus-continuity recipe](https://github.com/pertyjons/pert-ui/blob/main/crates/ui/src/guide/layout.md#button-rows-that-keep-list-navigation).
    ///
    /// With this callback the list consumes the press of Enter, with any
    /// modifiers, while it has an active item, in ordinary bubbling (stage 10
    /// of [`Runtime::command_key_input`](crate::Runtime::command_key_input)'s
    /// routing order). A command bound to Enter in a
    /// [`View`](crate::CommandScope::View),
    /// [`Window`](crate::CommandScope::Window) or
    /// [`Application`](crate::CommandScope::Application) scope therefore does
    /// not run while focus is in the list or in a row that leaves Enter to
    /// it; only a [`Capture`](crate::CommandScope::Capture) binding runs
    /// first. Without the callback the list leaves Enter to them.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_activate(
        mut self,
        activate: impl FnMut(&mut EventContext, &str) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.activate = Some(Box::new(activate));
        self
    }

    /// Makes items draggable and the list a drop target for
    /// [`ListDragItems`](crate::ListDragItems), which is how rows are reordered and moved between lists.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// A primary press on an item that the item's own content did not handle
    /// arms a drag; once it has moved [`DRAG_THRESHOLD`](crate::DRAG_THRESHOLD)
    /// the list starts a [drag session](EventContext::start_drag) carrying the
    /// pressed item's key, or every selected key when the pressed item is part of
    /// a selection. Pressing a selected item narrows the selection only on a
    /// release that did not become a drag. The preview is the pressed item built
    /// again from [`ListItems::build`](crate::ListItems::build), or a count for several items.
    ///
    /// While such a drag is over the list, a Primary insertion line marks the
    /// boundary a drop would use, and resting near an edge of an overflowing list
    /// scrolls it. On a drop `on_drop` receives a [`ListDrop`] whose position
    /// names the application's keys, never an index, and performs the edit in the
    /// application's model by replacing the [`ListSource`]: **a move is this one
    /// edit**, not an insertion here plus a removal at the source. Return `false`
    /// when the application refuses, and the source is told the drop was refused.
    /// Items from another list arrive the same way, with
    /// [`ListDrop::is_internal`] false.
    ///
    /// A drag is never the only way: with a [`ListSelection`], Alt with an arrow
    /// along the list moves the active item, or the selection containing it, by
    /// one place through the same callback.
    ///
    /// The list consumes that chord, Alt alone with an arrow along its axis,
    /// in ordinary bubbling (stage 10 of
    /// [`Runtime::command_key_input`](crate::Runtime::command_key_input)'s
    /// routing order), also while [`Self::reorder_permission`] denies
    /// reordering, when it moves the active item instead. A command bound to
    /// it in a [`View`](crate::CommandScope::View),
    /// [`Window`](crate::CommandScope::Window) or
    /// [`Application`](crate::CommandScope::Application) scope therefore does
    /// not run while focus is in the list; only a
    /// [`Capture`](crate::CommandScope::Capture) binding runs first.
    pub fn reorderable(
        mut self,
        on_drop: impl FnMut(&mut EventContext, &ListDrop<'_>) -> Result<bool, RuntimeError> + 'static,
    ) -> Self {
        self.reorder = Some(Box::new(on_drop));
        self
    }
    /// Restricts pointer and keyboard reordering and accepting collection drops.
    /// Default allowed; a callback installed through [`Self::reorderable`] is
    /// still required. Repeated restrictions combine through [`Permission::and`].
    /// Revocation clears an armed press/drop indication and cancels this list's
    /// active drag. Denied Alt-arrow reordering falls through to ordinary selection
    /// navigation. Selection, activation and scrolling remain available. Bound
    /// changes are observed during update without polling. Describing the list
    /// again replaces the restriction with the new description's; a fixed
    /// denial there cancels like a revocation.
    pub fn reorder_permission(mut self, permission: impl Into<Permission>) -> Self {
        self.reorder_access.enable(permission);
        self
    }

    /// The operations a drag started by this list permits; a move by default.
    /// Has no effect without [`Self::reorderable`].
    pub fn drag_operations(mut self, operations: DropOperations) -> Self {
        self.drag_operations = operations;
        self
    }

    fn axis(&self) -> Ref<'_, VirtualAxis> {
        self.axis.borrow()
    }

    /// Replaces the item boundaries a drop uses with a rule of the owner's, as
    /// [`Tree::reorderable`](crate::Tree::reorderable) does to offer dropping
    /// into a node and after an enclosing level. Has no effect without
    /// [`Self::reorderable`].
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input), on each movement of the drag.
    ///
    /// While a [`ListDragItems`](crate::ListDragItems) drag is over the list as the drop candidate,
    /// the rule receives the dragged keys and a [`ListDropPoint`], and answers
    /// where a drop there goes and how the list marks it, or `None` to forbid
    /// one there: the list then answers `Forbidden`, draws no mark, and a
    /// release cancels. The position it answers is what the reorder callback
    /// receives. It runs on the UI thread on every pointer movement of the
    /// drag, so it should answer from the application's model without
    /// building rows.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::GeometryError;
    /// struct Groups;
    /// impl ListItems for Groups {
    ///     fn len(&self) -> usize { 2 }
    ///     fn key(&self, index: usize) -> Option<String> {
    ///         ["reports", "settings"].get(index).map(|key| (*key).to_owned())
    ///     }
    ///     fn build(&self, index: usize) -> Option<RowItem> {
    ///         Some(Label::new(self.key(index)?).into())
    ///     }
    /// }
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let items = ui.signal(ListSource::new(Groups));
    /// // Every drop goes into the group under the pointer, never between.
    /// let list = VirtualList::new(items.read_only(), 24.0)?
    ///     .reorderable(|_, drop| Ok(matches!(drop.position(), ListDropPosition::Into(_))))
    ///     .placement(|_keys, at| {
    ///         let (Some(index), Some(key)) = (at.index(), at.key()) else {
    ///             return None;
    ///         };
    ///         Some(ListDropPlacement::new(
    ///             ListDropPosition::Into(key.to_owned()),
    ///             ListDropMark::Into(index),
    ///         ))
    ///     });
    /// # let _ = list;
    /// # Ok::<(), GeometryError>(())
    /// ```
    pub fn placement(
        mut self,
        rule: impl Fn(&[String], &ListDropPoint) -> Option<ListDropPlacement> + 'static,
    ) -> Self {
        self.set_placement(rule);
        self
    }

    /// Sets the placement rule in place, as [`Self::placement`] does, for an
    /// owner whose rule reads its own retained state.
    pub(crate) fn set_placement(
        &mut self,
        rule: impl Fn(&[String], &ListDropPoint) -> Option<ListDropPlacement> + 'static,
    ) {
        self.placer = Some(Box::new(rule));
    }

    /// Whether the description has a reorder callback.
    pub(crate) fn has_reorder(&self) -> bool {
        self.reorder.is_some()
    }

    /// The active item's position, if it is in the current source.
    pub(crate) const fn active_index(&self) -> Option<usize> {
        self.active_index
    }

    /// Hands a keyboard move an owner resolved to the reorder callback, as the
    /// list's own Alt with an arrow does. `false` when the list is not
    /// reorderable or the application refused.
    pub(crate) fn reorder_keys(
        &mut self,
        cx: &mut EventContext,
        keys: &[String],
        position: ListDropPosition,
    ) -> Result<bool, RuntimeError> {
        self.drop_items(
            cx,
            &ListDrop {
                items: keys,
                position,
                operation: DropOperation::Move,
                internal: true,
            },
        )
    }
    /// Hands a drop to the reorder callback; `false` when it is refused.
    fn drop_items(
        &mut self,
        cx: &mut EventContext,
        drop: &ListDrop<'_>,
    ) -> Result<bool, RuntimeError> {
        match &mut self.reorder {
            Some(reorder) if self.reorder_access.mode().is_available() => reorder(cx, drop),
            _ => Ok(false),
        }
    }

    /// Whether the list was made [`Self::reorderable`] and may be reordered.
    pub(crate) fn is_reorderable(&self) -> bool {
        self.reorder.is_some() && self.reorder_access.mode().is_available()
    }
    /// Whether a press on a row does something, so the row under the pointer
    /// is highlighted.
    fn rows_answer(&self) -> bool {
        self.selection.is_some() || self.row_press.is_some() || self.is_reorderable()
    }

    fn key_at(&self, index: usize) -> Option<String> {
        self.snapshot.as_ref()?.key(index)
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        self.snapshot.as_ref()?.index_of(key)
    }
    /// The key of the item at `index` while it is mounted.
    fn mounted_key(&self, index: usize) -> Option<&str> {
        let (_, key) = self.mounted.iter().find(|(mounted, _)| *mounted == index)?;
        Some(key)
    }
    /// The position of a mounted item.
    fn mounted_index(&self, key: &str) -> Option<usize> {
        let (index, _) = self.mounted.iter().find(|(_, mounted)| mounted == key)?;
        Some(*index)
    }

    // The keys a drag of the item at `index` carries: the selection when the
    // item belongs to it, in list order, and otherwise the item alone.
    pub(crate) fn dragged_keys(&self, index: usize) -> Vec<String> {
        let Some(items) = &self.snapshot else {
            return Vec::new();
        };
        let Some(key) = items.key(index) else {
            return Vec::new();
        };
        if self.selected.len() > 1 && self.selected.contains(&key) {
            let mut keys: Vec<_> = self
                .selected
                .iter()
                .filter_map(|key| items.index_of(key).map(|index| (index, key.clone())))
                .collect();
            keys.sort_by_key(|(index, _)| *index);
            keys.into_iter().map(|(_, key)| key).collect()
        } else {
            vec![key]
        }
    }

    /// The direction the items follow each other in: along the list in one
    /// lane, across it in a grid.
    fn item_direction(&self) -> Axis {
        if self.axis().lanes() == 1 {
            self.direction
        } else {
            self.direction.other()
        }
    }

    // The item boundary nearest a local point: `n` is before item `n`, and the
    // count is after the last item.
    fn boundary_at(&self, point: Point) -> usize {
        let count = self.axis().count();
        if count == 0 {
            return 0;
        }
        let along = self.direction.coordinate(point);
        let position = (f64::from(along) + self.offset.get()).max(0.0);
        if position >= self.axis().extent() {
            return count;
        }
        let Some(index) = self.item_at(point) else {
            return count;
        };
        let Ok(slot) = self.slot(index) else {
            return index;
        };
        let direction = self.item_direction();
        let (start, extent) = direction.span(slot);
        index + usize::from(direction.coordinate(point) >= start + extent / 2.0)
    }

    // The pointer as an owner's placement sees it: the item under it, clamped
    // into the list, and how far along that item it is.
    fn drop_point(&self, point: Point) -> ListDropPoint {
        let (along, across) = self.direction.order(point.x(), point.y());
        let count = self.axis().count();
        let viewport = self.viewport.get();
        let past_end = f64::from(along) + self.offset.get() >= self.axis().extent();
        let clamped = |value: f32, extent: f32| value.clamp(0.0, (extent - 0.5).max(0.0));
        let inside = Point::new(
            clamped(point.x(), viewport.width()),
            clamped(point.y(), viewport.height()),
        );
        let index = if count == 0 {
            None
        } else if past_end {
            Some(count - 1)
        } else {
            inside.ok().and_then(|inside| self.item_at(inside))
        };
        let fraction = match index {
            Some(_) if past_end => 1.0,
            Some(index) => self.slot(index).map_or(0.5, |slot| {
                let (start, extent) = self.direction.span(slot);
                if extent > 0.0 {
                    ((along - start) / extent).clamp(0.0, 1.0)
                } else {
                    0.5
                }
            }),
            None => 0.0,
        };
        ListDropPoint {
            index,
            key: index.and_then(|index| self.key_at(index)),
            fraction,
            across,
        }
    }

    // Where a drop at a local point goes: the owner's placement, or the item
    // boundary nearest it. `None` where the owner forbids a drop.
    fn placement_at(&self, keys: &[String], point: Point) -> Option<ListDropPlacement> {
        match &self.placer {
            Some(placer) => placer(keys, &self.drop_point(point)),
            None => {
                let boundary = self.boundary_at(point);
                Some(ListDropPlacement {
                    position: ListDropPosition::at(boundary, |index| self.key_at(index)),
                    mark: ListDropMark::Line {
                        boundary,
                        indent: 0.0,
                    },
                })
            }
        }
    }

    // The insertion line for a boundary, in the list's own coordinates.
    fn insertion_line(&self, boundary: usize, thickness: f32) -> Option<Rect> {
        let count = self.axis().count();
        let (index, trailing) = if boundary < count {
            (boundary, false)
        } else {
            (count.checked_sub(1)?, true)
        };
        // Across the lane in a single-lane list, along the item's leading or
        // trailing edge in a grid.
        let direction = self.item_direction();
        let slot = self.slot(index).ok()?;
        let (start, extent) = direction.span(slot);
        let at = if trailing { start + extent } else { start };
        let (across, length) = direction.other().span(slot);
        direction
            .rect((at - thickness / 2.0, across), (thickness, length))
            .ok()
    }

    // How fast a drag at `point` scrolls the list: negative towards the start.
    fn autoscroll_at(&self, point: Point) -> f32 {
        if !self.overflows() {
            return 0.0;
        }
        crate::shared::manipulation::edge_step(self.direction.coordinate(point), self.main())
    }

    fn set_row_hover(&mut self, cx: &mut EventContext, point: Option<Point>) {
        // Kept also while the rows do not answer, for when they do.
        if std::mem::replace(&mut self.hovered_point, point) != point && self.rows_answer() {
            cx.invalidate(Invalidation::Paint);
        }
    }

    fn end_drop_indication(&mut self, cx: &mut EventContext) {
        if self.mark.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
        self.drag_scroll.stop(cx);
    }

    // Moves the active item, or the selection containing it, one place.
    fn move_by_key(&mut self, cx: &mut EventContext, forward: bool) -> Result<bool, RuntimeError> {
        let Some(index) = self.active_index else {
            return Ok(false);
        };
        let keys = self.dragged_keys(index);
        let indices: Vec<_> = keys.iter().filter_map(|key| self.index_of(key)).collect();
        let position = match (indices.iter().min(), indices.iter().max()) {
            (Some(first), Some(last)) => {
                ListDropPosition::beside(*first, *last, forward, |index| self.key_at(index))
            }
            _ => None,
        };
        match position {
            Some(position) => self.reorder_keys(cx, &keys, position),
            None => Ok(false),
        }
    }

    // The viewport's extent along the list.
    fn main(&self) -> f32 {
        self.direction.along(self.viewport.get())
    }

    /// The list's rows and extents along its axis, for development
    /// validation's `UnboundedCollection`.
    fn extent_for_validation(&self) -> crate::CollectionExtent {
        crate::CollectionExtent {
            rows: self.axis().count(),
            content: self.axis().extent(),
            allocated: f64::from(self.main()),
            horizontal: self.direction == Axis::Horizontal,
        }
    }

    fn wanted(&self) -> (usize, usize) {
        self.window(self.overscan.saturating_add(self.search.get().extra))
    }

    fn window(&self, overscan: usize) -> (usize, usize) {
        let window = self.axis().window(self.offset.get(), self.main(), overscan);
        (window.start, window.end)
    }

    /// Notes whether the mounted range covers the lines in view, and returns
    /// the range to mount.
    ///
    /// Lines far shorter than their estimate bring only a few more into view
    /// each time some are measured. After a few misses the next ranges
    /// therefore grow by doubling, and shrink again once they cover the view.
    fn note_search(&self) -> (usize, usize) {
        let (start, end) = self.window(self.overscan);
        let search = if self.range.0 <= start && end <= self.range.1 {
            Search::default()
        } else {
            self.search.get().missed()
        };
        self.search.set(search);
        if search.extra == 0 {
            (start, end)
        } else {
            self.wanted()
        }
    }

    /// The items [`Self::report_items`] reports: one per row of the adopted
    /// source, each with the rectangle its row's record holds while the rows
    /// describe that source.
    fn reported_items(&self) -> Vec<crate::SemanticItem> {
        let Some(items) = &self.snapshot else {
            return Vec::new();
        };
        let placed = self.placed.borrow();
        (0..items.len())
            .map(|index| {
                let mut item = items
                    .semantic_item(index)
                    .unwrap_or_else(|| crate::SemanticItem::new(""));
                // Only the list knows where its rows are.
                let _ = item.take_local();
                let key = if self.rows_current {
                    items.key(index)
                } else {
                    None
                };
                match key.and_then(|key| placed.get(&key).copied()) {
                    Some(bounds) => item.local_bounds(bounds),
                    None => item,
                }
            })
            .collect()
    }

    // An item's slot in the list's own coordinates at the current offset.
    fn slot(&self, index: usize) -> Result<Rect, crate::GeometryError> {
        let cross = self.direction.across(self.viewport.get());
        // Both edges of a lane come from the same expression, so one lane's end is
        // exactly the next lane's start. Multiplying a rounded lane width instead
        // lets neighbors overlap by a fraction of a pixel. The width subtracts two
        // edges whose ratio is at most two, which floating point does exactly, so
        // `across + lane` reproduces the next edge bit for bit.
        let lanes = self.axis().lanes() as f32;
        let edge = |lane: usize| cross * lane as f32 / lanes;
        let across = edge(self.axis().lane(index));
        let lane = edge(self.axis().lane(index) + 1) - across;
        // Relative to the offset in `f64`, so the start is as small as the
        // viewport and exact in `f32` however far down the collection it is.
        let start = (self.axis().line_offset(index) - self.offset.get()) as f32;
        let extent = self.axis().line_extent(self.axis().line(index));
        self.direction.rect((start, across), (extent, lane))
    }

    // The item under a point in the list's own coordinates, if any.
    pub(crate) fn item_at(&self, point: Point) -> Option<usize> {
        let (along, across) = self.direction.order(point.x(), point.y());
        let cross = self.direction.across(self.viewport.get());
        if along < 0.0 || across < 0.0 || across >= cross || cross <= 0.0 {
            return None;
        }
        // Truncation is the intended floor of nonnegative quotients.
        let position = f64::from(along) + self.offset.get();
        if position >= self.axis().extent() {
            return None;
        }
        let line = self.axis().line_at(position);
        let lane = ((across / cross) * self.axis().lanes() as f32).floor() as usize;
        let index = line
            .checked_mul(self.axis().lanes())?
            .checked_add(lane.min(self.axis().lanes() - 1))?;
        (index < self.axis().count()).then_some(index)
    }

    /// How the list follows its end, without a controller not at all.
    fn follow(&self) -> ListFollow {
        self.scroll_state
            .as_ref()
            .map_or(ListFollow::Off, |state| state.follow.get())
    }
    fn following(&self) -> bool {
        self.follow() == ListFollow::Following
    }

    fn aim(&self, target: Placement) {
        let next = self.axis().reveal_aligned(
            target.index,
            self.offset.get(),
            self.main(),
            target.alignment,
        );
        self.apply_navigation(next, target.origin);
    }

    /// Has the next layout place the target of a jump again, and keep doing
    /// so while it measures new lines, if the jump was aimed with estimates.
    fn settle(&self, target: Placement) {
        if self.axis().is_estimated() {
            self.placement.set(Some(target));
        }
    }

    fn navigate(&self, next: f64, origin: ChangeOrigin) -> bool {
        // A newer navigation owns the offset even if the earlier target
        // still mounts and its receipt can complete successfully.
        if let Some(pending) = &self.revealing.0 {
            pending.alignment.set(None);
        }
        self.placement.set(None);
        self.active_awaited.set(false);
        self.apply_navigation(next, origin)
    }

    // Before the first layout the position is provisional until the viewport is known.
    fn apply_navigation(&self, next: f64, origin: ChangeOrigin) -> bool {
        let moved = self.offset.replace(next) != next;
        let Some(state) = &self.scroll_state else {
            return moved;
        };
        let old = state.follow.get();
        if old != ListFollow::Off {
            state.awaiting_viewport.set(self.main() == 0.);
            state
                .follow
                .set(if next == self.axis().maximum_offset(self.main()) {
                    ListFollow::Following
                } else {
                    ListFollow::Paused
                });
        }
        let changed = moved || state.follow.get() != old;
        if changed || state.origin.get().is_some() {
            state.origin.set(Some(origin));
        }
        changed
    }

    fn observe_layout(&self, count: usize) {
        let Some(state) = &self.scroll_state else {
            return;
        };
        // Focus or capture can release a retained row without any scrolling.
        if state.mounted.replace(Some(count)) != Some(count) && !state.count_pending.replace(true) {
            self.notices.borrow_mut().record(Notice::MountedCount);
        }
        let old = state.last.get();
        let origin = match (state.origin.take(), old) {
            (Some(origin), _) => origin,
            // Not delivered yet, so the change before this one still counts.
            (None, Some(last)) if state.pending.get() => last.origin,
            (None, _) => ChangeOrigin::Redescription,
        };
        let position = ListScroll {
            offset: self.offset.get(),
            maximum: self.axis().maximum_offset(self.main()),
            viewport: self.main(),
            follow: state.follow.get(),
            origin,
        };
        if old.is_some_and(|last| last.same_view(position)) {
            return;
        }
        state.last.set(Some(position));
        if !state.pending.replace(true) {
            self.notices.borrow_mut().record(Notice::Scroll);
        }
    }

    fn scroll(
        &self,
        cx: &mut EventContext,
        offset: f64,
        origin: ChangeOrigin,
    ) -> Result<bool, RuntimeError> {
        let next = self.axis().clamp_offset(offset, self.main());
        // A forward gesture can resume a paused view clamped to the end.
        // Backward gestures and zero deltas on a fitting list cannot.
        let resumes = offset > next && self.follow() == ListFollow::Paused;
        if next == self.offset.get() && !resumes {
            return Ok(false);
        }
        let changed = self.navigate(next, origin);
        if changed {
            cx.invalidate(Invalidation::Layout);
        }
        Ok(changed)
    }

    /// The scrollbar, while there is more than the viewport shows.
    fn bar(&self) -> Result<Option<((), ScrollbarGeometry)>, crate::GeometryError> {
        if !self.overflows() {
            return Ok(None);
        }
        let extents = self.bar_extents.get();
        let reserved = if self.crossing.as_ref().is_some_and(|crossing| crossing()) {
            extents.lane
        } else {
            0.0
        };
        let bar = scrollbar::geometry(
            extents,
            Rect::from_size(self.viewport.get()),
            self.direction,
            self.axis().extent(),
            self.offset.get(),
            reserved,
        )?;
        Ok(Some(((), bar)))
    }

    fn overflows(&self) -> bool {
        self.main() > 0.0 && self.axis().extent() > f64::from(self.main())
    }

    // Measures every mounted item at its lane's cross extent and records each
    // line as its tallest item, correcting the offset for lines above the view.
    fn measure_lines(&self, cx: &ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let cross = self.direction.across(size) / self.axis().lanes() as f32;
        let mut lines: std::collections::BTreeMap<usize, f32> = std::collections::BTreeMap::new();
        for child in 0..cx.len() {
            let key = cx.measurement().key(child)?;
            let Some(index) = self.mounted_index(key) else {
                continue;
            };
            let available = self.direction.constraints(None, Some(cross))?;
            let extent = self.direction.along(cx.measure(child, available)?);
            let line = self.axis().line(index);
            let tallest = lines.entry(line).or_insert(0.0);
            *tallest = tallest.max(extent);
        }
        let mut offset = self.offset.get();
        let mut axis = self.axis.borrow_mut();
        for (line, extent) in lines {
            // A row that measures to nothing keeps its estimate rather than
            // collapsing the line it is still expected to fill.
            if extent > 0.0 {
                offset = axis.measure_line(line, extent, offset)?;
            }
        }
        drop(axis);
        self.offset.set(offset);
        Ok(())
    }

    // Where keyboard navigation lands for a key, as an item index.
    fn destination(&self, code: KeyCode) -> Option<usize> {
        let count = self.axis().count();
        if count == 0 {
            return None;
        }
        let last = count - 1;
        let lanes = self.axis().lanes();
        let page = self
            .axis()
            .lines_per_page(self.main())
            .saturating_mul(lanes);
        let (forward, items) = match code {
            KeyCode::Home => return Some(0),
            KeyCode::End => return Some(last),
            KeyCode::PageDown => (true, page),
            KeyCode::PageUp => (false, page),
            code => match self.direction.arrow(code) {
                Some(forward) => (forward, lanes),
                None if lanes > 1 => (self.direction.other().arrow(code)?, 1),
                None => return None,
            },
        };
        Some(match (self.active_index, forward) {
            // With nothing active yet, forward keys start at the first item and
            // backward keys at the last, so the first press lands on an item.
            (None, true) => 0,
            (None, false) => last,
            (Some(current), true) => current.saturating_add(items).min(last),
            (Some(current), false) => current.min(last).saturating_sub(items),
        })
    }

    /// Extends the range to the pointer at `point`, and scrolls while it rests
    /// near an edge.
    fn drag_range(&mut self, cx: &mut EventContext, point: Point) -> Result<(), RuntimeError> {
        if let Some(range) = &self.ranges {
            let step = (self.autoscroll_at(point), range.across_step(point.x()));
            self.drag_scroll.aim(cx, step)?;
        }
        self.extend_range(point)
    }
    /// Extends the range to the item nearest `point`.
    fn extend_range(&mut self, point: Point) -> Result<(), RuntimeError> {
        let size = self.viewport.get();
        let Some(range) = &self.ranges else {
            return Ok(());
        };
        if size.width() <= 0. || size.height() <= 0. {
            return Ok(());
        }
        let x = point.x().clamp(0., size.width().next_down());
        let y = point.y().clamp(0., size.height().next_down());
        let Some(index) = self
            .item_at(Point::new(x, y)?)
            .or_else(|| self.axis().count().checked_sub(1))
        else {
            return Ok(());
        };
        if range.select(index, Some(x), true)? && self.active_index != Some(index) {
            self.apply(
                index,
                Gesture::Move {
                    extend: false,
                    keep: true,
                },
            )?;
        }
        Ok(())
    }

    fn end_range_drag(&mut self, cx: &EventContext) {
        if self.range_drag.take().is_some() {
            cx.release_pointer();
            self.drag_scroll.stop(cx);
        }
    }

    /// Applies the user's selection gesture to an item, which becomes the
    /// active one. `false` without a selection.
    fn apply(&mut self, index: usize, gesture: Gesture) -> Result<bool, RuntimeError> {
        let (Some(selection), Some(items)) = (&self.selection, &self.snapshot) else {
            return Ok(false);
        };
        selection.with_origin(ChangeOrigin::User, || {
            selection.apply(&**items, index, gesture)
        })?;
        self.active_index = Some(index);
        Ok(true)
    }

    // Applies a selection gesture to an item and scrolls it into view.
    fn choose(
        &mut self,
        cx: &mut EventContext,
        index: usize,
        gesture: Gesture,
    ) -> Result<(), RuntimeError> {
        if self.apply(index, gesture)? {
            let offset = self.axis().reveal(index, self.offset.get(), self.main());
            if self.scroll(cx, offset, ChangeOrigin::User)? {
                self.settle(Placement::nearest(index, ChangeOrigin::User));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
