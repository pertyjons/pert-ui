//! Retained overlapping windows inside an ordinary clipped view.
use super::frame::{self, FrameDrag, FrameKey, FramePart, reachable};
use crate::shared::{
    adopt::{adopt, adopt_source},
    caption::report_fit,
    chrome::{LineAlign, paint_line},
    geometry_report::GeometryReport,
    hover::{rested, set_hovered},
    support::{child_index, invalidation, rect},
};
use crate::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// Presentation lifetime of one in-view window, independent of application data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowStatus {
    /// The complete window is visible when its owner view is visible.
    Open,
    /// Only its title/drag bar is visible; content state is retained without deadlines.
    Minimized,
    /// Closing was accepted or the owner was removed. This incarnation cannot reopen.
    Closed,
}

/// The committed placement of a [`FloatingWindow`], as its
/// [`WindowController`] and the workspace keep it and
/// [`FloatingWindow::on_frame`] reports it, in the layer's logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct WindowPlacement {
    /// The preferred origin in the layer. The layer may clamp the shown
    /// position to keep the drag area reachable without changing this.
    pub position: Point,
    /// The preferred outer size, including decorations, or `None` while the
    /// window is sized by its content.
    pub size: Option<Size>,
}

/// UI-thread controller for one [`FloatingWindow`] incarnation.
/// Clones share state but do not keep the window mounted. Closing is terminal;
/// create a new description to reopen. This is local workspace state, not project
/// persistence, host undo or a worker/callback-safe endpoint. Hidden owners retain writes
/// and apply them on visibility restoration. Methods propagate signal lifecycle errors.
#[derive(Clone)]
#[must_use]
pub struct WindowController {
    status: Signal<WindowStatus>,
    placement: Signal<Option<WindowPlacement>>,
    initial: Rc<Cell<WindowPlacement>>,
    ended: Rc<Cell<bool>>,
    /// The cause of the last placement write, for [`FloatingWindow::on_frame`].
    origin: Rc<Cell<Option<ChangeOrigin>>>,
}
/// Shows the status, or the error reading it after runtime shutdown, and
/// whether this incarnation's owner has ended.
impl std::fmt::Debug for WindowController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowController")
            .field("status", &self.status.get())
            .field("ended", &self.ended.get())
            .finish()
    }
}
impl WindowController {
    fn current_placement(&self) -> Result<WindowPlacement, RuntimeError> {
        Ok(self.placement.get()?.unwrap_or_else(|| self.initial.get()))
    }
    /// Observable open/minimized/closed state. Owner teardown publishes Closed.
    pub fn status(&self) -> ReadSignal<WindowStatus> {
        self.status.read_only()
    }
    /// Accepts closure, bypassing the optional close-request callback. Idempotent.
    /// The next successful visible update removes the component subtree. Hidden
    /// owners remove it when next shown; removing their parent also tears it down.
    ///
    /// # Errors
    /// Returns the errors of [`Signal::set`](crate::Signal::set): `Closed` after shutdown,
    /// or the phase write error when called during update, layout, paint, inspection or
    /// parameter delivery.
    pub fn close(&self) -> Result<bool, RuntimeError> {
        self.status.set_changed(WindowStatus::Closed)
    }
    fn live(&self) -> Result<(), RuntimeError> {
        if self.ended.get() || self.status.get()? == WindowStatus::Closed {
            Err(RuntimeError::Unmounted)
        } else {
            Ok(())
        }
    }
    /// Collapses to the title/drag bar, retaining the full-size preference and content.
    /// An undecorated window without a drag bar can be restored through this handle.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] once the window is closed or its component
    /// removed, `BorrowConflict` for a reentrant read, and otherwise the errors of
    /// [`Signal::set`](crate::Signal::set): `Closed` after shutdown, or the phase write
    /// error when called during update, layout, paint, inspection or parameter delivery.
    pub fn minimize(&self) -> Result<bool, RuntimeError> {
        self.live()?;
        self.status.set_changed(WindowStatus::Minimized)
    }
    /// Restores minimized content with its retained identities and scroll state.
    /// Cancelled active gestures are not resumed.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] once the window is closed or its component
    /// removed, `BorrowConflict` for a reentrant read, and otherwise the errors of
    /// [`Signal::set`](crate::Signal::set): `Closed` after shutdown, or the phase write
    /// error when called during update, layout, paint, inspection or parameter delivery.
    pub fn restore(&self) -> Result<bool, RuntimeError> {
        self.live()?;
        self.status.set_changed(WindowStatus::Open)
    }
    /// Sets a preferred parent-local origin in logical pixels. The layer constrains
    /// actual placement to keep the top-left drag/restore area reachable; shrinking
    /// the layer does not overwrite this preference. Negative finite values are valid.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] once the window is closed or its component
    /// removed, `BorrowConflict` for a reentrant read, and otherwise the errors of
    /// [`Signal::set`](crate::Signal::set): `Closed` after shutdown, or the phase write
    /// error when called during update, layout, paint, inspection or parameter delivery.
    pub fn set_position(&self, position: Point) -> Result<bool, RuntimeError> {
        self.live()?;
        let mut p = self.current_placement()?;
        p.position = position;
        self.place(p, ChangeOrigin::Application)
    }
    /// Writes a committed placement with the cause it reports.
    fn place(
        &self,
        placement: WindowPlacement,
        origin: ChangeOrigin,
    ) -> Result<bool, RuntimeError> {
        let changed = self.placement.set_changed(Some(placement))?;
        if changed {
            self.origin.set(Some(origin));
        }
        Ok(changed)
    }
    /// Sets the preferred outer size in logical pixels, including decorations.
    /// Actual sizing respects window limits and chrome minima. This programmatic
    /// change is allowed even when user resizing is disabled. Zero is a valid
    /// preference; minimum geometry supplies the usable lower bound.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] once the window is closed or its component
    /// removed, `BorrowConflict` for a reentrant read, and otherwise the errors of
    /// [`Signal::set`](crate::Signal::set): `Closed` after shutdown, or the phase write
    /// error when called during update, layout, paint, inspection or parameter delivery.
    pub fn set_size(&self, size: Size) -> Result<bool, RuntimeError> {
        self.live()?;
        let mut p = self.current_placement()?;
        p.size = Some(size);
        self.place(p, ChangeOrigin::Application)
    }
}

