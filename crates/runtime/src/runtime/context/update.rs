//! The context passed to component updates.

use crate::{
    runtime::{ChildInfo, Invalidation, Node, RuntimeError, WidgetId},
    signal::{ReadSignal, Subscription},
};
use std::{rc::Rc, time::Duration};

/// Dependency collection and scheduling available while refreshing a component.
///
/// A context exists only during one update. Signal reads register a dependency
/// automatically; no subscriber callback runs during a write. Layout/paint are
/// invalidations are coalesced before the separate layout and paint phases.
pub struct UpdateContext {
    pub(in crate::runtime) children: Vec<ChildInfo>,
    pub(in crate::runtime) node: Rc<Node>,
    pub(in crate::runtime) kind: Invalidation,
    pub(in crate::runtime) subscriptions: Vec<Subscription>,
    /// The revisions of the series read so far.
    pub(in crate::runtime) series: Vec<ReadSignal<u64>>,
    pub(in crate::runtime) deadline: Option<Duration>,
}

/// Shows the number of children it describes, not the component or its
/// subscriptions.
impl std::fmt::Debug for UpdateContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateContext")
            .field("children", &self.children.len())
            .finish_non_exhaustive()
    }
}

impl UpdateContext {
    /// Creates a signal on this component's runtime, for a component that
    /// owns local state it creates while it describes its children and has no
    /// [`Runtime`](crate::Runtime) at hand, such as the open state of a `Menu` built
    /// with `Menu::with_state` from [`Component::update`](crate::Component::update).
    ///
    /// The signal is the same type [`Runtime::signal`](crate::Runtime::signal) returns. Creating it
    /// does not subscribe this component; reading it through [`Self::read`]
    /// does, as for any signal.
    /// Its value lives as long as any clone of the handle: the component
    /// usually keeps one in a field or hands it to a child it describes, and
    /// the value is dropped with the last clone, at the latest when the
    /// component and the children holding it are unmounted. A signal created
    /// in every update is a new signal each time, so keep it when state must
    /// survive a description. Reads and writes after the runtime closes fail
    /// with [`RuntimeError::Closed`]. Thread restrictions match
    /// [`Runtime::signal`](crate::Runtime::signal): the handle is UI-thread local.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, ComponentDetails, Element, Runtime, RuntimeError,
    ///     SemanticRole, Semantics, Signal, UpdateContext};
    ///
    /// struct Readout(String);
    /// impl Component for Readout {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         ComponentDetails {
    ///             semantics: Some(Semantics::new(SemanticRole::Label).name(self.0.clone())),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    ///
    /// /// Describes its child once, with state created during that update.
    /// #[derive(Default)]
    /// struct Counter {
    ///     count: Option<Signal<u32>>,
    /// }
    /// impl Component for Counter {
    ///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         if self.count.is_none() {
    ///             let count = cx.signal(3);
    ///             let text = format!("{}", count.get()?);
    ///             self.count = Some(count);
    ///             cx.request_children(vec![Element::new("text", Readout(text))]);
    ///         }
    ///         Ok(())
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("counter", Counter::default()))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let snapshot = ui.inspect();
    /// assert!(snapshot.components.iter().any(|item| item.key == "text"));
    /// # Ok::<(), RuntimeError>(())
    /// ```
    #[must_use]
    pub fn signal<T>(&self, value: T) -> crate::Signal<T> {
        crate::Signal::new(self.node.shared.clone(), value)
    }
    /// A handle through which this component asks for
    /// [`Component::deliver_notifications`](crate::Component::deliver_notifications), also from places without a
    /// context such as [`Component::restore_workspace_state`](crate::Component::restore_workspace_state). Keep it for the
    /// component's lifetime; it never retargets another component.
    #[must_use]
    pub fn notifier(&self) -> crate::Notifier {
        crate::Notifier::new(&self.node)
    }
    /// Cancels this component's pending [`EventContext::set_timer`](crate::EventContext::set_timer) request,
    /// for an update that learns the timer's purpose is gone, such as an
    /// application write that discards a debounced edit. Does nothing without
    /// a pending request. Scheduling a timer still needs an event phase.
    pub fn cancel_timer(&self) {
        self.node.stop_timer();
    }
    /// Requests removal of this component and its descendants after successful
    /// updates, before layout. Requests coalesce by mounted incarnation. A failed
    /// update leaves the request pending for retry; removal uses ordinary gesture,
    /// subscription and focus cleanup. Never removes a later reuse of the key.
    pub fn request_unmount(&mut self) {
        self.node
            .shared
            .requested_removals
            .borrow_mut()
            .insert(self.node.serial, Rc::downgrade(&self.node));
    }

    /// Identity of the component being updated, valid until it is unmounted.
    /// Use it to name this component as the owner of a requested move.
    #[must_use]
    pub fn id(&self) -> WidgetId {
        WidgetId(self.node.clone())
    }

    /// Requests moving a retained subtree to `parent` at `index`, applied after
    /// this flush's updates and before layout.
    ///
    /// This is the deferred form of [`Runtime::reparent`](crate::Runtime::reparent) for components that
    /// restructure their own content, with the same contract: the subtree keeps
    /// its incarnations, local state and focus, and `index` is its insertion
    /// position among the new owner's children. Requests apply in order.
    ///
    /// A container that moves its own described content into an owner it
    /// contains, such as an overflow surface among its children, keeps
    /// that content described by its own description: when an application
    /// describes the container again, a moved child is matched by key where it
    /// is, with its state, and one the description omits unmounts. A container
    /// therefore records the moved children's identities across its own
    /// `Component::reconcile` rather than expecting them back among its
    /// children. `Toolbar` collapses groups into its overflow surface this way.
    /// A request whose child or parent is unmounted before it applies is
    /// discarded; any other rejection is returned from `Runtime::flush`, which
    /// leaves the tree unchanged and keeps the remaining requests queued.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` immediately for a handle from another runtime.
    pub fn request_reparent(
        &mut self,
        child: &WidgetId,
        parent: &WidgetId,
        index: usize,
    ) -> Result<(), RuntimeError> {
        self.node.shared.check_same(&child.0.shared)?;
        self.node.shared.check_same(&parent.0.shared)?;
        self.node.shared.requested_moves.borrow_mut().push((
            Rc::downgrade(&child.0),
            Rc::downgrade(&parent.0),
            index,
        ));
        Ok(())
    }

    /// Requests that this component's children become `children`, applied after
    /// this flush's updates and before layout, exactly as
    /// [`Runtime::reconcile_children`](crate::Runtime::reconcile_children) would: surviving keys keep their retained
    /// component, state, focus and capture, new keys mount and update before
    /// they are measured, and absent keys unmount with ordinary cleanup.
    ///
    /// This is how a container that decides its own content, such as a list
    /// that mounts only the rows near its viewport, changes structure from
    /// `update`. Requests coalesce: a later request from the same component in
    /// the same flush replaces the earlier one. A rejection, such as a duplicate
    /// key, is returned from `Runtime::flush`, which leaves the tree unchanged
    /// and keeps the remaining requests queued. Until a request succeeds,
    /// content search treats a collection offering [`ContentRows`](crate::ContentRows)
    /// as having obsolete retained child subtrees, even when its provider reports
    /// current mounted rows.
    /// A component must converge: the
    /// mounts it requests trigger another update wave inside the same flush,
    /// bounded by [`Runtime::MAX_FLUSH_WAVES`](crate::Runtime::MAX_FLUSH_WAVES).
    ///
    /// The first request makes this component the owner of its children for
    /// the rest of its mount: when an application describes it again, through
    /// [`Runtime::reconcile_children`](crate::Runtime::reconcile_children) on an ancestor, its own `reconcile`
    /// runs but its current children stay mounted with their state, and a
    /// description that gives it children is rejected with
    /// `LayoutError::InvalidChild`, unless it opted into
    /// [`Component::retain_initial_children`](crate::Component::retain_initial_children) at mount; that policy discards
    /// incoming generated descendants before admission.
    pub fn request_children(&mut self, children: Vec<crate::Element>) {
        self.node.self_managed.set(true);
        self.node.children_current.set(false);
        let mut queued = self.node.shared.requested_children.borrow_mut();
        queued.retain(|(owner, _)| owner.as_ptr() != Rc::as_ptr(&self.node));
        queued.push((Rc::downgrade(&self.node), children));
    }

    /// Whether the runtime applied this component's latest
    /// [`Self::request_children`]: false from the request until it is
    /// applied, and after the runtime rejected it (a reconciliation error,
    /// such as a duplicate key, leaves the previous children mounted), until
    /// a later request succeeds; true before any request.
    ///
    /// A component that builds its children from a source, as
    /// `VirtualList` does, reads it to tell a rejected
    /// request from an applied one even when the requested keys equal the
    /// mounted ones, and requests its children again at its next update
    /// instead of assuming they are current. Reading it neither subscribes
    /// nor schedules anything. A rejection fails the flush that applied the
    /// request and does not update the component again by itself: the retry
    /// happens at its next update, from a binding it reads or another
    /// invalidation.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    ///
    /// struct Row;
    /// impl Component for Row {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    ///
    /// /// Requests two children with the same key once, then valid ones, and
    /// /// updates again whenever `tick` changes.
    /// struct Retrying { attempts: u32, tick: ReadSignal<u32> }
    /// impl Component for Retrying {
    ///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         cx.read(&self.tick)?;
    ///         if self.attempts == 0 || !cx.children_adopted() {
    ///             self.attempts += 1;
    ///             let second = if self.attempts == 1 { "a" } else { "b" };
    ///             cx.request_children(vec![
    ///                 Element::new("a", Row),
    ///                 Element::new(second, Row),
    ///             ]);
    ///         }
    ///         Ok(())
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let tick = ui.signal(0_u32);
    /// let id = ui.mount_tree(Element::new("rows", Retrying { attempts: 0, tick: tick.read_only() }))?;
    /// assert!(ui.flush(ui.now()).is_err(), "the duplicate keys are rejected");
    /// // Its next update sees the rejection and requests valid children.
    /// tick.set(1)?;
    /// ui.flush(ui.now())?;
    /// assert_eq!(ui.children(&id)?.len(), 2, "the retry was applied");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn children_adopted(&self) -> bool {
        self.node.children_adopted()
    }

    /// Runtime elapsed time for deterministic shared deadlines, never wall-clock time.
    pub fn now(&self) -> Duration {
        self.node.shared.now.get()
    }
    /// Whether the frontmost pointer target is this component or a descendant.
    /// Reading subscribes this component to ancestry transitions without polling.
    pub fn hovered(&self) -> bool {
        self.node.reads.update.hover.set(true);
        self.node.hover_within.get()
    }
    /// Whether this component or a logical descendant owns keyboard focus.
    /// Reading subscribes to focus-path changes; hidden views defer updates.
    pub fn focus_within(&self) -> bool {
        self.node.reads.update.focus.set(true);
        self.node.focus_within()
    }

    /// Current immediate children, including hidden ones, in logical order.
    /// Structure changes schedule the owner's update; keys never substitute for IDs.
    pub fn children(&self) -> &[ChildInfo] {
        &self.children
    }
    /// Releases this component's capture/edit ownership during a state change such
    /// as disabling resizing. Restore local preferences in the component itself;
    /// this does not invoke `Component::cancel_input` recursively.
    ///
    /// It ends everything this component owns as input context, as focus loss
    /// does: pointer capture it holds is released, parameter edits it began are
    /// cancelled, its pending [`EventContext::set_timer`](crate::EventContext::set_timer) deadline is dropped,
    /// and a drag session it is the source of is cancelled at the next flush.
    /// Restart a timer the component still needs after the change. A drag
    /// another component started, and capture held by another component, are
    /// left alone.
    pub fn cancel_input(&mut self) {
        self.node.lose_context();
    }

    /// Whether this component currently owns keyboard focus.
    #[must_use]
    pub fn focused(&self) -> bool {
        self.node.window().focused_serial() == Some(self.node.serial)
    }
    /// Current logical window extent and native scale (zero-sized until supplied).
    ///
    /// Reading it subscribes this component to window geometry: a resize or a
    /// scale change invalidates it for layout, so its next update sees the new
    /// extent. The subscription lasts until an update that does not read it.
    /// A component that only needs its own size reads the allocation in
    /// `measure`/`arrange` instead, which a resize does not invalidate unless
    /// the size changes.
    #[must_use]
    pub fn viewport(&self) -> crate::Viewport {
        self.node.reads.update.viewport.set(true);
        self.node.window().viewport.get()
    }

    /// Returns the strongest coalesced reason for this update.
    #[must_use]
    pub fn invalidation(&self) -> Invalidation {
        self.kind
    }

    /// Requests measurement and placement after this update, including ancestors
    /// whose preferred sizes can depend on this component. Requests coalesce in
    /// the current flush and do not schedule a second update or a timer.
    /// Use with `read_paint` when only some changes affect geometry, for example
    /// a numeric range acquiring another digit while ordinary values fit the
    /// reserved readout. Unchanged measurements must not request layout.
    pub fn request_layout(&mut self) {
        self.node.invalidate_layout();
    }

    /// Reads a binding and subscribes this component to layout-and-paint changes.
    ///
    /// # Errors
    /// Returns `ForeignRuntime`, `Closed` or `BorrowConflict` for an invalid read.
    pub fn read<T: Clone + 'static>(&mut self, signal: &ReadSignal<T>) -> Result<T, RuntimeError> {
        self.read_kind(signal, Invalidation::Layout)
    }

    /// Reads a binding that changes only presentation inside fixed geometry.
    ///
    /// # Errors
    /// Same read failures as [Self::read]. Component authors must use ordinary
    /// `read` when the value can affect measurements or placement, or explicitly
    /// call `request_layout` on the updates that change geometry.
    pub fn read_paint<T: Clone + 'static>(
        &mut self,
        signal: &ReadSignal<T>,
    ) -> Result<T, RuntimeError> {
        self.read_kind(signal, Invalidation::Paint)
    }

    fn read_kind<T: Clone + 'static>(
        &mut self,
        signal: &ReadSignal<T>,
        kind: Invalidation,
    ) -> Result<T, RuntimeError> {
        self.node.shared.check_same(signal.shared())?;
        let value = signal.get()?;
        self.subscriptions.push(signal.subscribe(&self.node, kind));
        Ok(value)
    }

    /// Reads a series source and subscribes this component to its drains.
    ///
    /// The closure receives the latest status and the retained window, borrowed
    /// for the call so no item is copied. Subscribing is what keeps the source
    /// draining; the subscription declares paint-only invalidation, so a
    /// component whose geometry depends on the data calls
    /// [`Self::request_layout`] itself.
    ///
    /// When an update fails, the series of the last successful one stay
    /// subscribed until the next update, so that no data is lost meanwhile.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for a source of another runtime, or the read
    /// failures of [`SeriesSource::with_window`](crate::SeriesSource::with_window).
    pub fn read_series<T: crate::LiveItem, R>(
        &mut self,
        source: &crate::SeriesSource<T>,
        f: impl FnOnce(&crate::Telemetry<T>, &pert_ui_core::SampleWindow<T>) -> R,
    ) -> Result<R, RuntimeError> {
        self.node.shared.check_same(source.shared())?;
        let revision = source.revision_signal().read_only();
        let _ = self.read_kind(&revision, crate::live_data::series::READ_KIND)?;
        self.series.push(revision);
        source.activate();
        source.with_window(f)
    }

    /// Requests another live presentation update at this window's presentation ceiling.
    ///
    /// Repeat while active; omitting this call stops animation. All requests in
    /// one flush share a deadline. Missed frames skip ahead without catch-up.
    /// Hidden, fully clipped and unmounted components have no live deadline.
    /// Revealing a retained component restarts its presentation. Unknown display
    /// rates use 60 Hz; see
    /// [`HostIntegration::set_presentation_rate`](crate::host::HostIntegration::set_presentation_rate).
    ///
    /// # Errors
    /// Returns `Exhausted` if elapsed time cannot represent the next deadline.
    pub fn animate(&mut self) -> Result<(), RuntimeError> {
        self.node.animated.set(true);
        self.wake_after(self.node.presentation_interval())
    }

    /// Requests a one-shot wake for a meaningful delay, such as a caret blink.
    ///
    /// This extension is for component authors; normal live displays use `animate`.
    /// Multiple requests keep the earliest deadline. No wall-clock timer is started.
    ///
    /// # Errors
    /// Returns `ZeroDelay` for zero or `Exhausted` if the deadline overflows.
    pub fn wake_after(&mut self, delay: Duration) -> Result<(), RuntimeError> {
        let deadline = self.node.deadline_after(delay)?;
        self.deadline = Some(self.deadline.map_or(deadline, |old| old.min(deadline)));
        Ok(())
    }
}
