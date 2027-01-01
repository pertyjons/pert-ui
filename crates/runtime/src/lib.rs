#![doc = include_str!("../README.md")]
// Doctests allow unused code by default; an example imports exactly what it
// uses, so an unused import fails it.
#![doc(test(attr(deny(unused_imports))))]

/// Implements `Debug` for a description, showing its type name and, for a
/// keyed item description, its key.
///
/// A description's content may be bound to signals, which formatting must not
/// read inside a runtime phase, and its callbacks cannot be formatted, so
/// neither is shown. Nothing bounds the description's type parameter.
macro_rules! description_debug {
    ($name:ident $(<$param:ident>)?) => {
        /// Shows only the type. A description's content, bindings and
        /// callbacks are not formatted; where the description is mounted as an
        /// [`Element`](crate::Element), that element's `Debug` shows its key.
        impl$(<$param>)? ::std::fmt::Debug for $name$(<$param>)? {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    };
    ($name:ident, key = $key:expr) => {
        /// Shows the item's key. Its content, bindings and callbacks are not
        /// formatted.
        impl ::std::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                let key: fn(&Self) -> &str = $key;
                f.debug_struct(stringify!($name))
                    .field("key", &key(self))
                    .finish_non_exhaustive()
            }
        }
    };
}

mod error;
mod input;
mod live_data;
mod painting;
mod theme;
mod tooling;
pub use error::{ApplicationError, ChoiceError, NumberInputError};
pub use tooling::conformance::{Redescribed, RedescriptionError, check_redescription, redescribe};
mod workspace;
pub use pert_ui_scene::{
    ArcGeometry, Border, Boundary, CaptureRenderError, Color, Corner, CornerKind, CornerPosition,
    DisplayList, DisplayListParts, DrawCommand, ExternalTextureAlpha, ExternalTextureId, FillRule,
    FrameError, FrameImage, FrameMapping, GeometryError, Gradient, GradientError, GradientExtend,
    GradientGeometry, GradientId, GradientMapping, GradientRangePolicy, GradientSpace,
    GradientStops, HexColorError, ImageId, ImageSampling, Inner, LayerClip, LayerPrepareError,
    Length, LimitError, LineCap, LineJoin, MaskBlend, MaskId, MaskImage, Opacity, OpacityError,
    OpaqueColor, Paint, Path, PathBuilder, PathElement, PathError, PhysicalExtent, Point,
    PreparedCorner, PreparedLayer, PreparedPaint, PreparedShadow, PreparedShape, PreparedStroke,
    Projection, QuarterTurn, RasterImage, RecordedPaint, Rect, ResourceKind, SceneError, Shadow,
    ShadowCaster, ShadowParameters, Shape, ShapeCoverage, ShapeGeometry, ShapeParameters,
    ShapePrepareError, ShapeStyle, Size, StrokeCoverage, StrokePrepareError, StrokeSegment,
    StrokeStyle, Transform2D, TranslucentColorError, TriangleGeometry, UiZoom, VectorGeometry,
    VectorId, VectorRasterizer, VectorStyle, ViewScale, ViewTransform, Viewport,
};
pub use text::editor_session::{
    EditorAttachment, EditorCompletion, EditorOutcome, EditorSession, EditorStart, EditorTrigger,
};
pub use workspace::{
    IgnoredEntry, RestoreRejection, ViewState, Workspace, WorkspaceError, WorkspacePath,
    WorkspaceReport, WorkspaceSettings, WorkspaceValue,
};
mod strings;
pub use strings::{StringRole, UiMessage, UiStringError, UiStrings};
mod content_search;
pub use content_search::{
    ContentField, ContentHit, ContentJump, ContentQuery, ContentRows, ContentSearch,
    ContentSearchError, ContentStep, ContentTarget, PendingJump,
};
pub use input::activation::ActivationState;
pub use painting::control_box::{ControlBox, ControlBoxKind, ControlState, MetricSource};
mod tables;
mod text;
pub use runtime::fonts::{FontManager, IconManager};
pub use text::input::{
    Clipboard, ClipboardError, SetNumberOutcome, TextCommand, TextCommandOutcome, TextEditError,
    TextInputState, TextPreedit,
};
pub use text::selection::{CaretAffinity, SelectionExtension, TextMovement, TextSelection};
pub use text::{
    DiscoveredFamily, FallbackDiscovery, FittedText, FontData, FontDiscovery, FontDiscoveryError,
    FontDiscoveryRequest, FontError, FontFamilyId, FontId, FontRole, FontSource, FontStyle,
    FontWeight, HighlightError, Icon, IconGlyph, IconSource, ParagraphDirection, ParagraphLayout,
    RichText, TextColor, TextError, TextFormat, TextLayout, TextLimit, TextOverflow, TextSpan,
    TextStyle,
};
mod layout;
pub use layout::{
    ArrangeContext, Constraints, EachItem, Element, IntoElement, LayoutError, MeasureContext,
    Orientation, Presence, RowItem, SizeLimits,
};
pub use live_data::requests::{RequestTicket, RequestTracker, TicketStatus};
pub use painting::{
    error::DrawError,
    images::ExternalTextureOptions,
    origins::{OriginRun, PaintOrigins, PaintPart, PresentedComponent},
    painter::Painter,
};
pub use theme::paint::{
    PaintGroup, PaintRole, ThemeCoord, ThemePaint, ThemePaintError, ThemePaintGeometry, ThemePoint,
    ThemeSource, ThemeSourceKind,
};
pub use tooling::capture::{Capture, CaptureError, CaptureJob, CaptureRequest, CaptureTarget};
pub use tooling::paint::{InspectedRamp, PaintInspection};
pub use tooling::service::{
    Depth, Detail, DiagnosticCommand, EventHistory, InspectionClient, InspectionQuery,
    InspectionReply, InspectionService, Pending, QueryResult, RequestError, Selector, WaitError,
};
#[cfg(feature = "serde")]
mod serde_float;
pub use input::click::ClickCounter;
pub use input::drag::{
    DRAG_THRESHOLD, DragEvent, DragInspection, DragOutcome, DragPayload, DragPhase, DragPreview,
    DragRole, DropOperation, DropOperations, DropResponse,
};
pub use input::gesture::{DragStep, DragTracker};
pub use input::pointer::{
    CursorIcon, InputOutcome, InteractionState, Magnification, ModalScope, PointerButton,
    PointerDispatch, PointerEvent, PointerKind,
};
pub use tooling::profiling::{ProfileOperation, ProfileSample, ProfileSnapshot, ProfileStats};
mod parameter_binding;
pub use parameter_binding::remote::{
    AuthorityReceipt, AuthorityResponse, AuthorityStatus, RemoteCommit, RemoteHost,
    ResponseDisposition, SubmissionDelivery,
};
pub mod host;
mod runtime;
pub mod testing;
pub use runtime::application::{BackgroundTask, IntervalTimer};
pub use runtime::commands::{
    CommandContext, CommandEntry, CommandId, CommandInfo, CommandKey, CommandKeyInput,
    CommandOutcome, CommandReceipt, CommandScope, CommandSource, CommandStatus, KeyChord,
    KeyDispatch, TextKeyOutcome,
};
pub use runtime::native_windows::{
    DetachedClosePolicy, NativeWindowId, NativeWindowOptions, PreparedDetach, PresentationAction,
    PresentationReceipt, PresentationRequest, PresentationStatus, WindowError,
};
pub use runtime::notify::{ChangeOrigin, Notifier, SelectionChange};
pub use runtime::pointer::{ModalBackdrop, PressTarget};
pub use runtime::presentation::PresentationRate;
pub use runtime::reveal::{
    ChildReveal, ListRevealReceipt, ListRevealStatus, RevealOutcome, RevealReceipt, RevealRefusal,
    RevealStatus,
};
pub use runtime::surfaces::{SurfaceDismissal, SurfaceKind};
pub use runtime::tasks::{ShownTaskReceipt, TaskReceipt, TaskStatus};
mod permission;
mod transition;
pub use permission::Permission;
pub use text::source::TextSource;
pub use transition::{Easing, Transition};
mod signal;

