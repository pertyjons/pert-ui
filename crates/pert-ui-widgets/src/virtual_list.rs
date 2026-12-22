//! A list or grid that mounts only the items near its viewport.

use std::{
    cell::{Cell, Ref, RefCell},
    rc::Rc,
};

use crate::{
    ArrangeContext, ColorRole, Component, ComponentDetails, Constraints, DragEvent, DragOutcome,
    DragPayload, DragPhase, DragPreview, DragRole, DrawError, DropOperation, DropOperations,
    DropResponse, Element, EventContext, InputOutcome, InspectValue, Invalidation, KeyCode,
    KeyEvent, KeyTransition, KeyboardState, Label, LayoutError, Length, ListDragItems, ListDrop,
    ListDropPosition, ListRevealReceipt, ListRevealStatus, ListSelection, MeasureContext,
    MetricRole, Orientation, Painter, Permission, Point, PointerButton, PointerEvent, PointerKind,
    ReadSignal, Rect, RowItem, RuntimeError, SemanticAction, SemanticRole, SemanticValue,
    Semantics, Shape, Signal, Size, UpdateContext, VirtualAxis, list_selection::Gesture, scrollbar,
};
use crate::{ChangeOrigin, RevealAlignment};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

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
    pointer: Option<Point>,
    scheduled: bool,
}

/// The rows a [`VirtualList`] can show, addressed by position and by stable key.
///
/// For a small collection, [`DataSource::list_rows`](crate::DataSource::list_rows) builds a source directly.
/// The list reads a [`ListSource`] from a binding and asks it for the
/// count, the key at a position and the row at a position; it never iterates
/// every row, except to inspect a list that
/// [reports its rows as items](VirtualList::report_items), which asks
/// [`Self::semantic_item`] and [`Self::key`] once for every row of the source
/// each time the list is inspected, content search included. Keys are the row
/// identity: a row that keeps its key across a
/// change of the binding keeps its retained component, state and focus, a row
/// whose key disappears is unmounted, and two rows must never share a key.
/// The list keys the row `build` returns with `key(index)`, through
/// [`RowItem::into_element`], so a row is built without a key.
///
/// Implementations are UI-local and read-only during an update; replacing the
/// bound `Rc` is how content changes, and it invalidates only the rows whose
/// keys or positions changed. A list scrolled away from the start keeps the
/// row at the top of its viewport in place by key across a replacement, when
/// the new source still has it. Implement `index_of` in better than linear time
/// when a host reveals rows by key in large collections.
///
/// An implementation is `'static`, as [`ListSource::new`] requires: it owns its
/// rows or shares them through an `Rc`, never borrowing from a local or a
/// component (see [`Component::content_rows`]).
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be used as list rows",
    label = "`{Self}` does not implement `ListItems`",
    note = "replace `ListSource::new(...)` with `DataSource::new(items).list_rows(key, build)` for a small collection or implement `ListItems` (`len`, `key`, `build`) for a custom source",
    note = "`ListSource::new` takes the implementation itself, not an `Rc` of it"
)]
pub trait ListItems {
    /// Number of rows.
    fn len(&self) -> usize;
    /// Whether there are no rows.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Stable key of the row at `index`, or `None` past the end.
    fn key(&self, index: usize) -> Option<String>;
    /// The row at `index`, or `None` past the end. The list keys it with
    /// `key(index)`; its own key is replaced.
    ///
    /// The list calls it for every mounted row, not only for a row that
    /// mounts, each time it describes its rows: when the source is replaced,
    /// and whenever the mounted rows or their positions change, as a scroll or
    /// a resize that mounts or unmounts another row does. A row that stays
    /// mounted receives the new description on its retained components.
    /// `build` gets no state owner, so a control in the row shows the
    /// record's value in one of four ways:
    ///
    /// - **Described.** A display control takes the record's value itself:
    ///   [`ProgressBar::new(record.status)`](crate::ProgressBar::new),
    ///   [`Spinner::new`](crate::Spinner::new),
    ///   [`ColorSwatch::new`](crate::ColorSwatch::new),
    ///   [`Image::new`](crate::Image::new), text through
    ///   [`Label::new`](crate::Label::new) or
    ///   [`InlineReadout::new`](crate::InlineReadout::new), and a status
    ///   through [`Field::status`](crate::Field::status). It binds and writes
    ///   nothing, so after the source is replaced the new description shows
    ///   the changed record after the next flush.
    /// - **Controlled.** [`Checkbox::controlled`](crate::Checkbox::controlled),
    ///   [`Toggle::controlled`](crate::Toggle::controlled),
    ///   [`InlineToggle::controlled`](crate::InlineToggle::controlled) and
    ///   [`InlineText::controlled`](crate::InlineText::controlled) take the
    ///   record's value itself and propose each user change to their
    ///   callback, which writes it to the application's records. They bind
    ///   nothing, so describing the row again with the same value keeps an
    ///   open draft and a pending press, and the changed record shows after
    ///   the next flush. Use this form for these controls.
    /// - **Per row.** For an editing control without a controlled form, create the
    ///   binding here with [`Signal::sibling`] from a
    ///   signal the source holds, and write changes back to the application's
    ///   records from the control's callback. Creating a signal is not a write,
    ///   so it is allowed here. Every description gives every mounted row a
    ///   new binding, which suits a control without a draft. A text editor
    ///   ends its open draft when its binding changes, so with this form a
    ///   change to any record, or a scroll that mounts another row, discards
    ///   what the user is typing.
    /// - **Retained.** For an editing control without a controlled form,
    ///   return a row component that creates its binding once,
    ///   in its first update, and requests the control as its child with
    ///   [`UpdateContext::request_children`]. It keeps the record's value from
    ///   each new description in [`Component::reconcile`] and, after a
    ///   [`Notifier`](crate::Notifier) request, writes it to its binding in
    ///   [`Component::deliver_notifications`], since neither an update nor a
    ///   reconciliation may write. The binding changes only with the record,
    ///   so a draft survives scrolling and changes to other rows.
    fn build(&self, index: usize) -> Option<RowItem>;
    /// Position of the row with `key`, or `None` when no row has it. The default
    /// scans every position.
    fn index_of(&self, key: &str) -> Option<usize> {
        (0..self.len()).find(|&index| self.key(index).as_deref() == Some(key))
    }
    /// Searchable text of the row at `index`, or `None` when the row offers
    /// none. The default offers none, so content search finds such a row only
    /// while it is mounted, through its widgets' semantics, unless its list
    /// [reports its rows as items](VirtualList::report_items): content search
    /// then also finds the row's [`Self::semantic_item`] name, mounted or not,
    /// as a [`ContentField::Item`](crate::ContentField::Item) hit on the list.
    ///
    /// [Content search](crate::Runtime::content_search) asks for it for rows
    /// that are not mounted, and filters can share it: it must be
    /// deterministic, free of side effects and I/O, and answered from data the
    /// source already holds. Its cost is the source's, once per row a search
    /// examines.
    ///
    /// A source that offers both this text and semantic items gives a row
    /// that is not mounted two hits when both texts match: the list's
    /// [`ContentField::Item`](crate::ContentField::Item) hit, which targets
    /// the list, and the [`ContentField::Row`](crate::ContentField::Row) hit,
    /// which targets the row by key. Search keeps both, since they are
    /// distinct reports with different targets.
    fn text(&self, index: usize) -> Option<String> {
        let _ = index;
        None
    }
    /// The [`SemanticItem`](crate::SemanticItem) describing the row at
    /// `index`, for a list that
    /// [reports its rows as items](VirtualList::report_items); `None` by
    /// default.
    ///
    /// The list asks for it for every row of the source it adopted, in index
    /// order, each time it is inspected, and gives each item the rectangle of
    /// its row ([`SemanticItem::local_bounds`](crate::SemanticItem::local_bounds))
    /// where it has one: a rectangle the item carries is replaced. A list
    /// without the opt-in never calls it. `None` for a row below
    /// [`Self::len`] reports an unnamed item without state or actions, so an
    /// item's index always equals its row's position.
    ///
    /// It runs during inspection, so it may read only data the source holds
    /// as plain values, and plain cells its owner writes in its own update,
    /// which inspection never overlaps. It must not read signals or bindings,
    /// build rows, filter, rank, measure, reveal, write or publish signals,
    /// schedule work, poll or perform I/O. Membership, order, keys and what
    /// the source itself holds are as of the source the list adopted; state
    /// an owner retains for it, such as a highlight or a permission, is as of
    /// the owner's last successful update, so between a signal write and the
    /// next flush the items show the previous state, as the rows do.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    ///
    /// struct Fruit;
    /// impl ListItems for Fruit {
    ///     fn len(&self) -> usize { 3 }
    ///     fn key(&self, index: usize) -> Option<String> {
    ///         ["apple", "pear", "plum"].get(index).map(|key| (*key).to_owned())
    ///     }
    ///     fn build(&self, index: usize) -> Option<RowItem> {
    ///         Some(Label::new(self.key(index)?).into())
    ///     }
    ///     fn semantic_item(&self, index: usize) -> Option<SemanticItem> {
    ///         Some(SemanticItem::new(self.key(index)?).action(SemanticAction::Activate))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(200.0, 200.0, 1.0)?)?;
    /// let items = ui.signal(ListSource::new(Fruit));
    /// let list = ui.mount_tree(
    ///     VirtualList::new(&items, 24.0)?.report_items(SemanticRole::ListBox).key("fruit"),
    /// )?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// let semantics = driver.semantics(&list)?;
    /// assert_eq!(semantics.role, SemanticRole::ListBox);
    /// assert_eq!(semantics.items[1].name.as_deref(), Some("pear"));
    /// let [_, y, _, height] = semantics.items[1].bounds.ok_or("laid out")?;
    /// assert_eq!((y, height), (24.0, 24.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn semantic_item(&self, index: usize) -> Option<crate::SemanticItem> {
        let _ = index;
        None
    }
}

/// A shared, replaceable set of rows for a [`VirtualList`], bound through a signal.
///
/// Two sources are equal when they share the same allocation, so writing the
/// same source back to a signal changes nothing, and wrapping a new
/// implementation is what tells the list its content changed. The source is
/// UI-local and shared by reference; a host keeps its own data model and
/// uses [`DataSource::list_rows`](crate::DataSource::list_rows) or implements [`ListItems`] over it.
#[derive(Clone)]
pub struct ListSource(Rc<dyn ListItems>);

impl ListSource {
    /// Wraps a row set.
    pub fn new(items: impl ListItems + 'static) -> Self {
        Self(Rc::new(items))
    }
    // For an owner that also keeps the rows it published, such as a tree.
    pub(crate) fn from_shared(items: Rc<dyn ListItems>) -> Self {
        Self(items)
    }
}

impl PartialEq for ListSource {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for ListSource {
    type Target = dyn ListItems;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}

/// The row at `index` keyed with the source's key for it, as the list mounts
/// it, or `None` when the source has no such row.
fn keyed_row(items: &ListSource, index: usize) -> Option<Element> {
    let key = items.key(index)?;
    Some(items.build(index)?.into_element(key))
}

impl core::fmt::Debug for ListSource {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ListSource")
            .field("len", &self.len())
            .finish()
    }
}

/// How a virtualized collection reacts to a change in its displayed extent.
/// See [`ListController::set_follow_end`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListFollow {
    /// Preserve the ordinary top or leading row anchor. The default.
    #[default]
    Off,
    /// Keep the trailing edge in view, even across a resize or source replacement.
    Following,
    /// Navigation moved away from the end. Keep the ordinary anchor until
    /// navigation returns to the end or the application resumes following.
    Paused,
}

