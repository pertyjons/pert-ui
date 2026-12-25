//! The contexts passed to component updates and events.

use super::{
    component::{ChildInfo, Invalidation},
    error::RuntimeError,
    node::{ContextLoss, Node, WidgetId},
};
use crate::signal::{ReadSignal, Subscription};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
    time::Duration,
};

/// Dependency collection and scheduling available while refreshing a component.
///
/// A context exists only during one update. Signal reads register a dependency
/// automatically; no subscriber callback runs during a write. Layout/paint are
/// invalidations are coalesced before the separate layout and paint phases.
pub struct UpdateContext {
    pub(super) children: Vec<ChildInfo>,
    pub(super) node: Rc<Node>,
    pub(super) kind: Invalidation,
    pub(super) subscriptions: Vec<Subscription>,
    /// The revisions of the series read so far.
    pub(super) series: Vec<ReadSignal<u64>>,
    pub(super) deadline: Option<Duration>,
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
    /// Cancels this component's pending [`EventContext::set_timer`] request,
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
        if !Rc::ptr_eq(&self.node.shared, &child.0.shared)
            || !Rc::ptr_eq(&self.node.shared, &parent.0.shared)
        {
            return Err(RuntimeError::ForeignRuntime);
        }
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
        self.node.hover_reader.set(true);
        self.node.hover_within.get()
    }
    /// Whether this component or a logical descendant owns keyboard focus.
    /// Reading subscribes to focus-path changes; hidden views defer updates.
    pub fn focus_within(&self) -> bool {
        self.node.focus_update_reader.set(true);
        let mut focused = self
            .node
            .window()
            .focus_node
            .borrow()
            .as_ref()
            .and_then(Weak::upgrade);
        while let Some(node) = focused {
            if node.serial == self.node.serial {
                return true;
            }
            focused = node.presentation_parent();
        }
        false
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
    /// cancelled, its pending [`EventContext::set_timer`] deadline is dropped,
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
        self.node.window().focused.get() == Some(self.node.serial)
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
        self.node.viewport_update.set(true);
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
        if !Rc::ptr_eq(&self.node.shared, signal.shared()) {
            return Err(RuntimeError::ForeignRuntime);
        }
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
        if !Rc::ptr_eq(&self.node.shared, source.shared()) {
            return Err(RuntimeError::ForeignRuntime);
        }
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
        if delay.is_zero() {
            return Err(RuntimeError::ZeroDelay);
        }
        let deadline = self
            .node
            .shared
            .now
            .get()
            .checked_add(delay)
            .ok_or(RuntimeError::Exhausted)?;
        self.deadline = Some(self.deadline.map_or(deadline, |old| old.min(deadline)));
        Ok(())
    }
}

/// Editing context scoped to one visible mounted component's event.
///
/// Created by [`Runtime::event`](crate::Runtime::event). Parameter gestures begun here are cancelled on
/// focus loss, hiding, unmount or runtime drop, even if a gesture handle survives.
pub struct EventContext {
    pub(crate) node: Rc<Node>,
}

/// Shows nothing of the component it is scoped to.
impl std::fmt::Debug for EventContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventContext").finish_non_exhaustive()
    }
}