pub use tooling::validation::{
    CollectionExtent, OverlapPolicy, ShortcutBinding, ShortcutScope, ValidationCode,
    ValidationHints, ValidationIssue, ValidationMarker, ValidationReport, ValidationSeverity,
};

pub use parameter_binding::{
    AnyDeliveryMonitor, AnyParameter, AnyParameterHost, AnyPreviewEvent, AnyTerminalEvent,
    BindingError, DeliveryError, DeliveryMonitor, DeliveryResolution, DeliverySnapshot,
    DeliveryStatus, EditSession, Parameter, ParameterHost, PreviewEvent, SinkError, SinkErrorKind,
    TerminalEvent,
};

pub use input::keyboard::{
    FocusDirection, KeyAction, KeyCode, KeyEvent, KeyTransition, KeyboardState, Modifiers,
};
pub use live_data::mailbox::{Mailbox, SendError, UiSender};
pub use live_data::series::{Delivery, Freshness, SeriesSource, SourceInspection, Telemetry};
pub use live_data::wake::{LiveWaker, WakeError};
pub use runtime::settings::{MotionPreference, TextRenderingMode, UiSettings};
pub use runtime::theme::ThemeManager;
pub use runtime::{
    ChildInfo, Component, EventContext, FailurePhase, FailureSite, FlushReport, Invalidation,
    Runtime, RuntimeError, UpdateContext, WeakWidgetId, WidgetId,
};
pub use signal::{
    CombineInput, CombineInputs, DescribeContext, ReadSignal, ReceiptStatus, Signal, StateOwner,
};
pub use theme::metrics::{Density, MetricRole, Spacing, ThemeMetrics, ThemeMode};
pub use theme::palette::{ColorRole, Palette, PaletteError};
pub use theme::value::Theme;
pub use tooling::diagnostics::{
    BorderInspection, BoxModelInspection, ComponentDetails, ComponentInspection, DebugMode,
    DebugOverlay, EventKind, EventRecord, EventStatus, InspectValue, InspectionSnapshot,
    ParameterInspection, SemanticAction, SemanticItem, SemanticRole, SemanticValue, Semantics,
    WindowInspection,
};

