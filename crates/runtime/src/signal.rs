//! Runtime-local values that components observe.

mod derived;
mod observed;
mod owner;
mod receipt;

pub(crate) use derived::Computation;
pub use derived::{CombineInput, CombineInputs};
pub(crate) use observed::{Observed, Setting};
pub use owner::{DescribeContext, StateOwner};
pub use receipt::ReceiptStatus;
pub(crate) use receipt::show_status;

use std::{
    cell::{Cell, RefCell, RefMut},
    collections::BTreeMap,
    rc::{Rc, Weak},
};

use crate::runtime::{Invalidation, Node, RuntimeError, Shared};

struct Inner<T> {
    shared: Rc<Shared>,
    value: RefCell<T>,
    /// Advances on every write that changed the value.
    revision: Cell<u64>,
    subscribers: RefCell<BTreeMap<usize, (Weak<Node>, Invalidation)>>,
    computations: RefCell<BTreeMap<usize, Weak<dyn Computation>>>,
}

impl<T> Inner<T> {
    fn new(shared: Rc<Shared>, value: T) -> Self {
        Self {
            shared,
            value: RefCell::new(value),
            revision: Cell::new(0),
            subscribers: RefCell::new(BTreeMap::new()),
            computations: RefCell::new(BTreeMap::new()),
        }
    }
    fn value_mut(&self) -> Result<RefMut<'_, T>, RuntimeError> {
        self.value
            .try_borrow_mut()
            .map_err(|_| RuntimeError::BorrowConflict)
    }
    /// Marks what is computed from this value as out of date.
    fn invalidate_computations(&self) {
        self.computations.borrow_mut().retain(|key, weak| {
            let Some(computation) = weak.upgrade() else {
                return false;
            };
            computation.invalidate();
            let mut pending = self.shared.computations.borrow_mut();
            pending.insert(*key, weak.clone());
            true
        });
    }
}

impl<T: PartialEq> Inner<T> {
    /// Puts `value` where `current` was, unless they are equal, and tells
    /// everything that observes it. The one way a value changes: it counts a
    /// revision, as [`Signal::revision`] documents, and drops the old value
    /// last, so its drop finds nothing borrowed. Returns whether it changed.
    fn store(
        &self,
        // Declared first to drop last, since its drop may read this signal.
        value: T,
        mut current: RefMut<'_, T>,
        invalidate: fn(&Rc<Node>, Invalidation),
    ) -> bool {
        if *current == value {
            return false;
        }
        let _old = std::mem::replace(&mut *current, value);
        drop(current);
        self.revision.set(self.revision.get().wrapping_add(1));
        self.invalidate_computations();
        self.subscribers.borrow_mut().retain(|_, (node, kind)| {
            let node = node.upgrade();
            if let Some(node) = &node {
                invalidate(node, *kind);
            }
            node.is_some()
        });
        true
    }
}

/// Mutable UI-local observable value created by [crate::Runtime::signal].
///
/// Clones share a value. Writes compare with `PartialEq`, notify only dependent
/// components and never invoke user callbacks synchronously. Flushes coalesce
/// notifications. Values with interior mutation must still be replaced through
/// `set`; invisible shared mutations do not notify. No worker or callback-safe endpoint.
///
/// A signal is also its own read binding: it dereferences to a [`ReadSignal`],
/// so `&signal` works wherever `&ReadSignal` is taken, such as
/// [`UpdateContext::read`](crate::UpdateContext::read);
/// [`ReadSignal::map`] derives from it directly; and it is one input of
/// [`ReadSignal::combine`]'s tuple as it is ([`CombineInput`]).
/// Parameters that take a binding by value accept `&signal` through `From`:
/// a reference converts to a clone sharing the value, and a writable signal
/// converts to a [`ReadSignal`] where only reading is needed.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::Runtime;
/// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let count = ui.signal(2);
/// let caption = count.map(|n| format!("{n} items"))?;
/// count.update(|n| *n += 1)?;
/// assert_eq!(caption.get()?, "3 items");
/// let enabled = ui.signal(false);
/// enabled.toggle()?;
/// assert!(enabled.get()?);
/// # Ok::<(), pert_ui::RuntimeError>(())
/// ```
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// let runtime = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none());
/// let signal = runtime.signal(0);
/// std::thread::spawn(move || drop(signal));
/// ```
pub struct Signal<T> {
    /// The read capability; a signal is a read binding that can also write.
    read: ReadSignal<T>,
}

