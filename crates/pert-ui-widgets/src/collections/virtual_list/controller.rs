//! Scrolling, revealing and following a list from outside it.

use crate::{
    ChangeOrigin, ColorRole, ListRevealReceipt, ListRevealStatus, ReadSignal, RevealAlignment,
    RuntimeError, Signal,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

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
    pub(crate) fn same_view(self, other: Self) -> bool {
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

pub(super) enum Notice {
    Selection(Option<crate::ListSelectionChange>),
    Scroll,
    MountedCount,
}

#[derive(Default)]
pub(super) struct ScrollState {
    pub(crate) seen: Option<u64>,
    pub(crate) awaiting_viewport: Cell<bool>,
    pub(crate) follow: Cell<ListFollow>,
    pub(crate) origin: Cell<Option<ChangeOrigin>>,
    pub(crate) last: Cell<Option<ListScroll>>,
    pub(crate) mounted: Cell<Option<usize>>,
    pub(crate) count_pending: Cell<bool>,
    pub(crate) pending: Cell<bool>,
}

/// Navigates and marks [`VirtualList`](crate::VirtualList) items by key and observes or follows scrolling.
///
/// Created with [`Self::new`] and handed to the list with
/// [`VirtualList::controller`](crate::VirtualList::controller). A reveal is a request: the list resolves the key
/// through [`ListItems::index_of`](crate::ListItems::index_of) at its next update, scrolls so the row is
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
    pub(crate) reveal: Signal<Option<RevealRequest>>,
    pub(crate) follow: Signal<(u64, bool)>,
    pub(crate) position: Signal<Option<ListScroll>>,
    pub(crate) mounted: Signal<Option<usize>>,
    pub(crate) markers: Signal<Rc<HashMap<String, ColorRole>>>,
}

/// Shows no pending request; a reveal reports through its receipt.
impl std::fmt::Debug for ListController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListController").finish_non_exhaustive()
    }
}

/// One keyed reveal request with the receipt it completes.
#[derive(Clone)]
pub(crate) struct RevealRequest {
    pub(crate) serial: u64,
    pub(crate) key: String,
    pub(crate) alignment: RevealAlignment,
    pub(crate) receipt: ListRevealReceipt,
    /// Whether a list over the controller has taken the request.
    pub(crate) claimed: Rc<Cell<bool>>,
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
    /// Leave space at that edge for the stripe (twice [`MetricRole::FocusWidth`](crate::MetricRole::FocusWidth))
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
    /// overscan and rows retained for focus, capture or [`VirtualList::keep_mounted`](crate::VirtualList::keep_mounted).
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
    /// The list scrolls as little as possible. An estimated list keeps the row
    /// in view while the lines around it are measured, as described for
    /// [`Self::reveal_aligned`].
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
