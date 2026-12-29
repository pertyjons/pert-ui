//! Why a driver's step failed.

use crate::{DrawError, RevealRefusal, RuntimeError};
use std::time::Duration;

#[cfg(test)]
mod tests;

/// The outcome of one compound action: the first error of its own steps and
/// the first error of the cleanup that releases what it pressed.
#[derive(Default)]
pub(super) struct Steps {
    pub(super) error: Option<TestError>,
    cleanup: Option<RuntimeError>,
}
impl Steps {
    /// Records an action step's error; returns whether the step succeeded.
    pub(super) fn step<T, E: Into<TestError>>(&mut self, result: Result<T, E>) -> bool {
        match result {
            Ok(_) => true,
            Err(error) => {
                self.error.get_or_insert_with(|| error.into());
                false
            }
        }
    }
    /// Records a cleanup step's error, keeping only the first.
    pub(super) fn cleanup<T>(&mut self, result: Result<T, RuntimeError>) {
        if let Err(error) = result {
            self.cleanup.get_or_insert(error);
        }
    }
    pub(super) fn finish(self) -> Result<(), TestError> {
        match (self.error, self.cleanup) {
            (Some(error), cleanup) => Err(error.with_cleanup(cleanup)),
            (None, Some(cleanup)) => Err(cleanup.into()),
            (None, None) => Ok(()),
        }
    }
}

/// Why a reveal stopped, as [`TestError::NotRevealed`] keeps it: a
/// [`RevealRefusal`] with inspection IDs in place of component handles.
///
/// Each number is the one [`Runtime::inspection_id`](crate::Runtime::inspection_id)
/// returned while the component was mounted. It means nothing in another
/// runtime, and stays the same after the component is gone;
/// [`Runtime::find_inspected`](crate::Runtime::find_inspected) finds the
/// component while it is mounted.
///
/// ```
/// use pert_ui_runtime::{RevealRefusal, testing::RefusedReveal};
/// let refusal = RefusedReveal::from(RevealRefusal::ModalBlocked);
/// assert_eq!(refusal, RefusedReveal::ModalBlocked);
/// assert_eq!(refusal.to_string(), "an open modal surface blocks it");
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RefusedReveal {
    /// A container that hides the target did not open
    /// ([`RevealRefusal::AncestorRefused`]).
    AncestorRefused {
        /// The container that refused.
        ancestor: u64,
    },
    /// The application controls the visibility that hides the target
    /// ([`RevealRefusal::ApplicationControlled`]).
    ApplicationControlled {
        /// The container whose visibility the application binds.
        ancestor: u64,
    },
    /// The target or one of its ancestors is hidden explicitly
    /// ([`RevealRefusal::Hidden`]).
    Hidden {
        /// The explicitly hidden component.
        component: u64,
    },
    /// An open modal surface blocks the target
    /// ([`RevealRefusal::ModalBlocked`]).
    ModalBlocked,
}
impl From<RevealRefusal> for RefusedReveal {
    fn from(refusal: RevealRefusal) -> Self {
        match refusal {
            RevealRefusal::AncestorRefused { ancestor } => Self::AncestorRefused {
                ancestor: ancestor.incarnation(),
            },
            RevealRefusal::ApplicationControlled { ancestor } => Self::ApplicationControlled {
                ancestor: ancestor.incarnation(),
            },
            RevealRefusal::Hidden { component } => Self::Hidden {
                component: component.incarnation(),
            },
            RevealRefusal::ModalBlocked => Self::ModalBlocked,
        }
    }
}
impl std::fmt::Display for RefusedReveal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AncestorRefused { ancestor } => {
                write!(f, "component {ancestor}, which hides it, did not open")
            }
            Self::ApplicationControlled { ancestor } => write!(
                f,
                "the application controls the visibility of component {ancestor}, which hides it"
            ),
            Self::Hidden { component } => write!(f, "component {component} is hidden explicitly"),
            Self::ModalBlocked => f.write_str("an open modal surface blocks it"),
        }
    }
}

