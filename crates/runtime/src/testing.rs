//! Driving an application in a headless test, as a user would.
//!
//! [`Driver`] clicks a component, a point or an item a component draws itself,
//! such as a table's column title, drags between points ([`PointerDrag`] for
//! one a test holds), replaces or types text, presses keys and chords, clears
//! focus, settles the runtime after each step, checks that a
//! window stays quiet over an interval ([`QuietReport`]), finds a
//! component's [`Semantics`] and lists the components one address segment
//! below a parent in order ([`AddressChild`]); [`TestError`] names what a
//! step could not do.
//! Neither needs a window, a GPU or an operating-system service. The module
//! also re-exports what a headless test writes besides the driver and the
//! prelude, so one glob covers it:
//!
//! ```
//! # #![allow(unused_imports)] // the two globs alone, shown for reference
//! # use pert_ui_runtime as pert_ui;
//! use pert_ui::prelude::*;
//! use pert_ui::testing::*;
//! ```
//!
//! - input by hand and the viewport: [`Viewport`], which every harness sets
//!   with [`Runtime::set_viewport`]; [`KeyAction`] and [`FocusDirection`], for
//!   key input and focus movement through [`Runtime::key_input`] and
//!   [`Runtime::focus_next`]; [`PointerEvent`], [`PointerKind`] with the
//!   [`Magnification`] of a pinch, and [`PointerButton`] for
//!   [`Runtime::pointer_input`]; [`CommandKeyInput`] for
//!   [`Runtime::command_key_input`]; the [`InputOutcome`] that pointer and key
//!   input return; and [`ClickCounter`], whose interval separates single
//!   clicks;
//! - what the driver's steps return: [`FlushReport`], which
//!   [`Driver::settle`] and [`Driver::advance`] return, the
//!   [`RefusedReveal`] that [`TestError::NotRevealed`] carries, the
//!   [`DrawError`] that [`TestError::Draw`] carries, and each
//!   [`AddressChild`] that [`Driver::address_children`] lists;
//! - semantics: [`Semantics`], which [`Driver::semantics`] returns, with
//!   [`SemanticRole`], [`SemanticValue`], [`SemanticAction`] and
//!   [`SemanticItem`];
//! - queries: [`InspectionQuery`], [`Selector`], [`Detail`] and [`Depth`] for
//!   [`Runtime::query`], and the [`QueryResult`] it returns, with its
//!   [`ComponentInspection`]s, their [`ComponentDetails`] and the
//!   [`InspectValue`] properties those hold;
//! - development validation: [`ValidationReport`] from
//!   [`Runtime::validation_report`], with its [`ValidationIssue`]s, their
//!   [`ValidationCode`] and its [`ValidationMarker`]s;
//! - captures: [`CaptureRequest`] and [`CaptureTarget`], with the
//!   [`NativeWindowId`] and [`Rect`] a target names, for
//!   [`Runtime::request_capture`], and the [`Pending`], [`InspectionReply`],
//!   [`WaitError`], [`Capture`], [`CaptureError`] and [`FrameImage`] it
//!   answers with. [`FrameImage::required_bytes`] returns [`LimitError`],
//!   whose resource errors identify the [`ResourceKind`];
//! - [`HostIntegration`], whose methods a test calls where it stands in for
//!   a host, such as selecting a native window or taking presentation
//!   requests. A test clears focus with [`Driver::clear_focus`] and checks
//!   idleness with [`Driver::quiet_for`] beside the driver's other actions.
//!
//! The key names a chord writes ([`KeyCode`](crate::KeyCode), [`Modifiers`](crate::Modifiers), [`CommandKey`](crate::CommandKey))
//! and [`Point`](crate::Point) are in the prelude.
//!
//! # Membership
//!
//! `testing` holds the driver and its error and the names for headless
//! input and observation beside the prelude: the viewport, input by hand, the query,
//! validation and capture names, and every type those names hand a test. It
//! is closed: each type that a member's constructors, methods and associated
//! constants take or return, and each type a member's public fields and
//! variants hold, is in `testing` or in the prelude, and the same holds for
//! every name this adds. An error nested inside another error is reached
//! through `?` and `Display` and stays where it is. The exceptions below are
//! records a test reads by field or passes on, and each is named with its
//! module. This covers the operations listed above, not every operation on
//! the prelude's `Runtime`: inspecting drawing commands from `Runtime::paint`
//! also uses `component::{DisplayList, DrawCommand}`. Application services
//! keep their own thematic imports.
//!
//! # Where the other names are
//!
//! - The window, event, parameter and live-source answers of a query
//!   ([`WindowInspection`](crate::WindowInspection),
//!   [`EventHistory`](crate::EventHistory),
//!   [`ParameterInspection`](crate::ParameterInspection),
//!   [`SourceInspection`](crate::SourceInspection)) are records for an
//!   application's own tooling, in [`inspection`](crate::inspection).
//! - What a component reports about its geometry, invalidation and
//!   validation hints ([`BoxModelInspection`](crate::BoxModelInspection),
//!   [`Invalidation`](crate::Invalidation),
//!   [`ValidationHints`](crate::ValidationHints)) is read by field and is in
//!   [`component`](crate::component) and [`inspection`](crate::inspection).
//! - Key routing and key records a test's key input ignores:
//!   [`KeyDispatch`](crate::KeyDispatch), which
//!   [`Runtime::command_key_input`] returns, in [`host`](crate::host);
//!   [`KeyEvent`](crate::KeyEvent), which [`Runtime::key_input`] returns, in
//!   [`component`](crate::component) and [`inspection`](crate::inspection);
//!   and [`KeyTransition`](crate::KeyTransition) in
//!   [`component`](crate::component).
//! - A host's [`PhysicalExtent`](crate::PhysicalExtent), for
//!   [`Viewport::from_physical`], is in [`host`](crate::host); a test builds
//!   its viewport with [`Viewport::new`].
//! - The [`DisplayList`](crate::DisplayList) that [`Runtime::paint`] returns
//!   is passed on to a renderer, and is in [`component`](crate::component)
//!   and [`host`](crate::host). The identities of its resources,
//!   [`VectorId`](crate::VectorId), [`MaskId`](crate::MaskId) and
//!   [`ImageId`](crate::ImageId), which [`SceneError::MissingVector`],
//!   [`SceneError::MissingMask`] and [`SceneError::MissingImage`] hold, are in
//!   [`component`](crate::component).
//! - [`GeometryError`](crate::GeometryError), which [`Viewport::new`] and the
//!   other value constructors return, is propagated with `?` and stays at the
//!   crate root with the other errors; so does an error nested in another,
//!   such as the [`PathError`](crate::PathError) of [`SceneError::Path`].
//! - What the [`HostIntegration`] methods take and return, such as
//!   presentation requests, capture jobs and the clipboard service, is the
//!   [`host`](crate::host) module's vocabulary.
//!
//! These names stay at the crate root too, except [`HostIntegration`], which
//! is reached through [`host`](crate::host) and this module; the module only
//! gathers them. The `pert-ui` facade's `testing` module re-exports this one
//! and adds its CPU renderer with the renderer's error and its headless
//! application entry.
//!
//! The driver is a test operation: [`Driver::wait_until`] polls with short
//! sleeps for background work. The runtime's hosts and its inspection never
//! poll.
//!
//! ```
//! # use pert_ui_runtime as pert_ui;
//! use pert_ui::prelude::*;
//! use pert_ui::testing::*;
//! # use pert_ui::component::{ArrangeContext, Component, TextCommandOutcome, UpdateContext};
//! # struct Stack;
//! # impl Component for Stack {
//! #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
//! #     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
//! #         for i in 0..cx.len() {
//! #             cx.place(i, Rect::new(0.0, i as f32 * 40.0, size.width(), 40.0)?)?;
//! #         }
//! #         Ok(())
//! #     }
//! # }
//! # struct Field { text: Signal<String>, value: String, selected_all: bool }
//! # impl Field {
//! #     fn new(text: Signal<String>) -> Self {
//! #         Self { text, value: String::new(), selected_all: false }
//! #     }
//! # }
//! # impl Component for Field {
//! #     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
//! #         self.value = cx.read(&self.text.read_only())?;
//! #         Ok(())
//! #     }
//! #     fn focusable(&self) -> bool { true }
//! #     fn text_command(&mut self, _: &mut EventContext, command: TextCommand)
//! #         -> Result<TextCommandOutcome, RuntimeError> {
//! #         if command == TextCommand::SelectAll {
//! #             self.selected_all = true;
//! #             return Ok(TextCommandOutcome::Handled);
//! #         }
//! #         Ok(TextCommandOutcome::Unavailable)
//! #     }
//! #     fn text_input(&mut self, _: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
//! #         if std::mem::take(&mut self.selected_all) {
//! #             self.value.clear();
//! #         }
//! #         self.value.push_str(text);
//! #         self.text.set(self.value.clone())
//! #     }
//! #     fn inspect(&self) -> ComponentDetails {
//! #         ComponentDetails {
//! #             semantics: Some(Semantics::new(SemanticRole::TextInput)
//! #                 .value(SemanticValue::Text(self.value.clone()))),
//! #             ..ComponentDetails::default()
//! #         }
//! #     }
//! # }
//! # struct Action { label: &'static str, on_click: Box<dyn FnMut() -> Result<(), RuntimeError>> }
//! # impl Action {
//! #     fn new(label: &'static str, on_click: impl FnMut() -> Result<(), RuntimeError> + 'static) -> Self {
//! #         Self { label, on_click: Box::new(on_click) }
//! #     }
//! # }
//! # impl Component for Action {
//! #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
//! #     fn focusable(&self) -> bool { true }
//! #     fn pointer_input(&mut self, _: &mut EventContext, event: PointerEvent)
//! #         -> Result<InputOutcome, RuntimeError> {
//! #         if event.kind() == PointerKind::Release(PointerButton::Primary) {
//! #             (self.on_click)()?;
//! #             return Ok(InputOutcome::Handled);
//! #         }
//! #         Ok(InputOutcome::Ignored)
//! #     }
//! #     fn inspect(&self) -> ComponentDetails {
//! #         ComponentDetails {
//! #             semantics: Some(Semantics::new(SemanticRole::Button).name(self.label)),
//! #             ..ComponentDetails::default()
//! #         }
//! #     }
//! # }
//!
//! /// The semantics of the component at `path` under `root`.
//! fn semantics_of(
//!     driver: &Driver<'_>,
//!     root: &WidgetId,
//!     path: &[&str],
//! ) -> Result<Semantics, TestError> {
//!     driver.semantics(&driver.find(root, path)?)
//! }
//!
//! let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
//! ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
//! let name = ui.signal(String::from("Draft"));
//! let saves = ui.signal(0);
//! let counter = saves.clone();
//! let root = ui.mount_tree(Element::new("form", Stack).children([
//!     Element::new("name", Field::new(name.clone())),
//!     Element::new("save", Action::new("Save", move || counter.update(|n| *n += 1))),
//! ]))?;
//!
//! let mut driver = Driver::new(&mut ui);
//! driver.settle()?;
//! let field = driver.find(&root, &["name"])?;
//! driver.replace_text(&field, "Report")?;
//! driver.click(&driver.find(&root, &["save"])?)?;
//! assert_eq!(name.get()?, "Report");
//! assert_eq!(saves.get()?, 1);
//! assert_eq!(
//!     driver.semantics(&field)?.value,
//!     Some(SemanticValue::Text("Report".into())),
//! );
//! let save = semantics_of(&driver, &root, &["save"])?;
//! assert!(matches!(save.role, SemanticRole::Button));
//! assert_eq!(save.name.as_deref(), Some("Save"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
use crate::{FailurePhase, Runtime, RuntimeError, WidgetId};
use std::time::{Duration, Instant};