impl EventContext {
    /// Creates a signal in this component's runtime, for state a component
    /// creates while it reacts to input, such as a menu it builds on demand.
    ///
    /// It is the same signal [`Runtime::signal`](crate::Runtime::signal) and [`UpdateContext::signal`]
    /// create, with the same lifetime: the value lives as long as any clone of
    /// the handle, which is UI-thread local. Reads and writes after the runtime
    /// closes fail with [`RuntimeError::Closed`].
    #[must_use]
    pub fn signal<T>(&self, value: T) -> crate::Signal<T> {
        crate::Signal::new(self.node.shared.clone(), value)
    }
    /// Prepares text with the shared cache and current scale/style for hit testing
    /// or validation before a committed edit. Width is optional logical pixels.
    /// Returns the same bounded text errors as `MeasureContext::text`; this does
    /// not register layout dependencies or schedule rendering.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Text`] with [`TextError::NoFont`](crate::TextError::NoFont)
    /// when no font is available for `format`'s role,
    /// [`TextError::Geometry`](crate::TextError::Geometry) for invalid geometry (a
    /// non-finite or negative width or a zero font size),
    /// [`TextError::Font`](crate::TextError::Font) for an unreadable font, or
    /// [`TextError::TooLarge`](crate::TextError::TooLarge) for a result beyond a
    /// [`TextLimit`](crate::TextLimit); [`RuntimeError::TextEdit`] with
    /// [`TextEditError::TooLarge`](crate::TextEditError::TooLarge) for text longer than
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES); and
    /// [`RuntimeError::BorrowConflict`] when text is prepared reentrantly.
    pub fn text(
        &self,
        text: &str,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
    ) -> Result<crate::TextLayout, RuntimeError> {
        let format = format.into();
        let size = self
            .node
            .shared
            .theme
            .borrow()
            .active_metrics()
            .metric(format.metric());
        self.node.shared.text.prepare(
            text,
            crate::text::TextRequest::new(format, size, &Cell::new(0))
                .width(width)
                .scale(self.node.raster_scale()),
        )
    }

    /// Shapes a paragraph for input handling, without scheduling layout.
    /// Width is in logical pixels. Use the same settings as during arrangement.
    ///
    /// # Errors
    /// As [`MeasureContext::paragraph`](crate::MeasureContext::paragraph).
    pub fn paragraph(
        &self,
        text: &str,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
        direction: crate::ParagraphDirection,
    ) -> Result<crate::ParagraphLayout, RuntimeError> {
        let format = format.into();
        let size = self
            .node
            .shared
            .theme
            .borrow()
            .active_metrics()
            .metric(format.metric());
        self.node.shared.text.with_service(|s| {
            s.paragraph(
                text,
                crate::text::TextRequest::new(format, size, &Cell::new(0))
                    .width(width)
                    .scale(self.node.raster_scale()),
                direction,
            )
        })
    }
    /// Whether `signal` belongs to the same runtime as this event context.
    #[must_use]
    pub fn owns_signal<T>(&self, signal: &crate::Signal<T>) -> bool {
        Rc::ptr_eq(&self.node.shared, signal.shared())
    }
    /// Current runtime elapsed time, for deterministic input timing such as
    /// double-click recognition. Native hosts advance this when dispatching events.
    ///
    /// It is the runtime's time, which only [`Runtime::flush`](crate::Runtime::flush) and
    /// [`HostIntegration::service_application`](crate::host::HostIntegration::service_application)
    /// advance: input dispatched without one of
    /// them in between shares one instant. A headless host or test therefore
    /// advances time, for example by flushing with a later time, before the
    /// next input, as here, where two presses half a second apart are not a
    /// double click and two presses in one instant are.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::testing::HostIntegration;
    /// use pert_ui::{component::*, prelude::*};
    /// use std::{cell::Cell, rc::Rc, time::Duration};
    /// struct Clicks { last: Option<Duration>, doubles: Rc<Cell<u32>> }
    /// impl Component for Clicks {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn pointer_input(&mut self, cx: &mut EventContext, event: PointerEvent)
    ///         -> Result<InputOutcome, RuntimeError> {
    ///         if event.kind() != PointerKind::Press(PointerButton::Primary) {
    ///             return Ok(InputOutcome::Ignored);
    ///         }
    ///         let now = cx.now();
    ///         if self.last.is_some_and(|last| now - last <= Duration::from_millis(400)) {
    ///             self.doubles.set(self.doubles.get() + 1);
    ///             self.last = None;
    ///         } else {
    ///             self.last = Some(now);
    ///         }
    ///         Ok(InputOutcome::Handled)
    ///     }
    /// }
    /// let doubles = Rc::new(Cell::new(0));
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("area", Clicks { last: None, doubles: doubles.clone() }))?;
    /// let press = |ui: &mut Runtime| -> Result<(), RuntimeError> {
    ///     let at = Point::new(10.0, 10.0)?;
    ///     ui.pointer_input(PointerEvent::new(at, PointerKind::Press(PointerButton::Primary)))?;
    ///     ui.pointer_input(PointerEvent::new(at, PointerKind::Release(PointerButton::Primary)))?;
    ///     Ok(())
    /// };
    /// ui.flush(Duration::ZERO)?;
    /// press(&mut ui)?;
    /// ui.flush(Duration::from_millis(500))?; // the clock moves here
    /// press(&mut ui)?;
    /// assert_eq!(doubles.get(), 0);
    /// press(&mut ui)?; // same instant as the previous press
    /// assert_eq!(doubles.get(), 1);
    /// ui.service_application(Duration::from_millis(1500))?; // also moves the clock
    /// press(&mut ui)?;
    /// press(&mut ui)?;
    /// assert_eq!(doubles.get(), 2);
    /// assert_eq!(ui.now(), Duration::from_millis(1500));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn now(&self) -> Duration {
        self.node.shared.now.get()
    }
    /// Converts a window-logical position into this component's local space.
    ///
    /// Pointer positions and component bounds share the window-logical space. A
    /// component reaches its own coordinates by subtracting its displayed origin
    /// and, inside a [view transform](crate::ViewTransform), dividing by the
    /// accumulated scale. This is that conversion, so the rule lives in one place
    /// rather than in every widget that handles a pointer:
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// # use pert_ui::component::*;
    /// # struct W;
    /// # impl Component for W {
    /// # fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// fn pointer_input(&mut self, cx: &mut EventContext, e: PointerEvent)
    ///     -> Result<InputOutcome, RuntimeError> {
    ///     if let Some(local) = cx.to_local(e.position()) {
    ///         let _ = local.x();
    ///     }
    ///     Ok(InputOutcome::Handled)
    /// }
    /// # }
    /// ```
    ///
    /// Returns `None` before this component has been arranged, since it then has no
    /// origin to subtract. The result may fall outside the component's own bounds,
    /// which is normal while it holds a pointer capture and the pointer leaves it;
    /// callers that need containment test it themselves.
    #[must_use]
    pub fn to_local(&self, point: crate::Point) -> Option<crate::Point> {
        self.node.window_to_local(point)
    }
    /// Converts a window-logical displacement, such as the difference between two
    /// pointer positions, into this component's local pixels.
    ///
    /// Outside a [view transform](crate::ViewTransform) the two are equal. Inside
    /// one, a drag of ten window pixels over content shown at 200% moves five
    /// local pixels. Thresholds that describe the hand rather than the content,
    /// such as a click or drag distance, stay in window pixels.
    ///
    /// A displacement too large to express at a deeply nested small scale
    /// saturates at the largest finite value with its sign.
    #[must_use]
    pub fn to_local_delta(&self, delta: crate::Point) -> crate::Point {
        let scale = f64::from(self.node.scale.get());
        let largest = f64::from(f32::MAX);
        let local = |value: f32| (f64::from(value) / scale).clamp(-largest, largest) as f32;
        crate::Point::new(local(delta.x()), local(delta.y())).unwrap_or(delta)
    }
    /// Converts a window-logical rectangle, such as the one
    /// [`Component::reveal`](crate::Component::reveal) receives, into this component's local space, where
    /// it compares with [`Self::size`]. `None` before this component is arranged.
    #[must_use]
    pub fn to_local_rect(&self, rect: crate::Rect) -> Option<crate::Rect> {
        let origin = self
            .node
            .window_to_local(crate::Point::new(rect.x(), rect.y()).ok()?)?;
        let scale = self.node.scale.get();
        crate::Rect::new(
            origin.x(),
            origin.y(),
            rect.width() / scale,
            rect.height() / scale,
        )
        .ok()
    }
    /// This component's origin in its presentation parent's content space: the
    /// position the parent's `arrange` gave it, whatever view transforms apply.
    /// `None` at a root or before layout.
    #[must_use]
    pub fn position_in_parent(&self) -> Option<crate::Point> {
        let parent = self.node.presentation_parent()?;
        let [x, y, _, _] = self.node.bounds.get()?.values();
        let [px, py, _, _] = parent.bounds.get()?.values();
        let content = f64::from(parent.content_scale.get());
        let parent_scale = f64::from(parent.scale.get());
        // The parent's view offset is whatever separates its origin from the
        // origin of its content; recover the content position from the scales.
        let offset = parent.view_offset.get();
        crate::Point::new(
            ((f64::from(x) - f64::from(px) - parent_scale * f64::from(offset.x())) / content)
                as f32,
            ((f64::from(y) - f64::from(py) - parent_scale * f64::from(offset.y())) / content)
                as f32,
        )
        .ok()
    }
    /// Last successful allocation of the presentation parent in the parent's own
    /// local pixels, the space [`Self::position_in_parent`] is measured in when
    /// the parent applies no view transform of its own.
    #[must_use]
    pub fn parent_size(&self) -> Option<crate::Size> {
        self.node.presentation_parent()?.size.get()
    }
    /// Accumulated [view scale](crate::ViewTransform) of this component's local
    /// space: window-logical pixels per local pixel, 1 outside any view transform.
    #[must_use]
    pub fn view_scale(&self) -> f32 {
        self.node.scale.get()
    }
    /// Last successful allocation in this component's own local pixels, absent
    /// before the component's first layout. Use this, not [`Self::bounds`], for
    /// local geometry: `bounds` is the window rectangle, which a view transform
    /// scales.
    #[must_use]
    pub fn size(&self) -> Option<crate::Size> {
        self.node.size.get()
    }

    /// Queues a text command for another component's own text, such as a
    /// context-menu item acting on the editor it was opened from, or a list's
    /// activation beginning the rename of a row's label.
    ///
    /// The runtime delivers it to [`Component::text_command`](crate::Component::text_command) in the event phase of
    /// this flush, in request order, so the receiving editor may commit edits as it
    /// does for key input. The clipboard is not read here, and only two
    /// commands request focus: [`TextCommand::BeginEdit`](crate::TextCommand::BeginEdit)
    /// moves it into the editing part, and
    /// [`TextCommand::DiscardDraft`](crate::TextCommand::DiscardDraft), when it
    /// ends an in-place session (such as an `InlineText`'s)
    /// whose editor holds focus, returns it to the owning control, as Escape
    /// does; an `InlineText` in
    /// row mode, which is not focusable at rest,
    /// requests none, and focus falls back to its nearest focusable ancestor,
    /// such as its list, as when Escape ends the session. Either request
    /// settles at the end of the same flush when that flush succeeds, as
    /// [`Self::request_focus`] describes. Routing
    /// follows [`Runtime::text_command`](crate::Runtime::text_command): a target that is not an editor passes
    /// the command on to the focused component inside its subtree.
    /// A request whose target is unmounted or hidden before it applies is dropped;
    /// a target blocked by current modality returns `ModalBlocked` from the flush
    /// without reading the clipboard or changing the editor. The refused request
    /// is spent and later requests remain queued.
    /// An error from the target propagates from `Runtime::flush` and leaves the
    /// remaining requests queued. Requesting a command for a component that is not
    /// an editor is not an error and does nothing.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` immediately for a handle from another runtime.
    pub fn request_text_command(
        &mut self,
        target: &WidgetId,
        command: crate::TextCommand,
    ) -> Result<(), RuntimeError> {
        if !Rc::ptr_eq(&self.node.shared, &target.0.shared) {
            return Err(RuntimeError::ForeignRuntime);
        }
        self.node
            .shared
            .requested_text_commands
            .borrow_mut()
            .push((Rc::downgrade(&target.0), command));
        Ok(())
    }
    /// Reads the host clipboard on the UI thread.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; `BorrowConflict` when
    /// called from inside the clipboard service;
    /// [`ClipboardError::Unavailable`](crate::ClipboardError::Unavailable) when no service
    /// is installed; and the service's own [`ClipboardError`](crate::ClipboardError), such
    /// as `NoText` or `Busy`.
    pub fn clipboard_text(&self) -> Result<String, RuntimeError> {
        self.node.shared.clipboard_read()
    }
    /// Writes the host clipboard on the UI thread. Cut should modify its binding
    /// only after this succeeds.
    ///
    /// # Errors
    /// As [`Self::clipboard_text`]; the service reports a failed write as its own
    /// [`ClipboardError`](crate::ClipboardError).
    pub fn set_clipboard_text(&self, text: &str) -> Result<(), RuntimeError> {
        self.node.shared.clipboard_write(text)
    }

    /// Current physical modifier state, including keys held before focus arrived.
    /// Window focus loss clears it independently of component gesture ownership.
    #[must_use]
    pub fn modifiers(&self) -> crate::Modifiers {
        self.node.shared.modifiers.get()
    }
    /// Identity of this event recipient, valid until unmount.
    #[must_use]
    pub fn id(&self) -> WidgetId {
        WidgetId(self.node.clone())
    }
    /// Enables/disables profiling from a UI event, retaining completed statistics.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase.
    pub fn set_profiling(&self, enabled: bool) -> Result<(), RuntimeError> {
        self.node.shared.writable()?;
        self.node.shared.profiler.enable(enabled);
        Ok(())
    }
    /// Captures completed timing scopes without polling or live runtime handles.
    #[must_use]
    pub fn profile(&self) -> crate::ProfileSnapshot {
        self.node.shared.profiler.snapshot()
    }
    /// Clears completed and in-flight timings while preserving profiling enablement.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase.
    pub fn clear_profile(&self) -> Result<(), RuntimeError> {
        self.node.shared.writable()?;
        self.node.shared.profiler.clear();
        Ok(())
    }
    /// A handle through which this component asks for
    /// [`Component::deliver_notifications`](crate::Component::deliver_notifications); see [`UpdateContext::notifier`].
    #[must_use]
    pub fn notifier(&self) -> crate::Notifier {
        crate::Notifier::new(&self.node)
    }
    /// Requests focus for this recipient after pending updates and layout complete.
    /// The request is ignored if it becomes hidden, unmounted or nonfocusable.
    /// A recipient hidden only until an ancestor's update still pending in the
    /// same flush shows it, such as an editor its owner reveals, keeps the
    /// request until that update has run, so focus moves when the flush
    /// settles successfully. A flush that fails first leaves the request
    /// pending with that update, and a later flush retries both. A focus
    /// restoration meanwhile cancels it, except that a focused component
    /// containing the recipient, as a label contains its editor, keeps focus
    /// for the transfer even when it stopped being focusable to make it.
    /// Multiple requests before a flush use the latest recipient; IDs are never retargeted.
    /// Explicit focus transfers and window focus loss cancel any older request.
    pub fn request_focus(&self) {
        *self.node.window().requested_focus.borrow_mut() = Some(Rc::downgrade(&self.node));
        self.node.window().requested_within.set(false);
        self.node.invalidate(Invalidation::Paint);
    }
    /// Requests focus for another mount, under the rules of [`Self::request_focus`]:
    /// it moves after pending updates and layout complete, and is ignored if the
    /// target is then hidden, unmounted, nonfocusable or outside an open modal
    /// surface. The request belongs to the target's native window and replaces an
    /// earlier pending request there.
    ///
    /// This is how application coordination, such as a form sending the user to
    /// its first field in error from a submit callback, moves focus without access
    /// to the `Runtime`. The ID is never retargeted: a control mounted later under
    /// the same key is a different identity and is not focused.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for an ID of another runtime.
    pub fn request_focus_for(&self, target: &WidgetId) -> Result<(), RuntimeError> {
        if !Rc::ptr_eq(&self.node.shared, &target.0.shared) {
            return Err(RuntimeError::ForeignRuntime);
        }
        *target.0.window().requested_focus.borrow_mut() = Some(Rc::downgrade(&target.0));
        target.0.window().requested_within.set(false);
        target.0.invalidate(Invalidation::Paint);
        Ok(())
    }
    /// Requests focus for the first focusable component inside another mount,
    /// in Tab order, or for the mount itself when it is focusable, under the
    /// rules of [`Self::request_focus_for`]: it moves after pending updates and
    /// layout complete, replaces an earlier pending request in the target's
    /// window, and is ignored if the target is then hidden or unmounted, or
    /// holds no visible focusable component that an open modal surface allows.
    ///
    /// It returns focus to a region whose components the caller does not know,
    /// as a tool window does when Escape sends the user back to the main
    /// content: the target is the region's container, which need not be
    /// focusable itself.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for an ID of another runtime.
    pub fn request_focus_within(&self, target: &WidgetId) -> Result<(), RuntimeError> {
        self.request_focus_for(target)?;
        target.0.window().requested_within.set(true);
        Ok(())
    }
    /// Last successful allocation in window-logical coordinates, absent before
    /// the component's first layout. Inside a
    /// [view transform](crate::ViewTransform) its extent is the displayed one;
    /// [`Self::size`] is the local allocation.
    #[must_use]
    pub fn bounds(&self) -> Option<crate::Rect> {
        self.node.bounds.get()
    }
    /// Last successful allocation of the logical parent, or None at a root.
    /// Coordinates are logical window pixels, like [`Self::bounds`].
    #[must_use]
    pub fn parent_bounds(&self) -> Option<crate::Rect> {
        self.node
            .presentation_parent()
            .and_then(|node| node.bounds.get())
    }
    /// Whether this recipient currently has keyboard focus.
    #[must_use]
    pub fn focused(&self) -> bool {
        self.node.window().focused.get() == Some(self.node.serial)
    }
    /// Whether the current pointer is inside this component's effective clip.
    #[must_use]
    pub fn pointer_inside(&self) -> bool {
        match (
            self.node.clip.get(),
            self.node.window().pointer_position.get(),
        ) {
            (Some(rect), Some(point)) => rect.contains(point),
            _ => false,
        }
    }
    /// The latest pointer position in this recipient's window, in window
    /// coordinates, or `None` before the first pointer event or after the
    /// pointer left the window.
    ///
    /// Pointer callbacks receive their position with the event. This is for
    /// work that another input triggers, such as re-checking which part of a
    /// component is under a stationary pointer after Escape cancels a drag.
    /// Convert it with [`Self::to_local`]; combine it with
    /// [`Self::pointer_inside`] to ignore a pointer over clipped-away parts.
    #[must_use]
    pub fn pointer_position(&self) -> Option<crate::Point> {
        self.node.window().pointer_position.get()
    }
    /// Keeps subsequent pointer events on this recipient until release/context loss.
    ///
    /// # Errors
    /// Returns [`RuntimeError::CaptureUnavailable`] when no pointer button is held or
    /// another component owns the capture.
    pub fn capture_pointer(&self) -> Result<(), RuntimeError> {
        if self.node.window().held_buttons.get() == 0
            || self
                .node
                .window()
                .capture
                .get()
                .is_some_and(|id| id != self.node.serial)
        {
            return Err(RuntimeError::CaptureUnavailable);
        }
        self.node.input_cancelled.set(false);
        self.node.window().capture.set(Some(self.node.serial));
        Ok(())
    }
    /// Releases this recipient's pointer capture, if any.
    pub fn release_pointer(&self) {
        if self.node.window().capture.get() == Some(self.node.serial) {
            self.node.window().capture.set(None);
        }
    }

    /// Invalidates retained local component data changed directly in an event.
    ///
    /// Signal bindings already invalidate automatically. Component authors use
    /// this for private state, requesting `Layout` when measurements can change.
    /// Invalidate only when that state changed: a layout is followed by a
    /// repeated pointer move ([`PointerEvent::is_refresh`](crate::PointerEvent::is_refresh)),
    /// so a move handler that invalidates layout unconditionally, or causes
    /// another layout through what it writes, never settles.
    pub fn invalidate(&self, kind: Invalidation) {
        self.node.invalidate(kind);
    }

    /// Schedules one event-phase wake for this recipient after `delay`.
    ///
    /// The runtime calls [`Component::timer_elapsed`](crate::Component::timer_elapsed) with an `EventContext` in the
    /// first flush at or after the deadline, before that flush's updates. A timed
    /// gesture such as a held step repeat or auto-scroll may therefore write
    /// bindings and commit parameter edits on time, exactly like ordinary input.
    /// [`UpdateContext::animate`] and [`UpdateContext::wake_after`] remain the
    /// presentation-only deadlines and are unaffected by this timer.
    ///
    /// A component owns at most one timer; this replaces a pending one. Repeat the
    /// call inside the callback to continue a repeat. Missed deadlines produce one
    /// call without catch-up, and the deterministic elapsed clock, not wall-clock
    /// time, decides eligibility: no OS timer or background executor is started,
    /// and the host wakes at [`Runtime::next_deadline`](crate::Runtime::next_deadline). The timer is cancelled
    /// with this component's input context, so focus loss, hiding, unmounting,
    /// presentation movement and `HostIntegration::cancel_input` all stop it. An Escape
    /// press that reaches the focused component's ordinary delivery stops it
    /// silently, without [`Component::cancel_input`](crate::Component::cancel_input). An earlier consumer of
    /// Escape (a drag, delayed help, an editor, an open surface; see
    /// [`Runtime::key_input`](crate::Runtime::key_input)) skips that step, so the timer keeps running
    /// unless the consumer's own lifecycle stops it, as closing a surface does
    /// for the components it hides. A hidden or removed component never
    /// receives the call.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, EventContext, InputOutcome, KeyAction,
    ///     KeyCode, KeyEvent, KeyTransition, KeyboardState, Runtime, RuntimeError, Signal,
    ///     UpdateContext};
    /// use std::time::Duration;
    ///
    /// struct HeldStep(Signal<i32>);
    /// impl Component for HeldStep {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn focusable(&self) -> bool { true }
    ///     fn keyboard_event(
    ///         &mut self,
    ///         cx: &mut EventContext,
    ///         event: KeyEvent,
    ///         _: &KeyboardState,
    ///     ) -> Result<InputOutcome, RuntimeError> {
    ///         match event.transition {
    ///             // The press saves one step and arms the repeat.
    ///             KeyTransition::Pressed => {
    ///                 self.0.set(self.0.get()? + 1)?;
    ///                 cx.set_timer(Duration::from_millis(400))?;
    ///             }
    ///             KeyTransition::Released | KeyTransition::UnmatchedRelease => cx.cancel_timer(),
    ///             KeyTransition::Repeated => {}
    ///         }
    ///         Ok(InputOutcome::Handled)
    ///     }
    ///     fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
    ///         self.0.set(self.0.get()? + 1)?;
    ///         cx.set_timer(Duration::from_millis(80))
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let steps = ui.signal(0);
    /// let stepper = ui.mount_tree(Element::new("stepper", HeldStep(steps.clone())))?;
    /// ui.focus(&stepper)?;
    /// ui.key_input(KeyCode::ArrowUp, KeyAction::Press)?;
    /// assert_eq!(steps.get()?, 1);
    /// ui.flush(Duration::from_millis(400))?;
    /// assert_eq!(steps.get()?, 2, "the held repeat committed when it was due");
    /// ui.key_input(KeyCode::ArrowUp, KeyAction::Release)?;
    /// ui.flush(Duration::from_secs(1))?;
    /// assert_eq!(steps.get()?, 2);
    /// assert_eq!(ui.next_deadline(), None);
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Runtime`](crate::Runtime)),
    /// [`RuntimeError::ZeroDelay`] for a zero delay and
    /// [`RuntimeError::Exhausted`] when elapsed time cannot represent the
    /// deadline.
    pub fn set_timer(&self, delay: Duration) -> Result<(), RuntimeError> {
        self.node.shared.writable()?;
        if delay.is_zero() {
            return Err(RuntimeError::ZeroDelay);
        }
        let deadline = self
            .node
            .shared
            .now
            .get()
            .checked_add(delay)
            .ok_or(RuntimeError::Exhausted)?;
        self.node.start_timer(deadline);
        Ok(())
    }

    /// Cancels a pending [`Self::set_timer`] request; does nothing without one.
    /// Terminal gestures should cancel explicitly instead of relying on input
    /// cancellation, which is a lifecycle event rather than a release.
    pub fn cancel_timer(&self) {
        self.node.stop_timer();
    }
    pub(crate) fn attach(&mut self, gesture: &Rc<dyn ContextLoss>) {
        self.node.input_cancelled.set(false);
        let mut gestures = self.node.gestures.borrow_mut();
        gestures.retain(|gesture| gesture.strong_count() > 0);
        gestures.push(Rc::downgrade(gesture));
    }
    pub(crate) fn source(&self) -> u64 {
        self.node.serial
    }
}