/// The settled scrolling axis of a list, grid, table body or tree.
/// Distances are logical pixels, with double precision for long lists.
/// Estimated lists include estimates for unmeasured lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListScroll {
    /// Distance from the leading edge, zero at the top or left.
    pub offset: f64,
    /// Largest available offset, zero if all rows fit.
    pub maximum: f64,
    /// Allocated length along the scrolling axis.
    pub viewport: f32,
    /// Whether this viewport follows its displayed end.
    pub follow: ListFollow,
    /// Cause of the last change. User scrolling includes thumb and keyboard
    /// movement. Reveals use `Reveal`, controller requests use `Application`,
    /// selection navigation follows its selection origin, and layout or data
    /// changes use `Redescription`.
    pub origin: ChangeOrigin,
}
impl ListScroll {
    fn same_view(self, other: Self) -> bool {
        Self {
            origin: other.origin,
            ..self
        } == other
    }

    /// Whether the viewport reaches the end, including an empty or fitting list.
    /// This describes geometry independently of [`Self::follow`].
    #[must_use]
    pub fn at_end(self) -> bool {
        self.offset == self.maximum
    }
}

enum Notice {
    Selection(Option<crate::ListSelectionChange>),
    Scroll,
    MountedCount,
}

#[derive(Default)]
struct ScrollState {
    seen: Option<u64>,
    awaiting_viewport: Cell<bool>,
    follow: Cell<ListFollow>,
    origin: Cell<Option<ChangeOrigin>>,
    last: Cell<Option<ListScroll>>,
    mounted: Cell<Option<usize>>,
    count_pending: Cell<bool>,
    pending: Cell<bool>,
}

/// Navigates and marks [`VirtualList`] items by key and observes or follows scrolling.
///
/// Created with [`Self::new`] and handed to the list with
/// [`VirtualList::controller`]. A reveal is a request: the list resolves the key
/// through [`ListItems::index_of`] at its next update, scrolls so the row is
/// inside the viewport, and mounts it. A list serves only requests made after
/// it was given the controller. A controller supports one mounted list at a
/// time, including while hidden; clones address that same list, not a group of
/// lists. It may outlive
/// that list and later be attached to another. Requests are UI-local signals, so they may be issued from event
/// handlers and application code, never from a component's `update`.
///
/// Each request returns a [`ListRevealReceipt`] that reports whether the row was
/// found and, once it is mounted, its [`WidgetId`](crate::WidgetId), so a jump
/// can go on to [`Runtime::reveal_and_focus`](crate::Runtime::reveal_and_focus)
/// the row. A row's widget does not exist until the list mounts it, which is
/// why collections keep this keyed request instead of taking a `WidgetId`.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
/// use pert_ui::{ListController, ListItems, ListRevealStatus, ListSource, VirtualList};
/// use std::time::Duration;
///
/// struct Rows;
/// impl ListItems for Rows {
///     fn len(&self) -> usize { 1000 }
///     fn key(&self, index: usize) -> Option<String> { Some(format!("row-{index}")) }
///     fn build(&self, index: usize) -> Option<RowItem> {
///         Some(Label::new(format!("Row {index}")).into())
///     }
///     fn index_of(&self, key: &str) -> Option<usize> {
///         key.strip_prefix("row-")?.parse().ok().filter(|index| *index < 1000)
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
/// let controller = ListController::new(&ui);
/// let items = ui.signal(ListSource::new(Rows));
/// ui.mount_tree(Element::new(
///     "list",
///     VirtualList::new(items.read_only(), 20.0)?.controller(controller.clone()),
/// ))?;
/// ui.flush(Duration::ZERO)?;
///
/// let mounted = controller.mounted_count().get()?.expect("list laid out");
/// assert!(mounted > 0 && mounted < 1000);
/// let receipt = controller.reveal_aligned("row-900", RevealAlignment::Center)?;
/// ui.flush(Duration::ZERO)?;
/// let ListRevealStatus::Mounted(row) = receipt.status() else { panic!("row not mounted") };
/// assert_eq!(ui.key(&row)?, "row-900");
/// assert_eq!(ui.bounds(&row)?.unwrap().center().y(), 100.0);
///
/// let missing = controller.reveal("row-5000")?;
/// ui.flush(Duration::ZERO)?;
/// assert_eq!(missing.status(), ListRevealStatus::NotFound);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone)]
pub struct ListController {
    reveal: Signal<Option<RevealRequest>>,
    follow: Signal<(u64, bool)>,
    position: Signal<Option<ListScroll>>,
    mounted: Signal<Option<usize>>,
    markers: Signal<Rc<HashMap<String, ColorRole>>>,
}

/// Shows no pending request; a reveal reports through its receipt.
impl std::fmt::Debug for ListController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListController").finish_non_exhaustive()
    }
}

/// One keyed reveal request with the receipt it completes.
#[derive(Clone)]
struct RevealRequest {
    serial: u64,
    key: String,
    alignment: RevealAlignment,
    receipt: ListRevealReceipt,
    /// Whether a list over the controller has taken the request.
    claimed: Rc<Cell<bool>>,
}
impl PartialEq for RevealRequest {
    fn eq(&self, other: &Self) -> bool {
        self.serial == other.serial && self.key == other.key && self.alignment == other.alignment
    }
}

impl ListController {
    /// Creates a controller belonging to `ui`.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    #[must_use]
    pub fn new(ui: &impl crate::StateOwner) -> Self {
        Self {
            reveal: ui.signal(None),
            follow: ui.signal((0, false)),
            position: ui.signal(None),
            mounted: ui.signal(None),
            markers: ui.signal(Rc::default()),
        }
    }

    /// Replaces the row markers with theme colors keyed by stable item identity.
    /// The last color for a repeated key wins. Pass an empty array to clear.
    /// The controller retains markers for absent keys across filtering,
    /// sorting and remounts until replaced. Initially there are none.
    ///
    /// Each visible match gets a narrow stripe at its left edge (top edge
    /// on a horizontal axis), over selection but behind the row's content.
    /// Leave space at that edge for the stripe (twice [`MetricRole::FocusWidth`])
    /// because opaque content can cover it. Markers do not change selection,
    /// focus, layout, scrolling, hit testing or semantics.
    /// Give meaningful status a text equivalent in the row. Replacing the set
    /// takes time proportional to the old and new sets. Painting looks up
    /// mounted keys only and never requests rows for markers.
    ///
    /// Call on the UI thread from application code or an event handler.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{ColorRole, DataSource, Element, Label, ListController, Runtime, Viewport, VirtualList};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(240., 80., 1.)?)?;
    /// let rows = DataSource::new([1, 2]).list_rows(
    ///     |id| id.to_string(), |id| Label::new(id.to_string()));
    /// let controller = ListController::new(&ui);
    /// controller.set_row_markers([("2".into(), ColorRole::Primary)])?;
    /// ui.mount_tree(Element::new("list", VirtualList::new(ui.signal(rows).read_only(), 40.)?
    ///     .controller(controller.clone())))?;
    /// ui.flush(ui.now())?;
    /// controller.set_row_markers([])?;
    /// ui.flush(ui.now())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Propagates [`Signal::set_changed`] failures including shutdown, a borrow
    /// conflict or a write outside a permitted phase.
    pub fn set_row_markers(
        &self,
        markers: impl IntoIterator<Item = (String, ColorRole)>,
    ) -> Result<(), RuntimeError> {
        let mut by_key = HashMap::new();
        for (key, role) in markers {
            by_key.insert(key, role);
        }
        self.markers.set_changed(Rc::new(by_key))?;
        Ok(())
    }

    /// Observes the most recent settled position on the UI thread, initially
    /// `None`. Changes publish after layout, including changes to the range,
    /// viewport or follow state without motion. Intermediate layouts coalesce.
    /// While hidden or unmounted the binding retains its last report. Reusing
    /// the controller replaces that report on the next list's first layout.
    /// As with [`Self::reveal`], attach to only one list at a time.
    #[must_use]
    pub fn scroll_position(&self) -> ReadSignal<Option<ListScroll>> {
        self.position.read_only()
    }

    /// Observes the number of row children after successful layout, including
    /// overscan and rows retained for focus, capture or [`VirtualList::keep_mounted`].
    /// Each row counts once, including in a multi-lane list. Initially `None`,
    /// an empty list reports `Some(0)`. Changes coalesce until notification
    /// delivery on the UI thread, independently of scroll position.
    /// Like [`Self::scroll_position`], this retains its last report while hidden
    /// or detached. Attach the controller to only one list at a time.
    #[must_use]
    pub fn mounted_count(&self) -> ReadSignal<Option<usize>> {
        self.mounted.read_only()
    }

    /// Starts or resumes following the displayed end, or stops without moving.
    /// Off by default. Every `true` requests the end again, even when paused.
    /// The latest request before update wins. The setting survives remounting,
    /// while a pause belongs to the mounted viewport.
    ///
    /// Following tracks the last displayed line across sorting, filtering,
    /// appends and measurement changes. It never writes selection or focus.
    /// Scrolling or navigating away pauses it. Navigating back to the end
    /// resumes it. A layout clamp alone never resumes a pause. A keyed reveal
    /// in the same update takes priority. A later follow request supersedes a
    /// pending reveal, as does following past its mounted range. Resuming
    /// also discards any alignment left unapplied by a failed layout without
    /// changing an already completed receipt. A horizontal list follows the
    /// right edge.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{DataSource, Element, Label, ListController, Runtime, Viewport, VirtualList};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(240., 80., 1.)?)?;
    /// let rows = |count| DataSource::new((0..count).collect::<Vec<usize>>())
    ///     .list_rows(|id| id.to_string(), |id| Label::new(id.to_string()));
    /// let data = ui.signal(rows(20));
    /// let controller = ListController::new(&ui);
    /// controller.set_follow_end(true)?;
    /// ui.mount_tree(Element::new("log", VirtualList::new(&data, 40.)?
    ///     .controller(controller.clone())))?;
    /// ui.flush(ui.now())?;
    /// data.set(rows(21))?;
    /// ui.flush(ui.now())?;
    /// let position = controller.scroll_position().get()?.unwrap();
    /// assert!(position.at_end());
    /// assert_eq!(position.offset, 760.);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Propagates [`Signal::update`] failures, including shutdown, a borrow
    /// conflict or a write outside an allowed application or event phase.
    pub fn set_follow_end(&self, enabled: bool) -> Result<(), RuntimeError> {
        self.follow.update(|(serial, on)| {
            *serial = serial.wrapping_add(1);
            *on = enabled;
        })
    }

    /// Asks the list to scroll to and mount the row with `key`, and returns a
    /// receipt for the outcome.
    ///
    /// The receipt becomes [`ListRevealStatus::NotFound`] at the list's next
    /// update for an unknown key, and [`ListRevealStatus::Mounted`] once the
    /// row is mounted, usually within the same flush. A newer request on this
    /// controller supersedes an earlier one that has not completed. A pending
    /// request is also superseded if navigation displaces its target from the
    /// mounted range before it can complete.
    ///
    /// # Errors
    /// The errors of [`Signal::set`](crate::Signal::set): `Closed` after the
    /// runtime shut down; `WriteDuringUpdate`, `WriteDuringLayout`,
    /// `WriteDuringPaint`, `WriteDuringInspection` or `WriteDuringDelivery`
    /// from inside that phase; or `BorrowConflict`.
    pub fn reveal(&self, key: impl Into<String>) -> Result<ListRevealReceipt, RuntimeError> {
        self.reveal_aligned(key, RevealAlignment::Nearest)
    }