mod error;
mod keys;
mod lookup;
mod pointer;

pub use error::{RefusedReveal, TestError};
pub use lookup::{AddressChild, ExposedPart};
pub use pointer::PointerDrag;

#[doc(no_inline)]
pub use crate::host::HostIntegration;
// Input by hand, the viewport and what the driver's steps return.
#[doc(no_inline)]
pub use crate::{
    ClickCounter, CommandKeyInput, DrawError, FlushReport, FocusDirection, InputOutcome, KeyAction,
    Magnification, PointerButton, PointerEvent, PointerKind, SceneError, Viewport,
};
// Reading what the runtime shows: semantics, queries and validation.
#[doc(no_inline)]
pub use crate::{
    ComponentDetails, ComponentInspection, Depth, Detail, InspectValue, InspectionQuery,
    QueryResult, Selector, SemanticAction, SemanticItem, SemanticRole, SemanticValue, Semantics,
    ValidationCode, ValidationIssue, ValidationMarker, ValidationReport, ValidationSeverity,
};
// Captures.
#[doc(no_inline)]
pub use crate::{
    Capture, CaptureError, CaptureRequest, CaptureTarget, FrameError, FrameImage, InspectionReply,
    LimitError, NativeWindowId, Pending, Rect, ResourceKind, WaitError,
};

