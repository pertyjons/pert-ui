//! Clicks and drags.

use super::{
    Driver, InputOutcome, NativeWindowId, PointerButton, PointerEvent, PointerKind, Rect,
    SemanticItem, TestError, error::Steps, keys::named,
};
use crate::{KeyCode, Point, RevealOutcome, Runtime, RuntimeError, WidgetId};

impl Driver<'_> {
    /// Clicks the middle of `id` with the primary button, then settles.
    ///
    /// The target is revealed first with [`Runtime::reveal`], which opens
    /// hiding containers and scrolls it into view and settles presentation
    /// itself. The press and release then go through
    /// [`Runtime::pointer_input`] at the middle of [`Runtime::bounds`].
    /// Whether the press reaches the target is not checked: a surface over it
    /// is a result the test asserts on.
    /// [`ProfileOperation::PointerButton`](crate::ProfileOperation::PointerButton)
    /// describes how profiling shows which components received one press sent
    /// through [`Runtime::pointer_input`].
    ///
    /// The clock moves only by the settle, so two clicks at one point are
    /// [`Self::FRAME`] apart. That is within
    /// [`ClickCounter::DEFAULT_INTERVAL`](crate::ClickCounter::DEFAULT_INTERVAL),
    /// so a built-in control counts them as a double click, or continues a
    /// press series that was already running; a component with its own
    /// interval counts by that one. For two separate single clicks, put
    /// [`Self::advance`] beyond the component's interval between them.
    ///
    /// Requires neutral keyboard input and no pointer button held; see
    /// [neutral input](Self#neutral-input-and-cleanup).
    ///
    /// # Errors
    /// Before any input: `ForeignRuntime` or `Unmounted` as
    /// [`TestError::Runtime`]; [`TestError::OtherWindow`] for a target outside
    /// the selected window; [`TestError::InputHeld`]. Then
    /// [`TestError::NotRevealed`] with the refusal of a reveal that stopped,
    /// `Unmounted` as [`TestError::Runtime`] for a target the reveal
    /// unmounted, [`TestError::NotLaidOut`] for a target without bounds, and
    /// the errors of [`Runtime::reveal`], [`Runtime::pointer_input`] and the
    /// settle, with [cleanup](Self#neutral-input-and-cleanup) as described.
    /// A host-hidden native window reports `RuntimeError::Hidden` through
    /// [`TestError::Runtime`]; retry after the host reports it visible.
    pub fn click(&mut self, id: &WidgetId) -> Result<(), TestError> {
        let key = self.target(id)?;
        self.reveal(id, &key)?;
        let bounds = self
            .runtime
            .bounds(id)?
            .ok_or(TestError::NotLaidOut { key })?;
        self.click_at(bounds.center())
    }

    /// Clicks the window point `at` with the primary button, then settles.
    ///
    /// For a place that is not a component's middle: a table cell, a point on
    /// a custom canvas, or outside an open menu. Nothing is revealed and the
    /// pointer is not moved there first; the press and release go through
    /// [`Runtime::pointer_input`] in the selected window, without a flush
    /// between them. Where [`Self::click`] clicks a component's middle,
    /// [`Rect::offset`] and [`Point::offset`] name another place in its
    /// [`Runtime::bounds`].
    ///
    /// Held keys and modifiers stay as they are, so a test of a Shift-click
    /// reports Shift with [`Runtime::native_modifiers`] first. Two clicks at
    /// one point are [`Self::FRAME`] apart and count as a double click, as for
    /// [`Self::click`]. Requires no pointer button held; see
    /// [neutral input](Self#neutral-input-and-cleanup).
    ///
    /// # Errors
    /// The errors of [`Runtime::pointer_input`], with
    /// [cleanup](Self#neutral-input-and-cleanup) as described, and of the
    /// settle.
    pub fn click_at(&mut self, at: Point) -> Result<(), TestError> {
        let mut steps = Steps::default();
        steps.step(self.send(at, PointerKind::Press(PointerButton::Primary)));
        steps.cleanup(self.send(at, PointerKind::Release(PointerButton::Primary)));
        steps.finish()?;
        self.settle()?;
        Ok(())
    }

    /// Sends one pointer event at the window point `at`, then settles.
    ///
    /// For the events no other action sends: hovering with
    /// [`PointerKind::Move`], the wheel with [`PointerKind::Scroll`], another
    /// button, or a press a test checks before it releases it. Returns what
    /// [`Runtime::pointer_input`] returned. Nothing is released for the test:
    /// a press it sends stays held until it sends the release. A test that
    /// needs several events before one flush, or an event outside the window,
    /// calls [`Runtime::pointer_input`] itself.
    ///
    /// # Errors
    /// The errors of [`Runtime::pointer_input`], after which nothing is
    /// settled, and of the settle.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    /// let mut driver = Driver::new(&mut ui);
    /// let outcome = driver.pointer(Point::new(5.0, 5.0)?, PointerKind::Move)?;
    /// assert_eq!(outcome, InputOutcome::Ignored); // nothing is mounted there
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn pointer(&mut self, at: Point, kind: PointerKind) -> Result<InputOutcome, TestError> {
        let outcome = self.send(at, kind)?;
        self.settle()?;
        Ok(outcome)
    }

    /// Drags with the primary button from one window point to another, then
    /// settles.
    ///
    /// Presses at `from`, moves to `to` in four equal steps and releases
    /// there, with a [`Self::settle`] after each event, so the component sees
    /// movement and layout as during a real drag. The first step is a quarter
    /// of the way: a component that waits for
    /// [`DRAG_THRESHOLD`](crate::DRAG_THRESHOLD) may start its drag at a later
    /// step, and a distance shorter than its threshold stays a click. A test
    /// that checks something during the drag, cancels it or takes another path
    /// uses [`Self::begin_drag`].
    ///
    /// Held keys and modifiers stay as they are unless the drag is abandoned.
    /// A press soon after a click at
    /// the same point continues its click series, as for [`Self::click`].
    /// Requires no pointer button held; see
    /// [neutral input](Self#neutral-input-and-cleanup).
    ///
    /// # Errors
    /// The errors of [`Runtime::pointer_input`] and of the settles. A drag
    /// whose press or movement failed is abandoned, as a dropped
    /// [`PointerDrag`] is, rather than completed; when that fails too,
    /// [`TestError::Cleanup`] carries both errors.
    pub fn drag(&mut self, from: Point, to: Point) -> Result<(), TestError> {
        let mut drag = self.begin_drag(from)?;
        for step in 1..=DRAG_STEPS {
            let moved = along(from, to, step as f32 / DRAG_STEPS as f32)
                .map_err(TestError::from)
                .and_then(|at| drag.move_to(at));
            if let Err(error) = moved {
                return Err(drag.abandon_after(error));
            }
        }
        drag.release()
    }

    /// Presses the primary button at the window point `at`, settles, and
    /// returns the drag to move, release or cancel.
    ///
    /// See [`PointerDrag`]. Held keys and modifiers stay as they are. Requires
    /// no pointer button held; see
    /// [neutral input](Self#neutral-input-and-cleanup).
    ///
    /// # Errors
    /// The errors of [`Runtime::pointer_input`] and of the settle, after
    /// abandoning the press; when that fails too, [`TestError::Cleanup`]
    /// carries both errors.
    pub fn begin_drag(&mut self, at: Point) -> Result<PointerDrag<'_>, TestError> {
        // Held before the press: one that fails can still have been admitted.
        let mut drag = PointerDrag {
            window: self.runtime.current_window(),
            driver: Driver::new(self.runtime),
            at,
            held: true,
        };
        match drag
            .driver
            .pointer(at, PointerKind::Press(PointerButton::Primary))
        {
            Ok(_) => Ok(drag),
            Err(error) => Err(drag.abandon_after(error)),
        }
    }

    /// Clicks the middle of the visible part of item `index` of `id`'s
    /// [`Semantics::items`](crate::Semantics::items) with the primary button, then settles.
    ///
    /// An item is a row a component draws itself rather than a child
    /// component, such as a `Table`'s column title, a menu
    /// command or a tab title; a component that gives an item its rectangle
    /// ([`SemanticItem::local_bounds`]) reports it as
    /// [`SemanticItem::bounds`], and only such an item can be clicked. The
    /// built-in components that do are listed with [`SemanticItem::bounds`],
    /// among them the open lists of a Select, a
    /// `MultiSelect` and a
    /// `QuickPick`, and a
    /// `VirtualList` that reports its rows
    /// as items. A toast stack's toast has the whole toast as its rectangle
    /// rather than its action or Dismiss control, so a test activates a toast
    /// through the stack's keys
    /// (`ToastHost`).
    ///
    /// The items are read with [`Self::semantics`]; the component is then
    /// revealed with [`Runtime::reveal`], as [`Self::click`] does, and its
    /// items are read again, since revealing flushes and may scroll. The press
    /// and release go through [`Runtime::pointer_input`] at the middle of the
    /// item's bounds, the visible part of the item.
    ///
    /// This is pointer input, not a semantic action: what the press does is
    /// the component's, and whether it reaches the component is not checked.
    /// On a table title, a press within the resize grip of a column's
    /// trailing edge starts a resize rather than a sort, and the middle of a
    /// title that horizontal scrolling leaves only a narrow visible part of
    /// can fall there. The driver does not scroll a component's own content
    /// to the item: a table column scrolled out of view has no bounds; bring
    /// it into view with Left or Right on the focused table, which scroll the
    /// active cell's column into view, or with a horizontal wheel through
    /// [`Runtime::pointer_input`]. A column can also be sorted from the
    /// keyboard, with Alt and Up or Down on the active column.
    ///
    /// Tab overflow arrows or wheel input bring offscreen titles into view;
    /// arrow-key selection also reveals the selected title. For a menu,
    /// Select, MultiSelect or QuickPick, obtain its list with
    /// [`Self::exposed_part`], open it through its trigger or controller, then
    /// click an item. A part query does not open a closed list, and reveal
    /// refuses a closed list's item; a list with no items, such as a
    /// MultiSelect showing "No matches", returns `NoItem` first, since the
    /// item is checked before the reveal, and a QuickPick without results has
    /// no `options` part at all. List wheel or keyboard navigation scrolls its
    /// options. A clipped row reports only its visible rectangle, which ends
    /// where an overflowing Select or menu list's scrollbar lane begins;
    /// separators and group headings have no item index. A disabled row keeps its rectangle and receives the
    /// press, which decides the outcome: a disabled menu command or Select or
    /// MultiSelect option does nothing, while a QuickPick passes a disabled
    /// result to its choose callback, as a press and release on its row do,
    /// although the item offers no action.
    ///
    /// The clock moves only by the settle, so two `click_item`s are
    /// [`Self::FRAME`] apart and a component that counts clicks sees a double
    /// click, as for [`Self::click`]; put [`Self::advance`] beyond its
    /// interval between them for two single clicks.
    ///
    /// Requires neutral keyboard input and no pointer button held; see
    /// [neutral input](Self#neutral-input-and-cleanup).
    ///
    /// # Errors
    /// Before any input, with nothing changed: `ForeignRuntime` or
    /// `Unmounted` as [`TestError::Runtime`]; [`TestError::OtherWindow`] for
    /// a target outside the selected window; [`TestError::InputHeld`];
    /// [`TestError::NoSemantics`] for a component that reports none and
    /// [`TestError::NoItem`] for an index it reports no item at. Then
    /// [`TestError::NotRevealed`] with the refusal of a reveal that stopped,
    /// `Unmounted` as [`TestError::Runtime`] for a target the reveal
    /// unmounted, `NoSemantics` or `NoItem` again when the reveal changed the
    /// items, [`TestError::ItemWithoutBounds`] for an item without bounds,
    /// and the errors of [`Runtime::reveal`], [`Runtime::pointer_input`] and
    /// the settle, with [cleanup](Self#neutral-input-and-cleanup) as
    /// described.
    /// A host-hidden native window reports `RuntimeError::Hidden` through
    /// [`TestError::Runtime`]; retry after the host reports it visible.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::{Component, MeasureContext, UpdateContext};
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// use std::{cell::RefCell, rc::Rc};
    ///
    /// struct HeaderBar {
    ///     clicked: Rc<RefCell<Vec<&'static str>>>,
    /// }
    /// impl Component for HeaderBar {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(200.0, 30.0)?)
    ///     }
    ///     fn pointer_input(&mut self, cx: &mut EventContext, event: PointerEvent)
    ///         -> Result<InputOutcome, RuntimeError> {
    ///         if event.kind() == PointerKind::Press(PointerButton::Primary) {
    ///             if let Some(local) = cx.to_local(event.position()) {
    ///                 let column = if local.x() < 100.0 { "name" } else { "size" };
    ///                 self.clicked.borrow_mut().push(column);
    ///                 return Ok(InputOutcome::Handled);
    ///             }
    ///         }
    ///         Ok(InputOutcome::Ignored)
    ///     }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         let item = |name, x| {
    ///             Rect::new(x, 0.0, 100.0, 30.0)
    ///                 .ok()
    ///                 .map(|rect| SemanticItem::new(name).local_bounds(rect))
    ///         };
    ///         let items = [item("Name", 0.0), item("Size", 100.0)].into_iter().flatten();
    ///         ComponentDetails {
    ///             semantics: Some(Semantics::new(SemanticRole::Group).items(items)),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(320.0, 200.0, 1.0)?)?;
    /// let clicked = Rc::new(RefCell::new(Vec::new()));
    /// let bar = ui.mount_tree(Element::new("header", HeaderBar { clicked: clicked.clone() }))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// driver.click_item(&bar, 1)?;
    /// assert_eq!(*clicked.borrow(), ["size"]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn click_item(&mut self, id: &WidgetId, index: usize) -> Result<(), TestError> {
        let key = self.target(id)?;
        self.item(id, &key, index)?;
        self.reveal(id, &key)?;
        let [x, y, width, height] = self
            .item(id, &key, index)?
            .bounds
            .ok_or(TestError::ItemWithoutBounds { key, index })?;
        let bounds = Rect::new(x, y, width, height).map_err(RuntimeError::from)?;
        self.click_at(bounds.center())
    }

    /// Item `index` of `id`'s semantics, as an inspection reports it now.
    fn item(&self, id: &WidgetId, key: &str, index: usize) -> Result<SemanticItem, TestError> {
        let mut items = self.semantics(id)?.items;
        let count = items.len();
        if index < count {
            Ok(items.swap_remove(index))
        } else {
            Err(TestError::NoItem {
                key: key.to_owned(),
                index,
                count,
            })
        }
    }

    /// Reveals the component keyed `key`, which must end shown.
    fn reveal(&mut self, id: &WidgetId, key: &str) -> Result<(), TestError> {
        match self.runtime.reveal(id)? {
            RevealOutcome::Refused(refusal) => Err(TestError::NotRevealed {
                key: key.to_owned(),
                refusal: refusal.into(),
            }),
            RevealOutcome::Unmounted => Err(RuntimeError::Unmounted.into()),
            _ => Ok(()),
        }
    }

    fn send(&mut self, at: Point, kind: PointerKind) -> Result<InputOutcome, RuntimeError> {
        self.runtime.pointer_input(PointerEvent::new(at, kind))
    }
}