/// Read-only view of a signal, with the same UI-thread ownership as its writer.
///
/// Reads in an update context automatically subscribe that component. [Self::get]
/// is an untracked read for event/application code. It clones only this value.
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// let runtime = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none());
/// let read = runtime.signal(0).read_only();
/// read.set(1); // no write capability
/// ```
pub struct ReadSignal<T> {
    inner: Rc<Inner<T>>,
    computation: Option<Rc<dyn Computation>>,
}

/// Shows no value: formatting must not borrow a value that may be borrowed
/// already, nor run the value's own `Debug` inside a runtime phase. Read it with
/// [`Signal::get`].
impl<T> core::fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Signal").finish_non_exhaustive()
    }
}

/// Shows whether the binding is derived, not the value, like [`Signal`]'s `Debug`.
impl<T> core::fmt::Debug for ReadSignal<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ReadSignal")
            .field("derived", &self.computation.is_some())
            .finish_non_exhaustive()
    }
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Self {
            read: self.read.clone(),
        }
    }
}

impl<T> std::ops::Deref for Signal<T> {
    type Target = ReadSignal<T>;
    fn deref(&self) -> &ReadSignal<T> {
        &self.read
    }
}

/// A clone sharing the value, so a constructor taking a signal accepts `&signal`.
impl<T> From<&Signal<T>> for Signal<T> {
    fn from(signal: &Signal<T>) -> Self {
        signal.clone()
    }
}

/// The read capability of a signal, for a parameter that only reads.
impl<T> From<Signal<T>> for ReadSignal<T> {
    fn from(signal: Signal<T>) -> Self {
        signal.read
    }
}

/// The read capability of a signal, sharing its value.
impl<T> From<&Signal<T>> for ReadSignal<T> {
    fn from(signal: &Signal<T>) -> Self {
        signal.read.clone()
    }
}

/// A clone sharing the source, so a constructor taking a read binding accepts
/// `&binding`.
impl<T> From<&ReadSignal<T>> for ReadSignal<T> {
    fn from(binding: &ReadSignal<T>) -> Self {
        binding.clone()
    }
}
impl<T> Clone for ReadSignal<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            computation: self.computation.clone(),
        }
    }
}

/// A signal the runtime publishes to without keeping it alive, so a runtime
/// setting that nobody observes costs nothing and `Shared` holds no cycle.
pub(crate) struct WeakSignal<T>(Weak<Inner<T>>);

impl<T> Default for WeakSignal<T> {
    fn default() -> Self {
        Self(Weak::new())
    }
}

impl<T> WeakSignal<T> {
    pub(crate) fn upgrade(&self) -> Option<Signal<T>> {
        self.0.upgrade().map(|inner| Signal {
            read: ReadSignal {
                inner,
                computation: None,
            },
        })
    }
}