/// Drives a runtime as a user would, one settled step at a time.
///
/// A driver borrows the [`Runtime`] and keeps no state of its own: its clock
/// is [`Runtime::now`], so a test builds one where it needs it,
/// `Driver::new(&mut ui)`, or keeps one for a block and reaches the runtime
/// through [`Self::runtime`] and [`Self::runtime_mut`]. Application state a
/// test reads, such as signals or an `Rc` model, stays outside it.
///
/// # Settling
///
/// Each action ends with [`Self::settle`], one [`Runtime::flush`] at
/// [`Self::FRAME`] past the runtime's clock. One flush settles what
/// `flush` settles: updates, layout, focus and hover feedback and the
/// notifications the input requested, within [`Runtime::MAX_FLUSH_WAVES`]. It
/// is not quiescence. Work a callback defers to a later flush, a background
/// result not yet delivered and timers due after the new time stay pending;
/// [`Self::wait_until`] and [`Self::advance`] reach them. Whether anything is
/// left, such as an animation or a timer that keeps running, is
/// [`Self::quiet_for`]'s check.
///
/// # Where input goes
///
/// Input goes where [`Runtime`]'s input methods send it: to the selected
/// window. The driver never selects another window itself, so a click followed
/// by typing stays in one place. A test of a detached window selects it with
/// [`HostIntegration::select_window`] first; [`Self::click`],
/// [`Self::click_item`] and [`Self::replace_text`] refuse a target in another
/// window ([`TestError::OtherWindow`]).
///
/// # Synthetic keys
///
/// [`Self::key`] and [`Self::chord`] enter through
/// [`Runtime::command_key_input`], the native host's entry point, so
/// application commands see them. They build [`CommandKeyInput::new`] events:
/// the base and logical identities are the same key, the physical code is the
/// one given, and no event carries text or a composition. They are for named
/// keys and command chords, not for typing, keyboard layouts, AltGr, dead keys
/// or an input method. Text is typed with [`Self::type_text`]. A test of a
/// printable key's native press, which carries text, of a layout or of a
/// composition builds [`CommandKeyInput`] itself, and a test of one
/// component's own key handling calls [`Runtime::key_input`].
///
/// # Neutral input and cleanup
///
/// [`Self::key`], [`Self::chord`], [`Self::replace_text`], [`Self::click`]
/// and [`Self::click_item`] require that no key is held and no modifier is reported
/// ([`Runtime::keyboard`]), and report [`TestError::InputHeld`] otherwise, so
/// a helper never releases a press the test made through the low-level
/// methods. The actions at a window point, [`Self::pointer`],
/// [`Self::click_at`], [`Self::drag`] and [`Self::begin_drag`], leave the
/// keyboard alone and accept held keys and modifiers, which are part of many
/// pointer gestures, such as a Shift-click; only an abandoned drag, as after
/// a failed step, drops them. The runtime exposes no
/// pointer-button state: a test that pressed a button through
/// [`Self::pointer`] or [`Runtime::pointer_input`] releases it before an
/// action that presses one.
///
/// A compound action releases everything it pressed, even when a step fails:
/// a key or button whose press returned an error is still released, because
/// delivery can report an unrelated error after admitting the press. Cleanup
/// goes on after a release fails. The action's own error is returned; when
/// cleanup failed too, [`TestError::Cleanup`] carries both, with the first
/// cleanup failure, and later cleanup failures of the same action are not
/// reported. When only cleanup failed, its first error is the result.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
/// # use pert_ui::component::{Component, UpdateContext};
/// # struct Field(Signal<String>);
/// # impl Component for Field {
/// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
/// #     fn focusable(&self) -> bool { true }
/// #     fn text_input(&mut self, _: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
/// #         self.0.update(|value| value.push_str(text))
/// #     }
/// # }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
/// let text = ui.signal(String::new());
/// let field = ui.mount_tree(Element::new("field", Field(text.clone())))?;
/// let mut driver = Driver::new(&mut ui);
/// driver.settle()?;
/// driver.runtime_mut().focus(&field)?;
/// driver.type_text("Hello")?;
/// assert_eq!(text.get()?, "Hello");
/// assert_eq!(driver.runtime().focused(), Some(field));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use = "a driver does nothing until an action is called on it"]
pub struct Driver<'a> {
    runtime: &'a mut Runtime,
}