/// Result of a user close request. Host callbacks own save/confirmation policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowCloseAction {
    /// Accept and remove this window's component subtree at the next safe flush.
    Close,
    /// Keep the window open, for example while a host-owned confirmation dialog runs.
    KeepOpen,
}
type CloseRequest = Box<dyn FnMut(&mut EventContext) -> Result<WindowCloseAction, RuntimeError>>;

/// Owned description of a persistent, nonmodal window inside [`WindowLayer`].
///
/// Defaults: decorated, closable, movable and resizable at the bottom-right grip;
/// minimization is opt-in. Size is content-based until an initial/programmatic size
/// or resize establishes a preference. Decorations use the runtime theme and icons.
/// Content is an arbitrary [`Element`] with automatic two-axis overflow scrolling.
/// All views, controls, custom components and owned surfaces use normal lifecycle.
///
/// Title/corner dragging captures the pointer: motion is tentative and primary
/// release commits once. Escape, focus/context loss, hiding, removal, scale changes
/// or locking an active resize cancel it. A programmatic geometry replacement wins.
/// The movable title uses [`PaintRole::FloatingTitleHover`](crate::PaintRole::FloatingTitleHover)
/// over the base, defaulting to SurfaceHover. The enabled corner grip uses
/// ResizeHandleHover while hovered; neither changes frame geometry.
/// Focus the frame and use Alt+arrows to move eight logical pixels per key event;
/// Alt+Shift+arrows resizes an open, resize-enabled frame. OS repeats step again.
/// Chords that add Control or Super are left to command bindings.
/// These keyboard steps commit individually; they cannot take over a pointer drag.
/// Minimized/locked frames consume resize shortcuts without moving or changing the
/// retained restore size. No gesture enters application parameter edits or undo.
/// A title wider than its bar ends in an ellipsis; the window's inspection name
/// keeps the full title.
///
/// Builders configure initial structure before mounting. Use [`Self::controller`] for
/// programmatic changes and ordinary content bindings afterward. Keys must be
/// nonempty/unique siblings and titles must be nonblank, including undecorated
/// windows. Mount/update validates these rules; text resource errors propagate.
/// A bound title is checked when read: a blank value keeps the last valid
/// title and fails the window's update with [`RuntimeError::EmptyWindowTitle`].
#[must_use]
pub struct FloatingWindow {
    key: String,
    title: TextSource,
    state: WindowController,
    content: Element,
    actions: Vec<Element>,
    drag_area: Option<Element>,
    decorated: bool,
    title_paint: Option<Paint>,
    closable: bool,
    minimizable: bool,
    movable: Permission,
    resizable: Permission,
    limits: SizeLimits,
    close_request: Option<CloseRequest>,
    report: GeometryReport<WindowPlacement>,
    /// The application's button labels, or `None` for the string table's.
    minimize_label: Option<TextSource>,
    close_label: Option<TextSource>,
}
description_debug!(FloatingWindow, key = |window| window.key.as_str());
impl FloatingWindow {
    /// Creates one UI-local window with ordinary content and standard decorations.
    /// `ui` supplies bindings only; no window/GPU is opened. Last declared window
    /// starts frontmost in the layer; the first pointer/focus activation raises it.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    ///
    /// The title is a [`TextSource`]: fixed text, or a binding the title bar,
    /// inspection `title` property and accessible name follow without
    /// describing the window again. Only its plain text is shown. A blank
    /// fixed title is refused when the window is described; a blank bound
    /// title is refused when read, keeping the last valid title.
    pub fn new(
        ui: &impl crate::StateOwner,
        key: impl Into<String>,
        title: impl Into<TextSource>,
        content: Element,
    ) -> Self {
        let initial = WindowPlacement {
            position: Point::default(),
            size: None,
        };
        Self {
            key: key.into(),
            title: title.into(),
            content,
            actions: Vec::new(),
            drag_area: None,
            state: WindowController {
                status: ui.signal(WindowStatus::Open),
                placement: ui.signal(None),
                initial: Rc::new(Cell::new(initial)),
                ended: Rc::new(Cell::new(false)),
                origin: Rc::new(Cell::new(None)),
            },
            decorated: true,
            title_paint: None,
            closable: true,
            minimizable: false,
            movable: Permission::allowed(),
            resizable: Permission::allowed(),
            limits: SizeLimits::default(),
            close_request: None,
            report: GeometryReport::new(initial),
            minimize_label: None,
            close_label: None,
        }
    }
    /// Clones this description's controller. Retain it before moving into the layer.
    pub fn controller(&self) -> WindowController {
        self.state.clone()
    }
    /// Sets the initial logical origin.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] once this description's controller
    /// is closed or its window removed, [`RuntimeError::Closed`] after the
    /// runtime shut down and `BorrowConflict` for a reentrant read of its
    /// status. This builder is valid during component update; it writes no
    /// signal. A programmatic controller placement supersedes initial geometry.
    pub fn position(self, position: Point) -> Result<Self, RuntimeError> {
        self.state.live()?;
        let mut initial = self.state.initial.get();
        initial.position = position;
        self.state.initial.set(initial);
        Ok(self)
    }
    /// Sets the initial preferred outer size, including the title bar and grip.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] once this description's controller
    /// is closed or its window removed, [`RuntimeError::Closed`] after the
    /// runtime shut down and `BorrowConflict` for a reentrant read of its
    /// status. Initial geometry writes no signal and is valid during update.
    /// Programmatic controller placement supersedes initial geometry.
    pub fn initial_size(self, size: Size) -> Result<Self, RuntimeError> {
        self.state.live()?;
        let mut initial = self.state.initial.get();
        initial.size = Some(size);
        self.state.initial.set(initial);
        Ok(self)
    }
    /// Sets the outer size and disables user resizing; movement is independent.
    /// Chrome minima still apply; overflow content remains scrollable.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] once this description's controller
    /// is closed or its window removed, [`RuntimeError::Closed`] after the
    /// runtime shut down and `BorrowConflict` for a reentrant read of its
    /// status. Initial geometry writes no signal and is valid during update.
    /// Programmatic controller placement supersedes initial geometry.
    pub fn fixed_size(mut self, size: Size) -> Result<Self, RuntimeError> {
        self.state.live()?;
        let mut initial = self.state.initial.get();
        initial.size = Some(size);
        self.state.initial.set(initial);
        self.resizable = self.resizable.and(false);
        Ok(self)
    }
    /// Supplies validated outer min/max bounds. Chrome minima may increase the
    /// minimum; an incompatible maximum fails layout with
    /// [`GeometryError::InvertedBounds`](crate::GeometryError::InvertedBounds).
    /// Content minima are handled by the internal scroll viewport.
    pub fn size_limits(mut self, limits: SizeLimits) -> Self {
        self.limits = limits;
        self
    }
    /// Sets the decorated title surface to a fixed paint in window-local logical
    /// pixels. The origin is the upper left of this floating window. Resizing
    /// crops or extends the surface while preserving the paint's geometry.
    /// The override remains visible on hover. By default the base and hover
    /// surfaces follow the theme. Describing the window again replaces or
    /// removes an earlier override.
    ///
    /// ```
    /// use pert_ui_widgets::{Color, Element, FloatingWindow, Gradient, Label, Point, Runtime};
    /// let ui = Runtime::with_fonts(pert_ui_widgets::FontSource::none());
    /// let ramp = Gradient::linear(Point::default(), Point::new(40., 0.)?,
    ///     [(0., Color::ACCENT), (1., Color::SURFACE)])?;
    /// let window = FloatingWindow::new(&ui, "output", "Output",
    ///     Element::new("content", Label::new("Ready"))).title_paint(ramp);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn title_paint(mut self, paint: impl Into<Paint>) -> Self {
        self.title_paint = Some(paint.into());
        self
    }
    /// Enables/disables the frame and standard title bar. Default true.
    /// Resizing stays independent. Undecorated windows can use [`Self::drag_area`].
    pub fn decorated(mut self, decorated: bool) -> Self {
        self.decorated = decorated;
        self
    }
    /// Enables/disables the standard close button (default true when decorated).
    /// This is a fixed choice of title-bar part, not a [`Permission`]: it does
    /// not compose with `and` or follow a binding, and a later call replaces
    /// it. Programmatic closure remains available through
    /// [`WindowController::close`].
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }
    /// Adds a minimize/restore title button (default false). Content is hidden,
    /// not unmounted, while minimized; its latest bound data appears on restore.
    /// This is a fixed choice of title-bar part, not a [`Permission`], and a
    /// later call replaces it; [`WindowController::minimize`] works without it.
    pub fn minimizable(mut self, enabled: bool) -> Self {
        self.minimizable = enabled;
        self
    }
    /// Restricts title/drag-bar movement and Alt+arrow moves (allowed by
    /// default), independently of resizing. Takes a fixed `bool` or a bound
    /// `ReadSignal<bool>`, as any [`Permission`]; calls combine restrictively
    /// ([`Permission::and`]), so a later `true` or a true signal does not lift
    /// a fixed denial. Re-describing the window replaces its permission. The
    /// window reads a binding in its update; revoking movement during a move
    /// cancels that gesture and restores the original position, and reports
    /// no frame change. Programmatic placement through the
    /// [`WindowController`] stays available.
    pub fn movable(mut self, movable: impl Into<Permission>) -> Self {
        self.movable = self.movable.and(movable);
        self
    }
    /// Reports each change of the window's committed placement, with its
    /// origin, from an event phase after layout settles, as
    /// [`Component::deliver_notifications`] describes.
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
    ///
    /// The callback receives the placement after the change:
    /// [`ChangeOrigin::User`] when a title-bar move or a corner resize ends
    /// on release, or for each Alt+arrow step; [`ChangeOrigin::Restore`] when
    /// [`Runtime::restore_workspace`] applies a saved frame; and
    /// [`ChangeOrigin::Application`] for a [`WindowController::set_position`]
    /// or [`WindowController::set_size`] write. Motion during a gesture is a
    /// preview and is never reported, nor is a gesture cancelled by Escape,
    /// by revoking [`Self::movable`] or [`Self::resizable`], or by losing
    /// input. Changes within one flush are delivered once, with the last
    /// placement and the origin of the last write; a write that changes
    /// nothing calls nothing.
    ///
    /// A new description replaces the callback, including removing it, and a
    /// description without one discards a change not yet delivered. The
    /// callback runs on the UI thread and may write bindings; its error is
    /// returned from the flush, the placement stays and nothing is replayed.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{
    ///     ChangeOrigin, Element, FloatingWindow, Label, Point, Runtime, WindowLayer,
    /// };
    /// use std::{cell::RefCell, rc::Rc, time::Duration};
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let reports = Rc::new(RefCell::new(Vec::new()));
    /// let log = reports.clone();
    /// let window = FloatingWindow::new(&ui, "mixer", "Mixer", Element::new("body", Label::new("Kanaler")))
    ///     .on_frame(move |_, placement, origin| {
    ///         log.borrow_mut().push((placement.position, origin));
    ///         Ok(())
    ///     });
    /// let controller = window.controller();
    /// ui.mount_tree(Element::new("layer", WindowLayer::new([window])))?;
    /// ui.flush(Duration::ZERO)?;
    /// controller.set_position(Point::new(40.0, 24.0)?)?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(*reports.borrow(), [(Point::new(40.0, 24.0)?, ChangeOrigin::Application)]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_frame(
        mut self,
        on_frame: impl FnMut(
            &mut EventContext,
            WindowPlacement,
            ChangeOrigin,
        ) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        self.report.report_to(on_frame);
        self
    }
    /// Restricts user resizing (allowed by default), independently of
    /// decoration and movement. Takes a fixed `bool` or a bound
    /// `ReadSignal<bool>`, as any [`Permission`]. Calls combine restrictively
    /// ([`Permission::and`]): a later `true` or a true signal does not lift a
    /// fixed denial or the denial set by [`Self::fixed_size`]. Revoking the
    /// permission during a resize cancels that gesture and restores its
    /// original size without recreating content.
    pub fn resizable(mut self, enabled: impl Into<Permission>) -> Self {
        self.resizable = self.resizable.and(enabled);
        self
    }
    /// Adds ordinary interactive title-bar content before the standard buttons.
    /// Use Button::frameless or Menu::icon for icons directly on the title bar,
    /// with a readable action name. Child input
    /// is delivered normally and this area never starts a window drag.
    /// Ignored when undecorated; keys are scoped to the action row.
    pub fn title_action(mut self, action: Element) -> Self {
        self.actions.push(action);
        self
    }
    /// Supplies a custom top drag bar, including for undecorated windows. Child
    /// controls consume their own input; ignored primary presses drag the window.
    /// The bar remains visible while minimized. The title remains its inspection name.
    pub fn drag_area(mut self, content: Element) -> Self {
        self.drag_area = Some(content);
        self
    }
    /// Replaces default close-button acceptance with host policy. Called once per
    /// completed activation on the UI thread. Errors propagate and keep the window
    /// open; the action is never replayed. Return KeepOpen while asking the user,
    /// then call WindowController::close after confirmation. No implicit save/undo occurs.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_close(
        mut self,
        action: impl FnMut(&mut EventContext) -> Result<WindowCloseAction, RuntimeError> + 'static,
    ) -> Self {
        self.close_request = Some(Box::new(action));
        self
    }
    /// Replaces the accessible name and help of the minimize/restore title
    /// button. By default the installed [`UiStrings`](crate::UiStrings) supply
    /// [`StringRole::WindowMinimize`](crate::StringRole::WindowMinimize),
    /// `"Minimize or restore"` in English, and the button follows a replaced
    /// table. Only shown when [`Self::minimizable`]; re-describing the window
    /// applies a changed label. The label is a [`TextSource`], so a binding
    /// keeps it current; only its plain text is used.
    pub fn minimize_label(mut self, label: impl Into<TextSource>) -> Self {
        self.minimize_label = Some(label.into());
        self
    }
    /// Replaces the accessible name and help of the close title button. By
    /// default the installed [`UiStrings`](crate::UiStrings) supply
    /// [`StringRole::WindowClose`](crate::StringRole::WindowClose),
    /// `"Close window"` in English. Only
    /// shown when [`Self::closable`]; re-describing the window applies a changed
    /// label. The label is a [`TextSource`], so a binding keeps it current;
    /// only its plain text is used.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, FloatingWindow, Label, Runtime, WindowLayer};
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let window = FloatingWindow::new(&ui, "mixer", "Mixer", Element::new("body", Label::new("Kanaler")))
    ///     .minimizable(true)
    ///     .minimize_label("Minimera eller återställ")
    ///     .close_label("Stäng fönstret");
    /// ui.mount_tree(Element::new("layer", WindowLayer::new([window])))?;
    /// ui.flush(Duration::ZERO)?;
    /// let names: Vec<_> = ui.inspect().components.into_iter()
    ///     .filter(|c| c.key == "button")
    ///     .filter_map(|c| c.details.properties.get("text").cloned())
    ///     .collect();
    /// assert!(names.contains(&pert_ui::InspectValue::Text("Stäng fönstret".into())));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn close_label(mut self, label: impl Into<TextSource>) -> Self {
        self.close_label = Some(label.into());
        self
    }
    /// Converts to an ordinary element for mounting or keyed reconciliation of a
    /// WindowLayer.
    ///
    /// Describing a mounted window again, under the same key, applies the new
    /// title, decoration, drag area, title actions, button labels, close policy,
    /// movement and resize settings and size limits to it; content reconciles by
    /// key. The mounted window keeps its original controller, placement and
    /// status, so the new description's position and size are not applied: keep
    /// the original controller and use it for programmatic changes. The new
    /// description's own controller is never attached and reports
    /// [`WindowStatus::Closed`] once the description is dropped.
    pub fn into_element(mut self) -> Element {
        let mut children = vec![
            Element::new(
                "content",
                ScrollArea::new(self.content).axes(ScrollAxes::Both),
            )
            .part("content"),
        ];
        let has_bar = self.decorated || self.drag_area.is_some();
        if has_bar {
            children.push(
                Element::new(
                    "title",
                    View::new(self.drag_area.take().unwrap_or_else(|| {
                        Element::new(
                            "label",
                            WindowTitle {
                                text: Caption::new(self.title.clone()),
                                prepared: RefCell::new(None),
                                shown: RefCell::new(None),
                                size: Cell::new(Size::ZERO),
                            },
                        )
                        .structural()
                    })),
                )
                .structural(),
            );
        }
        // The title buttons act on whichever controller the mounted frame keeps;
        // reconciliation points this at it.
        let chrome = Rc::new(RefCell::new(self.state.clone()));
        if self.decorated {
            let mut actions = if self.actions.is_empty() {
                Vec::new()
            } else {
                vec![
                    Element::new(
                        "custom",
                        Row::new(std::mem::take(&mut self.actions)).gap(Length::from(0)),
                    )
                    .structural(),
                ]
            };
            if self.minimizable {
                let chrome = chrome.clone();
                let label = self.state.status.ui_settings().library_text(
                    self.minimize_label.clone(),
                    crate::StringRole::WindowMinimize,
                );
                actions.push(Element::new(
                    "window-minimize",
                    named_tooltip(
                        Button::icon(Icon::Remove, label.clone(), move |_| {
                            let state = chrome.borrow().clone();
                            if state.status.get()? == WindowStatus::Minimized {
                                state.restore()?;
                            } else {
                                state.minimize()?;
                            }
                            Ok(())
                        })
                        .frameless(),
                        label,
                    ),
                ));
            }
            if self.closable {
                let chrome = chrome.clone();
                let mut action = self.close_request.take();
                let label = self
                    .state
                    .status
                    .ui_settings()
                    .library_text(self.close_label.clone(), crate::StringRole::WindowClose);
                actions.push(Element::new(
                    "window-close",
                    named_tooltip(
                        Button::icon(Icon::Close, label.clone(), move |cx| {
                            let decision = match &mut action {
                                Some(action) => action(cx)?,
                                None => WindowCloseAction::Close,
                            };
                            if decision == WindowCloseAction::Close {
                                let state = chrome.borrow().clone();
                                state.close()?;
                            }
                            Ok(())
                        })
                        .frameless(),
                        label,
                    ),
                ));
            }
            if !actions.is_empty() {
                children.push(
                    Element::new("actions", Row::new(actions).gap(Length::from(0))).structural(),
                );
            }
        }
        let label = self.title.fixed().map(RichText::plain_text);
        let element = Element::new(
            self.key,
            WindowFrame {
                title: Caption::new(self.title),
                state: Mounted(self.state),
                chrome,
                children,
                decorated: self.decorated,
                title_paint: self.title_paint,
                has_bar,
                movable: self.movable.fixed().unwrap_or(true),
                move_permission: self.movable,
                resizable: self.resizable.fixed().unwrap_or(true),
                resize_permission: self.resizable,
                limits: self.limits,
                report: self.report,
                committed: None,
                placement: WindowPlacement {
                    position: Point::default(),
                    size: None,
                },
                status: WindowStatus::Open,
                geometry: Cell::new(None),
                drag: None,
                hover: None,
            },
        );
        // A bound title names the window through its semantics once read.
        match label {
            Some(label) => element.with_label(label),
            None => element,
        }
    }
}
impl From<FloatingWindow> for Element {
    /// Converts as [`FloatingWindow::into_element`] does, so a list of floating windows can be
    /// collected into the `Vec<Element>` that
    /// [`Runtime::reconcile_children`](crate::Runtime::reconcile_children)
    /// takes with `.map(Element::from)` or `.map(Into::into)`.
    fn from(window: FloatingWindow) -> Self {
        window.into_element()
    }
}

