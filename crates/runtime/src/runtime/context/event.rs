//! The context passed to component events.

use crate::runtime::{Invalidation, Node, RuntimeError, WidgetId, node::ContextLoss};
use std::{rc::Rc, time::Duration};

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
    pub(in crate::runtime) fn new(node: &Rc<Node>) -> Self {
        Self { node: node.clone() }
    }
    /// Creates a signal in this component's runtime, for state a component
    /// creates while it reacts to input, such as a menu it builds on demand.
    ///
    /// It is the same signal [`Runtime::signal`](crate::Runtime::signal) and [`UpdateContext::signal`](crate::UpdateContext::signal)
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
        self.unread_request(format, width, |request| {
            self.node.shared.text.prepare(text, request)
        })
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
        self.unread_request(format, width, |request| {
            let service = &self.node.shared.text;
            service.with_service(|service| service.paragraph(text, request, direction))
        })
    }
    /// Text of the theme's size for `format`, which subscribes to nothing.
    fn unread_request<R>(
        &self,
        format: impl Into<crate::TextFormat>,
        width: Option<f32>,
        prepare: impl FnOnce(crate::text::TextRequest<'_>) -> R,
    ) -> R {
        let format = format.into();
        let size = self.node.shared.theme.borrow().metrics();
        let size = size.metric(format.metric());
        let reads = crate::runtime::Roles::default();
        let request = crate::text::TextRequest::new(format, size, &reads);
        prepare(request.width(width).scale(self.node.raster_scale()))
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
        let [x, y, _, _] = self.node.bounds()?.values();
        let [px, py, _, _] = parent.bounds()?.values();
        let content = f64::from(parent.content_scale.get());
        let parent_scale = f64::from(parent.scale.get());
        // The parent's view offset is whatever separates its origin from the
        // origin of its content; recover the content position from the scales.
        let offset = parent.geometry.get()?.view_offset;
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
        self.node.presentation_parent()?.size()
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
        self.node.size()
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
        self.node.shared.check_same(&target.0.shared)?;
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
    /// [`Component::deliver_notifications`](crate::Component::deliver_notifications); see [`UpdateContext::notifier`](crate::UpdateContext::notifier).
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
        self.node.request_focus(false);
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
        self.request_focus_of(target, false)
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
        self.request_focus_of(target, true)
    }
    fn request_focus_of(&self, target: &WidgetId, within: bool) -> Result<(), RuntimeError> {
        self.node.shared.check_same(&target.0.shared)?;
        target.0.request_focus(within);
        Ok(())
    }
    /// Last successful allocation in window-logical coordinates, absent before
    /// the component's first layout. Inside a
    /// [view transform](crate::ViewTransform) its extent is the displayed one;
    /// [`Self::size`] is the local allocation.
    #[must_use]
    pub fn bounds(&self) -> Option<crate::Rect> {
        self.node.bounds()
    }
    /// Last successful allocation of the logical parent, or None at a root.
    /// Coordinates are logical window pixels, like [`Self::bounds`].
    #[must_use]
    pub fn parent_bounds(&self) -> Option<crate::Rect> {
        self.node
            .presentation_parent()
            .and_then(|node| node.bounds())
    }
    /// Whether this recipient currently has keyboard focus.
    #[must_use]
    pub fn focused(&self) -> bool {
        self.node.window().focused_serial() == Some(self.node.serial)
    }
    /// Whether the current pointer is inside this component's effective clip.
    #[must_use]
    pub fn pointer_inside(&self) -> bool {
        self.pointer_position()
            .is_some_and(|point| self.node.covers(point))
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
        self.node.release_capture();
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
    /// [`UpdateContext::animate`](crate::UpdateContext::animate) and [`UpdateContext::wake_after`](crate::UpdateContext::wake_after) remain the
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
        let deadline = self.node.deadline_after(delay)?;
        self.node.window().timers.set(&self.node, deadline);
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
        self.node.gestures.add(Rc::downgrade(gesture));
    }
    pub(crate) fn source(&self) -> u64 {
        self.node.serial
    }
}
