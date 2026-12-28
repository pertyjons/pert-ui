//! Who may create runtime-local state.

use super::Signal;

/// A runtime-local owner that creates new state: [`crate::Runtime`],
/// [`crate::UpdateContext`], [`crate::EventContext`] and
/// [`crate::DescribeContext`], and references to them.
///
/// Constructors of built-in components that need local state (the open state
/// of a `Select` or `ContextMenu`, a controller's signals)
/// take `&impl StateOwner`, so they can be called with the [`crate::Runtime`]
/// while an application builds its tree, and with the [`crate::UpdateContext`]
/// or [`crate::EventContext`] a [`crate::Component`] receives when it
/// describes its children from `update` or reacts to input. Each creates the
/// same [`Signal`] type in the same runtime; the handle is UI-thread local and
/// its value lives as long as any clone of it, as [`crate::Runtime::signal`]
/// documents. A component that creates state in every update creates new
/// state each time, so it keeps what must survive a description.
///
/// The trait is sealed: the library implements it, so it can gain methods
/// without breaking applications. An application's own type holds the
/// [`crate::Runtime`] or the context it was given and passes that on; it
/// cannot implement the trait, and this does not compile:
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Runtime, Signal, StateOwner, UiSettings};
///
/// struct MyOwner(Runtime);
/// impl StateOwner for MyOwner {
///     fn signal<T>(&self, value: T) -> Signal<T> {
///         self.0.signal(value)
///     }
///     fn ui_settings(&self) -> UiSettings {
///         self.0.ui_settings()
///     }
/// }
/// ```
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Component, Element, ReadSignal, Runtime, RuntimeError, StateOwner, UpdateContext};
///
/// struct Counter(ReadSignal<u8>);
/// impl Counter {
///     fn new(ui: &impl StateOwner) -> Self {
///         Self(ui.signal(1_u8).read_only())
///     }
/// }
/// impl Component for Counter {
///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
///         let _ = cx.read(&self.0)?;
///         Ok(())
///     }
/// }
///
/// /// A custom component that creates child state from its update, with no `Runtime` at hand.
/// #[derive(Default)]
/// struct Panel {
///     described: bool,
/// }
/// impl Component for Panel {
///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
///         if !self.described {
///             cx.request_children(vec![Element::new("mode", Counter::new(cx))]);
///             self.described = true;
///         }
///         Ok(())
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.mount_tree(Element::new("panel", Panel::default()))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// assert!(ui.inspect().components.iter().any(|item| item.key == "mode"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot create signals",
    label = "expected a `Runtime`, `UpdateContext`, `EventContext` or `DescribeContext`",
    note = "pass the runtime or the context of the callback you are in; `StateOwner` cannot be implemented outside pert-ui"
)]
pub trait StateOwner: sealed::StateOwnerSeal {
    /// Creates a signal owned by this owner's runtime, holding `value`.
    #[must_use]
    fn signal<T>(&self, value: T) -> Signal<T>;
    /// Shared UI-thread presentation settings for this owner's runtime.
    ///
    /// Clones share the installed settings. Reading them while constructing
    /// initial child descriptions subscribes nothing; retained components use
    /// [`UpdateContext::strings`](crate::UpdateContext::strings) in update to
    /// track later table changes. Setters obey ordinary phase restrictions.
    /// The handle can outlive the owner; getters return `Closed` after shutdown.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Runtime, StateOwner, UiStrings};
    /// fn initial_strings(owner: &impl StateOwner) -> Result<UiStrings, pert_ui::RuntimeError> {
    ///     owner.ui_settings().strings()
    /// }
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// assert_eq!(initial_strings(&ui)?, UiStrings::english());
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    fn ui_settings(&self) -> crate::UiSettings;
}
pub(crate) mod sealed {
    /// Seals [`StateOwner`](super::StateOwner). The distinct name keeps rustc
    /// from pointing at a dependency's own `Sealed` trait when an application
    /// tries to implement `StateOwner`, and the message below replaces the
    /// private path in that error.
    #[diagnostic::on_unimplemented(
        message = "`StateOwner` is sealed and cannot be implemented for `{Self}`",
        label = "not one of pert-ui's state owners",
        note = "only `Runtime`, `UpdateContext`, `EventContext` and `DescribeContext` own state; hold one of them, or take `&impl StateOwner` and pass one through"
    )]
    pub trait StateOwnerSeal {}
    impl StateOwnerSeal for crate::Runtime {}
    impl StateOwnerSeal for crate::UpdateContext {}
    impl StateOwnerSeal for crate::EventContext {}
    impl<O: StateOwnerSeal + ?Sized> StateOwnerSeal for &O {}
    impl<O: StateOwnerSeal + ?Sized> StateOwnerSeal for &mut O {}
}
impl StateOwner for crate::Runtime {
    fn signal<T>(&self, value: T) -> Signal<T> {
        Self::signal(self, value)
    }
    fn ui_settings(&self) -> crate::UiSettings {
        Self::ui_settings(self)
    }
}
impl StateOwner for crate::UpdateContext {
    fn signal<T>(&self, value: T) -> Signal<T> {
        Self::signal(self, value)
    }
    fn ui_settings(&self) -> crate::UiSettings {
        Self::ui_settings(self)
    }
}
impl StateOwner for crate::EventContext {
    fn signal<T>(&self, value: T) -> Signal<T> {
        Self::signal(self, value)
    }
    fn ui_settings(&self) -> crate::UiSettings {
        Self::ui_settings(self)
    }
}
impl<O: StateOwner + ?Sized> StateOwner for &O {
    fn signal<T>(&self, value: T) -> Signal<T> {
        O::signal(self, value)
    }
    fn ui_settings(&self) -> crate::UiSettings {
        O::ui_settings(self)
    }
}
impl<O: StateOwner + ?Sized> StateOwner for &mut O {
    fn signal<T>(&self, value: T) -> Signal<T> {
        O::signal(self, value)
    }
    fn ui_settings(&self) -> crate::UiSettings {
        O::ui_settings(self)
    }
}

/// The state owner a description callback of a reactive container (`Dynamic`,
/// `Show`, `Each`, or a custom equivalent) receives, for constructors that
/// create their own UI-local state.
///
/// It only creates state: the callback runs during the component's update,
/// where writes are rejected, and it offers no tracked reads and cannot change
/// structure. Reading a captured signal with `get` inside the callback creates
/// no dependency, so a change of that signal alone describes nothing again:
/// combine every input the description depends on into the source binding,
/// for example with [`ReadSignal::combine`](crate::ReadSignal::combine). A signal created here is new on
/// every description, so a control bound to it starts over whenever the value
/// changes; keep state that must survive in signals created outside the
/// callback.
pub struct DescribeContext<'a>(&'a crate::UpdateContext);

impl<'a> DescribeContext<'a> {
    /// Creates a state-creation-only context from an active `UpdateContext`.
    #[must_use]
    pub fn from_update(cx: &'a crate::UpdateContext) -> Self {
        Self(cx)
    }
}

/// Shows nothing of the component being described.
impl std::fmt::Debug for DescribeContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DescribeContext").finish_non_exhaustive()
    }
}

impl sealed::StateOwnerSeal for DescribeContext<'_> {}
impl StateOwner for DescribeContext<'_> {
    fn signal<T>(&self, value: T) -> Signal<T> {
        self.0.signal(value)
    }
    fn ui_settings(&self) -> crate::UiSettings {
        self.0.ui_settings()
    }
}
