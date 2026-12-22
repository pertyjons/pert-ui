use crate::{
    ApplicationError, BindingError, ChoiceError, ClipboardError, DeliveryError, DrawError,
    EditError, FontError, GeometryError, LayoutError, LiveError, NormalizedValueError,
    NumberInputError, OpacityError, ParameterError, ParameterIdError, RuntimeError, TextEditError,
    TextError, WindowError, WorkspaceError,
};

/// Compiles only if every higher-level error converts from `E`, which
/// [`leaf_conversions`](super::leaf_conversions) provides. The facade's
/// `AppError` converts from whatever `DrawError` converts from, so this
/// check covers it too.
fn leaf<E>()
where
    RuntimeError: From<E>,
    DrawError: From<E>,
    WindowError: From<E>,
    WorkspaceError: From<E>,
{
}

/// Every leaf error `RuntimeError` wraps reaches every higher-level error
/// through `?`. The match is exhaustive inside this crate, so a new
/// variant does not compile until it is sorted here: a wrapped leaf is
/// checked with [`leaf`], and a unit variant joins the last arm.
#[test]
fn every_wrapped_leaf_converts_into_every_higher_level_error() {
    let check = |error: &RuntimeError| match error {
        RuntimeError::Binding(binding) => {
            leaf::<BindingError>();
            match binding {
                BindingError::Edit(_) => leaf::<EditError>(),
                BindingError::Delivery(_) => leaf::<DeliveryError>(),
                BindingError::DuplicateParameter | BindingError::KindMismatch { .. } => {}
            }
        }
        RuntimeError::Application(_) => leaf::<ApplicationError>(),
        RuntimeError::NumberInput(_) => leaf::<NumberInputError>(),
        RuntimeError::Opacity(_) => leaf::<OpacityError>(),
        RuntimeError::TextEdit(_) => leaf::<TextEditError>(),
        RuntimeError::Clipboard(_) => leaf::<ClipboardError>(),
        RuntimeError::Parameter(_) => leaf::<ParameterError>(),
        RuntimeError::ParameterId(_) => leaf::<ParameterIdError>(),
        RuntimeError::NormalizedValue(_) => leaf::<NormalizedValueError>(),
        RuntimeError::Live(_) => leaf::<LiveError>(),
        RuntimeError::Choice(_) => leaf::<ChoiceError>(),
        RuntimeError::Geometry(_) => leaf::<GeometryError>(),
        RuntimeError::Layout(_) => leaf::<LayoutError>(),
        RuntimeError::Text(_) => leaf::<TextError>(),
        RuntimeError::Font(_) => leaf::<FontError>(),
        RuntimeError::InvalidPresentationRate
        | RuntimeError::TaskQueueFull
        | RuntimeError::BackgroundFull
        | RuntimeError::BackgroundSpawn(_)
        | RuntimeError::BackgroundPanicked
        | RuntimeError::IntervalsFull
        | RuntimeError::EmptyCommandName
        | RuntimeError::ShortcutConflict(_)
        | RuntimeError::NotDetachable
        | RuntimeError::StaleCommand
        | RuntimeError::StaleCommandTarget
        | RuntimeError::WindowRequestFull
        | RuntimeError::RevealQueueFull
        | RuntimeError::CommandQueueFull
        | RuntimeError::AlreadyDetached
        | RuntimeError::NotReplaceableRoot
        | RuntimeError::NotDetached
        | RuntimeError::StalePresentation
        | RuntimeError::EmptyWindowTitle
        | RuntimeError::ModalConflict
        | RuntimeError::ModalBlocked
        | RuntimeError::DialogBusy
        | RuntimeError::DraftEditorBusy
        | RuntimeError::ToastFull
        | RuntimeError::ForeignRuntime
        | RuntimeError::Unmounted
        | RuntimeError::Hidden
        | RuntimeError::DuplicateKey(_)
        | RuntimeError::EmptyKey
        | RuntimeError::EmptyExposedPartName
        | RuntimeError::AmbiguousExposedPart { .. }
        | RuntimeError::AmbiguousKey(_)
        | RuntimeError::WriteDuringUpdate
        | RuntimeError::WriteDuringPaint
        | RuntimeError::WriteDuringInspection
        | RuntimeError::WriteDuringDelivery
        | RuntimeError::BorrowConflict
        | RuntimeError::Closed
        | RuntimeError::TimeReversed
        | RuntimeError::Exhausted
        | RuntimeError::UpdateLimit
        | RuntimeError::ZeroDelay
        | RuntimeError::GestureInProgress
        | RuntimeError::WriteDuringLayout
        | RuntimeError::ChildTypeChanged(_)
        | RuntimeError::CaptureUnavailable
        | RuntimeError::DragUnavailable
        | RuntimeError::DropNotPermitted
        | RuntimeError::NotMovable => {}
    };
    check(&RuntimeError::Closed);
    check(&RuntimeError::Geometry(GeometryError::NonFinite));
}