#[doc(inline)]
pub use pert_ui_core::{
    AnyParameterSnapshot, AnySpec, AnyValue, Capacity, ChoiceId, ChoiceOption, ChoiceOptionGroup,
    DrainReport, EditError, EditOutcome, EditSequence, EditSource, EditToken, HostValue,
    Incarnation, LiveError, LiveItem, NormalizedValue, NormalizedValueError, ParameterError,
    ParameterFamily, ParameterId, ParameterIdError, ParameterMapping, ParameterSnapshot,
    ParameterSpec, ParameterState, ParameterValue, PowerExponent, PreviewOutcome, PublishOutcome,
    Revision, Sample, SampleWindow, SampleWindowEntry, Sequence, SeriesConfig, SeriesConsumer,
    SeriesEndpoint, Timestamp, WakeFlag, series_bridge,
};

/// The core runtime names for `use pert_ui_runtime::prelude::*`.
///
/// Built-in widgets live in `pert-ui-widgets` and are combined with this
/// prelude by `pert_ui_widgets::prelude` and the `pert_ui` facade's `prelude`.
pub mod prelude {
    // Application-wide names.
    #[doc(no_inline)]
    pub use crate::{
        ApplicationError, Element, EventContext, FontData, FontSource, IntoElement, Permission,
        ReadSignal, Runtime, RuntimeError, Signal, StateOwner, WidgetId,
    };
    // Vocabulary: layout, paint and geometry.
    #[doc(no_inline)]
    pub use crate::{
        ChangeOrigin, Color, ColorRole, Constraints, Corner, CornerPosition, CursorIcon,
        ImageSampling, Length, ListRevealReceipt, ListRevealStatus, MetricRole, Opacity,
        Orientation, Point, QuarterTurn, RasterImage, RowItem, SelectionChange, Shadow, Shape,
        Size, SizeLimits, Spacing, SurfaceDismissal,
    };
    // Vocabulary: text and editing.
    #[doc(no_inline)]
    pub use crate::{
        DropOperation, DropOperations, EditorCompletion, EditorOutcome, EditorTrigger,
        FocusDirection, FontStyle, FontWeight, Icon, IconSource, NumberInputError, RichText,
        TextColor, TextCommand, TextFormat, TextOverflow, TextSpan, TextStyle,
    };
    // Commands and keys a shortcut writes.
    #[doc(no_inline)]
    pub use crate::{CommandKey, CommandScope, KeyChord, KeyCode, Modifiers};
    // The theme mode a theme switch writes; the theme services stay at the root.
    #[doc(no_inline)]
    pub use crate::ThemeMode;
    // Zoom geometry vocabulary.
    #[doc(no_inline)]
    pub use crate::{ViewScale, ViewTransform};
}