impl<T> Signal<T> {
    pub(crate) fn downgrade(&self) -> WeakSignal<T> {
        WeakSignal(Rc::downgrade(&self.inner))
    }
    pub(crate) fn new(shared: Rc<Shared>, value: T) -> Self {
        Self {
            read: ReadSignal {
                inner: Rc::new(Inner::new(shared, value)),
                computation: None,
            },
        }
    }
    /// Creates another signal on the same runtime as this one, holding
    /// `value`.
    ///
    /// A component receives bindings, not the [`Runtime`](crate::Runtime), so
    /// this is how one that owns UI-local state of its own, such as the open
    /// state of a popup it builds, creates that state from a binding it was
    /// given. The new signal is independent: it shares only the runtime and
    /// its UI thread, not the value. It never fails: a signal of a closed
    /// runtime creates a signal whose writes fail with
    /// [`RuntimeError::Closed`], like the original's.
    ///
    /// A row of a collection gets no state owner in
    /// `ListItems::build` or
    /// `TableItems::cell`. A display control in a
    /// row takes the record's value itself, such as
    /// `ProgressBar::new`, with no binding. An
    /// editing control should be controlled where it can be:
    /// `Checkbox::controlled`,
    /// `Toggle::controlled`,
    /// `InlineToggle::controlled` and
    /// `InlineText::controlled` take the
    /// record's value and propose each change, with no binding. For an
    /// editing control without a controlled form, a per-row binding made here
    /// is the advanced form: call it in `build` on a signal the rows hold, with the record's
    /// value, and write changes back to the records from the control's
    /// callback. Creating a signal is not a write, so any phase may. The cost
    /// is a new binding for every mounted row each time the collection
    /// describes its rows again: when the source is replaced, and when a
    /// scroll or resize changes which rows are mounted. A new binding ends an
    /// open text draft; `ListItems::build` describes the retained alternative
    /// for a control that keeps one.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::Runtime;
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let color = ui.signal(0_u32);
    /// let open = color.sibling(false);
    /// open.set(true)?;
    /// assert!(open.get()?);
    /// assert_eq!(color.get()?, 0);
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    #[must_use]
    pub fn sibling<U>(&self, value: U) -> Signal<U> {
        Signal::new(self.inner.shared.clone(), value)
    }
    pub(crate) fn shared(&self) -> &Rc<Shared> {
        &self.inner.shared
    }
    /// Counts subscribed components and how many of them are visible, pruning
    /// dead entries; visibility is what keeps a live-data source draining.
    pub(crate) fn subscriber_counts(&self) -> (usize, usize) {
        let mut subscribers = self.inner.subscribers.borrow_mut();
        subscribers.retain(|_, (node, _)| node.strong_count() > 0);
        let visible = subscribers
            .values()
            .filter(|(node, _)| node.upgrade().is_some_and(|node| node.is_presented()))
            .count();
        (subscribers.len(), visible)
    }
    pub(crate) fn presentation_interval(&self) -> Option<std::time::Duration> {
        self.inner
            .subscribers
            .borrow()
            .values()
            .filter_map(|(node, _)| node.upgrade())
            .filter(|node| node.is_presented())
            .map(|node| node.presentation_interval())
            .min()
    }
    /// A counter that advances by one, wrapping, on every write that changed
    /// the value, from any clone of this signal; a write of an equal value
    /// leaves it. Starts at zero.
    ///
    /// Comparing two readings tells whether the value was written in
    /// between even when it was changed and then changed back, which
    /// comparing values cannot. A component that holds a draft over a
    /// binding uses it to let any write since the draft began win over the
    /// draft. It is untracked: reading it subscribes nothing.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::Runtime;
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let value = ui.signal(1);
    /// let before = value.revision();
    /// value.set(2)?;
    /// value.set(1)?;
    /// assert_eq!(value.get()?, 1);
    /// assert_ne!(value.revision(), before);
    /// value.set(1)?; // unchanged: no new revision
    /// assert_eq!(value.revision(), before.wrapping_add(2));
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.inner.revision.get()
    }
    /// Returns a read-only binding sharing this value, without cloning its contents.
    #[must_use]
    pub fn read_only(&self) -> ReadSignal<T> {
        self.read.clone()
    }
}

impl<T: Clone> Signal<T> {
    /// Clones the current value without registering a component dependency.
    ///
    /// # Errors
    /// Returns `Closed` after runtime drop, or `BorrowConflict` for a reentrant read.
    pub fn get(&self) -> Result<T, RuntimeError> {
        self.read.get()
    }
}

