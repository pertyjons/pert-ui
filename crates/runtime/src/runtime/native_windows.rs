//! Retained native presentation roots. Window/GPU creation belongs to the host.
use super::*;

mod flushing;
mod movement;
mod requests;
mod state;

pub use movement::PreparedDetach;
pub use requests::{
    PresentationAction, PresentationReceipt, PresentationRequest, PresentationStatus,
};
pub(super) use state::{WindowData, WindowShared};

/// Identity of one retained native presentation root in a runtime.
///
/// UI-thread only. Clones retain the identity, not its mounted lifetime. A retired
/// identity never addresses a replacement window and must not be persisted.
#[derive(Clone)]
#[must_use]
pub struct NativeWindowId(pub(super) Rc<WindowShared>);
impl NativeWindowId {
    /// The title this detached window opened with, `None` for the main
    /// window, so a container that retitles it knows what it shows first.
    #[must_use]
    pub fn opening_title(&self) -> Option<String> {
        self.0.opening_title.borrow().clone()
    }
}
impl PartialEq for NativeWindowId {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for NativeWindowId {}
impl std::hash::Hash for NativeWindowId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Rc::as_ptr(&self.0), state);
    }
}
impl NativeWindowId {
    /// The incarnation number inspection reports for this window,
    /// [`WindowInspection::id`](crate::WindowInspection::id) and the window
    /// of a [`CaptureJob`](crate::CaptureJob). Distinct for every window the
    /// runtime ever creates; never an operating-system handle.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.0.serial
    }
}
impl std::fmt::Debug for NativeWindowId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWindowId")
            .field("serial", &self.0.serial)
            .field("mounted", &self.0.mounted.get())
            .finish()
    }
}

/// Action after the host accepts closing a detached native window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DetachedClosePolicy {
    /// Return the retained view to its original owner. Failure keeps it available.
    #[default]
    Redock,
    /// Unmount the view through normal runtime lifetime cleanup. Hosts using
    /// declarative reconciliation must also remove it from their source state.
    RemoveView,
    /// Keep the window available; useful when the host presents its own controls.
    KeepOpen,
}

/// Validated options for a detached native window. Ordinary native decorations
/// and independent stacking are used. Defaults to 640 × 480 logical pixels.
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct NativeWindowOptions {
    title: String,
    size: crate::Size,
    close_policy: DetachedClosePolicy,
}
impl NativeWindowOptions {
    /// Creates default options.
    ///
    /// # Errors
    /// Returns [`RuntimeError::EmptyWindowTitle`](crate::RuntimeError::EmptyWindowTitle)
    /// for an empty or whitespace-only title.
    pub fn new(title: impl Into<String>) -> Result<Self, RuntimeError> {
        let title = title.into();
        if title.trim().is_empty() {
            return Err(RuntimeError::EmptyWindowTitle);
        }
        Ok(Self {
            title,
            size: crate::Size::from([640, 480]),
            close_policy: DetachedClosePolicy::default(),
        })
    }
    /// Sets the action after host close admission. Defaults to re-dock.
    pub fn close_policy(mut self, policy: DetachedClosePolicy) -> Self {
        self.close_policy = policy;
        self
    }
    /// Configured detached close behavior.
    pub const fn closing_policy(&self) -> DetachedClosePolicy {
        self.close_policy
    }
    /// Sets a nonzero logical initial size. Native placement remains OS policy.
    ///
    /// # Errors
    /// [`RuntimeError::Geometry`] holding
    /// [`GeometryError::Empty`](crate::GeometryError::Empty) for a zero width or
    /// height.
    pub fn size(mut self, size: crate::Size) -> Result<Self, RuntimeError> {
        if size.width() <= 0.0 || size.height() <= 0.0 {
            return Err(crate::GeometryError::Empty.into());
        }
        self.size = size;
        Ok(self)
    }
    /// Human-readable native title, independent of identity.
    pub fn title(&self) -> &str {
        &self.title
    }
    /// Initial logical size, before user zoom and native DPI scaling.
    pub const fn initial_size(&self) -> crate::Size {
        self.size
    }
}