/// Shows no runtime state: the runtime has its own inspection.
impl std::fmt::Debug for Driver<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Driver").finish_non_exhaustive()
    }
}

impl<'a> Driver<'a> {
    /// The clock step of one [`Self::settle`]: 16 ms, about one frame at
    /// 60 Hz.
    pub const FRAME: Duration = Duration::from_millis(16);

    /// Drives `runtime` until the driver is dropped.
    pub fn new(runtime: &'a mut Runtime) -> Self {
        Self { runtime }
    }

    /// The driven runtime, for reading what it shows.
    pub fn runtime(&self) -> &Runtime {
        self.runtime
    }

    /// The driven runtime, for input or changes the driver has no action for,
    /// such as [`HostIntegration::select_window`] or [`Runtime::focus`].
    pub fn runtime_mut(&mut self) -> &mut Runtime {
        self.runtime
    }

    /// Flushes once at [`Self::FRAME`] past [`Runtime::now`].
    ///
    /// This is the flush every action ends with. It settles what one
    /// [`Runtime::flush`] settles, not everything pending; see
    /// [settling](Self#settling). A test of repeated ticks, such as a
    /// debounce that counts frames, calls it in a loop.
    ///
    /// # Errors
    /// [`TestError::ClockOverflow`] when the clock cannot advance that far,
    /// and the errors of [`Runtime::flush`] as [`TestError::Runtime`].
    pub fn settle(&mut self) -> Result<FlushReport, TestError> {
        self.advance(Self::FRAME)
    }