/// How many moves one [`Driver::drag`] makes.
const DRAG_STEPS: u8 = 4;

/// The point `fraction` of the way from one point to another, exactly `to` at
/// one.
fn along(from: Point, to: Point, fraction: f32) -> Result<Point, RuntimeError> {
    if fraction >= 1.0 {
        return Ok(to);
    }
    // In double precision, since the distance between two points can be
    // beyond the range of `f32` when every point between them is not.
    let between = |from: f32, to: f32| {
        let (from, to) = (f64::from(from), f64::from(to));
        (from + (to - from) * f64::from(fraction)) as f32
    };
    Ok(Point::new(
        between(from.x(), to.x()),
        between(from.y(), to.y()),
    )?)
}

/// A drag with the primary button held, from [`Driver::begin_drag`].
///
/// The pointer's events go to the window that was selected when the drag
/// began, each followed by a [`Driver::settle`] there. The drag borrows the
/// runtime, which [`Self::runtime`] and [`Self::runtime_mut`] reach while the
/// button is held; a window selected through them stays selected.
///
/// A drag ends with [`Self::release`] or [`Self::cancel`]. Dropping it before
/// that, as an early return from a failed check does, abandons it so that the
/// test leaves no button held: [`HostIntegration::cancel_input`](crate::host::HostIntegration::cancel_input) ends the gesture and
/// drops held keys, and the button is released outside the window, where no
/// control takes it for a click. Errors while dropping are ignored, and
/// nothing is settled.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::component::*;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
///
/// /// Follows the pointer while the button is held; Escape restores it.
/// struct Handle { at: Signal<f32>, start: Option<f32> }
/// impl Component for Handle {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
///     fn focusable(&self) -> bool { true }
///     fn cancel_input(&mut self, _: &mut EventContext) { self.start = None; }
///     fn pointer_input(&mut self, cx: &mut EventContext, event: PointerEvent)
///         -> Result<InputOutcome, RuntimeError> {
///         match event.kind() {
///             PointerKind::Press(PointerButton::Primary) => {
///                 cx.request_focus();
///                 cx.capture_pointer()?;
///                 self.start = Some(self.at.get()?);
///             }
///             PointerKind::Move if self.start.is_some() => self.at.set(event.position().x())?,
///             PointerKind::Release(PointerButton::Primary) => {
///                 self.start = None;
///                 cx.release_pointer();
///             }
///             _ => return Ok(InputOutcome::Ignored),
///         }
///         Ok(InputOutcome::Handled)
///     }
///     fn keyboard_event(&mut self, _: &mut EventContext, event: KeyEvent, _: &KeyboardState)
///         -> Result<InputOutcome, RuntimeError> {
///         match (event.code, self.start.take()) {
///             (KeyCode::Escape, Some(start)) => {
///                 self.at.set(start)?;
///                 Ok(InputOutcome::Handled)
///             }
///             (_, start) => {
///                 self.start = start;
///                 Ok(InputOutcome::Ignored)
///             }
///         }
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
/// let at = ui.signal(10.0);
/// ui.mount_tree(Element::new("handle", Handle { at: at.clone(), start: None }))?;
/// let mut driver = Driver::new(&mut ui);
/// driver.settle()?;
///
/// let start = Point::new(10.0, 10.0)?;
/// let mut drag = driver.begin_drag(start)?;
/// drag.move_to(start.offset(50.0, 0.0)?)?;
/// assert_eq!(at.get()?, 60.0);
/// drag.cancel()?;
/// assert_eq!(at.get()?, 10.0);
///
/// driver.drag(start, start.offset(50.0, 0.0)?)?;
/// assert_eq!(at.get()?, 60.0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use = "a dropped drag is abandoned"]
pub struct PointerDrag<'a> {
    driver: Driver<'a>,
    /// The window that holds the button.
    window: NativeWindowId,
    at: Point,
    held: bool,
}