/// Recoverable native presentation failure. Existing windows remain available.
///
/// It sits above [`RuntimeError`]: every runtime failure, including invalid
/// geometry of a reported size or scale, is [`Self::Runtime`], and a
/// [`DrawError`](crate::DrawError) that holds a runtime error converts to that
/// same form. Backend causes are their diagnostic text.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum WindowError {
    /// Window allocation failed before presentation was moved.
    #[error("native window creation failed: {0}")]
    Creation(String),
    /// GPU/surface preparation failed before presentation was moved.
    #[error("native surface preparation failed: {0}")]
    Surface(String),
    /// Identity, modality or component cleanup rejected movement, or the native
    /// window reported a size or scale that yields no valid viewport, so
    /// presentation was not moved.
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
    /// The moved content could not be drawn. Never holds
    /// [`DrawError::Runtime`](crate::DrawError::Runtime); that is [`Self::Runtime`].
    #[error(transparent)]
    Drawing(crate::DrawError),
    /// The moved content held an analytic shape the renderer could not
    /// prepare: its geometry lies outside the range a renderer evaluates, or
    /// the command is malformed. A host that draws the content before
    /// completing the request reports it here. `App` completes a detach
    /// before drawing it, so a shape it then cannot prepare is the
    /// component's failure (`AppError::Shape`), not this request's.
    #[error(transparent)]
    Shape(crate::ShapePrepareError),
    /// The host discarded the request or shut down before completing it,
    /// including after a failure of its own unrelated to windows.
    #[error("native window request cancelled")]
    Cancelled,
}
impl From<WindowError> for crate::RuntimeError {
    /// Carries a window operation failure out of an application callback with `?`, as
    /// [`RuntimeError::Application`](crate::RuntimeError::Application) holding
    /// the whole error, downcastable through
    /// [`ApplicationError::downcast_ref`](crate::ApplicationError::downcast_ref).
    /// [`WindowError::Runtime`] becomes the runtime error it holds, so a runtime
    /// failure keeps one form. This is the error policy's callback-boundary
    /// exception; see [`RuntimeError`](crate::RuntimeError).
    fn from(error: WindowError) -> Self {
        match error {
            WindowError::Runtime(error) => error,
            error => Self::Application(crate::ApplicationError::new(error)),
        }
    }
}
impl From<crate::DrawError> for WindowError {
    /// [`DrawError::Runtime`](crate::DrawError::Runtime) becomes
    /// [`WindowError::Runtime`], so a runtime failure has one form.
    fn from(error: crate::DrawError) -> Self {
        match error {
            crate::DrawError::Runtime(error) => Self::Runtime(error),
            error => Self::Drawing(error),
        }
    }
}
crate::error::leaf_conversions!(WindowError => WindowError::Runtime);
impl Shared {
    /// Refuses a window of another runtime or a closed one.
    fn check_window(&self, window: &NativeWindowId) -> Result<(), RuntimeError> {
        if !std::ptr::eq(window.0.runtime.as_ptr(), self) {
            return Err(RuntimeError::ForeignRuntime);
        }
        if !window.0.mounted.get() {
            return Err(RuntimeError::Unmounted);
        }
        Ok(())
    }
    /// Whether `window` is an open presentation root of this runtime.
    pub(super) fn has_window(&self, window: &NativeWindowId) -> bool {
        self.check_window(window).is_ok()
    }
}