    /// Flushes once at `by` past [`Runtime::now`].
    ///
    /// One deadline jump: missed deadlines produce one update, as
    /// [`Runtime::flush`] documents, so `advance(320 ms)` is not twenty
    /// 16 ms ticks. Use it to let an interval pass, such as a double-click
    /// interval between two separate clicks.
    ///
    /// # Errors
    /// [`TestError::ClockOverflow`] when the clock cannot advance by `by`,
    /// checked before anything runs, and the errors of [`Runtime::flush`] as
    /// [`TestError::Runtime`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::Driver;
    /// use std::time::Duration;
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let mut driver = Driver::new(&mut ui);
    /// driver.advance(Duration::from_secs(1))?;
    /// assert_eq!(driver.runtime().now(), Duration::from_secs(1));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn advance(&mut self, by: Duration) -> Result<FlushReport, TestError> {
        let at = self
            .runtime
            .now()
            .checked_add(by)
            .ok_or(TestError::ClockOverflow)?;
        Ok(self.runtime.flush(at)?)
    }

    /// Flushes until `condition` holds, for background work.
    ///
    /// Each round flushes at the same [`Runtime::now`], so the runtime clock
    /// does not move: work already due and delivered background results run,
    /// and future deadlines do not. When `condition` does not hold yet, the
    /// driver sleeps 1 ms of wall time and repeats, for at most `timeout` of
    /// wall time. It polls rather than installing
    /// [`HostIntegration::set_wake_delivery`], which would replace a delivery the test
    /// or its host set.
    ///
    /// # Errors
    /// [`TestError::TimedOut`] with the wall time waited when `condition`
    /// still does not hold after `timeout`; the errors of [`Runtime::flush`]
    /// and of `condition` as [`TestError::Runtime`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::Driver;
    /// use std::time::Duration;
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let result = ui.signal(None::<u32>);
    /// let target = result.clone();
    /// let _task = ui.spawn(|| 6 * 7, move |answer| target.set(Some(answer)))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.wait_until(Duration::from_secs(5), |_| Ok(result.get()?.is_some()))?;
    /// assert_eq!(result.get()?, Some(42));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn wait_until(
        &mut self,
        timeout: Duration,
        mut condition: impl FnMut(&Runtime) -> Result<bool, RuntimeError>,
    ) -> Result<(), TestError> {
        let start = Instant::now();
        loop {
            self.runtime.flush(self.runtime.now())?;
            if condition(self.runtime)? {
                return Ok(());
            }
            let waited = start.elapsed();
            if waited >= timeout {
                return Err(TestError::TimedOut { waited });
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Paints the selected window, lets `interval` of runtime time pass in
    /// [`Self::FRAME`] steps without painting, and reports what happened.
    ///
    /// This is the check that a window is idle: nothing updates, nothing is
    /// scheduled and nothing needs painting. A test paints first so that
    /// damage from before the call does not count, and lets time pass in
    /// frames because one jump of the whole interval runs a periodic
    /// component once, as [`Self::advance`] documents. The report's
    /// [`QuietReport::is_idle`] is the usual assertion; its fields say which
    /// kind of work remains.
    ///
    /// # The interval
    ///
    /// - **Baseline:** one [`Runtime::flush`] at the current
    ///   [`Runtime::now`], then one [`Runtime::paint`], whose display list is
    ///   dropped. Work already due when the call starts runs here and is not
    ///   counted. The baseline does not move the clock, so the clock moves by
    ///   exactly `interval`.
    /// - **Steps:** the clock advances to `now + interval` in [`Self::FRAME`]
    ///   steps, one [`Runtime::flush`] each, and nothing is painted between
    ///   them, so damage made anywhere in the interval is still pending at its
    ///   end. A final partial frame is one shorter step that lands exactly on
    ///   the end: `quiet_for(40 ms)` flushes at 16, 32 and 40 ms past the
    ///   start.
    /// - **A zero interval** makes no step: the report holds the state right
    ///   after the baseline, a check that nothing is scheduled now without
    ///   letting time pass.
    /// - **A refused baseline:** when the baseline flush leaves work queued,
    ///   such as a command a notification queued, the runtime refuses the
    ///   paint with [`DrawError::PendingUpdates`]. That work is activity, not
    ///   an error: the interval runs from the unpainted state and
    ///   [`QuietReport::baseline_painted`] is false, so the report is not
    ///   idle. The refusal is told apart from a component that returns
    ///   `PendingUpdates` itself by [`Runtime::last_failure`], which names no
    ///   [`FailurePhase::Paint`] site after a refusal; a component's own
    ///   error ends the call.
    ///
    /// # Scope
    ///
    /// The selected window's own updates, deadlines, timers and presentation,
    /// as [`Self::settle`] covers them, plus the work all windows share that
    /// [`Runtime::next_deadline`] includes: interval timers, view-scale
    /// settling, polled live sources, queued deferred tasks and background
    /// results that have arrived, whichever window they serve. Another window's own timer or animation does not
    /// make the report non-idle, because the driver's flushes do not run it;
    /// a test checks that window by selecting it with
    /// [`HostIntegration::select_window`] and calling `quiet_for` again.
    /// [`QuietReport::components_updated`] counts the notification followups
    /// a step delivers in other visible windows, as [`FlushReport`] does.
    ///
    /// A background worker still computing is not observed: its thread runs
    /// outside the runtime until its result arrives, so a report can be idle
    /// while a worker of [`Runtime::spawn`] is blocked or busy. A result that
    /// arrives during the interval is delivered by a step and can show as
    /// activity through what its delivery changes, but delivery alone does
    /// not make the report busy, and a result that arrives later is not
    /// foreseen. A test of
    /// background work waits for its result with [`Self::wait_until`] first,
    /// then checks that the window is quiet.
    ///
    /// A runtime operation nested inside a step runs flushes of its own: a
    /// queued command's admission flushes every eligible window, a queued
    /// reveal flushes its target's window, and a deferred task or interval
    /// tick may call any operation that flushes. Those flushes can run other
    /// windows' due work, and their updates are not counted. Command admission
    /// and reveals restore the selected window, so the final observations,
    /// [`QuietReport::next_deadline`] and [`QuietReport::needs_paint`], stay
    /// the selected window's.
    ///
    /// # Cost
    ///
    /// One flush per [`Self::FRAME`] of runtime time and no wall-clock sleep:
    /// a second is 63 flushes. Choose an interval longer than the longest
    /// period the test means to rule out: a `Spinner` steps
    /// every 100 ms and a focused text field's caret blinks every 500 ms. A
    /// deadline beyond the interval, such as a toast's expiry, still shows in
    /// [`QuietReport::next_deadline`], so it is never mistaken for idleness.
    ///
    /// No input is sent, so neutral input is not required. A component-owned
    /// held action that schedules work, such as a number field's held step
    /// button, is activity the report shows.
    ///
    /// # Errors
    /// [`TestError::ClockOverflow`] when `now + interval` overflows, checked
    /// before anything is flushed or painted. A flush's error, of the baseline
    /// or of a step, as [`TestError::Runtime`], ending the call with the clock
    /// where that flush left it. A paint error other than the refusal above,
    /// a component's own [`DrawError::PendingUpdates`] included, as
    /// [`TestError::Draw`], or as [`TestError::Runtime`] for
    /// [`DrawError::Runtime`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::{Component, UpdateContext};
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// use std::time::Duration;
    ///
    /// /// Schedules a wake every 100 ms while `busy` is true.
    /// struct Pulse(ReadSignal<bool>);
    /// impl Component for Pulse {
    ///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         if cx.read(&self.0)? {
    ///             cx.wake_after(Duration::from_millis(100))?;
    ///         }
    ///         Ok(())
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    /// let busy = ui.signal(true);
    /// ui.mount_tree(Element::new("busy", Pulse(busy.read_only())))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// let report = driver.quiet_for(Duration::from_millis(250))?;
    /// assert!(!report.is_idle());
    /// assert!(report.components_updated >= 2 && report.needs_paint);
    /// busy.set(false)?;
    /// assert!(driver.quiet_for(Duration::from_millis(250))?.is_idle());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn quiet_for(&mut self, interval: Duration) -> Result<QuietReport, TestError> {
        let start = self.runtime.now();
        let end = start
            .checked_add(interval)
            .ok_or(TestError::ClockOverflow)?;
        self.runtime.flush(start)?;
        let baseline_painted = match self.runtime.paint() {
            Ok(_) => true,
            // The runtime's refusal records no failure site; a component's
            // own `PendingUpdates` records a paint site and is its error.
            Err(DrawError::PendingUpdates)
                if !self
                    .runtime
                    .last_failure()
                    .is_some_and(|site| site.phase == FailurePhase::Paint) =>
            {
                false
            }
            Err(error) => return Err(error.into()),
        };
        let mut components_updated = 0_usize;
        let mut at = start;
        while at < end {
            at = at
                .checked_add(Self::FRAME)
                .map_or(end, |next| next.min(end));
            let report = self.runtime.flush(at)?;
            components_updated = components_updated.saturating_add(report.components_updated);
        }
        Ok(QuietReport {
            components_updated,
            next_deadline: self.runtime.next_deadline(),
            needs_paint: HostIntegration::needs_paint(&*self.runtime),
            baseline_painted,
        })
    }

    fn key_of(&self, id: &WidgetId) -> Result<String, TestError> {
        Ok(self.runtime.key(id)?.to_owned())
    }

    /// The key of a component to act on. Refuses one outside the selected
    /// window, and held input, before anything changes.
    fn target(&self, id: &WidgetId) -> Result<String, TestError> {
        let key = self.key_of(id)?;
        if self.runtime.window_of(id)? != self.runtime.current_window() {
            return Err(TestError::OtherWindow { key });
        }
        self.require_neutral()?;
        Ok(key)
    }
}

/// What happened in the selected window over a [`Driver::quiet_for`]
/// interval.
///
/// [`Self::is_idle`] is the usual assertion; the fields say which kind of
/// work remains: components that updated during the interval, a deadline
/// still scheduled at its end, a window that needs painting, or a baseline
/// that could not be painted. It is not a [`FlushReport`]: it aggregates the
/// reports the driver's interval steps return, without the counts of flushes
/// nested inside them, and adds the window's paint need. Only the driver
/// constructs it, and fields may be added.
///
/// The report is `#[must_use]`, so `driver.quiet_for(interval)?;`, which
/// checks nothing, warns:
///
/// ```compile_fail
/// #![deny(unused_must_use)]
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::testing::{Driver, TestError};
/// use std::time::Duration;
/// fn check(driver: &mut Driver<'_>) -> Result<(), TestError> {
///     driver.quiet_for(Duration::from_millis(100))?; // denied: the report is discarded
///     Ok(())
/// }
/// ```
///
/// Reading it compiles under the same lint:
///
/// ```
/// #![deny(unused_must_use)]
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::testing::{Driver, TestError};
/// use std::time::Duration;
/// fn check(driver: &mut Driver<'_>) -> Result<(), TestError> {
///     let report = driver.quiet_for(Duration::from_millis(100))?;
///     assert!(report.is_idle());
///     Ok(())
/// }
/// # let mut ui = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none());
/// # check(&mut Driver::new(&mut ui))?;
/// # Ok::<(), TestError>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
#[must_use = "a quiet interval checks nothing unless its report is read"]
pub struct QuietReport {
    /// The components the interval's flushes updated: the saturating sum of
    /// each step's [`FlushReport::components_updated`], including the
    /// notification followups a step delivers in other visible windows. The
    /// baseline flush's updates are not counted. A component of another
    /// window that a binding change only marks pending is updated when that
    /// window flushes, and is not counted. Nor are the updates of a flush
    /// nested inside a step, such as a queued command's admission, a queued
    /// reveal, or a deferred task or interval tick that flushes; a test that
    /// needs them observes the components themselves.
    pub components_updated: usize,
    /// [`Runtime::next_deadline`] after the last step, or after the baseline
    /// for a zero interval: absolute runtime time, as
    /// [`FlushReport::next_deadline`] is, and the current time while
    /// immediate work waits. It holds the selected window's update deadlines
    /// and timers and the work all windows share (interval timers,
    /// view-scale settling, polled live sources, queued deferred tasks and
    /// background results that have arrived), not another window's own
    /// deadlines and not a background worker still computing. `None` when
    /// nothing is scheduled.
    pub next_deadline: Option<Duration>,
    /// [`HostIntegration::needs_paint`] after the last step, or after the
    /// baseline for a zero interval: whether the selected window needs
    /// painting at the interval's end. A capture waiting for this window keeps
    /// it true.
    pub needs_paint: bool,
    /// Whether the baseline paint succeeded. False when the runtime refused
    /// it with [`DrawError::PendingUpdates`] because the baseline flush left
    /// work queued, which keeps the report from being idle; see
    /// [`Driver::quiet_for`].
    pub baseline_painted: bool,
}
impl QuietReport {
    /// The baseline was painted, and then nothing updated, nothing is
    /// scheduled and nothing needs painting.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.baseline_painted
            && self.components_updated == 0
            && self.next_deadline.is_none()
            && !self.needs_paint
    }
}