/// The core names implementing [`Component`] writes, for
/// `use pert_ui_runtime::component::*`.
///
/// Built-in embedded editor components (`DraftEditor` and its support types)
/// are added by `pert_ui_widgets::component` and re-exported by `pert_ui::component`.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{component::*, prelude::*};
/// use std::time::Duration;
///
/// struct Lamp {
///     on: bool,
/// }
///
/// impl Component for Lamp {
///     fn update(&mut self, _cx: &mut UpdateContext) -> Result<(), RuntimeError> {
///         Ok(())
///     }
///     fn focusable(&self) -> bool {
///         true
///     }
///     fn measure(
///         &self,
///         _cx: &MeasureContext<'_>,
///         _available: Constraints,
///     ) -> Result<Size, RuntimeError> {
///         Ok(Size::new(24.0, 24.0)?)
///     }
///     fn pointer_input(
///         &mut self,
///         cx: &mut EventContext,
///         event: PointerEvent,
///     ) -> Result<InputOutcome, RuntimeError> {
///         if let PointerKind::Press(PointerButton::Primary) = event.kind() {
///             self.on = !self.on;
///             cx.invalidate(Invalidation::Paint);
///             return Ok(InputOutcome::Handled);
///         }
///         Ok(InputOutcome::Ignored)
///     }
///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
///         let color = if self.on { Color::ACCENT } else { Color::SURFACE };
///         painter.fill_rect(Rect::new(0.0, 0.0, 24.0, 24.0)?, color);
///         Ok(())
///     }
///     fn inspect(&self) -> ComponentDetails {
///         ComponentDetails {
///             semantics: Some(
///                 Semantics::new(SemanticRole::Switch).value(SemanticValue::Bool(self.on)),
///             ),
///             properties: [("on".to_owned(), InspectValue::Bool(self.on))].into(),
///             ..ComponentDetails::default()
///         }
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::new(100.0, 50.0, 1.0)?)?;
/// ui.mount_tree(Element::new("lamp", Lamp { on: false }))?;
/// ui.flush(Duration::ZERO)?;
/// let press = PointerEvent::new(
///     Point::new(5.0, 5.0)?,
///     PointerKind::Press(PointerButton::Primary),
/// );
/// assert_eq!(ui.pointer_input(press)?, InputOutcome::Handled);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub mod component {
    #[doc(no_inline)]
    pub use crate::{
        ActivationState, ArrangeContext, ChildInfo, ChildReveal, CollectionExtent, Component,
        ComponentDetails, ContentRows, ControlBox, ControlBoxKind, ControlState, EventContext,
        Invalidation, MeasureContext, MetricSource, Notifier, UpdateContext, WeakWidgetId,
        WidgetId,
    };
    #[doc(no_inline)]
    pub use crate::{ApplicationError, DrawError, RuntimeError, SceneError};
    #[doc(no_inline)]
    pub use crate::{
        BorderInspection, BoxModelInspection, GradientExtend, GradientRangePolicy, GradientSpace,
        InspectValue, InspectedRamp, OverlapPolicy, PaintInspection, SemanticAction, SemanticItem,
        SemanticRole, SemanticValue, Semantics, ShortcutBinding, ShortcutScope, ValidationHints,
    };
    #[doc(no_inline)]
    pub use crate::{ClickCounter, DragStep, DragTracker, Easing, Transition};
    #[doc(no_inline)]
    pub use crate::{
        Color, ColorRole, Corner, CornerKind, CornerPosition, DisplayList, DrawCommand,
        ExternalTextureAlpha, ExternalTextureId, ExternalTextureOptions, FillRule, FontStyle,
        FontWeight, Icon, IconSource, ImageId, ImageSampling, LayerClip, Length, LineCap, LineJoin,
        MaskBlend, MaskId, MaskImage, MetricRole, Opacity, PaintPart, PaintRole, Painter, Path,
        PathBuilder, PathElement, QuarterTurn, RasterImage, RichText, Shadow, ShadowCaster, Shape,
        ShapeStyle, StrokeStyle, TextFormat, TextLayout, TextOverflow, TextStyle, VectorGeometry,
        VectorId, VectorStyle,
    };
    #[doc(no_inline)]
    pub use crate::{
        CommandContext, CommandId, CommandOutcome, CommandReceipt, CommandSource, CommandStatus,
    };
    #[doc(no_inline)]
    pub use crate::{
        CommandKey, CommandKeyInput, FocusDirection, InputOutcome, KeyAction, KeyCode, KeyEvent,
        KeyTransition, KeyboardState, Magnification, Modifiers, PointerButton, PointerEvent,
        PointerKind, SetNumberOutcome, TextCommand, TextCommandOutcome, TextInputState,
        TextKeyOutcome, TextPreedit,
    };
    #[doc(no_inline)]
    pub use crate::{
        Constraints, CursorIcon, ModalBackdrop, Point, Presence, Rect, Size, SizeLimits,
        SurfaceDismissal, SurfaceKind, Transform2D, ViewScale, ViewTransform, Viewport,
    };
    #[doc(no_inline)]
    pub use crate::{
        DRAG_THRESHOLD, DragEvent, DragOutcome, DragPayload, DragPhase, DragPreview, DragRole,
        DropOperation, DropOperations, DropResponse,
    };
    #[doc(no_inline)]
    pub use crate::{
        DetachedClosePolicy, NativeWindowId, NativeWindowOptions, PresentationReceipt,
        PresentationStatus, RevealOutcome, RevealReceipt, RevealRefusal, RevealStatus,
        ShownTaskReceipt, TaskReceipt, TaskStatus,
    };
    #[doc(no_inline)]
    pub use crate::{EditorAttachment, EditorOutcome, EditorSession, EditorStart, EditorTrigger};
    #[doc(no_inline)]
    pub use crate::{Element, MotionPreference, ReadSignal, ReceiptStatus, Signal};
    #[doc(no_inline)]
    pub use crate::{RestoreRejection, ViewState, WorkspaceError, WorkspaceValue};
}

