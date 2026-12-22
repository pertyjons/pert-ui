//! Runtime failures and where in a component they happened.

/// The component where a failing flush or paint first failed, as
/// [`Runtime::last_failure`](crate::Runtime::last_failure) reports it.
///
/// The error itself is the one the flush or paint returned; this says where it
/// arose, for a report a developer can act on.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct FailureSite {
    /// The keys from the root to the component the failure belongs to, the
    /// root's first: the component whose callback failed, or for
    /// [`FailurePhase::Reconcile`] the component whose requested children were
    /// rejected. Every key names a mounted component.
    pub path: Vec<String>,
    /// What failed for that component.
    pub phase: FailurePhase,
    /// For [`FailurePhase::Reconcile`], the keys from the requested children
    /// down to the rejected description: the duplicated key, the element
    /// whose type changed or whose description failed, the parent of an empty
    /// key, or a surviving child that manages its own children but was given
    /// some. These descriptions need not be mounted. Empty for the other
    /// phases, and for an error that names no element, such as an owner that
    /// cannot take children.
    pub description: Vec<String>,
}

/// What a [`FailureSite`] says failed: one of the component's callbacks, or
/// the runtime's reconciliation of the children it requested.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FailurePhase {
    /// [`Component::update`](crate::Component::update).
    Update,
    /// [`Component::measure`](crate::Component::measure) or [`Component::measure_limits`](crate::Component::measure_limits).
    Measure,
    /// [`Component::arrange`](crate::Component::arrange).
    Arrange,
    /// [`Component::paint`](crate::Component::paint) or [`Component::paint_foreground`](crate::Component::paint_foreground).
    Paint,
    /// The children the component requested through
    /// [`UpdateContext::request_children`](crate::UpdateContext::request_children), as `Dynamic`,
    /// `Show` and `Each` do, were rejected before they replaced the current ones: an
    /// empty or duplicated key, a changed component type under a kept key,
    /// or an error from [`Component::check_description`](crate::Component::check_description). A panic is not
    /// reported here: it resumes unwinding.
    Reconcile,
}

impl std::fmt::Display for FailureSite {
    /// Writes the phase and the key path, as in `update of root/form/name`,
    /// followed for a rejected description by its keys, as in
    /// `reconciliation of root/list at items/row-3`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let phase = match self.phase {
            FailurePhase::Update => "update",
            FailurePhase::Measure => "measurement",
            FailurePhase::Arrange => "arrangement",
            FailurePhase::Paint => "painting",
            FailurePhase::Reconcile => "reconciliation",
        };
        write!(f, "{phase} of {}", self.path.join("/"))?;
        if !self.description.is_empty() {
            write!(f, " at {}", self.description.join("/"))?;
        }
        Ok(())
    }
}