impl<T: PartialEq> Signal<T> {
    /// Publishes a live revision, which presentation-only readers behind clips
    /// may take later.
    pub(crate) fn publish_presentation(&self, value: T) {
        self.inner.store(
            value,
            self.inner.value.borrow_mut(),
            Node::invalidate_presentation,
        );
    }
    /// Publishes a component-owned lifecycle status or revision value without
    /// enforcing the application write-phase check.
    ///
    /// Reserved for component lifecycle transitions (such as unmount cleanup
    /// or internal revision publication) where the value's equality and drop
    /// perform no user callbacks. Ordinary application writes must use
    /// [`Self::set`] or [`Self::set_changed`].
    pub fn publish_lifecycle(&self, value: T) {
        self.publish_trusted(value);
    }
    /// Publishes a library-owned value whose equality and drop run no user code,
    /// so no reentrant borrow can occur and publication cannot fail.
    pub(crate) fn publish_trusted(&self, value: T) {
        self.inner
            .store(value, self.inner.value.borrow_mut(), Node::invalidate);
    }
    /// Replaces a changed value and coalesces dependent component invalidations.
    ///
    /// An equal value changes nothing; use [`Self::set_changed`] to learn
    /// whether the value changed. No user callback runs as a notification.
    /// Equality follows `T`; use validated values if NaN equality is undesirable.
    ///
    /// # Errors
    /// Every error leaves the value unchanged and notifies nobody:
    /// `Closed` after the runtime shut down; `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint` or `WriteDuringInspection` from
    /// inside that phase; `WriteDuringDelivery` from inside a parameter delivery
    /// callback, such as a
    /// [`ParameterHost`](crate::ParameterHost) sink, which must defer the write
    /// itself until the callback has returned; and `BorrowConflict` for a
    /// reentrant write from the value's own `PartialEq`.
    pub fn set(&self, value: T) -> Result<(), RuntimeError> {
        self.set_changed(value).map(|_| ())
    }
    /// Writes like [`Self::set`] and returns whether the value changed.
    ///
    /// # Errors
    /// The errors of [`Self::set`], with the same guarantee that a failed write
    /// changes nothing.
    pub fn set_changed(&self, value: T) -> Result<bool, RuntimeError> {
        self.inner.shared.writable()?;
        self.publish(value)
    }
    fn publish(&self, value: T) -> Result<bool, RuntimeError> {
        Ok(self
            .inner
            .store(value, self.inner.value_mut()?, Node::invalidate))
    }
}

impl<T: Clone + PartialEq> Signal<T> {
    /// Changes a copy of the current value in `change` and writes it like
    /// [`Self::set`], so an unchanged copy notifies nobody.
    ///
    /// The write capability is checked before `change` runs, so a forbidden
    /// phase never runs it. `change` receives an owned copy and holds no
    /// borrow of the signal, so it may read this signal or others. A write it
    /// makes itself, to this signal or another, is an ordinary write that takes
    /// effect at once; the changed copy is then written over it.
    ///
    /// `change` cannot fail. An edit that can fail reads the value with
    /// [`Self::get`], decides, and writes with [`Self::set`] only on success.
    /// If `change` panics, the panic propagates and this method's own write
    /// is not made, so the signal keeps its value and nobody is notified;
    /// writes `change` made itself before panicking stay made.
    ///
    /// # Errors
    /// The errors of [`Self::get`] and [`Self::set`]. They concern this
    /// method's own write, which an error leaves unmade, notifying nobody;
    /// writes `change` made itself stay made.
    pub fn update(&self, change: impl FnOnce(&mut T)) -> Result<(), RuntimeError> {
        self.inner.shared.writable()?;
        let mut value = self.get()?;
        change(&mut value);
        self.set(value)
    }
}