/// Why a [`Driver`](super::Driver) step could not do what it was asked.
///
/// A runtime failure keeps its one form, [`Self::Runtime`]; the other variants
/// name what the driver refused or could not find. This is not an `AppError`:
/// a test returns `Result<(), Box<dyn std::error::Error>>`, which both
/// convert into.
///
/// It holds no handle to the runtime and is `Send + Sync`, so a tool of the
/// application's own that drives a runtime can pass it on, for example in an
/// [`ApplicationError`](crate::ApplicationError).
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TestError {
    /// The runtime refused or failed an operation the step made.
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
    /// No component is mounted at this key path ([`Driver::find`](super::Driver::find)).
    #[error(
        "no component is mounted at {}; {}",
        path.join("/"),
        if resolved.is_empty() {
            "not even its first segment resolves".to_owned()
        } else {
            format!("the path resolves as far as {}", resolved.join("/"))
        }
    )]
    NotFound {
        /// The path that was looked up, one key per segment.
        path: Vec<String>,
        /// The longest leading part of `path`, shorter than it, that resolves
        /// below the component the lookup started from: [`Runtime::find`](crate::Runtime::find)
        /// returns a component for it or refuses it as ambiguous. Empty when
        /// not even the first segment does.
        resolved: Vec<String>,
    },
    /// No part with this exact name is exposed below the given owner.
    #[error("component {owner} (`{key}`) exposes no part named `{name}`; available: {available:?}")]
    ExposedPartNotFound {
        /// Runtime-local owner incarnation, as inspection reports it.
        owner: u64,
        /// The owner's logical key, for diagnostics rather than unique identity.
        key: String,
        /// The exact requested name.
        name: String,
        /// Declared names in the scope's logical description order, including duplicates.
        available: Vec<String>,
    },
    /// The component reports no item at this index ([`Driver::click_item`](super::Driver::click_item)).
    #[error("`{key}` reports {count} items, none at index {index}")]
    NoItem {
        /// The component's key.
        key: String,
        /// The index asked for.
        index: usize,
        /// How many items the component reports.
        count: usize,
    },
    /// The item has no visible rectangle to click ([`Driver::click_item`](super::Driver::click_item)):
    /// its component gives it none, or it is scrolled or clipped out of view.
    #[error("item {index} of `{key}` has no visible bounds")]
    ItemWithoutBounds {
        /// The component's key.
        key: String,
        /// The item's index.
        index: usize,
    },
    /// The target is in another window than the selected one, which receives
    /// the driver's input. Nothing changed; select the target's window with
    /// [`HostIntegration::select_window`](crate::host::HostIntegration::select_window) first.
    #[error("`{key}` is not in the selected window")]
    OtherWindow {
        /// The target's key.
        key: String,
    },
    /// Revealing the target before a click stopped ([`Driver::click`](super::Driver::click),
    /// [`Driver::click_item`](super::Driver::click_item)).
    #[error("`{key}` could not be revealed: {refusal}")]
    NotRevealed {
        /// The target's key.
        key: String,
        /// Where and why the reveal stopped.
        refusal: RefusedReveal,
    },
    /// The target has no bounds to click after its reveal ([`Driver::click`](super::Driver::click)).
    ///
    /// The reveal flushes, and layout gives every revealed component its
    /// bounds, so this is the driver's typed report of a broken layout
    /// invariant rather than a panic; a test should not reach it.
    #[error("`{key}` has not been laid out")]
    NotLaidOut {
        /// The target's key.
        key: String,
    },
    /// The target is not a text editor ([`Driver::replace_text`](super::Driver::replace_text)).
    #[error("`{key}` is not a text editor")]
    NotAnEditor {
        /// The target's key.
        key: String,
    },
    /// The component reports no semantics ([`Driver::semantics`](super::Driver::semantics),
    /// [`Driver::click_item`](super::Driver::click_item)).
    #[error("`{key}` reports no semantics")]
    NoSemantics {
        /// The component's key.
        key: String,
    },
    /// The condition of [`Driver::wait_until`](super::Driver::wait_until) did not hold in time.
    #[error("the condition did not hold within {waited:?}")]
    TimedOut {
        /// The wall time waited.
        waited: Duration,
    },
    /// The runtime clock cannot advance that far without overflowing
    /// ([`Driver::advance`](super::Driver::advance), [`Driver::quiet_for`](super::Driver::quiet_for) and the settle every
    /// action ends with).
    #[error("the runtime clock cannot advance that far")]
    ClockOverflow,
    /// A key is held or a modifier is reported, so the driver's keys would not
    /// be what it sends ([`Driver::key`](super::Driver::key), [`Driver::chord`](super::Driver::chord),
    /// [`Driver::replace_text`](super::Driver::replace_text), [`Driver::click`](super::Driver::click), [`Driver::click_item`](super::Driver::click_item)).
    /// Release them first.
    #[error("a key or modifier is held; release it before driving input")]
    InputHeld,
    /// A step failed, and releasing what the action had pressed failed too.
    #[error("{error}; releasing the pressed input also failed")]
    Cleanup {
        /// The step's own error.
        error: Box<TestError>,
        /// The first cleanup failure; later ones in the same action are not
        /// reported.
        #[source]
        cleanup: RuntimeError,
    },
    /// Painting the selected window failed ([`Driver::quiet_for`](super::Driver::quiet_for)'s baseline
    /// paint), such as a component whose paint returned
    /// [`SceneError::TooComplex`](crate::SceneError::TooComplex).
    ///
    /// The driver and `From<DrawError> for TestError` report a runtime
    /// failure as [`Self::Runtime`] instead, so neither produces
    /// [`DrawError::Runtime`] here.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// # use pert_ui::component::{Component, UpdateContext};
    /// # struct Title;
    /// # impl Component for Title {
    /// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// # }
    ///
    /// /// Flushes and paints the selected window, as a host's frame does.
    /// fn frame(ui: &mut Runtime) -> Result<(), TestError> {
    ///     ui.flush(ui.now())?;
    ///     ui.paint()?;
    ///     Ok(())
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("title", Title))?;
    /// frame(&mut ui)?;
    /// assert_eq!(TestError::from(DrawError::Scene(SceneError::TooComplex)), TestError::Draw(DrawError::Scene(SceneError::TooComplex)));
    /// let runtime = RuntimeError::Closed;
    /// assert_eq!(TestError::from(DrawError::Runtime(runtime.clone())), TestError::Runtime(runtime));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[error(transparent)]
    Draw(DrawError),
}

/// Keeps a runtime failure in its one form: [`DrawError::Runtime`] becomes
/// [`TestError::Runtime`], every other variant [`TestError::Draw`]. A test
/// helper that returns `TestError` applies `?` to [`Runtime::paint`](crate::Runtime::paint).
impl From<DrawError> for TestError {
    fn from(error: DrawError) -> Self {
        match error {
            DrawError::Runtime(error) => Self::Runtime(error),
            error => Self::Draw(error),
        }
    }
}
impl TestError {
    /// This error of an action, whose cleanup may have failed too.
    pub(super) fn with_cleanup(self, cleanup: Option<RuntimeError>) -> Self {
        match cleanup {
            Some(cleanup) => Self::Cleanup {
                error: Box::new(self),
                cleanup,
            },
            None => self,
        }
    }
}