impl Runtime {
    /// The main presentation root, retained until runtime destruction.
    pub fn primary_window(&self) -> NativeWindowId {
        self.primary_window.clone()
    }
    // Documented on `crate::host::HostIntegration::current_window`.
    pub(crate) fn current_window(&self) -> NativeWindowId {
        NativeWindowId(self.window.shared.clone())
    }
    /// All mounted native presentation roots, in creation order.
    pub fn native_windows(&self) -> Vec<NativeWindowId> {
        let windows = self.shared.windows.live().into_iter();
        windows
            .filter(|window| window.mounted.get())
            .map(NativeWindowId)
            .collect()
    }
    /// The selected window's data, then the others'.
    pub(super) fn windows(&self) -> impl Iterator<Item = &WindowData> {
        std::iter::once(&self.window).chain(self.parked_windows.values())
    }
    pub(super) fn window_mut(&mut self, serial: u64) -> Option<&mut WindowData> {
        if self.window.shared.serial == serial {
            Some(&mut self.window)
        } else {
            self.parked_windows.get_mut(&serial)
        }
    }
    /// Runs `act` with `window` selected, then selects the window that was,
    /// unless `act` retired it.
    pub(crate) fn in_window<T, E: From<RuntimeError>>(
        &mut self,
        window: &NativeWindowId,
        act: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let previous = self.current_window();
        self.select_window(window)?;
        let result = act(self);
        self.restore_window(&previous)?;
        result
    }
    /// Selects the window an operation started in again, unless it retired it.
    pub(super) fn restore_window(&mut self, previous: &NativeWindowId) -> Result<(), RuntimeError> {
        if previous.0.mounted.get() {
            self.select_window(previous)
        } else {
            Ok(())
        }
    }
    /// Selects `previous` again after a failed movement, so a headless host's
    /// next operation reaches the root it had selected. A root the failed
    /// operation retired cannot be selected and is skipped.
    pub(super) fn restore_selection(&mut self, previous: &NativeWindowId) {
        if self.contains_window(previous)
            && let Err(error) = self.select_window(previous)
        {
            // Only a closed runtime or a forbidden phase refuses a mounted root;
            // both already refused the movement, so this is not reached.
            self.window.focus_errors.push_back(error);
        }
    }
    /// Whether any open root is shown, so that a flush of it can present.
    pub(crate) fn any_root_shown(&self) -> bool {
        self.native_windows()
            .iter()
            .any(|window| window.0.visible.get())
    }
    // Documented on `crate::host::HostIntegration::select_window`.
    pub(crate) fn select_window(&mut self, window: &NativeWindowId) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        self.shared.check_window(window)?;
        if self.current_window() != *window {
            let next = self.parked_windows.remove(&window.0.serial);
            let next = next.ok_or(RuntimeError::Unmounted)?;
            let previous = std::mem::replace(&mut self.window, next);
            self.parked_windows.insert(previous.shared.serial, previous);
        }
        Ok(())
    }
    /// The view's current presentation window.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for a view of another runtime and `Unmounted` for an
    /// unmounted one.
    pub fn window_of(&self, view: &WidgetId) -> Result<NativeWindowId, RuntimeError> {
        self.check(view)?;
        Ok(NativeWindowId(view.0.window()))
    }
    /// Whether this identity still names an available presentation root.
    pub fn contains_window(&self, window: &NativeWindowId) -> bool {
        self.shared.has_window(window)
    }
    /// Borrows `window`'s retained data without selecting it.
    pub(super) fn window_data(&self, window: &NativeWindowId) -> Result<&WindowData, RuntimeError> {
        self.shared.check_window(window)?;
        if *window == self.current_window() {
            return Ok(&self.window);
        }
        self.parked_windows
            .get(&window.0.serial)
            .ok_or(RuntimeError::Unmounted)
    }
    // Documented on `crate::host::HostIntegration::set_window_visible`.
    pub(crate) fn set_window_visible(&mut self, visible: bool) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        if self.window.shared.visible.replace(visible) == visible {
            return Ok(());
        }
        if !visible {
            self.clear_focus();
            self.window.resume_modal = !self.window.surfaces.is_empty();
        }
        self.native_hiding = !visible;
        for root in self.root_order() {
            self.refresh_visibility(root, visible);
        }
        self.native_hiding = false;
        Ok(())
    }
    /// Current detached root's content, absent for the main window.
    pub fn detached_view(&self) -> Option<WidgetId> {
        self.window.detached_root.clone()
    }
    // Documented on `crate::host::HostIntegration::native_window_options`.
    pub(crate) fn native_window_options(&self) -> Option<&NativeWindowOptions> {
        self.window.options.as_ref()
    }
    /// Reads UI-local state without subscribing.
    /// Native hosts use this for deferred admission; it never schedules polling.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for a signal of another runtime, `Closed` after shutdown
    /// and `BorrowConflict` when the value is being written.
    pub fn read_signal<T: Clone + 'static>(
        &self,
        signal: &ReadSignal<T>,
    ) -> Result<T, RuntimeError> {
        self.shared.check_same(signal.shared())?;
        signal.get()
    }
}

impl ChildInfo {
    /// Detached presentation root, or None when the child is laid out inline.
    /// Ownership and identity are retained in both cases.
    pub fn detached_window(&self) -> Option<NativeWindowId> {
        self.id
            .0
            .detached
            .get()
            .then(|| NativeWindowId(self.id.0.window()))
    }
}