impl Signal<bool> {
    /// Inverts the value, as [`Self::update`] with `!`.
    ///
    /// # Errors
    /// The errors of [`Self::update`].
    pub fn toggle(&self) -> Result<(), RuntimeError> {
        self.update(|value| *value = !*value)
    }
}

impl<T: Clone> ReadSignal<T> {
    /// Clones the current value without tracking; use the update context to bind it.
    ///
    /// # Errors
    /// Returns `Closed` after runtime drop or `BorrowConflict` on a reentrant borrow.
    /// A dirty derived binding cannot evaluate during paint, layout, inspection
    /// or delivery and returns that phase's write error; read it during update
    /// first. Reading an already settled derived value is safe in those phases.
    pub fn get(&self) -> Result<T, RuntimeError> {
        self.inner.shared.readable()?;
        if let Some(computation) = &self.computation {
            computation.refresh()?;
        }
        Ok(self
            .inner
            .value
            .try_borrow()
            .map_err(|_| RuntimeError::BorrowConflict)?
            .clone())
    }
}

impl<T: 'static> ReadSignal<T> {
    /// Returns a [`UiSettings`](crate::UiSettings) handle for this binding's
    /// owning runtime.
    pub fn ui_settings(&self) -> crate::UiSettings {
        crate::UiSettings::from_shared(self.inner.shared.clone())
    }
    /// Checks whether the owning runtime currently permits state writes,
    /// without modifying any value.
    ///
    /// Component controllers that hold side state alongside a signal use this
    /// to reject mutations during forbidden phases or after shutdown before
    /// touching their internal state.
    ///
    /// # Errors
    /// Returns the phase or shutdown error that [`Signal::set`] would return.
    pub fn check_writable(&self) -> Result<(), RuntimeError> {
        self.inner.shared.writable()
    }
    pub(crate) fn shared(&self) -> &Rc<Shared> {
        &self.inner.shared
    }
    /// The stored value's write counter, as [`Signal::revision`]; for a derived
    /// binding, its published result's. Read it after reading the value, which
    /// settles a derived binding.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.inner.revision.get()
    }
    pub(crate) fn subscribe(&self, node: &Rc<Node>, kind: Invalidation) -> Subscription {
        let key = Rc::as_ptr(node) as usize;
        self.inner
            .subscribers
            .borrow_mut()
            .entry(key)
            .and_modify(|(_, old)| *old = (*old).max(kind))
            .or_insert((Rc::downgrade(node), kind));
        Subscription::to(&self.inner, move |inner| {
            inner.subscribers.borrow_mut().remove(&key);
        })
    }
}

/// What a component or a derived binding observes; dropping it stops that.
pub(crate) struct Subscription {
    remove: Option<Box<dyn FnOnce()>>,
}

impl Subscription {
    /// A subscription that `remove` takes back from `inner`, if it still exists.
    fn to<T: 'static>(inner: &Rc<Inner<T>>, remove: impl FnOnce(&Inner<T>) + 'static) -> Self {
        let inner = Rc::downgrade(inner);
        Self {
            remove: Some(Box::new(move || {
                if let Some(inner) = inner.upgrade() {
                    remove(&inner);
                }
            })),
        }
    }
    /// Keeps `value` alive until the subscription is released, for a weakly
    /// held setting signal that a component reads.
    pub(crate) fn keep_alive<T: 'static>(value: T) -> Self {
        Self {
            remove: Some(Box::new(move || drop(value))),
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(remove) = self.remove.take() {
            remove();
        }
    }
}

impl<T> ReadSignal<T> {
    /// Whether two handles observe the same stored signal or derived computation.
    ///
    /// Compares identity without reading or evaluating values, including after
    /// shutdown. Equal values in distinct signals are not the same source. Use
    /// during `Component::reconcile` to retain caches/subscriptions when a binding
    /// has not changed; clones of one handle always share a source.
    #[must_use]
    pub fn same_source(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}