/// A clipped, nonmodal collection of independently positioned overlapping windows.
///
/// Fills finite available space; unbounded axes prefer 640×400 logical pixels.
/// Last declared child starts frontmost. Pointer/focus activation raises a window
/// without changing logical child order or identity. Tab traversal remains in
/// logical order and raises covered recipients; ordinary menus/dialogs retain their
/// existing ownership, dismissal and modality. This layer introduces no event loop.
///
/// Place in a View, tab, split or RegionLayout. Hiding its ancestor suspends all
/// descendants. Windows may exceed this viewport; their origin is constrained so
/// at least the smaller of 48 pixels, the window extent and the layer extent
/// of the top-left corner stays reachable. Preferences
/// survive temporary viewport clamping. Partially overlapped windows remain active;
/// this does not implement opaque-region occlusion culling.
///
/// Re-describing the layer reconciles its windows by key; each window's
/// placement and status stay in its controller.
#[must_use]
pub struct WindowLayer {
    children: Vec<Element>,
}
description_debug!(WindowLayer);
impl WindowLayer {
    /// Creates a layer with default presentation from window descriptions.
    pub fn new(windows: impl IntoIterator<Item = FloatingWindow>) -> Self {
        Self {
            children: windows
                .into_iter()
                .map(FloatingWindow::into_element)
                .collect(),
        }
    }
}
impl Component for WindowLayer {
    fn stacks_children(&self) -> bool {
        true
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        _: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            available.width().unwrap_or(640.0),
            available.height().unwrap_or(400.0),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        for index in 0..cx.len() {
            let preferred = cx.measurement().position(index)?;
            let child = cx.measure(index, Constraints::bounded(size))?;
            let origin = (preferred.x(), preferred.y());
            let (x, y) = reachable(origin, child, Some(size));
            cx.place(index, rect(x, y, child.width(), child.height())?)?;
        }
        Ok(())
    }
}