/// Shows where the pointer is and no runtime state.
impl std::fmt::Debug for PointerDrag<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PointerDrag")
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

impl PointerDrag<'_> {
    /// The driven runtime, for reading what it shows during the drag.
    pub fn runtime(&self) -> &Runtime {
        self.driver.runtime()
    }

    /// The driven runtime, for input or changes made while the button is held.
    pub fn runtime_mut(&mut self) -> &mut Runtime {
        self.driver.runtime_mut()
    }

    /// Moves the pointer to the window point `at`, in one step, then settles.
    ///
    /// # Errors
    /// The errors of [`Runtime::pointer_input`] and of the settle. The button
    /// stays held.
    pub fn move_to(&mut self, at: Point) -> Result<(), TestError> {
        self.at = at;
        self.in_window(|driver| driver.pointer(at, PointerKind::Move).map(drop))
    }

    /// Releases the button where the pointer is, then settles. The component
    /// decides what that completes.
    ///
    /// # Errors
    /// The errors of [`Runtime::pointer_input`] and of the settle. The button
    /// counts as released either way.
    pub fn release(mut self) -> Result<(), TestError> {
        // The runtime forgets the button even when a callback fails, so the
        // release is never sent twice.
        self.held = false;
        let at = self.at;
        self.in_window(|driver| {
            driver
                .pointer(at, PointerKind::Release(PointerButton::Primary))
                .map(drop)
        })
    }

    /// Presses and releases Escape, then releases the button where the pointer
    /// is and settles.
    ///
    /// This is how a user cancels a drag. Escape takes the
    /// [native path](Driver#synthetic-keys), so a command or an open surface
    /// may use it first, and it is the component that gives up its change. A
    /// test of lost capture drops the drag instead.
    ///
    /// # Errors
    /// [`TestError::InputHeld`] while Escape is already held, since another
    /// press of it is a repeat, which cancels nothing; the drag is then
    /// abandoned as when it is dropped. Otherwise the errors of
    /// [`Runtime::command_key_input`], of [`Runtime::pointer_input`] and of the
    /// settles. The button is released also when Escape failed, with
    /// [cleanup](Driver#neutral-input-and-cleanup) as described.
    pub fn cancel(mut self) -> Result<(), TestError> {
        if self.runtime().keyboard().is_pressed(KeyCode::Escape) {
            return Err(self.abandon_after(TestError::InputHeld));
        }
        self.held = false;
        let at = self.at;
        self.in_window(|driver| {
            let mut steps = Steps::default();
            steps.step(driver.tap(named(KeyCode::Escape)));
            steps.step(driver.settle());
            steps.cleanup(driver.send(at, PointerKind::Release(PointerButton::Primary)));
            steps.finish()?;
            driver.settle()?;
            Ok(())
        })
    }

    /// Runs `action` in the drag's window. A test that has selected another one
    /// gets it back, unless `action` retired it; otherwise a window that a
    /// callback selects during `action` stays selected.
    fn in_window<E: From<RuntimeError>>(
        &mut self,
        action: impl FnOnce(&mut Driver<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.driver.runtime.current_window() == self.window {
            return action(&mut self.driver);
        }
        let runtime = &mut *self.driver.runtime;
        runtime.in_window(&self.window, |ui| action(&mut Driver::new(ui)))
    }

    /// Ends the gesture without completing it. The release is outside the
    /// window; it also ends a press that closed a menu, which the runtime
    /// otherwise pairs with the next release.
    fn abandon(&mut self) -> Result<(), RuntimeError> {
        self.held = false;
        let release = PointerKind::Release(PointerButton::Primary);
        let release = PointerEvent::new(self.at, release).outside();
        self.in_window(|driver| {
            let cancelled = driver.runtime.cancel_input();
            let released = driver.runtime.pointer_input(release);
            cancelled?;
            released?;
            Ok(())
        })
    }

    /// Abandons a drag that failed with `error`, and the error to report.
    fn abandon_after(mut self, error: TestError) -> TestError {
        let cleanup = self.abandon().err();
        error.with_cleanup(cleanup)
    }
}

impl Drop for PointerDrag<'_> {
    fn drop(&mut self) {
        if self.held {
            // A failed check dropped the drag; its error is the one to report.
            let _ = self.abandon();
        }
    }
}