    /// Scrolls to the line containing `key` using the requested alignment.
    /// Explicit alignment moves even a visible line, within scroll limits.
    /// Grids align the whole line and horizontal lists align along the x axis.
    /// Estimated lists keep aligning while newly mounted lines are measured.
    /// Later navigation cancels outstanding alignment even when the row
    /// stays in the mounted range and the receipt reports a successful mount.
    /// The request is one-shot. It leaves focus and selection unchanged and
    /// follows the same receipt and supersession rules as [`Self::reveal`].
    ///
    /// # Errors
    /// Propagates the same signal access errors as [`Self::reveal`].
    pub fn reveal_aligned(
        &self,
        key: impl Into<String>,
        alignment: RevealAlignment,
    ) -> Result<ListRevealReceipt, RuntimeError> {
        let previous = self.reveal.get()?;
        let serial = previous
            .as_ref()
            .map_or(1, |request| request.serial.wrapping_add(1));
        let receipt = ListRevealReceipt::new_for(&self.reveal);
        self.reveal.set(Some(RevealRequest {
            serial,
            key: key.into(),
            alignment,
            receipt: receipt.clone(),
            claimed: Rc::default(),
        }))?;
        if let Some(previous) = previous {
            previous.receipt.finish(ListRevealStatus::Superseded);
        }
        Ok(receipt)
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
/// and it honors the [`Component::reveal`] contract, so `Runtime::focus` and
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
/// [`ListItems::build`].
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
/// active item into view and mounts it. In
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
/// A selected one shows focus by its fill, to which
/// [`SelectionMode::Multiple`](crate::SelectionMode::Multiple) adds one
/// [`ColorRole::OnSelection`] band of [`MetricRole::FocusWidth`], since
/// several rows can share the fill. An interactive row uses SurfaceHover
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
    horizontal: bool,
    overscan: usize,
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
    /// Changes recorded for [`Self::on_selection_change`] and not yet
    /// delivered, one per requested delivery. A removed callback empties the
    /// slots but keeps them, so the requests already made stay matched.
    notices: RefCell<VecDeque<Notice>>,
    scroll_state: Option<ScrollState>,
    notifier: Option<crate::Notifier>,
    outline: bool,
    /// Whether an owner's scrollbar crosses this list's at the far end, so
    /// the thumb stops a lane short of the corner.
    crossing: Option<Rc<dyn Fn() -> bool>>,
    /// Whether interactive content inside items takes part in Tab traversal.
    item_stops: bool,
    /// The key of an item kept mounted outside the range ([`Self::keep_mounted`]).
    keep: Option<ReadSignal<Option<String>>>,
    on_text: Option<OnText>,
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
    // Recompute explicit placement once layout knows the viewport and line size.
    placement: Cell<Option<(usize, RevealAlignment)>>,
    /// Layout gave the rows another height since the last update.
    extent_changed: Cell<bool>,
    drag: Option<crate::ScrollbarGrab>,
    focused: bool,
    active: Option<String>,
    active_index: Option<usize>,
    /// The selection's keys, shared with it: an update reads them without
    /// copying, and only mounted keys are looked up when painting.
    selected: Rc<BTreeSet<String>>,
    markers: Option<Rc<HashMap<String, ColorRole>>>,
    reorder: Option<Reorder>,
    reorder_permission: Permission,
    /// Whether the permission allowed reordering at the last update while
    /// the list had a reorder callback.
    reorder_allowed: bool,
    reordering: bool,
    drag_operations: DropOperations,
    /// A primary press on an item that may still become a drag.
    armed: Option<Armed>,
    /// How a drop over the list is shown: the insertion line or the item it
    /// would go into.
    mark: Option<ListDropMark>,
    /// An owner's rule for where a drop goes, in place of item boundaries.
    placer: Option<Placer>,
    /// Logical pixels scrolled on each tick while a drag rests near an edge.
    autoscroll: f32,
    /// The pointer rests over the scrollbar, presented as draggable.
    bar_hover: bool,
    /// Local pointer position, so scrolling changes which row is highlighted
    /// even when the pointer does not move.
    hovered_point: Option<Point>,
}
description_debug!(VirtualList);

pub(crate) type RowHandler = Box<dyn FnMut(&mut EventContext, &str) -> Result<(), RuntimeError>>;
type OnText = Box<dyn FnMut(&mut EventContext, &str) -> Result<(), RuntimeError>>;
type OnSelection =
    Box<dyn FnMut(&mut EventContext, &crate::ListSelectionChange) -> Result<(), RuntimeError>>;
type Reorder = Box<dyn FnMut(&mut EventContext, &ListDrop<'_>) -> Result<bool, RuntimeError>>;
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

/// The pointer over a [reorderable](VirtualList::reorderable) list during a
/// drag, as a [placement rule](VirtualList::placement) sees it.
///
/// It names the item under the pointer twice: by its position in the rows the
/// list shows, which is where a mark is drawn, and by its key. The
/// application's model may have changed since those rows were built, so a rule
/// resolves the key against its own model to decide the position and marks by
/// the shown position.
#[derive(Clone, Debug, PartialEq)]
pub struct ListDropPoint {
    index: Option<usize>,
    key: Option<String>,
    fraction: f32,
    across: f32,
}

impl ListDropPoint {
    /// The shown position of the item under the pointer, clamped into the
    /// list: the last item past the end, and `None` only in an empty list.
    #[must_use]
    pub const fn index(&self) -> Option<usize> {
        self.index
    }
    /// The key of that item in the rows the list shows; `None` in an empty
    /// list.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }
    /// How far along that item the pointer is, along the scrolling axis: from
    /// 0 at its start to 1 at its end, and 1 past the last item.
    #[must_use]
    pub const fn fraction(&self) -> f32 {
        self.fraction
    }
    /// The pointer's position across the scrolling axis, in the list's local
    /// logical pixels: x in a vertical list, y in a horizontal one. It may lie
    /// outside the list while a drag rests beside it.
    #[must_use]
    pub const fn across(&self) -> f32 {
        self.across
    }
}

/// Where a drop goes and how the list shows it, as a
/// [placement rule](VirtualList::placement) answers.
#[derive(Clone, Debug, PartialEq)]
pub struct ListDropPlacement {
    position: ListDropPosition,
    mark: ListDropMark,
}

impl ListDropPlacement {
    /// A drop at `position`, shown with `mark`.
    #[must_use]
    pub const fn new(position: ListDropPosition, mark: ListDropMark) -> Self {
        Self { position, mark }
    }
    /// Where the drop goes; the reorder callback receives it in its
    /// [`ListDrop`].
    #[must_use]
    pub const fn position(&self) -> &ListDropPosition {
        &self.position
    }
    /// How the list shows it.
    #[must_use]
    pub const fn mark(&self) -> ListDropMark {
        self.mark
    }
}

/// The indication a list draws for a drop over it, by shown position.
///
/// Positions are the rows the list shows, as [`ListDropPoint::index`] reports
/// them. A boundary past the last item draws at the list's end, and an item
/// outside the viewport draws nothing visible, so a stale mark cannot fail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListDropMark {
    /// A Primary insertion line at an item boundary.
    Line {
        /// The boundary before the item at this position; the item count is
        /// the boundary after the last item.
        boundary: usize,
        /// Logical pixels the line starts into the lane, for nesting such as
        /// a tree's levels. Only a single-lane vertical list indents; zero,
        /// negative and NaN draw the full lane, and the indent never exceeds
        /// it.
        indent: f32,
    },
    /// The item at this position is outlined: the drop goes into it.
    Into(usize),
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

/// The height of a collection's rows: a fixed number of logical pixels, or
/// a theme measurement the rows follow.
///
/// A plain number converts to [`Self::Fixed`] and a [`MetricRole`] to
/// [`Self::Metric`], so `VirtualList::new(items, 24.0)` keeps rows 24 pixels
/// tall in every density, while
/// `VirtualList::new(items, MetricRole::ControlHeight)` makes them as tall
/// as a control and lets them follow a density change. Rows that hold
/// controls or an editable cell need at least the control height.
///
/// A constructor validates a fixed height. A measurement is read at layout:
/// a theme that sets it to zero fails that layout with
/// [`GeometryError::Empty`](crate::GeometryError::Empty), and the rows keep
/// their last valid height. When the height changes, the row at the top of
/// the viewport stays there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowHeight {
    /// This many logical pixels, whatever the density. It must be finite and
    /// positive.
    Fixed(f32),
    /// The current value of a theme measurement, read at layout, so a
    /// density or metrics change lays the rows out again. The measurement
    /// must be positive; a theme that sets it to zero fails the layout with
    /// [`GeometryError::Empty`](crate::GeometryError::Empty).
    Metric(MetricRole),
}
impl From<f32> for RowHeight {
    fn from(height: f32) -> Self {
        Self::Fixed(height)
    }
}
impl From<MetricRole> for RowHeight {
    fn from(role: MetricRole) -> Self {
        Self::Metric(role)
    }
}
impl RowHeight {
    /// The height before any layout: the fixed value, or the measurement's
    /// built-in Standard value until the theme is read.
    pub(crate) fn initial(self) -> f32 {
        match self {
            Self::Fixed(height) => height,
            Self::Metric(role) => crate::ThemeMetrics::default().metric(role),
        }
    }
    /// The height in the current theme, subscribing the layout to a
    /// measurement it follows.
    pub(crate) fn resolve(self, cx: &MeasureContext<'_>) -> f32 {
        match self {
            Self::Fixed(height) => height,
            Self::Metric(role) => cx.metric(role),
        }
    }
}

// A drag resting this close to an edge of an overflowing list scrolls it.
pub(crate) const AUTOSCROLL_ZONE: f32 = 24.0;
// The fastest autoscroll, reached at the edge itself, per tick.
pub(crate) const AUTOSCROLL_STEP: f32 = 12.0;
pub(crate) const AUTOSCROLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(30);

impl VirtualList {
    /// The lines mounted before and after the visible ones by default.
    pub const DEFAULT_OVERSCAN: usize = 4;