/// The width a title asks for where the content does not decide it.
const TITLE_WIDTH: f32 = 160.0;

/// The extents of what surrounds a window's content.
struct Chrome {
    border: f32,
    header: f32,
    /// The side of the corner grip, zero while there is none.
    grip: f32,
    actions: Size,
}
#[derive(Clone, Copy)]
struct Geometry {
    size: Size,
    title: Rect,
    grip: Rect,
    limits: SizeLimits,
}
/// The controller of a mounted window, which ends with it.
struct Mounted(WindowController);
impl std::ops::Deref for Mounted {
    type Target = WindowController;
    fn deref(&self) -> &WindowController {
        &self.0
    }
}
impl Drop for Mounted {
    fn drop(&mut self) {
        self.ended.set(true);
        self.status.publish_lifecycle(WindowStatus::Closed);
    }
}
struct WindowFrame {
    title: Caption,
    state: Mounted,
    /// The controller the title buttons of this description act on.
    chrome: Rc<RefCell<WindowController>>,
    children: Vec<Element>,
    decorated: bool,
    title_paint: Option<Paint>,
    has_bar: bool,
    /// Whether moving is allowed, as last read from `move_permission`.
    movable: bool,
    move_permission: Permission,
    /// Whether resizing is allowed, as last read from `resize_permission`.
    resizable: bool,
    resize_permission: Permission,
    limits: SizeLimits,
    report: GeometryReport<WindowPlacement>,
    /// The committed placement, as last read.
    committed: Option<WindowPlacement>,
    /// The placement shown: the committed one, or where a gesture leads.
    placement: WindowPlacement,
    status: WindowStatus,
    geometry: Cell<Option<Geometry>>,
    /// A gesture and the committed placement it started from.
    drag: Option<(FrameDrag, WindowPlacement)>,
    hover: Option<FramePart>,
}
impl WindowFrame {
    fn metrics(&self, cx: &MeasureContext<'_>) -> Result<Chrome, RuntimeError> {
        let metric = |shown: bool, role| if shown { cx.metric(role) } else { 0.0 };
        let border = metric(self.decorated, MetricRole::BorderWidth);
        let mut header = metric(self.has_bar, MetricRole::ControlHeight);
        let mut actions = Size::ZERO;
        if let Some(index) = child_index(cx, "actions")? {
            actions = cx.measure(index, Constraints::default())?;
            header = header.max(actions.height());
        }
        if let Some(index) = child_index(cx, "title")? {
            let title = cx.measure(index, Constraints::new(Some(TITLE_WIDTH), None)?)?;
            header = header.max(title.height());
        }
        let grip = if self.allows(FramePart::Grip) {
            cx.metric(MetricRole::ResizeWidth).max(12.0)
        } else {
            0.0
        };
        // Use whole logical-pixel chrome extents so adjacent translated title/body
        // boundaries do not acquire fractional overlap from f32 addition.
        Ok(Chrome {
            border: border.ceil(),
            header: header.ceil(),
            grip: grip.ceil(),
            actions,
        })
    }
    /// Whether the user moves or resizes the window, whichever `part` stands for.
    fn allows(&self, part: FramePart) -> bool {
        match part {
            FramePart::Title => self.movable,
            FramePart::Grip => self.resizable && self.status == WindowStatus::Open,
        }
    }
    /// Whether the pointer can take hold of `part`. A window without a bar moves
    /// with the keys alone.
    fn has(&self, part: FramePart) -> bool {
        self.allows(part) && (part == FramePart::Grip || self.has_bar)
    }
    /// As [`Self::allows`], for an event that comes before the update of a
    /// revoked permission.
    fn may(&self, part: FramePart) -> bool {
        let permission = match part {
            FramePart::Title => &self.move_permission,
            FramePart::Grip => &self.resize_permission,
        };
        self.allows(part) && permission.get().unwrap_or(false)
    }
    fn part_at(&self, point: Point) -> Option<FramePart> {
        let g = self.geometry.get()?;
        let parts = [(FramePart::Grip, g.grip), (FramePart::Title, g.title)];
        parts
            .into_iter()
            .find(|(part, area)| self.has(*part) && area.contains(point))
            .map(|(part, _)| part)
    }
    fn cancel(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_some() {
            // Where the gesture started, or a programmatic replacement since.
            if let Ok(placement) = self.state.current_placement() {
                self.placement = placement;
            }
            cx.release_pointer();
            cx.invalidate(Invalidation::Layout);
        }
    }
    /// The committed placement with the frame a gesture or a key led `part` to.
    fn placed(&self, part: FramePart, frame: Rect) -> Result<WindowPlacement, RuntimeError> {
        let mut placement = self.state.current_placement()?;
        let [x, y, width, height] = frame.values();
        match part {
            FramePart::Title => placement.position = Point::new(x, y)?,
            FramePart::Grip => placement.size = Some(Size::new(width, height)?),
        }
        Ok(placement)
    }
    fn motion(&mut self, cx: &mut EventContext, event: PointerEvent) -> Result<(), RuntimeError> {
        // A pointer outside the window reports where it was before it left,
        // which can be behind what the gesture already shows.
        if event.is_outside() {
            return Ok(());
        }
        let (Some((drag, original)), Some(g)) = (self.drag, self.geometry.get()) else {
            return Ok(());
        };
        if self.state.current_placement()? != original {
            // A programmatic placement wins over the gesture.
            self.drag = None;
            cx.release_pointer();
            return Ok(());
        }
        let next = match drag.follow(cx, event, g.limits)? {
            Some(frame) => self.placed(drag.part, frame)?,
            None => original,
        };
        if adopt(&mut self.placement, next) {
            cx.invalidate(Invalidation::Layout);
        }
        Ok(())
    }
}
impl Component for WindowFrame {
    fn check_description(&self) -> Result<(), RuntimeError> {
        // A bound title is checked when its update reads it.
        if !self.title.source().is_bound() && self.title.text().trim().is_empty() {
            return Err(RuntimeError::EmptyWindowTitle);
        }
        Ok(())
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The new title buttons were adopted by the reconciled children; point
        // them at the controller this mounted window keeps.
        *next.chrome.borrow_mut() = self.state.clone();
        self.chrome = next.chrome;
        // The frame does not draw the title, but its name follows it.
        let layout = self.title.reconcile(next.title)
            | adopt(&mut self.decorated, next.decorated)
            | adopt(&mut self.has_bar, next.has_bar)
            | adopt(&mut self.limits, next.limits)
            | adopt_source(&mut self.move_permission, next.move_permission)
            | adopt_source(&mut self.resize_permission, next.resize_permission);
        self.movable = self.move_permission.fixed().unwrap_or(self.movable);
        let committed = self.committed.unwrap_or(self.placement);
        self.report.reconcile(next.report, committed);
        invalidation(layout, adopt(&mut self.title_paint, next.title_paint))
    }
    fn workspace_state(&self) -> Result<Option<crate::ViewState>, crate::WorkspaceError> {
        let placement = self.state.current_placement()?;
        let minimized = self.state.status.get()? == WindowStatus::Minimized;
        let mut state = crate::ViewState::new("floating-window")?
            .with(
                "x",
                crate::WorkspaceValue::number(f64::from(placement.position.x()))?,
            )?
            .with(
                "y",
                crate::WorkspaceValue::number(f64::from(placement.position.y()))?,
            )?
            .with("minimized", crate::WorkspaceValue::flag(minimized))?;
        // A window that never left its described size has none of its own.
        if let Some(size) = placement.size {
            state = state
                .with(
                    "width",
                    crate::WorkspaceValue::number(f64::from(size.width()))?,
                )?
                .with(
                    "height",
                    crate::WorkspaceValue::number(f64::from(size.height()))?,
                )?;
        }
        Ok(Some(state))
    }
    fn restore_workspace_state(
        &mut self,
        state: &crate::ViewState,
    ) -> Result<Invalidation, crate::RestoreRejection> {
        use crate::RestoreRejection;
        state.expect_only(&["x", "y", "width", "height", "minimized"])?;
        if self.drag.is_some() {
            return Err(RestoreRejection::Busy);
        }
        // A closed window or removed component no longer exists; any other
        // refusal is the runtime's and keeps its cause.
        let refused = |error: RuntimeError| match error {
            RuntimeError::Unmounted => RestoreRejection::Unresolved("window".to_owned()),
            error => RestoreRejection::Runtime(error),
        };
        self.state.live().map_err(refused)?;
        let extent = |name: &str| -> Result<f32, RestoreRejection> {
            let number = state.number(name)?;
            let value = number as f32;
            if value.is_finite() && (!matches!(name, "width" | "height") || number >= 0.0) {
                Ok(value)
            } else {
                Err(RestoreRejection::OutOfRange(name.to_owned()))
            }
        };
        let position = Point::new(extent("x")?, extent("y")?)
            .map_err(|_| RestoreRejection::OutOfRange("x".to_owned()))?;
        let size = match (state.get("width"), state.get("height")) {
            (None, None) => None,
            (Some(_), Some(_)) => Some(
                Size::new(extent("width")?, extent("height")?)
                    .map_err(|_| RestoreRejection::OutOfRange("width".to_owned()))?,
            ),
            // Half a size is not a size.
            _ => return Err(RestoreRejection::Value("width".to_owned())),
        };
        let minimized = state.flag("minimized")?;
        let previous = self.state.current_placement().map_err(refused)?;
        self.state
            .place(WindowPlacement { position, size }, ChangeOrigin::Restore)
            .map_err(refused)?;
        let status = if minimized {
            self.state.minimize()
        } else {
            self.state.restore()
        };
        if let Err(error) = status {
            // Nothing is applied in part: the placement returns as well. The
            // status write's cause is the one reported.
            let _ = self.state.placement.set(Some(previous));
            return Err(refused(error));
        }
        Ok(Invalidation::Layout)
    }
    fn layout_position(&self) -> Point {
        self.placement.position
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn focusable(&self) -> bool {
        self.status != WindowStatus::Closed
    }
    fn child_visible(&self, key: &str) -> bool {
        self.status == WindowStatus::Open || key != "content"
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if self.title.source().is_bound() {
            // The frame names the window; its bar child draws the title.
            self.title
                .update_nonblank(cx, || RuntimeError::EmptyWindowTitle)?;
        } else if self.title.text().trim().is_empty() {
            return Err(RuntimeError::EmptyWindowTitle);
        }
        let status = cx.read(&self.state.status())?;
        let placement = cx
            .read(&self.state.placement)?
            .unwrap_or_else(|| self.state.initial.get());
        self.resizable = self.resize_permission.read(cx)?;
        self.movable = self.move_permission.read(cx)?;
        let other_status = adopt(&mut self.status, status);
        if other_status
            || self
                .drag
                .is_some_and(|(drag, original)| original != placement || !self.has(drag.part))
        {
            // A cancelled gesture restores its original placement below and
            // commits nothing.
            self.drag = None;
            cx.cancel_input();
        }
        self.report.set_notifier(|| cx.notifier());
        let origin = self.state.origin.take();
        match self.committed.replace(placement) {
            None => self.report.know(placement),
            Some(before) if before != placement => {
                self.report
                    .record(origin.unwrap_or(ChangeOrigin::Application));
            }
            Some(_) => {}
        }
        if self.drag.is_none() {
            self.placement = placement;
        }
        if status == WindowStatus::Closed {
            cx.request_unmount();
        }
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let Chrome {
            border,
            header,
            grip,
            actions,
        } = self.metrics(cx)?;
        let mut title_minimum: f32 = if self.has_bar { 48.0 } else { grip };
        if let Some(index) = child_index(cx, "title")? {
            title_minimum = title_minimum.max(cx.limits(index)?.minimum().width());
        }
        let gap = if self.has_bar {
            cx.metric(MetricRole::ItemGap)
        } else {
            0.0
        };
        let minimum = Size::new(
            self.limits
                .minimum()
                .width()
                .max(actions.width() + 2.0 * border + title_minimum + gap),
            if self.status == WindowStatus::Minimized {
                header + 2.0 * border
            } else {
                self.limits
                    .minimum()
                    .height()
                    .max(header + grip + 2.0 * border + 24.0)
            },
        )?;
        let maximum = if self.status == WindowStatus::Minimized {
            Constraints::new(self.limits.maximum().width(), Some(minimum.height()))?
        } else {
            self.limits.maximum()
        };
        Ok(SizeLimits::new(minimum, maximum)?)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let Chrome {
            border,
            header,
            grip,
            actions,
        } = self.metrics(cx)?;
        let limits = self.measure_limits(cx)?;
        if let Some(size) = self.placement.size {
            return Ok(limits.constrain(size));
        }
        let mut content = Size::ZERO;
        if let Some(index) = child_index(cx, "content")? {
            let (width, height) = (2.0 * border, header + grip + 2.0 * border);
            let within = |room: Option<f32>, chrome: f32| room.map(|room| (room - chrome).max(0.0));
            content = cx.measure(
                index,
                Constraints::new(
                    within(available.width(), width),
                    within(available.height(), height),
                )?,
            )?;
        }
        Ok(limits.constrain(Size::new(
            (content.width() + 2.0 * border).max(actions.width() + TITLE_WIDTH),
            content.height() + header + grip + 2.0 * border,
        )?))
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let Chrome {
            border,
            header,
            grip,
            actions,
        } = self.metrics(cx.measurement())?;
        let gap = if self.has_bar && actions.width() > 0.0 {
            cx.measurement().metric(MetricRole::ItemGap)
        } else {
            0.0
        };
        let title_width = (size.width() - 2.0 * border - actions.width() - gap).max(0.0);
        let title = rect(border, border, title_width, header)?;
        let resize = rect(
            (size.width() - grip - border).max(0.0),
            (size.height() - grip - border).max(0.0),
            grip,
            grip,
        )?;
        self.geometry.set(Some(Geometry {
            size,
            title,
            grip: resize,
            limits: self.measure_limits(cx.measurement())?,
        }));
        for i in 0..cx.len() {
            let area = match cx.measurement().key(i)? {
                "content" => rect(
                    border,
                    border + header,
                    (size.width() - 2.0 * border).max(0.0),
                    (size.height() - 2.0 * border - header - grip).max(0.0),
                )?,
                "title" => title,
                "actions" => rect(
                    size.width() - border - actions.width(),
                    border,
                    actions.width(),
                    header,
                )?,
                _ => return Err(LayoutError::InvalidChild.into()),
            };
            cx.place_clipped(i, area, area)?;
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some(g) = self.geometry.get() else {
            return Ok(());
        };
        if self.decorated {
            let bar = g.title.y() + g.title.height();
            frame::paint_frame(p, g.size, bar, self.title_paint.clone())?;
            if self.title_paint.is_none()
                && self.hover == Some(FramePart::Title)
                && let Some(overlay) = p.resolve_paint(
                    PaintRole::FloatingTitleHover,
                    Rect::new(0.0, 0.0, g.size.width(), bar)?,
                )
            {
                let border = p.metric(MetricRole::BorderWidth);
                let radius = p.metric(MetricRole::CornerRadius);
                let inner_radius = Length::new((radius - border).max(0.0))?;
                let mut hover_shape = Shape::RECTANGLE.with_corner(
                    crate::CornerPosition::TopLeft,
                    crate::Corner::round(inner_radius),
                );
                // Round the top-right corner only when the title bar reaches the
                // inner right edge (i.e. when no title-bar action buttons occupy it).
                if g.title.x() + g.title.width() >= g.size.width() - border - 0.5 {
                    hover_shape = hover_shape.with_corner(
                        crate::CornerPosition::TopRight,
                        crate::Corner::round(inner_radius),
                    );
                }
                p.fill_shape(g.title, hover_shape, overlay)?;
            }
        }
        if self.hover == Some(FramePart::Grip) {
            frame::paint_grip_hover(p, g.grip)?;
        }
        Ok(())
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some(g) = self.geometry.get() else {
            return Ok(());
        };
        if self.decorated {
            frame::paint_border(p, g.size, p.focus_within())?;
        }
        if self.allows(FramePart::Grip) {
            frame::paint_corner_triangle(p, g.grip)?;
        }
        Ok(())
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        let held = self.drag.map(|(drag, _)| drag.part);
        held.or_else(|| self.part_at(point)).map(FramePart::cursor)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if self
            .drag
            .is_some_and(|(drag, _)| !(self.has(drag.part) && self.may(drag.part)))
        {
            self.cancel(cx);
            return Ok(InputOutcome::Handled);
        }
        if let Some(rest) = rested(cx, event) {
            let part = rest.and_then(|point| self.part_at(point));
            set_hovered(cx, &mut self.hover, part);
        }
        match (event.kind(), self.drag) {
            (PointerKind::Press(PointerButton::Primary), None) if !event.is_outside() => {
                let local = cx.to_local(event.position());
                let part = local.and_then(|point| self.part_at(point));
                let Some(part) = part.filter(|part| self.may(*part)) else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.request_focus();
                let original = self.state.current_placement()?;
                self.drag = FrameDrag::begin(cx, event, part)?.map(|drag| (drag, original));
            }
            (PointerKind::Move, Some(_)) => self.motion(cx, event)?,
            (PointerKind::Release(PointerButton::Primary), Some(_)) => {
                self.motion(cx, event)?;
                if self.drag.take().is_some() {
                    cx.release_pointer();
                    self.state.place(self.placement, ChangeOrigin::User)?;
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            set_hovered(cx, &mut self.hover, None);
        }
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.drag.is_some() {
            if keyboard.control_key(event) == KeyCode::Escape
                && event.transition == KeyTransition::Pressed
            {
                self.cancel(cx);
                return Ok(InputOutcome::Handled);
            }
            return Ok(InputOutcome::Ignored);
        }
        // Only the frame itself takes these keys, not what it holds.
        let key = FrameKey::of(keyboard, event).filter(|_| cx.focused());
        let (Some(key), Some(g)) = (key, self.geometry.get()) else {
            return Ok(InputOutcome::Ignored);
        };
        // A key for what the user may not change is consumed all the same.
        if self.may(key.part)
            && let Some(frame) = key.lead(cx, g.limits)?
        {
            self.state.live()?;
            let placement = self.placed(key.part, frame)?;
            self.state.place(placement, ChangeOrigin::User)?;
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.cancel(cx);
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        match self.committed {
            Some(placement) => self.report.deliver(cx, placement),
            None => Ok(()),
        }
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties.insert(
            "title".into(),
            InspectValue::Text(self.title.text().to_owned()),
        );
        d.properties.insert(
            "window_status".into(),
            InspectValue::Text(format!("{:?}", self.status)),
        );
        d.properties
            .insert("decorated".into(), InspectValue::Bool(self.decorated));
        d.properties
            .insert("resizable".into(), InspectValue::Bool(self.resizable));
        d.properties
            .insert("movable".into(), InspectValue::Bool(self.movable));
        d.semantics = Some(
            Semantics::new(SemanticRole::Window)
                .name(self.title.text())
                .actions(self.movable.then_some(SemanticAction::Move))
                .actions(
                    self.allows(FramePart::Grip)
                        .then_some(SemanticAction::Resize),
                ),
        );
        d
    }
}

// A one-line title ends in an ellipsis instead of growing chrome when
// narrowed; the window's semantics keep the full title. Uses the same public
// text and local drawing contract as an external component.
struct WindowTitle {
    text: Caption,
    prepared: RefCell<Option<TextLayout>>,
    /// The shown text while the title is truncated.
    shown: RefCell<Option<String>>,
    size: Cell<Size>,
}
impl Component for WindowTitle {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.text
            .reconcile(next.text)
            .then_some(Invalidation::Layout)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // The frame reports a blank title; the bar keeps the last valid one.
        match self
            .text
            .update_nonblank(cx, || RuntimeError::EmptyWindowTitle)
        {
            Ok(_) | Err(RuntimeError::EmptyWindowTitle) => Ok(()),
            Err(error) => Err(error),
        }
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        let padding = 2.0 * cx.metric(MetricRole::ControlPaddingX);
        let line = a
            .width()
            .map_or(f32::MAX, |width| (width - padding).max(0.0));
        let fitted = cx.fitted_text(
            self.text.text(),
            line,
            TextStyle::Body,
            TextOverflow::Ellipsis,
        )?;
        *self.shown.borrow_mut() = fitted.shown().map(str::to_owned);
        let layout = fitted.into_layout();
        let size = layout.size();
        *self.prepared.borrow_mut() = Some(layout);
        Ok(Size::new(
            (size.width() + padding).min(a.width().unwrap_or(f32::MAX)),
            crate::ControlBox::new(cx, crate::ControlBoxKind::Framed).height(size.height()),
        )?)
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.size.set(size);
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        if let Some(text) = self.prepared.borrow().as_ref() {
            let (size, lead) = (self.size.get(), p.metric(MetricRole::ControlPaddingX));
            let room = Rect::new(lead, 0.0, (size.width() - lead).max(0.0), size.height())?;
            let color = p.color(ColorRole::OnSurfaceContainer);
            paint_line(p, text, room, LineAlign::Left, color)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "text".into(),
            InspectValue::Text(self.text.text().to_owned()),
        );
        report_fit(self.shown.borrow().as_deref(), &mut details);
        details
    }
}

/// A title-bar button in its tooltip, which shows the button's name: both
/// follow the string table's text when the label is the library's.
fn named_tooltip(button: Button, label: TextSource) -> Tooltip {
    Tooltip::new(Element::new("button", button), label)
}