/// Authoritative values, for `use pert_ui_runtime::parameter::*`: parameters,
/// edit gestures, hosts and external authority.
///
/// The parameter-only controls (`Slider`, `DragControl`, `InlineSlider`) are
/// added by `pert_ui_widgets::parameter` and re-exported by `pert_ui::parameter`.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{parameter::*, prelude::*};
///
/// let amount = ParameterSpec::new("Amount", -100.0, 100.0, 0.0)?;
/// let position = NormalizedValue::try_from(0.75)?;
/// assert_eq!(amount.denormalize(position), 50.0);
/// assert_eq!(amount.normalize(&f32::NAN), Err(ParameterError::NonFinite));
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// // The host owner must stay alive: dropping it removes the parameter.
/// let (value, host) = ui.parameter(ParameterId::new(1, 42, "amount")?, amount)?;
/// host.write_base(25.0)?;
/// assert_eq!(value.snapshot().get()?.base, 25.0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub mod parameter {
    #[doc(no_inline)]
    pub use crate::{
        AnyDeliveryMonitor, AnyParameter, AnyParameterHost, AnyParameterSnapshot, AnyPreviewEvent,
        AnySpec, AnyTerminalEvent, AnyValue, AuthorityReceipt, AuthorityResponse, AuthorityStatus,
        BindingError, ChoiceId, ChoiceOption, ChoiceOptionGroup, DeliveryError, DeliveryMonitor,
        DeliveryResolution, DeliverySnapshot, DeliveryStatus, EditError, EditOutcome, EditSequence,
        EditSession, EditSource, EditToken, HostValue, NormalizedValue, NormalizedValueError,
        Parameter, ParameterError, ParameterFamily, ParameterHost, ParameterId, ParameterIdError,
        ParameterMapping, ParameterSnapshot, ParameterSpec, ParameterState, ParameterValue,
        PowerExponent, PreviewEvent, PreviewOutcome, RemoteCommit, RemoteHost, ResponseDisposition,
        Revision, SinkError, SinkErrorKind, SubmissionDelivery, TerminalEvent,
    };
}

/// Commands and shortcuts, for `use pert_ui_runtime::commands::*`.
///
/// The command palette widget is added by `pert_ui_widgets::commands` and
/// re-exported by `pert_ui::commands`.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{commands::*, prelude::*};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let deleted = ui.signal(0);
/// let count = deleted.clone();
/// let delete: CommandId = ui.register_command(
///     "Delete",
///     CommandScope::Application,
///     vec![KeyChord::named(KeyCode::Delete)],
///     move |_, _| count.update(|n| *n += 1),
/// )?;
/// let context = ui.command_context(CommandSource::Programmatic);
/// let info: CommandInfo = ui.command_info(&delete, &context)?;
/// assert!(info.enabled);
/// let outcome = ui.invoke_command(&delete, context)?;
/// assert!(matches!(outcome, CommandOutcome::Invoked));
/// assert_eq!(deleted.get()?, 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub mod commands {
    #[doc(no_inline)]
    pub use crate::{
        CommandContext, CommandEntry, CommandId, CommandInfo, CommandKey, CommandOutcome,
        CommandReceipt, CommandScope, CommandSource, CommandStatus, HeldCancellation, HeldInputId,
        IconSource, KeyChord, KeyCode, Modifiers, NativeWindowId,
    };
}