    /// Creates a vertical single-lane list over a binding of rows with one
    /// row height: a fixed number of logical pixels, or a theme measurement
    /// the rows follow (see [`RowHeight`]).
    ///
    /// `items` is a binding of a [`ListSource`], not the [`ListItems`] value:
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
    /// one measurement per mounted row to each arrangement, and a changed height
    /// may cost one more update wave inside the same flush.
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
            horizontal: false,
            overscan: Self::DEFAULT_OVERSCAN,
            controller: None,
            selection: None,
            on_selection: None,
            observe_gate: None,
            gate_removals: 0,
            owned_callbacks: false,
            selection_seen: None,
            notices: RefCell::default(),
            scroll_state: None,
            notifier: None,
            activate: None,
            row_press: None,
            ranges: None,
            range_drag: None,
            outline: true,
            crossing: None,
            item_stops: true,
            keep: None,
            on_text: None,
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
            drag: None,
            focused: false,
            active: None,
            active_index: None,
            selected: Rc::default(),
            markers: None,
            reorder: None,
            reorder_permission: Permission::allowed(),
            reorder_allowed: true,
            reordering: false,
            drag_operations: DropOperations::MOVE,
            armed: None,
            mark: None,
            placer: None,
            bar_hover: false,
            hovered_point: None,
            autoscroll: 0.0,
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
        self.horizontal = orientation == Orientation::Horizontal;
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
    /// while it has focus, and a selected one its band in a multiple
    /// selection; true by default. An owner that marks the active item itself, as a table does
    /// for its active cell, turns it off.
    pub fn active_outline(mut self, outline: bool) -> Self {
        self.outline = outline;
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
    /// [`Component::descendant_tab_stops`], so Tab moves past the list in one
    /// step; pointer presses and explicit focus still reach the content. The
    /// list keeps its own focusability: with a selection it is one stop while
    /// it has items, without one only while it overflows. An owner that turns
    /// this off gives keyboard users another way to reach the content.
    pub fn item_tab_stops(mut self, stops: bool) -> Self {
        self.item_stops = stops;
        self
    }

    /// Reports the rows as [`Semantics::items`] of the list, which inspection
    /// then describes with `role` in place of [`SemanticRole::List`]; by
    /// default the list reports no items and lets its mounted rows describe
    /// themselves.
    ///
    /// The list reports one item per row of the source it adopted, in index
    /// order, each described by [`ListItems::semantic_item`]. Its value and
    /// actions are unchanged. An item whose row is placed in view gets the
    /// visible part of that row's slot as its
    /// [`local_bounds`](crate::SemanticItem::local_bounds), so
    /// [`Driver::click_item`](crate::testing::Driver::click_item) can click it
    /// and a test can find its row by name; a composite exposes the list as
    /// a part ([`Element::expose_part`]) and names it with
    /// [`Element::with_label`], as the built-in pickers do. Rows outside the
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
    ///   adopted source ([`ListItems::build`] returned `None`).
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
    /// Forgets the changes not yet delivered, for a removed callback: their
    /// delivery requests stay, and find nothing. The next observation is a
    /// first one again.
    fn discard_selection_changes(&mut self) {
        for notice in self.notices.get_mut() {
            if let Notice::Selection(change) = notice {
                *change = None;
            }
        }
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
                .push_back(Notice::Selection(Some(crate::ListSelectionChange {
                    previous_active,
                    active: active.clone(),
                    previous_selected,
                    selected: selected.clone(),
                    origin: selection.last_origin(),
                })));
            if let Some(notifier) = &self.notifier {
                notifier.request();
            }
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
    /// [focus-continuity recipe](https://github.com/pertyjons/pert-ui/blob/main/crates/pert-ui/src/guide/layout.md#button-rows-that-keep-list-navigation).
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
    /// [`ListDragItems`], which is how rows are reordered and moved between lists.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// A primary press on an item that the item's own content did not handle
    /// arms a drag; once it has moved [`DRAG_THRESHOLD`](crate::DRAG_THRESHOLD)
    /// the list starts a [drag session](EventContext::start_drag) carrying the
    /// pressed item's key, or every selected key when the pressed item is part of
    /// a selection. Pressing a selected item narrows the selection only on a
    /// release that did not become a drag. The preview is the pressed item built
    /// again from [`ListItems::build`], or a count for several items.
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
        self.reorder_permission = self.reorder_permission.and(permission);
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
    /// While a [`ListDragItems`] drag is over the list as the drop candidate,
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
        self.placer = Some(Box::new(rule));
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
        if !self.reorder_allowed {
            return Ok(false);
        }
        let Some(reorder) = &mut self.reorder else {
            return Ok(false);
        };
        reorder(
            cx,
            &ListDrop {
                items: keys,
                position,
                operation: DropOperation::Move,
                internal: true,
            },
        )
    }

    /// Whether the list was made [`Self::reorderable`].
    pub(crate) fn is_reorderable(&self) -> bool {
        self.reorder.is_some() && self.reorder_allowed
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

    // The item boundary nearest a local point: `n` is before item `n`, and the
    // count is after the last item.
    fn boundary_at(&self, point: Point) -> usize {
        let count = self.axis().count();
        let (along, across) = self.along(point);
        let position = (f64::from(along) + self.offset.get()).max(0.0);
        if count == 0 {
            return 0;
        }
        if position >= self.axis().extent() {
            return count;
        }
        let Some(index) = self.item_at(point) else {
            return count;
        };
        let Ok(slot) = self.slot(index) else {
            return index;
        };
        // Items follow each other along the list in one lane and across it in a
        // grid, so the half that decides before or after lies along that order.
        let after = if self.axis().lanes() == 1 {
            let (start, extent) = if self.horizontal {
                (slot.x(), slot.width())
            } else {
                (slot.y(), slot.height())
            };
            along >= start + extent / 2.0
        } else {
            let (start, extent) = if self.horizontal {
                (slot.y(), slot.height())
            } else {
                (slot.x(), slot.width())
            };
            across >= start + extent / 2.0
        };
        index + usize::from(after)
    }

    fn position_for(&self, boundary: usize) -> ListDropPosition {
        let Some(items) = &self.snapshot else {
            return ListDropPosition::End;
        };
        match items.key(boundary) {
            Some(key) => ListDropPosition::Before(key),
            None => match boundary.checked_sub(1).and_then(|last| items.key(last)) {
                Some(key) => ListDropPosition::After(key),
                None => ListDropPosition::End,
            },
        }
    }

    // The pointer as an owner's placement sees it: the item under it, clamped
    // into the list, and how far along that item it is.
    fn drop_point(&self, point: Point) -> ListDropPoint {
        let (along, across) = self.along(point);
        let count = self.axis().count();
        let viewport = self.viewport.get();
        let (main, cross) = if self.horizontal {
            (viewport.width(), viewport.height())
        } else {
            (viewport.height(), viewport.width())
        };
        let past_end = f64::from(along) + self.offset.get() >= self.axis().extent();
        let clamped = |value: f32, extent: f32| value.clamp(0.0, (extent - 0.5).max(0.0));
        let inside = if self.horizontal {
            Point::new(clamped(along, main), clamped(across, cross))
        } else {
            Point::new(clamped(across, cross), clamped(along, main))
        };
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
                let (start, extent) = if self.horizontal {
                    (slot.x(), slot.width())
                } else {
                    (slot.y(), slot.height())
                };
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
            key: index.and_then(|index| self.snapshot.as_ref()?.key(index)),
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
                    position: self.position_for(boundary),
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
        let slot = self.slot(index).ok()?;
        let [x, y, w, h] = slot.values();
        let single = self.axis().lanes() == 1;
        // Across the lane in a single-lane list, along the item's leading or
        // trailing edge in a grid.
        let vertical_line = single == self.horizontal;
        if vertical_line {
            let at = if trailing { x + w } else { x };
            Rect::new(at - thickness / 2.0, y, thickness, h).ok()
        } else {
            let at = if trailing { y + h } else { y };
            Rect::new(x, at - thickness / 2.0, w, thickness).ok()
        }
    }

    // How fast a drag at `point` scrolls the list: negative towards the start.
    fn autoscroll_at(&self, point: Point) -> f32 {
        if !self.overflows() {
            return 0.0;
        }
        let (along, _) = self.along(point);
        let main = self.main();
        crate::manipulation::edge_step(along, main)
    }

    fn set_bar_hover(&mut self, cx: &mut EventContext, hover: bool) {
        if self.bar_hover != hover {
            self.bar_hover = hover;
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn set_row_hover(&mut self, cx: &mut EventContext, point: Option<Point>) {
        if self.hovered_point != point {
            self.hovered_point = point;
            cx.invalidate(Invalidation::Paint);
        }
    }

    fn end_drop_indication(&mut self, cx: &mut EventContext) {
        if self.mark.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
        if std::mem::take(&mut self.autoscroll) != 0.0 {
            cx.cancel_timer();
        }
    }

    // Moves the active item, or the selection containing it, one place.
    fn move_by_key(&mut self, cx: &mut EventContext, forward: bool) -> Result<bool, RuntimeError> {
        let (Some(index), Some(items)) = (self.active_index, self.snapshot.clone()) else {
            return Ok(false);
        };
        let keys = self.dragged_keys(index);
        let indices: Vec<_> = keys.iter().filter_map(|key| items.index_of(key)).collect();
        let (Some(first), Some(last)) = (indices.iter().min(), indices.iter().max()) else {
            return Ok(false);
        };
        let position = if forward {
            match items.key(last + 1) {
                Some(key) => ListDropPosition::After(key),
                None => return Ok(false),
            }
        } else {
            match first
                .checked_sub(1)
                .and_then(|previous| items.key(previous))
            {
                Some(key) => ListDropPosition::Before(key),
                None => return Ok(false),
            }
        };
        if !self.reorder_allowed {
            return Ok(false);
        }
        let Some(reorder) = &mut self.reorder else {
            return Ok(false);
        };
        reorder(
            cx,
            &ListDrop {
                items: &keys,
                position,
                operation: DropOperation::Move,
                internal: true,
            },
        )
    }

    // The viewport's extent along and across the scrolling axis.
    fn main(&self) -> f32 {
        let viewport = self.viewport.get();
        if self.horizontal {
            viewport.width()
        } else {
            viewport.height()
        }
    }
    fn along(&self, point: Point) -> (f32, f32) {
        if self.horizontal {
            (point.x(), point.y())
        } else {
            (point.y(), point.x())
        }
    }

    /// The list's rows and extents along its axis, for development
    /// validation's `UnboundedCollection`.
    fn extent_for_validation(&self) -> crate::CollectionExtent {
        crate::CollectionExtent {
            rows: self.axis().count(),
            content: self.axis().extent(),
            allocated: f64::from(self.main()),
            horizontal: self.horizontal,
        }
    }

    fn wanted(&self) -> (usize, usize) {
        let window = self
            .axis()
            .window(self.offset.get(), self.main(), self.overscan);
        (window.start, window.end)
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
                let bounds = self
                    .rows_current
                    .then(|| items.key(index))
                    .flatten()
                    .and_then(|key| placed.get(&key).copied());
                match bounds {
                    Some(bounds) => item.local_bounds(bounds),
                    None => item,
                }
            })
            .collect()
    }

    // An item's slot in the list's own coordinates at the current offset.
    fn slot(&self, index: usize) -> Result<Rect, crate::GeometryError> {
        let viewport = self.viewport.get();
        let cross = if self.horizontal {
            viewport.height()
        } else {
            viewport.width()
        };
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
        if self.horizontal {
            Rect::new(start, across, extent, lane)
        } else {
            Rect::new(across, start, lane, extent)
        }
    }

    // The item under a point in the list's own coordinates, if any.
    pub(crate) fn item_at(&self, point: Point) -> Option<usize> {
        let (along, across) = self.along(point);
        let viewport = self.viewport.get();
        let cross = if self.horizontal {
            viewport.height()
        } else {
            viewport.width()
        };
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

    fn following(&self) -> bool {
        self.scroll_state
            .as_ref()
            .is_some_and(|s| s.follow.get() == ListFollow::Following)
    }

    fn aim(&self, index: usize, alignment: RevealAlignment) {
        let next = self
            .axis()
            .reveal_aligned(index, self.offset.get(), self.main(), alignment);
        self.apply_navigation(next, ChangeOrigin::Reveal);
    }

    fn navigate(&self, next: f64, origin: ChangeOrigin) -> bool {
        // A newer navigation owns the offset even if the earlier target
        // still mounts and its receipt can complete successfully.
        if let Some(pending) = &self.revealing.0 {
            pending.alignment.set(None);
        }
        self.placement.set(None);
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
        let (Some(state), Some(notifier)) = (&self.scroll_state, &self.notifier) else {
            return;
        };
        // Focus or capture can release a retained row without any scrolling.
        if state.mounted.replace(Some(count)) != Some(count) && !state.count_pending.replace(true) {
            self.notices.borrow_mut().push_back(Notice::MountedCount);
            notifier.request();
        }
        let old = state.last.get();
        let position = ListScroll {
            offset: self.offset.get(),
            maximum: self.axis().maximum_offset(self.main()),
            viewport: self.main(),
            follow: state.follow.get(),
            origin: state.origin.take().unwrap_or_else(|| {
                if state.pending.get() {
                    old.map_or(ChangeOrigin::Redescription, |s| s.origin)
                } else {
                    ChangeOrigin::Redescription
                }
            }),
        };
        if old.is_some_and(|last| last.same_view(position)) {
            return;
        }
        state.last.set(Some(position));
        if !state.pending.replace(true) {
            self.notices.borrow_mut().push_back(Notice::Scroll);
            notifier.request();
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
        if next == self.offset.get()
            && !(offset > next
                && self
                    .scroll_state
                    .as_ref()
                    .is_some_and(|s| s.follow.get() == ListFollow::Paused))
        {
            return Ok(false);
        }
        let changed = self.navigate(next, origin);
        if changed {
            cx.invalidate(Invalidation::Layout);
        }
        Ok(changed)
    }

    fn bar(&self) -> Result<scrollbar::ScrollbarGeometry, crate::GeometryError> {
        let extents = self.bar_extents.get();
        let reserved = if self.crossing.as_ref().is_some_and(|crossing| crossing()) {
            extents.lane
        } else {
            0.0
        };
        scrollbar::geometry(
            extents,
            Rect::from_size(self.viewport.get()),
            !self.horizontal,
            self.axis().extent(),
            self.offset.get(),
            reserved,
        )
    }

    fn overflows(&self) -> bool {
        self.main() > 0.0 && self.axis().extent() > f64::from(self.main())
    }

    fn drag_to(&self, cx: &mut EventContext, point: Point) -> Result<(), RuntimeError> {
        let Some(grab) = self.drag else {
            return Ok(());
        };
        if !self.overflows() {
            return Ok(());
        }
        let bar = self.bar()?;
        if let Some(next) = bar.offset_for_pointer(point, grab) {
            self.scroll(cx, next, ChangeOrigin::User)?;
        }
        Ok(())
    }

    // Measures every mounted item at its lane's cross extent and records each
    // line as its tallest item, correcting the offset for lines above the view.
    fn measure_lines(&self, cx: &ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let lanes = self.axis().lanes() as f32;
        let cross = if self.horizontal {
            size.height()
        } else {
            size.width()
        } / lanes;
        let mut lines: std::collections::BTreeMap<usize, f32> = std::collections::BTreeMap::new();
        for child in 0..cx.len() {
            let key = cx.measurement().key(child)?;
            let Some(index) = self
                .mounted
                .iter()
                .find(|(_, mounted)| mounted == key)
                .map(|(index, _)| *index)
            else {
                continue;
            };
            let available = if self.horizontal {
                Constraints::new(None, Some(cross))?
            } else {
                Constraints::new(Some(cross), None)?
            };
            let measured = cx.measure(child, available)?;
            let extent = if self.horizontal {
                measured.width()
            } else {
                measured.height()
            };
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
        let lanes = self.axis().lanes();
        let (next, previous, next_lane, previous_lane) = if self.horizontal {
            (
                KeyCode::ArrowRight,
                KeyCode::ArrowLeft,
                KeyCode::ArrowDown,
                KeyCode::ArrowUp,
            )
        } else {
            (
                KeyCode::ArrowDown,
                KeyCode::ArrowUp,
                KeyCode::ArrowRight,
                KeyCode::ArrowLeft,
            )
        };
        let page = self
            .axis()
            .lines_per_page(self.main())
            .saturating_mul(lanes);
        let last = count - 1;
        // With nothing active yet, forward keys start at the first item and
        // backward keys at the last, so the first press always lands on an item.
        let Some(current) = self.active_index else {
            return if code == next || code == next_lane && lanes > 1 {
                Some(0)
            } else if code == previous || code == previous_lane && lanes > 1 {
                Some(last)
            } else {
                match code {
                    KeyCode::Home | KeyCode::PageDown => Some(0),
                    KeyCode::End | KeyCode::PageUp => Some(last),
                    _ => None,
                }
            };
        };
        let current = current.min(last);
        Some(if code == next {
            current.saturating_add(lanes).min(last)
        } else if code == previous {
            current.saturating_sub(lanes)
        } else if code == next_lane && lanes > 1 {
            current.saturating_add(1).min(last)
        } else if code == previous_lane && lanes > 1 {
            current.saturating_sub(1)
        } else {
            match code {
                KeyCode::PageDown => current.saturating_add(page).min(last),
                KeyCode::PageUp => current.saturating_sub(page),
                KeyCode::Home => 0,
                KeyCode::End => last,
                _ => return None,
            }
        })
    }

    fn extend_drag(
        &mut self,
        cx: &mut EventContext,
        point: Point,
        tick: bool,
    ) -> Result<(), RuntimeError> {
        let Some(range) = &self.ranges else {
            return Ok(());
        };
        let size = self.viewport.get();
        if size.width() <= 0. || size.height() <= 0. {
            return Ok(());
        }
        if let Some(drag) = &self.range_drag {
            let dy = self.autoscroll_at(point);
            let dx = range.across_step(point.x());
            let moving = if tick {
                let across = range.scroll_across(dx)?;
                let down =
                    self.scroll(cx, self.offset.get() + f64::from(dy), ChangeOrigin::User)?;
                across || down
            } else {
                dx != 0. || dy != 0.
            };
            // A stream of motion events must not postpone the pending step.
            if moving && (tick || !drag.scheduled) {
                cx.set_timer(AUTOSCROLL_INTERVAL)?;
            } else if !moving && drag.scheduled {
                cx.cancel_timer();
            }
            if let Some(drag) = &mut self.range_drag {
                drag.scheduled = moving;
            }
        }
        let x = point.x().clamp(0., size.width().next_down());
        let y = point.y().clamp(0., size.height().next_down());
        let Some(index) = self
            .item_at(Point::new(x, y)?)
            .or_else(|| self.axis().count().checked_sub(1))
        else {
            return Ok(());
        };
        if range.select(index, Some(x), true)?
            && self.active_index != Some(index)
            && let (Some(selection), Some(items)) = (&self.selection, &self.snapshot)
        {
            selection.with_origin(ChangeOrigin::User, || {
                selection.apply(
                    &**items,
                    index,
                    Gesture::Move {
                        extend: false,
                        keep: true,
                    },
                )
            })?;
            self.active_index = Some(index);
        }
        Ok(())
    }

    fn end_range_drag(&mut self, cx: &EventContext) {
        if self.range_drag.take().is_some() {
            cx.release_pointer();
            cx.cancel_timer();
        }
    }

    // Applies a selection gesture to an item and scrolls it into view.
    fn choose(
        &mut self,
        cx: &mut EventContext,
        index: usize,
        gesture: Gesture,
    ) -> Result<(), RuntimeError> {
        if let (Some(selection), Some(items)) = (&self.selection, &self.snapshot) {
            selection.with_origin(crate::ChangeOrigin::User, || {
                selection.apply(&**items, index, gesture)
            })?;
            self.active_index = Some(index);
            let offset = self.axis().reveal(index, self.offset.get(), self.main());
            self.scroll(cx, offset, ChangeOrigin::User)?;
        }
        Ok(())
    }
}

/// A served reveal can still report its row after navigation cancels its alignment.
struct PendingReveal {
    key: String,
    receipt: ListRevealReceipt,
    alignment: Cell<Option<RevealAlignment>>,
}

/// A list removed before mounting the requested row cancels the receipt.
#[derive(Default)]
struct Revealing(Option<PendingReveal>);
impl Drop for Revealing {
    fn drop(&mut self) {
        if let Some(request) = self.0.take() {
            request.receipt.finish(ListRevealStatus::Cancelled);
        }
    }
}

/// The rows a list offers to content search: its current source and the
/// controller through which a hit for a row that is not mounted is revealed.
struct ListContent {
    items: ListSource,
    controller: Option<ListController>,
    revision: u64,
    mounted_current: bool,
}
impl crate::ContentRows for ListContent {
    fn len(&self) -> usize {
        self.items.len()
    }
    fn key(&self, index: usize) -> Option<String> {
        self.items.key(index)
    }
    fn text(&self, index: usize) -> Option<String> {
        self.items.text(index)
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn mounted_rows_current(&self) -> bool {
        self.mounted_current
    }
    fn reveal(&self, key: &str) -> Result<ListRevealReceipt, RuntimeError> {
        // Only a list that has never been shown lacks a controller; a jump
        // shows the list before it reveals a row.
        self.controller
            .as_ref()
            .ok_or(RuntimeError::Hidden)?
            .reveal(key)
    }
}

/// The last request serial this list has read from its controller. A list
/// removed while a newer request is waiting, for example because it was
/// hidden and never updated again, cancels that request when no other list
/// has taken it, since no list attached later replays it.
#[derive(Default)]
struct Unserved {
    seen: u64,
    source: Option<Signal<Option<RevealRequest>>>,
}
impl Drop for Unserved {
    fn drop(&mut self) {
        if let Some(Ok(Some(request))) = self.source.as_ref().map(Signal::get)
            && request.serial != self.seen
            && !request.claimed.get()
        {
            request.receipt.finish(ListRevealStatus::Cancelled);
        }
    }
}

impl Component for VirtualList {
    fn collection_extent(&self) -> Option<crate::CollectionExtent> {
        Some(self.extent_for_validation())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.apply_gate();
        match self.notices.get_mut().pop_front() {
            Some(Notice::Selection(Some(change))) => {
                if let Some(handler) = &mut self.on_selection {
                    handler(cx, &change)?;
                }
            }
            Some(Notice::MountedCount) => {
                if let (Some(state), Some(controller)) = (&self.scroll_state, &self.controller) {
                    state.count_pending.set(false);
                    controller.mounted.set_changed(state.mounted.get())?;
                }
            }
            Some(Notice::Scroll) => {
                if let (Some(state), Some(controller)) = (&self.scroll_state, &self.controller) {
                    state.pending.set(false);
                    if let Some(position) = state.last.get()
                        && !controller
                            .position
                            .get()?
                            .is_some_and(|last| last.same_view(position))
                    {
                        controller.position.set(Some(position))?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The source binding, axis, lanes, overscan, controller, selection and
        // owner options stay: they describe the retained rows and state.
        // Reporting items follows every description, also an owner's: it
        // changes only what inspection reads, from records kept either way.
        self.report = next.report;
        if self.owned_callbacks {
            // The owner adopted its new callbacks; a removal it recorded
            // discards undelivered changes, and a callback it gained needs an
            // update to see the selection it starts from.
            self.apply_gate();
            return (self.observes_selection() && self.selection_seen.is_none())
                .then_some(Invalidation::Paint);
        }
        let observed = self.on_selection.is_some();
        self.on_selection = next.on_selection;
        if self.on_selection.is_none() {
            self.discard_selection_changes();
        }
        // A new callback reports changes from the selection the update this
        // schedules sees.
        let mut update = !observed && self.on_selection.is_some();
        self.activate = next.activate;
        if self.row_press.is_some()
            && next.row_press.is_none()
            && self.selection.is_none()
            && !self.is_reorderable()
            && self.hovered_point.take().is_some()
        {
            update = true;
        }
        self.row_press = next.row_press;
        self.on_text = next.on_text;
        // The update re-reads whether the list is reorderable and cancels an
        // armed or active reorder that no longer is.
        update |= self.reorder.is_some() != next.reorder.is_some();
        self.reorder = next.reorder;
        self.placer = next.placer;
        self.drag_operations = next.drag_operations;
        if !self.reorder_permission.same_as(&next.reorder_permission) {
            self.reorder_permission = next.reorder_permission;
            update = true;
        }
        update.then_some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.apply_gate();
        // Reordering needs both the callback and the permission; losing
        // either ends an armed or active reorder.
        let allowed = self.reorder_permission.read_paint(cx)? && self.reorder.is_some();
        if self.reorder_allowed && !allowed {
            if self.armed.is_some() || self.reordering {
                cx.cancel_input();
            } else if self.autoscroll != 0.0 {
                cx.cancel_timer();
            }
            self.armed = None;
            self.mark = None;
            self.autoscroll = 0.0;
        }
        self.reorder_allowed = allowed;
        // Reading focus subscribes the list to focus moving into, out of or
        // within it, so a row that loses focus stops being pinned promptly.
        let _ = cx.focus_within();
        self.focused = cx.focused();
        let items = cx.read(&self.items)?;
        let replaced = self.snapshot.as_ref() != Some(&items) || !self.rows_current;
        if let Some(range) = &mut self.ranges {
            range.update(cx)?;
            if self.range_drag.is_some() && (replaced || !self.focused) {
                self.range_drag = None;
                cx.cancel_input();
            }
        }
        self.rows_current = false;
        if replaced {
            // A position, and a key's slot, may now belong to another row:
            // no row keeps a rectangle placed for an earlier source.
            self.placed.get_mut().clear();
            self.placement.set(None);
            self.replacement_pending.set(true);
        }
        if let (Some(state), Some(controller)) = (&mut self.scroll_state, &self.controller) {
            self.notifier.get_or_insert_with(|| cx.notifier());
            let markers = cx.read_paint(&controller.markers)?;
            self.markers = (!markers.is_empty()).then_some(markers);
            let (serial, enabled) = cx.read(&controller.follow)?;
            if state.seen != Some(serial) {
                state.seen = Some(serial);
                state.awaiting_viewport.set(false);
                state.follow.set(if enabled {
                    ListFollow::Following
                } else {
                    ListFollow::Off
                });
                if enabled {
                    // A parent layout error can leave placement pending even
                    // after the row's mount receipt has completed.
                    self.placement.set(None);
                    if let Some(request) = self.revealing.0.take() {
                        request.receipt.finish(ListRevealStatus::Superseded);
                    }
                }
                if serial != 0 {
                    state.origin.set(Some(ChangeOrigin::Application));
                    cx.request_layout();
                }
            }
        }
        // A replaced source, such as a filtered one, keeps the row at the top
        // of the viewport where it was, by key, rather than the numeric
        // offset, which would now show another row.
        let anchor = match (&self.snapshot, replaced) {
            (Some(previous), true) if !self.following() && self.offset.get() > 0.0 => {
                let axis = self.axis.borrow();
                let index = axis.line_at(self.offset.get()) * axis.lanes();
                previous
                    .key(index)
                    .map(|key| (key, self.offset.get() - axis.line_offset(index)))
            }
            _ => None,
        };
        {
            let mut axis = self.axis.borrow_mut();
            axis.set_count(items.len());
            // A position may now hold another row, so its measurement is stale.
            if replaced {
                axis.forget();
            }
        }
        if let Some((key, within)) = anchor
            && let Some(index) = items.index_of(&key)
        {
            let start = self.axis.borrow().line_offset(index);
            self.offset.set(start + within);
            cx.request_layout();
        }
        // Geometry and the anchor now describe this source, even if building
        // its rows later fails. Track row construction separately for search.
        self.snapshot = Some(items.clone());
        // A list without an application controller keeps its own, so content
        // search can reveal a row that is not mounted through the same
        // keyed request as an application would.
        if self.controller.is_none() {
            let controller = ListController::new(cx);
            self.reveal_seen = Unserved {
                seen: 0,
                source: Some(controller.reveal.clone()),
            };
            self.controller = Some(controller);
        }
        if let Some(selection) = self.selection.clone() {
            let active = cx.read_paint(&selection.active())?;
            self.selected = cx.read_paint(&selection.selected())?;
            if self.observes_selection() {
                self.notifier.get_or_insert_with(|| cx.notifier());
            }
            self.observe_selection(active.clone());
            // The position is resolved only when the key or the source changed,
            // since a source may answer `index_of` in linear time.
            if replaced || active != self.active {
                self.active_index = active.as_deref().and_then(|key| items.index_of(key));
                // An active item set from outside, by the application or an owner
                // such as a tree, is shown like one reached by the keyboard.
                if active != self.active
                    && let Some(index) = self.active_index
                {
                    self.navigate(
                        self.axis().reveal(index, self.offset.get(), self.main()),
                        selection.last_origin(),
                    );
                    cx.request_layout();
                }
                self.active = active;
            }
        }
        if let Some(controller) = &self.controller
            && let Some(request) = cx.read(&controller.reveal)?
            && request.serial != self.reveal_seen.seen
        {
            self.reveal_seen.seen = request.serial;
            request.claimed.set(true);
            if let Some(older) = self.revealing.0.take() {
                older.receipt.finish(ListRevealStatus::Superseded);
            }
            if let Some(index) = items.index_of(&request.key) {
                self.placement.set(None);
                self.aim(index, request.alignment);
                cx.request_layout();
                self.revealing.0 = Some(PendingReveal {
                    key: request.key,
                    receipt: request.receipt,
                    alignment: Cell::new(Some(request.alignment)),
                });
            } else {
                request.receipt.finish(ListRevealStatus::NotFound);
            }
        }
        // A reveal aimed with the earlier row height is aimed again.
        if self.extent_changed.take()
            && let Some(request) = &self.revealing.0
            && let Some(alignment) = request.alignment.get()
            && let Some(index) = items.index_of(&request.key)
        {
            self.aim(index, alignment);
            cx.request_layout();
        }
        // Resolve navigation against the prior viewport before following.
        // Compute the range here because navigation can invalidate the window
        // that prompted this update.
        if self.following() {
            let end = self.axis().maximum_offset(self.main());
            if self.offset.replace(end) != end || replaced {
                cx.request_layout();
            }
        }
        let (start, end) = self.wanted();
        let count = self.axis().count();
        let (start, end) = (start.min(count), end.min(count));
        // Items outside the range stay mounted while they own focus or a
        // gesture, or while the owner keeps them.
        let kept = match &self.keep {
            Some(key) => cx.read(key)?.and_then(|key| items.index_of(&key)),
            None => None,
        };
        let pinned = cx
            .children()
            .iter()
            .filter(|child| child.focus_within() || child.captures_pointer())
            .filter_map(|child| items.index_of(child.key()))
            .chain(kept);
        let mut wanted = Vec::new();
        for index in self.axis().mount_order(start..end, pinned) {
            wanted.push((index, items.key(index).ok_or(LayoutError::InvalidChild)?));
        }
        // A rejected request leaves the previous children mounted, so the
        // rows are requested again until the runtime adopts them, even when
        // the wanted rows are the ones requested last.
        if replaced || wanted != self.mounted || !cx.children_adopted() {
            let mut elements = Vec::with_capacity(wanted.len());
            for (index, key) in &wanted {
                let row = items.build(*index).ok_or(LayoutError::InvalidChild)?;
                elements.push(row.into_element(key.clone()));
            }
            // A row entering or leaving the requested rows keeps no record,
            // so a newly mounted row never inherits a rectangle. Records only
            // exist for rows requested before, so this keeps the rows that
            // stay requested, and with them their retained components.
            let staying: HashSet<&str> = wanted.iter().map(|(_, key)| key.as_str()).collect();
            self.placed
                .get_mut()
                .retain(|key, _| staying.contains(key.as_str()));
            cx.request_children(elements);
            self.mounted = wanted;
            cx.request_layout();
        } else if self.placement.get().is_some() && self.range != (start, end) {
            // Pinned rows can keep the mounted set unchanged across a range
            // change. Still finish the placement in this layout cycle.
            cx.request_layout();
        }
        self.range = (start, end);
        // A requested row completes its receipt once it is mounted and stays
        // wanted; mounting it schedules the next update, which finds it.
        if let Some(PendingReveal {
            key,
            receipt,
            alignment,
        }) = &self.revealing.0
        {
            let wanted = self.mounted.iter().any(|(_, wanted)| wanted == key);
            let index = items.index_of(key);
            if index.is_none() {
                receipt.finish(ListRevealStatus::NotFound);
                self.revealing.0 = None;
            } else if !wanted && self.main() > 0. {
                // A competing navigation displaced the target. Before first
                // layout the window is empty and the request still stands.
                receipt.finish(ListRevealStatus::Superseded);
                self.revealing.0 = None;
            } else if wanted
                && let Some(child) = cx.children().iter().find(|child| child.key() == key)
            {
                receipt.finish(ListRevealStatus::Mounted(child.id().clone()));
                if let Some(alignment) = alignment.get()
                    && alignment != RevealAlignment::Nearest
                {
                    // The initial offset may have used estimates or an empty
                    // viewport. Finish placement with the adopted row's size.
                    self.placement.set(index.map(|index| (index, alignment)));
                    cx.request_layout();
                }
                self.revealing.0 = None;
            }
        }
        self.rows_current = true;
        Ok(())
    }

    fn can_reveal(&self) -> bool {
        true
    }

    fn content_rows(&self) -> Option<Rc<dyn crate::ContentRows>> {
        // The legacy optional hook cannot report unavailable bound rows.
        // Runtime uses the fallible hook below and preserves those failures.
        self.try_content_rows().unwrap_or_default()
    }

    fn try_content_rows(&self) -> Result<Option<Rc<dyn crate::ContentRows>>, RuntimeError> {
        // Hidden lists do not update presentation, but searches need the current
        // source. The search retains this allocation, so its identity cannot be
        // reused while its cursor still references it.
        let items = self.items.get()?;
        let revision = Rc::as_ptr(&items.0).cast::<()>() as usize as u64;
        let mounted_current = self.rows_current && self.snapshot.as_ref() == Some(&items);
        Ok(Some(Rc::new(ListContent {
            items,
            controller: self.controller.clone(),
            revision,
            mounted_current,
        })))
    }

    fn descendant_tab_stops(&self) -> bool {
        self.item_stops
    }

    fn focusable(&self) -> bool {
        if self.selection.is_some() {
            self.axis().count() > 0
        } else {
            self.overflows()
        }
    }

    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        self.follow_row_height(cx)?;
        // The natural size of an unconstrained list; a long list is given a
        // viewport, so the rounding of a huge extent never places anything.
        let extent = self.axis().extent() as f32;
        Ok(if self.horizontal {
            Size::new(
                available.width().unwrap_or(extent),
                available.height().unwrap_or(0.0),
            )?
        } else {
            Size::new(
                available.width().unwrap_or(0.0),
                available.height().unwrap_or(extent),
            )?
        })
    }

    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.viewport.set(size);
        self.bar_extents
            .set(scrollbar::ScrollbarMetrics::read(cx.measurement()));
        self.follow_row_height(cx.measurement())?;
        if self.axis().is_estimated() {
            self.measure_lines(cx, size)?;
        }
        let placement = self.placement.take();
        if let Some((index, alignment)) = placement {
            self.aim(index, alignment);
        }
        let axis = self.axis();
        let maximum = axis.maximum_offset(self.main());
        let next = if self.following() {
            maximum
        } else {
            axis.clamp_offset(self.offset.get(), self.main())
        };
        self.offset.set(next);
        if self.main() > 0.
            && let Some(state) = &self.scroll_state
            && state.awaiting_viewport.take()
            && next == maximum
        {
            state.follow.set(ListFollow::Following);
        }
        drop(axis);
        let shown = Rect::from_size(size);
        let mut placed = HashMap::with_capacity(cx.len());
        // Whether the children are the rows last requested, which they are
        // unless the runtime rejected that request.
        let mut adopted = cx.children_adopted();
        for child in 0..cx.len() {
            let key = cx.measurement().key(child)?;
            let Some(index) = self
                .mounted
                .iter()
                .find(|(_, mounted)| mounted == key)
                .map(|(index, _)| *index)
            else {
                // A row left mounted by a request the runtime rejected. It is
                // no longer wanted, so it is laid out where it shows nothing,
                // and the next update requests the rows again.
                adopted = false;
                cx.place_clipped(child, shown, Rect::from_size(Size::ZERO))?;
                continue;
            };
            let key = key.to_owned();
            let slot = self.slot(index)?;
            let visible = slot.intersection(shown);
            if !visible.is_empty() {
                placed.insert(key, visible);
            }
            // A fixed-extent list gives every line the same extent along its
            // axis, so an item that needs more is cut off: declaring the slot
            // lets development validation report it. An estimated list sizes
            // its lines from its items.
            if self.axis().is_estimated() {
                cx.place_clipped(child, slot, slot)?;
            } else {
                let axis = if self.horizontal {
                    Orientation::Horizontal
                } else {
                    Orientation::Vertical
                };
                cx.place_fixed_slot(child, slot, slot, axis)?;
            }
        }
        if adopted {
            self.replacement_pending.set(false);
        } else {
            cx.request_update();
        }
        // Rows the runtime adopted for a replaced source may still show the
        // previous one until a request for it succeeds.
        if self.replacement_pending.get() {
            placed.clear();
        }
        *self.placed.borrow_mut() = placed;
        if adopted {
            // Hidden rows stay mounted but are absent from the layout context.
            self.observe_layout(self.mounted.len());
        }
        let wanted = self.wanted();
        if wanted != self.range {
            // Newly mounted lines before the target can shift its position
            // again. The index is valid only for this source and navigation
            // clears it, including a later request to follow the end.
            if self.axis().is_estimated() {
                self.placement.set(placement);
            }
            cx.request_update();
        }
        // If the row height changed while a reveal is pending, schedule the
        // update that aims it again even when the mounted range did not change;
        // otherwise clear the flag so a later reveal does not see a stale one.
        if self.extent_changed.get() {
            if self.revealing.0.is_some() {
                cx.request_update();
            } else {
                self.extent_changed.set(false);
            }
        }
        Ok(())
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        if let Some(drag) = &mut self.range_drag {
            match event.kind() {
                PointerKind::Move => {
                    if drag.pointer.is_some()
                        || point.distance(drag.origin) >= crate::DRAG_THRESHOLD
                    {
                        drag.pointer = Some(point);
                        self.extend_drag(cx, point, false)?;
                    }
                    return Ok(InputOutcome::Handled);
                }
                PointerKind::Release(PointerButton::Primary) => {
                    let moved = drag.pointer.is_some()
                        || point.distance(drag.origin) >= crate::DRAG_THRESHOLD;
                    self.end_range_drag(cx);
                    if moved {
                        self.extend_drag(cx, point, false)?;
                    }
                    return Ok(InputOutcome::Handled);
                }
                _ => {}
            }
        }
        // The bar under the pointer shows that it can be dragged. Moving onto an
        // item that takes the pointer delivers `Leave` here, which clears it.
        if self.drag.is_none() && matches!(event.kind(), PointerKind::Move | PointerKind::Leave) {
            let over = event.kind() == PointerKind::Move
                && !event.is_outside()
                && cx.pointer_inside()
                && self.hit_test_foreground(point);
            self.set_bar_hover(cx, over);
            let row = if !over
                && event.kind() == PointerKind::Move
                && !event.is_outside()
                && cx.pointer_inside()
                && (self.selection.is_some() || self.row_press.is_some() || self.is_reorderable())
            {
                self.item_at(point).map(|_| point)
            } else {
                None
            };
            self.set_row_hover(cx, row);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if cx.pointer_inside() && !event.is_outside() =>
            {
                if self.overflows() {
                    let bar = self.bar()?;
                    if bar.track.contains(point) {
                        let grab = bar.grab(point);
                        cx.capture_pointer()?;
                        self.drag = Some(grab);
                        self.drag_to(cx, point)?;
                        return Ok(InputOutcome::Handled);
                    }
                }
                let item = self.item_at(point);
                let modifiers = cx.modifiers();
                // Pressing one of several selected items keeps them all, so they
                // can be dragged together; a plain release narrows it instead.
                let deferred = self.reorder.is_some()
                    && self.reorder_allowed
                    && !modifiers.shift
                    && !modifiers.control
                    && self.selected.len() > 1
                    && item
                        .and_then(|index| self.snapshot.as_ref()?.key(index))
                        .is_some_and(|key| self.selected.contains(&key));
                if self.reorder.is_some()
                    && self.reorder_allowed
                    && let Some(key) = item.and_then(|index| self.snapshot.as_ref()?.key(index))
                {
                    cx.capture_pointer()?;
                    self.armed = Some(Armed {
                        origin: event.position(),
                        key,
                        deferred,
                    });
                }
                if self.selection.is_some()
                    && let Some(index) = item
                {
                    cx.request_focus();
                    let mut extending = false;
                    if let Some(range) = &self.ranges
                        && !modifiers.control
                        && !modifiers.alt
                        && !modifiers.super_key
                    {
                        extending = modifiers.shift;
                        if range.select(index, Some(point.x()), extending)? {
                            cx.capture_pointer()?;
                            self.range_drag = Some(RangeDrag {
                                origin: point,
                                pointer: None,
                                scheduled: false,
                            });
                        }
                    }
                    if extending {
                        self.choose(
                            cx,
                            index,
                            Gesture::Move {
                                extend: false,
                                keep: true,
                            },
                        )?;
                    } else if !deferred {
                        self.choose(
                            cx,
                            index,
                            Gesture::Press {
                                extend: modifiers.shift,
                                toggle: modifiers.control,
                            },
                        )?;
                    }
                }
                if let Some(press) = &mut self.row_press
                    && let Some(index) = item
                    && let Some((_, key)) = self.mounted.iter().find(|(row, _)| *row == index)
                    && self
                        .placed
                        .borrow()
                        .get(key)
                        .is_some_and(|slot| slot.contains(point))
                {
                    press(cx, key)?;
                    return Ok(InputOutcome::Handled);
                }
                if (item.is_some() && self.selection.is_some()) || self.armed.is_some() {
                    return Ok(InputOutcome::Handled);
                }
            }
            PointerKind::Move if self.armed.is_some() => {
                if let Some(armed) = &self.armed
                    && event.position().distance(armed.origin) >= crate::DRAG_THRESHOLD
                {
                    // The pressed item by key; it may have moved or gone.
                    let index = self
                        .snapshot
                        .as_ref()
                        .and_then(|items| items.index_of(&armed.key));
                    self.armed = None;
                    let Some(index) = index else {
                        cx.release_pointer();
                        return Ok(InputOutcome::Handled);
                    };
                    let keys = self.dragged_keys(index);
                    let preview = match (keys.len(), self.snapshot.as_ref()) {
                        (1, Some(items)) => keyed_row(items, index)
                            .map_or_else(DragPreview::none, DragPreview::element),
                        (count, _) => DragPreview::element(Element::new(
                            "items",
                            Label::new(
                                cx.strings()
                                    .format(crate::UiMessage::DragItemCount { count }),
                            ),
                        )),
                    };
                    if !keys.is_empty() {
                        cx.start_drag(
                            DragPayload::new(ListDragItems::new(keys)),
                            self.drag_operations,
                            preview,
                        )?;
                        self.reordering = true;
                    }
                }
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Release(PointerButton::Primary) if self.armed.is_some() => {
                if let Some(armed) = self.armed.take() {
                    cx.release_pointer();
                    if armed.deferred
                        && let Some(index) = self
                            .snapshot
                            .as_ref()
                            .and_then(|items| items.index_of(&armed.key))
                    {
                        self.choose(
                            cx,
                            index,
                            Gesture::Press {
                                extend: false,
                                toggle: false,
                            },
                        )?;
                    }
                }
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Move if self.drag.is_some() => {
                self.drag_to(cx, point)?;
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                self.drag_to(cx, point)?;
                self.drag = None;
                cx.release_pointer();
                let over =
                    !event.is_outside() && cx.pointer_inside() && self.hit_test_foreground(point);
                self.set_bar_hover(cx, over);
                cx.invalidate(Invalidation::Paint);
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Scroll(delta) => {
                // A wheel with one axis still scrolls a horizontal list.
                let amount = if self.horizontal && delta.x() != 0.0 {
                    delta.x()
                } else {
                    delta.y()
                };
                if self.scroll(
                    cx,
                    self.offset.get() + f64::from(amount),
                    ChangeOrigin::User,
                )? {
                    return Ok(InputOutcome::Handled);
                }
            }
            _ => {}
        }
        Ok(InputOutcome::Ignored)
    }

    fn text_input(&mut self, cx: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        match &mut self.on_text {
            Some(handler) => handler(cx, text),
            None => Ok(()),
        }
    }

    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if !matches!(
            event.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            return Ok(InputOutcome::Ignored);
        }
        if control == KeyCode::Escape && self.range_drag.is_some() {
            self.end_range_drag(cx);
            // The owner handles Escape after any header or scrollbar gesture.
            return Ok(InputOutcome::Ignored);
        }
        if control == KeyCode::Escape && self.drag.take().is_some() {
            // The drag's emphasis ends; as on release, the bar stays emphasized
            // only if the stationary pointer is still over it.
            cx.release_pointer();
            let over = cx
                .pointer_position()
                .filter(|_| cx.pointer_inside())
                .and_then(|point| cx.to_local(point))
                .is_some_and(|point| self.hit_test_foreground(point));
            self.set_bar_hover(cx, over);
            cx.invalidate(Invalidation::Paint);
            return Ok(InputOutcome::Handled);
        }
        if self.selection.is_some() {
            let pressed = event.transition == KeyTransition::Pressed;
            let (forward, backward) = if self.horizontal {
                (KeyCode::ArrowRight, KeyCode::ArrowLeft)
            } else {
                (KeyCode::ArrowDown, KeyCode::ArrowUp)
            };
            let modifiers = keys.chord_modifiers(event);
            // The keyboard equivalent of dragging the active item one place.
            if self.reorder.is_some()
                && self.reorder_allowed
                && crate::support::alt_only(modifiers)
                && (control == forward || control == backward)
            {
                self.move_by_key(cx, control == forward)?;
                return Ok(InputOutcome::Handled);
            }
            match (control, self.active_index) {
                // Allow unmodified Space and Ctrl+Space (non-contiguous toggle
                // while holding Control during keyboard navigation), leaving
                // Shift/Alt/Super chords to command bindings.
                (KeyCode::Space, Some(index))
                    if pressed && !(modifiers.shift || modifiers.alt || modifiers.super_key) =>
                {
                    self.choose(cx, index, Gesture::Toggle)?;
                    return Ok(InputOutcome::Handled);
                }
                (KeyCode::Enter, Some(_))
                    if pressed && modifiers == crate::Modifiers::default() =>
                {
                    if let (Some(activate), Some(key)) = (&mut self.activate, &self.active) {
                        activate(cx, key)?;
                        return Ok(InputOutcome::Handled);
                    }
                    return Ok(InputOutcome::Ignored);
                }
                _ => {}
            }
            // Shift extends and Control keeps; Alt along the list belongs to
            // reordering, which falls through here only when denied. Other
            // chords are left to command bindings.
            let reorder_key = self.reorder.is_some()
                && (control == forward || control == backward)
                && crate::support::alt_only(modifiers);
            if modifiers.super_key || (modifiers.alt && !reorder_key) {
                return Ok(InputOutcome::Ignored);
            }
            let Some(index) = self.destination(control) else {
                return Ok(InputOutcome::Ignored);
            };
            let mut extending = false;
            if let Some(range) = &self.ranges
                && !modifiers.control
            {
                extending = modifiers.shift;
                range.select(index, None, extending)?;
            }
            self.choose(
                cx,
                index,
                Gesture::Move {
                    extend: modifiers.shift && !extending,
                    keep: modifiers.control || extending,
                },
            )?;
            return Ok(InputOutcome::Handled);
        }
        // Modified scrolling chords are left to command bindings.
        if cx.modifiers() != crate::Modifiers::default() {
            return Ok(InputOutcome::Ignored);
        }
        let old = self.offset.get();
        let page = f64::from(self.main() * scrollbar::PAGE_STEP_FRACTION);
        let step = f64::from(self.axis().item_extent());
        let (forward, backward) = if self.horizontal {
            (KeyCode::ArrowRight, KeyCode::ArrowLeft)
        } else {
            (KeyCode::ArrowDown, KeyCode::ArrowUp)
        };
        let next = if control == forward {
            old + step
        } else if control == backward {
            old - step
        } else {
            match control {
                KeyCode::PageDown => old + page,
                KeyCode::PageUp => old - page,
                KeyCode::Home => 0.0,
                KeyCode::End => self.axis().extent(),
                _ => return Ok(InputOutcome::Ignored),
            }
        };
        Ok(if self.scroll(cx, next, ChangeOrigin::User)? {
            InputOutcome::Handled
        } else {
            InputOutcome::Ignored
        })
    }

    fn reveal(&mut self, cx: &mut EventContext, rect: Rect) -> Result<bool, RuntimeError> {
        // Compared in local pixels, where the scroll offset is measured.
        let (Some(size), Some(rect)) = (cx.size(), cx.to_local_rect(rect)) else {
            return Ok(false);
        };
        let (start, extent, target, length) = if self.horizontal {
            (0.0, size.width(), rect.x(), rect.width())
        } else {
            (0.0, size.height(), rect.y(), rect.height())
        };
        let delta = scrollbar::reveal_delta(start, extent, target, length);
        self.scroll(
            cx,
            self.offset.get() + f64::from(delta),
            ChangeOrigin::Reveal,
        )
    }

    fn hit_test_foreground(&self, point: Point) -> bool {
        self.overflows() && self.bar().is_ok_and(|bar| bar.track.contains(point))
    }

    fn input_reset(&mut self) {
        self.range_drag = None;
        self.drag = None;
        self.armed = None;
        self.bar_hover = false;
        self.hovered_point = None;
        // Hiding ends a drop indication without a `Leave`. A pending
        // autoscroll tick then finds nothing to do and stops.
        self.mark = None;
        self.autoscroll = 0.0;
    }

    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.set_bar_hover(cx, false);
            self.set_row_hover(cx, None);
        }
    }

    fn drag_event(
        &mut self,
        cx: &mut EventContext,
        event: &DragEvent<'_>,
    ) -> Result<DropResponse, RuntimeError> {
        let Some(items) = event.payload().downcast_ref::<ListDragItems>() else {
            return Ok(DropResponse::Rejected);
        };
        if !self.reorder_allowed || self.reorder.is_none() || event.phase() == DragPhase::Leave {
            self.end_drop_indication(cx);
            return Ok(DropResponse::Rejected);
        }
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(DropResponse::Rejected);
        };
        // A list above the target scrolls at its edges and marks nothing.
        let candidate = event.role() == DragRole::Candidate;
        let placement = candidate
            .then(|| self.placement_at(items.keys(), point))
            .flatten();
        if event.phase() == DragPhase::Drop {
            self.end_drop_indication(cx);
            let Some(placement) = placement else {
                return Ok(DropResponse::Forbidden);
            };
            let position = placement.position;
            let internal = *event.source() == cx.id();
            let Some(reorder) = &mut self.reorder else {
                return Ok(DropResponse::Rejected);
            };
            let performed = reorder(
                cx,
                &ListDrop {
                    items: items.keys(),
                    position,
                    operation: event.preferred(),
                    internal,
                },
            )?;
            return Ok(if performed {
                DropResponse::Accepted(event.preferred())
            } else {
                DropResponse::Rejected
            });
        }
        let mark = placement.as_ref().map(|placement| placement.mark);
        if self.mark != mark {
            self.mark = mark;
            cx.invalidate(Invalidation::Paint);
        }
        let speed = self.autoscroll_at(point);
        if speed != 0.0 && self.autoscroll == 0.0 {
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        } else if speed == 0.0 && self.autoscroll != 0.0 {
            cx.cancel_timer();
        }
        self.autoscroll = speed;
        Ok(if candidate && placement.is_none() {
            DropResponse::Forbidden
        } else {
            DropResponse::Accepted(event.preferred())
        })
    }

    fn drag_finished(&mut self, cx: &mut EventContext, _: DragOutcome) -> Result<(), RuntimeError> {
        self.reordering = false;
        self.armed = None;
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }

    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(point) = self.range_drag.as_ref().and_then(|d| d.pointer) {
            return self.extend_drag(cx, point, true);
        }
        if self.autoscroll == 0.0 || !cx.drag_active() {
            self.autoscroll = 0.0;
            return Ok(());
        }
        // The rows move under a still pointer, so the runtime resolves the drag
        // again after this layout and the insertion line follows.
        if self.scroll(
            cx,
            self.offset.get() + f64::from(self.autoscroll),
            ChangeOrigin::User,
        )? {
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        } else {
            self.autoscroll = 0.0;
        }
        Ok(())
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        if self.ranges.is_none()
            && self.selected.is_empty()
            && self.hovered_point.is_none()
            && self.markers.is_none()
        {
            return Ok(());
        }
        let bounds = Rect::from_size(painter.size());
        let hovered_index = self.hovered_point.and_then(|point| self.item_at(point));
        let thickness = 2. * painter.metric(MetricRole::FocusWidth);
        for (index, key) in &self.mounted {
            let selected = self.selected.contains(key);
            let hovered = hovered_index == Some(*index);
            let marker = self.markers.as_ref().and_then(|markers| markers.get(key));
            if self.ranges.is_none() && !selected && !hovered && marker.is_none() {
                continue;
            }
            let slot = self.slot(*index)?;
            if selected || hovered {
                painter.fill_rect(
                    slot.intersection(bounds),
                    painter.color(if selected && self.focused {
                        ColorRole::SelectionFocused
                    } else if selected {
                        ColorRole::Selection
                    } else {
                        ColorRole::SurfaceHover
                    }),
                );
            }
            if let Some(range) = &self.ranges {
                range.paint(painter, *index, slot.intersection(bounds))?;
            }
            // Paint below children so an editor or a table cell always has
            // its whole focus outline, even at the edge of the viewport.
            if let Some(role) = marker {
                let [x, y, w, h] = slot.values();
                let stripe = if self.horizontal {
                    Rect::new(x, y, w, thickness.min(h))?
                } else {
                    Rect::new(x, y, thickness.min(w), h)?
                }
                .intersection(bounds);
                if !stripe.is_empty() {
                    painter.fill_rect(stripe, painter.color(*role));
                }
            }
        }
        Ok(())
    }

    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        // While a drop is indicated, it takes precedence over focus.
        if self.focused
            && self.outline
            && self.mark.is_none()
            && let Some(index) = self.active_index
            && let Some((_, key)) = self.mounted.iter().find(|(mounted, _)| *mounted == index)
        {
            let slot = self.slot(index)?.intersection(Rect::from_size(size));
            let multiple = self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.mode() == crate::SelectionMode::Multiple);
            if slot.is_empty() {
            } else if !self.selected.contains(key) {
                painter.focus_ring(slot, Shape::RECTANGLE)?;
            } else if multiple {
                // Among several selected rows the fill cannot tell which one
                // the keyboard acts on; one band in the row's text color can.
                let width = Length::new(painter.metric(MetricRole::FocusWidth))?;
                painter.stroke_shape(
                    slot,
                    Shape::RECTANGLE,
                    width,
                    painter.color(ColorRole::OnSelection),
                )?;
            }
            // A single selection's one selected row shows focus by its fill.
        }
        if let Some(ListDropMark::Into(index)) = self.mark {
            let slot = self.slot(index)?.intersection(Rect::from_size(size));
            if !slot.is_empty() {
                let width = Length::new(painter.metric(MetricRole::FocusWidth))?;
                painter.stroke_shape(
                    slot,
                    Shape::RECTANGLE,
                    width,
                    painter.color(ColorRole::Primary),
                )?;
            }
        }
        if let Some(ListDropMark::Line { boundary, indent }) = self.mark
            && let Some(line) =
                self.insertion_line(boundary, painter.metric(MetricRole::FocusWidth))
        {
            // An indent moves the start of a line across a single vertical
            // lane, which is where an owner such as a tree nests its items.
            let line = if indent > 0.0 && !self.horizontal && self.axis().lanes() == 1 {
                let [x, y, w, h] = line.values();
                let indent = indent.min(w);
                Rect::new(x + indent, y, w - indent, h)?
            } else {
                line
            };
            // Kept inside the list so the first and last boundaries stay visible.
            let [x, y, w, h] = line.values();
            let line = Rect::new(
                x.clamp(0.0, (size.width() - w).max(0.0)),
                y.clamp(0.0, (size.height() - h).max(0.0)),
                w,
                h,
            )?;
            painter.fill_rect(line, painter.color(ColorRole::Primary));
        }
        if self.overflows() {
            let bar = self.bar()?;
            let active = self.bar_hover || self.drag.is_some();
            bar.paint(painter, active);
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        let count = self.axis().count();
        details
            .properties
            .insert("rows".into(), InspectValue::Number(count as f64));
        details.properties.insert(
            "mounted".into(),
            InspectValue::Number(self.mounted.len() as f64),
        );
        details.properties.insert(
            "range_start".into(),
            InspectValue::Number(self.range.0 as f64),
        );
        details.properties.insert(
            "range_end".into(),
            InspectValue::Number(self.range.1 as f64),
        );
        details.properties.insert(
            if self.horizontal {
                "scroll_x"
            } else {
                "scroll_y"
            }
            .into(),
            InspectValue::Number(self.offset.get()),
        );
        details.properties.insert(
            "lanes".into(),
            InspectValue::Number(self.axis().lanes() as f64),
        );
        details.properties.insert(
            "reorderable".into(),
            InspectValue::Bool(self.reorder.is_some() && self.reorder_allowed),
        );
        match self.mark {
            Some(ListDropMark::Line { boundary, .. }) => {
                details.properties.insert(
                    "drop_boundary".into(),
                    InspectValue::Number(boundary as f64),
                );
            }
            Some(ListDropMark::Into(index)) => {
                details
                    .properties
                    .insert("drop_into".into(), InspectValue::Number(index as f64));
            }
            None => {}
        }
        details.validation.interactive = self.focusable();
        // Only part of a long collection is mounted, so the count is reported
        // here rather than left to be counted from the children. The rows are
        // enumerated as items only for a list that opted in, since that asks
        // the source about every row on each inspection.
        // A reorderable list names the action, not the gesture: its items move
        // by drag and, with a selection, by Alt with an arrow.
        let mut semantics = Semantics::new(self.report.unwrap_or(SemanticRole::List))
            .enabled_actions(
                (self.reorder.is_some() && self.reorder_allowed && count > 0)
                    .then_some(SemanticAction::Move),
            );
        if self.report.is_some() {
            semantics = semantics.items(self.reported_items());
        }
        details.semantics = Some(if self.selection.is_some() {
            semantics
                .value(SemanticValue::Choice {
                    selected: self.active_index,
                    count,
                    label: None,
                    group: None,
                })
                .enabled_actions((count > 0).then_some(SemanticAction::Select))
                .enabled_actions(self.overflows().then_some(SemanticAction::Scroll))
        } else {
            semantics
                .value(SemanticValue::Number {
                    value: count as f64,
                    minimum: Some(0.0),
                    maximum: None,
                })
                .enabled_actions(self.overflows().then_some(SemanticAction::Scroll))
        });
        details
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Empty;
    impl ListItems for Empty {
        fn len(&self) -> usize {
            0
        }
        fn key(&self, _: usize) -> Option<String> {
            None
        }
        fn build(&self, _: usize) -> Option<RowItem> {
            None
        }
    }

    #[test]
    fn reveal_request_equality_includes_alignment() {
        let ui = crate::noto_runtime();
        let controller = ListController::new(&ui);
        let _receipt = controller.reveal("item").unwrap();
        let request = controller.reveal.get().unwrap().unwrap();
        let mut other = request.clone();
        assert!(request == other);
        other.alignment = RevealAlignment::Center;
        assert!(request != other);
    }

    #[test]
    fn an_owner_that_adopts_the_callbacks_still_follows_the_item_report() {
        let ui = crate::noto_runtime();
        let items = ui.signal(ListSource::new(Empty));
        let list = |role: Option<SemanticRole>| {
            let list = VirtualList::new(items.read_only(), 10.0)
                .unwrap()
                .owned_callbacks();
            match role {
                Some(role) => list.report_items(role),
                None => list,
            }
        };
        let mut mounted = list(Some(SemanticRole::ListBox));
        assert_eq!(mounted.reconcile(list(None)), None, "no update needed");
        assert_eq!(mounted.report, None, "removed");
        assert_eq!(mounted.reconcile(list(Some(SemanticRole::Menu))), None);
        assert_eq!(mounted.report, Some(SemanticRole::Menu), "set again");
        assert_eq!(
            mounted.inspect().semantics.map(|semantics| semantics.role),
            Some(SemanticRole::Menu)
        );
    }
}