/// Failure in UI-local state or component scheduling, the error of component
/// and runtime callbacks.
///
/// Leaf errors, such as [`GeometryError`](crate::GeometryError),
/// [`BindingError`](crate::BindingError) or [`ChoiceError`](crate::ChoiceError),
/// convert into it with `?`, and each has exactly one form here. An
/// application's own failure is [`Self::Application`]. Higher-level errors
/// ([`DrawError`](crate::DrawError), [`WorkspaceError`](crate::WorkspaceError),
/// [`WindowError`](crate::WindowError) and the facade's application error) wrap
/// it; it never wraps them structurally. The one exception is at the callback
/// boundary: `?` in an application callback converts a
/// [`WorkspaceError`](crate::WorkspaceError) or
/// [`CaptureError`](crate::CaptureError) returned by a runtime method, or the
/// [`WindowError`](crate::WindowError) a
/// [`PresentationReceipt`](crate::PresentationReceipt) reports in
/// [`PresentationStatus::Failed`](crate::PresentationStatus::Failed), into
/// [`Self::Application`], holding the whole error for downcasting, except that
/// one holding a runtime failure in its `Runtime` variant becomes that failure.
/// Through the facade such a callback failure is `AppError::Runtime`; code
/// that returns `AppError` directly, such as an `App` initializer, converts
/// these errors with `.map_err(RuntimeError::from)?`. The set grows with the
/// runtime, so matches need a wildcard arm. `docs/contracts.md` records this
/// error policy.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{GeometryError, Runtime, RuntimeError, Viewport};
/// fn configure(ui: &mut Runtime, width: f32) -> Result<(), RuntimeError> {
///     ui.set_viewport(Viewport::new(width, 200.0, 1.0)?)?;
///     Ok(())
/// }
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// assert_eq!(
///     configure(&mut ui, -10.0),
///     Err(RuntimeError::Geometry(GeometryError::Negative))
/// );
/// ```
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum RuntimeError {
    /// Presentation ceilings must be finite and between
    /// [`PresentationRate::MIN`](crate::PresentationRate::MIN) and
    /// [`PresentationRate::MAX`](crate::PresentationRate::MAX), 1 and 1000 Hz.
    #[error(
        "presentation rate must be finite and between {} and {} Hz",
        crate::PresentationRate::MIN.hertz(),
        crate::PresentationRate::MAX.hertz()
    )]
    InvalidPresentationRate,
    /// A parameter binding, its edit protocol or its host delivery refused the
    /// operation.
    #[error(transparent)]
    Binding(#[from] crate::BindingError),
    /// An opacity value was non-finite or outside `0.0..=1.0`.
    #[error(transparent)]
    Opacity(#[from] crate::OpacityError),
    /// An application's own failure, returned from a callback through the
    /// library. The library never produces it. A boxed
    /// `Box<dyn Error + Send + Sync>` becomes one with
    /// [`ApplicationError::from`](crate::ApplicationError::from), which keeps
    /// its source chain; `RuntimeError` has no conversion from the box itself.
    #[error(transparent)]
    Application(#[from] crate::ApplicationError),
    /// The bounded application operation queue is full; the operation was refused.
    #[error("application operation queue is full")]
    TaskQueueFull,
    /// [`Runtime::MAX_BACKGROUND_TASKS`](crate::Runtime::MAX_BACKGROUND_TASKS) background tasks wait for their
    /// results; [`Runtime::spawn`](crate::Runtime::spawn) started nothing.
    #[error("too many background tasks are waiting")]
    BackgroundFull,
    /// The operating system could not start a background thread for
    /// [`Runtime::spawn`](crate::Runtime::spawn); nothing was started.
    #[error("a background thread could not start: {0}")]
    BackgroundSpawn(std::io::ErrorKind),
    /// Work started with [`Runtime::spawn`](crate::Runtime::spawn) panicked, so it has no result to
    /// deliver.
    #[error("background work panicked")]
    BackgroundPanicked,
    /// [`Runtime::MAX_INTERVALS`](crate::Runtime::MAX_INTERVALS) interval timers run;
    /// [`Runtime::start_interval`](crate::Runtime::start_interval) started nothing.
    #[error("too many interval timers are running")]
    IntervalsFull,
    /// Command registration requires a nonblank human-readable name.
    #[error("command name is empty")]
    EmptyCommandName,
    /// Two aliases/bindings match ambiguously in the same scope and phase; the
    /// chord is the one that conflicts. A held-key registration reports its
    /// conflicting key with the registration's modifiers.
    #[error("shortcut {0} is ambiguous in its scope")]
    ShortcutConflict(crate::KeyChord),
    /// The view's description forbids moving it to its own presentation root.
    #[error("view is not detachable")]
    NotDetachable,
    /// A command identity is foreign or no longer registered.
    #[error("command is no longer registered")]
    StaleCommand,
    /// A captured command target is hidden, removed or moved to another window.
    #[error("command target is no longer available")]
    StaleCommandTarget,
    /// The native presentation request queue holds
    /// [`Runtime::MAX_WINDOW_REQUESTS`](crate::Runtime::MAX_WINDOW_REQUESTS) requests; the request was refused.
    #[error("native window request queue is full")]
    WindowRequestFull,
    /// The queued reveal request queue holds [`Runtime::MAX_REVEAL_REQUESTS`](crate::Runtime::MAX_REVEAL_REQUESTS)
    /// requests; the request was refused.
    #[error("reveal request queue is full")]
    RevealQueueFull,
    /// The queued command invocation queue holds
    /// [`Runtime::MAX_QUEUED_COMMANDS`](crate::Runtime::MAX_QUEUED_COMMANDS) invocations; the invocation was refused.
    #[error("command invocation queue is full")]
    CommandQueueFull,
    /// The view already occupies its own native presentation root.
    #[error("view is already detached")]
    AlreadyDetached,
    /// Root replacement requires an ordinary, attached root in the selected
    /// primary window. A child or a drag preview cannot be replaced this way.
    #[error("component is not a replaceable root in the selected primary window")]
    NotReplaceableRoot,
    /// The requested root is not a detached view.
    #[error("window is not detached")]
    NotDetached,
    /// A prepared movement no longer matches the view presentation.
    #[error("presentation changed while native resources were prepared")]
    StalePresentation,
    /// A floating window requires a nonblank human-readable title, independently of its key.
    #[error("floating window title must not be empty")]
    EmptyWindowTitle,
    /// A modal chain already occupies the requested scope; the new dialog closes
    /// with a failure outcome and the existing chain remains active.
    #[error("modal scope already occupied")]
    ModalConflict,
    /// An input/focus target is blocked by an active modal surface.
    #[error("target is blocked by a modal surface")]
    ModalBlocked,
    /// A dialog is already open or its previous outcome has not been taken.
    #[error("dialog is open or has an unread outcome")]
    DialogBusy,
    /// A `DraftEditorController` is already used by another mounted
    /// `DraftEditor`; the later mount fails its updates
    /// until the earlier one unmounts.
    #[error("draft editor controller is used by another mounted editor")]
    DraftEditorBusy,
    /// A notification queue has reached its documented visible plus pending capacity.
    #[error("notification queue is full")]
    ToastFull,

    /// Numeric input configuration or an external numeric value was rejected.
    #[error(transparent)]
    NumberInput(#[from] crate::NumberInputError),
    /// Text validation or composition input was rejected.
    #[error(transparent)]
    TextEdit(#[from] crate::TextEditError),
    /// A clipboard operation failed without deleting source text.
    #[error(transparent)]
    Clipboard(#[from] crate::ClipboardError),
    /// A parameter specification rejected a canonical value.
    #[error(transparent)]
    Parameter(#[from] crate::ParameterError),
    /// A parameter identity could not be constructed or advanced.
    #[error(transparent)]
    ParameterId(#[from] crate::ParameterIdError),
    /// A position could not become a normalized value.
    #[error(transparent)]
    NormalizedValue(#[from] crate::NormalizedValueError),
    /// A live-data bridge could not be configured or restarted.
    #[error(transparent)]
    Live(#[from] crate::LiveError),
    /// A choice or menu list is invalid, such as one with duplicate values or an
    /// empty action key.
    #[error(transparent)]
    Choice(#[from] crate::ChoiceError),
    /// A coordinate, extent, scale or transform was invalid.
    #[error(transparent)]
    Geometry(#[from] crate::GeometryError),
    /// A handle belongs to a different runtime.
    #[error("handle belongs to another runtime")]
    ForeignRuntime,
    /// A component has been unmounted.
    #[error("component is not mounted")]
    Unmounted,
    /// The component is hidden and cannot receive the requested operation.
    /// Reveal also returns this for a host-hidden native window; retry after
    /// the host reports that window visible.
    #[error("component is hidden")]
    Hidden,
    /// A component key, the one held here, is already mounted under the same
    /// parent.
    #[error("component key `{0}` is already in use")]
    DuplicateKey(String),
    /// A key must contain a non-whitespace character.
    #[error("component key must not be empty")]
    EmptyKey,
    /// A declared or queried exposed-part name contains no non-whitespace
    /// character. See [`Element::expose_part`](crate::Element::expose_part).
    #[error("an exposed component part name must not be blank")]
    EmptyExposedPartName,
    /// A singular exposed-part lookup matched several declarations in the
    /// same composite scope. No target was chosen.
    #[error("several exposed parts of component {owner} have the name `{name}`")]
    AmbiguousExposedPart {
        /// Runtime-local incarnation of the lookup's owner, as inspection reports it.
        owner: u64,
        /// The exact requested part name.
        name: String,
    },
    /// A key or address lookup below an ancestor matched more than one
    /// descendant, because keys are unique only among siblings; see
    /// [`Runtime::find_descendant`](crate::Runtime::find_descendant) and [`Runtime::find`](crate::Runtime::find). It holds the key, or
    /// for an address lookup the address with its segments joined by `/`.
    #[error("several descendants share the key `{0}`")]
    AmbiguousKey(String),
    /// State writes during component evaluation are forbidden.
    #[error("state cannot be written during component update")]
    WriteDuringUpdate,
    /// State writes while recording drawing commands are forbidden.
    #[error("state cannot be written during paint")]
    WriteDuringPaint,
    /// State writes from an inspection provider are forbidden.
    #[error("state cannot be written during inspection")]
    WriteDuringInspection,
    /// State writes from a parameter delivery callback are forbidden; defer UI
    /// work to the next ordinary application event.
    #[error("state cannot be written during parameter delivery")]
    WriteDuringDelivery,
    /// A user-defined clone/equality operation reentered a borrowed signal.
    #[error("signal is already borrowed")]
    BorrowConflict,
    /// The owning runtime has been dropped.
    #[error("runtime is closed")]
    Closed,
    /// Supplied elapsed time moved backwards.
    #[error("runtime clock must be monotonic")]
    TimeReversed,
    /// A deadline or identity counter cannot advance.
    #[error("runtime counter or deadline exhausted")]
    Exhausted,
    /// One flush and its internal follow-ups exceeded [`Runtime::MAX_FLUSH_WAVES`](crate::Runtime::MAX_FLUSH_WAVES).
    /// Pending updates/focus work remain available for explicit repair and retry.
    #[error("component updates did not settle within the flush wave limit")]
    UpdateLimit,
    /// A custom wake delay must be strictly positive.
    #[error("wake delay must be positive")]
    ZeroDelay,
    /// A user gesture owns the state the write addresses until it ends, such
    /// as a column width while its header edge is being dragged. Nothing was
    /// changed; retry after the gesture ends.
    #[error("a user gesture owns this state until it ends")]
    GestureInProgress,
    /// State writes during measurement or placement are forbidden.
    #[error("state cannot be written during layout")]
    WriteDuringLayout,
    /// Custom layout returned invalid geometry or child placement.
    #[error(transparent)]
    Layout(#[from] crate::LayoutError),
    /// A surviving child key, the one held here, cannot change its concrete
    /// component type.
    #[error("retained child `{0}` changed its component type")]
    ChildTypeChanged(String),
    /// Text preparation or font resolution failed.
    #[error(transparent)]
    Text(#[from] crate::TextError),
    /// Font registration, identity or icon mapping failed.
    #[error(transparent)]
    Font(#[from] crate::FontError),
    /// Capture requires a held button and cannot steal another component's capture.
    #[error("pointer capture is unavailable")]
    CaptureUnavailable,
    /// A drag session is already active or requested, or the source permits no
    /// operation.
    #[error("a drag session cannot start now")]
    DragUnavailable,
    /// A drop target accepted an operation its source does not permit.
    #[error("drop target accepted an operation the source does not permit")]
    DropNotPermitted,
    /// A retained subtree cannot move to the requested owner: the move would leave
    /// its native presentation root, the subtree contains a detached view, or the
    /// component is a promoted surface root anchored to its current owner.
    #[error("component cannot move to the requested owner")]
    NotMovable,
}

impl From<crate::EditError> for RuntimeError {
    /// The binding form, [`RuntimeError::Binding`] holding [`BindingError::Edit`](crate::BindingError::Edit).
    fn from(error: crate::EditError) -> Self {
        Self::Binding(error.into())
    }
}
impl From<crate::DeliveryError> for RuntimeError {
    /// The binding form, [`RuntimeError::Binding`] holding [`BindingError::Delivery`](crate::BindingError::Delivery).
    fn from(error: crate::DeliveryError) -> Self {
        Self::Binding(error.into())
    }
}
impl From<crate::FontDiscoveryError> for RuntimeError {
    /// The font form, [`RuntimeError::Font`] holding [`FontError::Discovery`](crate::FontError::Discovery).
    fn from(error: crate::FontDiscoveryError) -> Self {
        Self::Font(error.into())
    }
}