/// Native window identities, options and presentation receipts, for
/// `use pert_ui_runtime::windowing::*`.
///
/// Built-in windowing layout widgets (`WindowLayer`, `SplitPane`,
/// `RegionLayout`, `ToolWindowLayout`, etc.) are added by
/// `pert_ui_widgets::windowing` and re-exported by `pert_ui::windowing`.
pub mod windowing {
    #[doc(no_inline)]
    pub use crate::{
        DetachedClosePolicy, NativeWindowId, NativeWindowOptions, NormalizedValue,
        PresentationReceipt, PresentationStatus, Rect, WindowError,
    };
}

/// Inspection, capture, profiling and validation, for an application's own
/// tooling and tests, for `use pert_ui_runtime::inspection::*`.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{component::*, inspection::*, prelude::*};
/// use std::time::Duration;
///
/// struct Title;
/// impl Component for Title {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
///     fn inspect(&self) -> ComponentDetails {
///         ComponentDetails {
///             semantics: Some(Semantics::new(SemanticRole::Label).name("Profile")),
///             ..ComponentDetails::default()
///         }
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
/// ui.mount_tree(Element::new("title", Title))?;
/// ui.flush(Duration::ZERO)?;
/// let query = InspectionQuery::components(Selector::key("title")).detail(Detail::Semantics);
/// let result: QueryResult = ui.query(&query);
/// let semantics: &Semantics = result.components[0]
///     .details
///     .semantics
///     .as_ref()
///     .ok_or("the component has semantics")?;
/// assert_eq!(semantics.name.as_deref(), Some("Profile"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub mod inspection {
    #[doc(no_inline)]
    pub use crate::{
        BorderInspection, BoxModelInspection, Capture, CaptureError, CaptureRequest, CaptureTarget,
        ComponentDetails, ComponentInspection, DebugMode, DebugOverlay, Depth, Detail,
        DiagnosticCommand, DragInspection, EventHistory, EventKind, EventRecord, EventStatus,
        FailurePhase, FailureSite, FlushReport, FrameError, FrameImage, GradientExtend,
        GradientRangePolicy, GradientSpace, InspectValue, InspectedRamp, InspectionClient,
        InspectionQuery, InspectionReply, InspectionService, InspectionSnapshot, Invalidation,
        KeyEvent, LimitError, ModalScope, NativeWindowId, OverlapPolicy, PaintInspection,
        ParameterInspection, Pending, PressTarget, ProfileOperation, ProfileSample,
        ProfileSnapshot, ProfileStats, QueryResult, Rect, RequestError, ResourceKind, Selector,
        SemanticAction, SemanticItem, SemanticRole, SemanticValue, Semantics, ShortcutBinding,
        ShortcutScope, SourceInspection, ValidationCode, ValidationHints, ValidationIssue,
        ValidationMarker, ValidationReport, ValidationSeverity, Viewport, WaitError,
        WindowInspection,
    };
}

/// Data from other threads, for `use pert_ui_runtime::live::*`: lossy live
/// series and owned values through mailboxes.
///
/// The live widgets (`LevelMeter` and `Trace`) are added by
/// `pert_ui_widgets::live` and re-exported by `pert_ui::live`.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{live::*, prelude::*};
/// use std::time::Duration;
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let (mut endpoint, consumer) = series_bridge::<f32>(SeriesConfig::new(Capacity::new(64)?));
/// let _source = ui.series_source(consumer, Delivery::Polled);
/// ui.flush(Duration::ZERO)?;
/// endpoint.publish(0.5, Timestamp::new(1));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub mod live {
    #[doc(no_inline)]
    pub use crate::{
        Capacity, Delivery, DrainReport, Freshness, Incarnation, LiveError, LiveItem, LiveWaker,
        Mailbox, ParameterSpec, PublishOutcome, Sample, SampleWindow, SampleWindowEntry, SendError,
        Sequence, SeriesConfig, SeriesConsumer, SeriesEndpoint, SeriesSource, Telemetry, Timestamp,
        UiSender, WakeError, WakeFlag, series_bridge,
    };
}

pub use runtime::held::{HeldCancellation, HeldInputId};
