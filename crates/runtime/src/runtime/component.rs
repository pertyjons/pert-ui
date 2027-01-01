//! The component contract and what a parent reads about its children.

use super::{
    context::{EventContext, UpdateContext},
    error::RuntimeError,
    node::WidgetId,
};
use std::rc::Rc;

/// Work a component must refresh. Layout invalidation also requires paint.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum Invalidation {
    /// Only presentation data changed; geometry can be reused.
    Paint,
    /// Measurements/placement and presentation may have changed.
    Layout,
}

/// A retained, general component evaluated only for pending work.
///
/// This is the backend-independent lifecycle and layout contract. Store
/// retained presentation data in the component. In `update`, read all current
/// dependencies through the context on every evaluation, including paint-only
/// passes; previous subscriptions are replaced. No state writes are permitted
/// during evaluation. Errors preserve dirtiness for a later retry.
/// Callbacks run on the runtime's owning thread. None is safe for time-critical producers.
///
/// A component is `'static`, as [`Any`](std::any::Any) requires: it owns its
/// data or shares it through an `Rc`, and never borrows from a local or from
/// the code that builds it. The same holds for the rows and services it hands
/// to the runtime; [`Self::content_rows`] shows the pattern.
///
/// # Hooks by concern
///
/// Only [`update`](Self::update) is required; every other hook has a
/// default. A typical widget implements `update`, [`measure`](Self::measure)
/// and [`paint`](Self::paint) first. An interactive one adds
/// [`focusable`](Self::focusable), [`pointer_input`](Self::pointer_input) or
/// [`keyboard_event`](Self::keyboard_event) and [`cancel_input`](Self::cancel_input),
/// and one that tools should understand adds [`inspect`](Self::inspect). The
/// table groups the hooks by concern; their declaration order below is
/// unchanged.
///
/// | Concern | Hooks |
/// |---|---|
/// | Lifecycle | [`update`](Self::update), [`reconcile`](Self::reconcile), [`check_description`](Self::check_description), [`mounted`](Self::mounted), [`visibility_changed`](Self::visibility_changed), [`unmounted`](Self::unmounted), [`take_children`](Self::take_children), [`retain_initial_children`](Self::retain_initial_children) |
/// | Pointer and keys | [`pointer_input`](Self::pointer_input), [`keyboard_event`](Self::keyboard_event), [`key_input`](Self::key_input), [`receives_unfocused_keys`](Self::receives_unfocused_keys), [`hover_changed`](Self::hover_changed), [`cursor`](Self::cursor), [`hit_test`](Self::hit_test), [`hit_test_foreground`](Self::hit_test_foreground), [`command_target`](Self::command_target), [`timer_elapsed`](Self::timer_elapsed), [`cancel_input`](Self::cancel_input), [`input_reset`](Self::input_reset) |
/// | Focus | [`focusable`](Self::focusable), [`tab_stop`](Self::tab_stop), [`descendant_tab_stops`](Self::descendant_tab_stops), [`tab_navigation`](Self::tab_navigation), [`focus_siblings_on_removal`](Self::focus_siblings_on_removal), [`focus_gained`](Self::focus_gained), [`focus_lost`](Self::focus_lost), [`focus_within_changed`](Self::focus_within_changed) |
/// | Text editing | [`text_key_event`](Self::text_key_event), [`text_input`](Self::text_input), [`text_preedit`](Self::text_preedit), [`text_input_state`](Self::text_input_state), [`text_command`](Self::text_command) |
/// | Tools | [`set_number`](Self::set_number) |
/// | Drag and drop | [`drag_event`](Self::drag_event), [`drag_finished`](Self::drag_finished) |
/// | Layout | [`measure`](Self::measure), [`arrange`](Self::arrange), [`size_limits`](Self::size_limits), [`measure_limits`](Self::measure_limits), [`fills_row_height`](Self::fills_row_height), [`layout_position`](Self::layout_position), [`clips_children`](Self::clips_children), [`child_transform`](Self::child_transform) |
/// | Children and surfaces | [`child_visible`](Self::child_visible), [`child_surface`](Self::child_surface), [`dismiss_surface`](Self::dismiss_surface), [`modal_backdrop`](Self::modal_backdrop), [`stacks_children`](Self::stacks_children), [`child_stacking_priority`](Self::child_stacking_priority), [`accepts_hidden_redock`](Self::accepts_hidden_redock), [`child_redocked`](Self::child_redocked), [`can_reveal`](Self::can_reveal), [`reveal`](Self::reveal), [`reveal_child`](Self::reveal_child) |
/// | Painting | [`paint`](Self::paint), [`paint_foreground`](Self::paint_foreground) |
/// | Notifications | [`deliver_notifications`](Self::deliver_notifications) |
/// | Inspection and search | [`inspect`](Self::inspect), [`conceals_input`](Self::conceals_input), [`content_rows`](Self::content_rows), [`try_content_rows`](Self::try_content_rows) |
/// | Workspace | [`workspace_state`](Self::workspace_state), [`workspace_state_with_children`](Self::workspace_state_with_children), [`restore_workspace_state`](Self::restore_workspace_state), [`restore_workspace_state_with_children`](Self::restore_workspace_state_with_children) |
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a pert-ui component",
    label = "`{Self}` does not implement `Component`",
    note = "a component type implements `Component`, where only `update` is required, and owns its data (`'static`)",
    note = "if this value is an `Element`, from `.key(..)` or `Element::new`, it is already described: pass it as a child instead of describing it again"
)]
pub trait Component: std::any::Any {
    /// Applies a new same-key, same-type description to this mounted component.
    ///
    /// Called after new descendants have mounted successfully, before the next
    /// update/layout pass. Children have already been extracted from `next`.
    /// Copy configuration, bindings and callbacks from `next`, retaining local
    /// interaction state, drafts and caches that are still valid. Return the
    /// narrowest invalidation needed, or `None` when nothing changed.
    ///
    /// The default retains constructor values, for components configured solely
    /// through bindings. Components with replaceable description properties must
    /// override this method. No application writes, I/O or panics are permitted;
    /// this is an infallible property application, not an event callback. Changing
    /// an edit target requires explicitly cancelling the old edit before rebinding.
    /// Identity, focus and pointer capture are preserved by the runtime.
    ///
    /// Because this method cannot fail, it applies the new description without
    /// validating it. Validate bindings in [`Self::update`] as on the first
    /// update: an invalid replacement, such as a signal from another runtime,
    /// then fails that update, the error is returned from the flush, and the
    /// component stays dirty and keeps its previous presentation, so every
    /// later flush retries until a valid description replaces it. Check an
    /// implementation with [`crate::check_redescription`], which compares a
    /// re-described component with a fresh mount of the same description.
    fn reconcile(&mut self, _next: Self) -> Option<Invalidation>
    where
        Self: Sized,
    {
        None
    }

    /// Checks this description before the runtime mounts it or applies it to
    /// a mounted component. The default accepts every description.
    ///
    /// [`Runtime::mount_tree`](crate::Runtime::mount_tree) and [`Runtime::reconcile_children`](crate::Runtime::reconcile_children), and the
    /// children a component requests through
    /// [`UpdateContext::request_children`], call it on every described
    /// component, recursively, after validating keys and before anything
    /// mounts, unmounts or is reconciled: an error here rejects the whole call
    /// and leaves the tree unchanged. Use it for errors a description can see
    /// on its own, such as invalid or duplicate keys among the children it
    /// builds, so that an invalid description cannot remove mounted children
    /// it fails to describe. It has no runtime access; bindings are checked in
    /// [`Self::update`], as [`Self::reconcile`] describes. It must be cheap,
    /// deterministic and free of side effects, and must not panic.
    ///
    /// # Errors
    /// Returns the error the call that mounts or reconciles this description
    /// reports, conventionally [`LayoutError::InvalidChild`](crate::LayoutError::InvalidChild).
    fn check_description(&self) -> Result<(), RuntimeError> {
        Ok(())
    }

    /// Declares a content command target independent of focusability or registered
    /// shortcuts. Pointer/focus interaction selects the nearest such presentation
    /// ancestor. Toolbar/menu components keep the default false to preserve it.
    fn command_target(&self) -> bool {
        false
    }

    /// A virtualized collection's row count and scrolling-axis extents, for
    /// development validation of
    /// [`ValidationCode::UnboundedCollection`](crate::ValidationCode::UnboundedCollection).
    ///
    /// The default returns `None`. Virtualized collection components override
    /// this so development validation can detect an unbounded viewport.
    fn collection_extent(&self) -> Option<crate::CollectionExtent> {
        None
    }

    /// Optional editing phase before capture bindings and ordinary bubbling.
    /// Custom editors return InsertText for printable insertion, Handled for
    /// editing chords (including disabled local undo), and Ignored to continue
    /// from their parent without dispatching the editing action twice.
    ///
    /// The phase starts at the focused component and passes on to the parent
    /// of each editor that returns Ignored, so a control that owns an embedded
    /// editor, such as a row with a `DraftEditor`, answers
    /// the keys that editor leaves to it (Enter, Escape, stepping keys) before
    /// capture-scope commands and held-input registrations see them. The first
    /// component that returns NotAnEditor, the default, ends the phase, and
    /// ordinary bubbling starts at it. [`Runtime::command_key_input`](crate::Runtime::command_key_input), the
    /// native path, runs this phase; the headless [`Runtime::key_input`](crate::Runtime::key_input) runs
    /// it only for a fresh Escape while an interactive surface is open, so an
    /// editor answers Escape before the surface closes on both paths.
    ///
    /// # Errors
    /// An implementation returns an error when handling the key fails, such as a rejected
    /// binding write or edit commit. The error propagates from [`Runtime::key_input`](crate::Runtime::key_input) and
    /// the key reaches no other handler. The default never fails.
    fn text_key_event(
        &mut self,
        _cx: &mut EventContext,
        _input: crate::CommandKeyInput,
        _transition: crate::KeyTransition,
        _keyboard: &crate::KeyboardState,
    ) -> Result<crate::TextKeyOutcome, RuntimeError> {
        Ok(crate::TextKeyOutcome::NotAnEditor)
    }

    /// Performs a text command on this component's own text: a clipboard or
    /// selection action on its selection and caret, or beginning an edit.
    ///
    /// The runtime calls this for a [`TextCommand`](crate::TextCommand) queued with
    /// [`EventContext::request_text_command`], during the event phase of the flush
    /// that reaches it, so an implementation may write bindings and commit edits
    /// exactly as it does for ordinary key input, and synchronously for
    /// [`Runtime::text_command`](crate::Runtime::text_command). Default reports `NotAnEditor`.
    ///
    /// An implementation reads and writes the clipboard through the context, keeps
    /// a failed clipboard operation from destroying text, and reports `Unavailable`
    /// rather than failing when the command does not apply to its current state.
    /// Only [`TextCommand::BeginEdit`](crate::TextCommand::BeginEdit) moves
    /// focus: an editor with a resting state answers it as its own editing key
    /// does, requesting focus for its editing part with
    /// [`EventContext::request_focus`] or
    /// [`EventContext::request_focus_for`], and reports `Handled` only when it
    /// began editing. The other commands never request focus.
    ///
    /// # Errors
    /// An implementation returns an error for a failed binding write or edit commit, not
    /// for a command that does not apply (that is `Unavailable`). The error propagates from
    /// [`Runtime::flush`](crate::Runtime::flush). The default never fails.
    fn text_command(
        &mut self,
        _cx: &mut EventContext,
        _command: crate::TextCommand,
    ) -> Result<crate::TextCommandOutcome, RuntimeError> {
        Ok(crate::TextCommandOutcome::NotAnEditor)
    }

    /// Replaces this component's number, as one complete edit that begins,
    /// previews and commits before it returns. For tools and assistive hosts,
    /// which name a value rather than a gesture:
    /// [`Runtime::set_number`](crate::Runtime::set_number) calls it, with a
    /// finite number. Default reports `NotOffered`.
    ///
    /// Implement it where inspection reports a
    /// [`SemanticValue::Number`](crate::SemanticValue::Number) with
    /// [`SemanticAction::SetValue`](crate::SemanticAction::SetValue), in the unit
    /// of that value. Refuse a number outside its bounds instead of moving it
    /// there, and before it is rounded. Leave a gesture or a draft in progress as
    /// it is and report `Unavailable`, also when the preview of a gesture happens
    /// to be the number. Start no edit for a number that is the value already.
    ///
    /// # Errors
    /// An implementation returns an error for a failed binding write or edit
    /// commit, not for a number it refuses. The default never fails.
    fn set_number(
        &mut self,
        _cx: &mut EventContext,
        _number: f64,
    ) -> Result<crate::SetNumberOutcome, RuntimeError> {
        Ok(crate::SetNumberOutcome::NotOffered)
    }

    /// Whether an accepted native close or explicit redock may return this
    /// detached child while this owner or its window is hidden. Defaults to
    /// false, keeping the window available until its owner is shown.
    ///
    /// Answer from local state without side effects. Admission can be checked
    /// again after input cleanup. Opt in only for children that can return
    /// without revealing a view or requesting focus. [`Self::child_redocked`]
    /// must then account for the return even while hidden. The runtime skips
    /// focus restoration and retains layout work until the owner is shown.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::host::HostIntegration;
    /// use pert_ui::{Component, Element, NativeWindowOptions, PresentationStatus,
    ///     Runtime, RuntimeError, UpdateContext, WidgetId};
    /// struct Panel;
    /// impl Component for Panel {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    /// }
    /// struct PanelHost;
    /// impl Component for PanelHost {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn accepts_hidden_redock(&self, _: &WidgetId) -> bool { true }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let owner = ui.mount_tree(Element::new("host", PanelHost)
    ///     .children([Element::new("panel", Panel)]))?;
    /// let panel = ui.children(&owner)?[0].clone();
    /// let prepared = ui.prepare_detach(&panel, NativeWindowOptions::new("Tools")?)?;
    /// let window = ui.commit_detach(prepared)?;
    /// ui.set_visible(&owner, false)?;
    /// ui.select_window(&window)?;
    /// assert_eq!(ui.close_detached_window()?, PresentationStatus::Closed);
    /// assert_eq!(ui.window_of(&panel)?, ui.primary_window());
    /// assert_eq!(ui.focus(&panel), Err(RuntimeError::Hidden));
    /// ui.set_visible(&owner, true)?;
    /// ui.focus(&panel)?;
    /// # Ok::<(), RuntimeError>(())
    /// ```
    fn accepts_hidden_redock(&self, _child: &WidgetId) -> bool {
        false
    }

    /// A retained child returned from a native window. Containers may select the
    /// child by its stable identity. Default does nothing. Called on the UI thread.
    /// The callback must not fail after moving presentation; update local state only.
    fn child_redocked(&mut self, _cx: &mut EventContext, _child: &WidgetId) {}

    /// Enables independent back-to-front ordering of immediate children. Default
    /// is false. Pointer presses and explicit/keyboard focus raise the containing
    /// child within equal [`Self::child_stacking_priority`] values before dispatch,
    /// including presses consumed by descendants. Logical
    /// child order and identities remain unchanged. Children intentionally overlap;
    /// the parent must provide geometry and clipping through ordinary layout.
    /// Promoted menus/dialogs retain their existing surface ordering and modality.
    /// Request layout when this flag changes to refresh stationary hover and drag targets.
    fn stacks_children(&self) -> bool {
        false
    }

    /// Relative presentation priority of one immediate child of a stacking parent.
    ///
    /// Default is zero for every child. When [`Self::stacks_children`] is true,
    /// larger priorities draw and hit-test above smaller priorities. Focus and
    /// pointer raising change order only among equal-priority children; their
    /// initial order follows logical child order. This changes neither layout,
    /// logical navigation nor retained identity. Promoted surfaces keep their
    /// separate surface order. Nonstacking parents ignore priorities.
    ///
    /// `key` is the immediate child's stable sibling key. This bounded UI-thread
    /// query must be read-only and use retained state prepared during update;
    /// request layout when priorities change, even with unchanged geometry, so
    /// stationary hover and drag targets refresh. Use [`Invalidation::Layout`] or
    /// [`UpdateContext::request_layout`]. Do not write signals or
    /// mutate retained state during the query. Stacking traversal allocates a
    /// child-order buffer and stably sorts it; priority queries may run repeatedly
    /// during sorting, so keep them cheap. Nonstacking parents avoid this work.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// use std::time::Duration;
    /// struct Pane;
    /// impl Component for Pane {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn focusable(&self) -> bool { true }
    /// }
    /// struct Layers(Vec<Element>);
    /// impl Component for Layers {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         std::mem::take(&mut self.0)
    ///     }
    ///     fn stacks_children(&self) -> bool { true }
    ///     fn child_stacking_priority(&self, key: &str) -> i32 {
    ///         if key == "tool" { 1 } else { 0 }
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, space: Constraints)
    ///         -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(space.width().unwrap_or(200.0), space.height().unwrap_or(100.0))?)
    ///     }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size)
    ///         -> Result<(), RuntimeError> {
    ///         for index in 0..cx.len() { cx.place(index, Rect::from_size(size))?; }
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    /// let root = ui.mount_tree(Element::new("layers", Layers(vec![
    ///     Element::new("tool", Pane),
    ///     Element::new("center", Pane),
    /// ])))?;
    /// ui.flush(Duration::ZERO)?;
    /// let tool = ui.find_descendant(&root, "tool")?.unwrap();
    /// let center = ui.find_descendant(&root, "center")?.unwrap();
    /// ui.focus(&center)?;
    /// ui.pointer_input(PointerEvent::new(Point::new(5.0, 5.0)?,
    ///     PointerKind::Press(PointerButton::Primary)))?;
    /// assert_eq!(ui.focused(), Some(tool));
    /// # Ok::<(), RuntimeError>(())
    /// ```
    fn child_stacking_priority(&self, _key: &str) -> i32 {
        0
    }

    /// Preferred parent-local logical origin for freely positioned containers.
    /// Ordinary flow containers ignore it. Default is zero. Change retained
    /// position in input/update and invalidate layout; never write during measure.
    fn layout_position(&self) -> crate::Point {
        crate::Point::default()
    }

    /// How this container presents its children: one uniform scale and one offset.
    ///
    /// Default is the identity. Children are measured, arranged and painted in
    /// content space and never learn that they are scaled, except that text and
    /// shape coverage is prepared at the displayed size so it stays sharp. A
    /// child's local point `p`, placed at `child_origin` by [`Self::arrange`],
    /// appears at `offset + scale * (child_origin + p)` in this component's local
    /// space. Transforms nest by multiplication. Clipping, hit testing and culling
    /// keep working on rectangles, and pointer positions reach children through
    /// [`EventContext::to_local`] as usual.
    ///
    /// Return retained state, and invalidate layout when it changes:
    /// `cx.invalidate(Invalidation::Layout)` from an event. A changed **offset**
    /// moves retained drawing, so a pan costs what scrolling costs. A changed
    /// **scale** additionally invalidates the layout of every component under
    /// this one, because text is prepared for the scale it is shown at. During a
    /// continuous zoom, when the scale changes again at a later time within
    /// 150 ms, the runtime instead stretches the drawing prepared at the earlier
    /// scale and prepares the components once the scale has rested that long,
    /// so each step of the gesture costs about what a pan costs. Both are
    /// ordinary layout invalidations of this container, so its ancestors are
    /// arranged again as for any other; nothing outside it is updated.
    ///
    /// Surfaces a descendant opens (popovers, menus, tooltips, dialogs, drag
    /// previews) are not scaled: they are placed against the anchor's displayed
    /// rectangle at the window's own scale. `docs/rendering-platform.md` has the contract.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// struct Leaf;
    /// impl Component for Leaf {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct Magnifier(ViewTransform, Vec<Element>);
    /// impl Component for Magnifier {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn take_children(&mut self) -> Vec<Element> { std::mem::take(&mut self.1) }
    ///     fn child_transform(&self) -> ViewTransform { self.0 }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    /// let view = ViewTransform::new(ViewScale::new(2.0)?, Point::new(10.0, 0.0)?);
    /// let content = vec![Element::new("leaf", Leaf)];
    /// let root = ui.mount_tree(Element::new("magnifier", Magnifier(view, content)))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let leaf = ui.children(&root)?[0].clone();
    /// let shown = ui.bounds(&leaf)?.expect("laid out");
    /// // The default arrangement fills the 200 × 100 allocation; shown at 200%
    /// // from an offset of ten pixels.
    /// assert_eq!(shown.values(), [10.0, 0.0, 400.0, 200.0]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn child_transform(&self) -> crate::ViewTransform {
        crate::ViewTransform::IDENTITY
    }

    /// Promotes an immediate child to an anchored window presentation layer.
    /// Default is ordinary layout. The parent allocation is the anchor (for
    /// tooltip help, the part given with
    /// [`ArrangeContext::set_help_anchor`](crate::ArrangeContext::set_help_anchor)
    /// when the arrangement gave one); runtime
    /// flips/constrains the child's preferred placement to the window and escapes
    /// ancestor clips while retaining logical ownership. Child visibility controls
    /// admission. Modal kinds allocate the full window/owner scope; context menus
    /// and submenus use the child's local placement and notifications use the
    /// window's bottom right. Tooltip help goes on a compass side of the anchor
    /// and is clipped to the room it is given, as [`crate::SurfaceKind::Tooltip`]
    /// describes. Implementations provide scroll access for oversized
    /// interactive content and never promote interactive tooltip descendants.
    /// Changing a visible child's kind runs admission again, including conflict,
    /// cancellation and focus policy, while retaining its original opener until
    /// the surface closes. Failed admission preserves current modal blocking
    /// until the actual admission can be retried.
    fn child_surface(&self, _key: &str) -> Option<crate::SurfaceKind> {
        None
    }
    /// Closes this owner's surface in response to shared routing/lifecycle rules.
    /// Must hide its surface child on the next update and release local actions,
    /// except modal owners may ignore Escape when explicit response is required
    /// and ignore outside press, focus leaving and native focus loss. Ownership
    /// removal/hiding and admission failure must always terminate modal sessions.
    /// Do not activate application commands here.
    ///
    /// # Errors
    /// An implementation returns an error when releasing its local state fails. It
    /// propagates from the input call that dismissed the surface, or from the next
    /// [`Runtime::flush`](crate::Runtime::flush) when an infallible teardown or focus-loss operation dismissed it.
    /// The default never fails.
    fn dismiss_surface(
        &mut self,
        _cx: &mut EventContext,
        _reason: crate::SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        Ok(())
    }

    /// Returns a cursor for a point in local logical coordinates, or `None` to
    /// defer to ancestors. Called read-only on the UI thread after layout; no
    /// writes or I/O are allowed. Captured components may return a resize cursor
    /// outside their bounds until the gesture ends. Default defers.
    fn cursor(&self, _point: crate::Point) -> Option<crate::CursorIcon> {
        None
    }

    /// Whether automatic keyboard traversal and pointer presses may focus this component.
    /// Default is false; explicit low-level `Runtime::focus` remains available.
    ///
    /// When the focused component becomes non-focusable (having been focusable when
    /// it received focus; explicit [`Runtime::focus`](crate::Runtime::focus) on a non-focusable component is
    /// left alone), or is hidden or removed, focus moves at the end of the flush to
    /// its nearest presentation ancestor that is shown and focusable, and otherwise
    /// to the window's first focusable component. A focus request made in the same
    /// flush takes precedence. A pointer press directly on a non-focusable
    /// component whose subtree already holds focus leaves focus where it is.
    ///
    /// Focus already inside an admitted interactive surface (a popover,
    /// context menu, submenu or modal dialog, as [`Self::child_surface`]
    /// declares it), the surface's root included, also stays where it is when
    /// a press finds no focusable component between its target and that root:
    /// a press on a non-focusable row of a popup whose search field holds
    /// focus keeps the focus and the popup, and a press inside a dialog
    /// neither moves focus out of it nor is refused for an ancestor the dialog
    /// blocks. A focusable component
    /// inside the surface still takes the focus. Focus outside the surface,
    /// such as on the opener of a popup with nothing focusable inside, goes to
    /// the nearest focusable ancestor as before, even when that moves it out
    /// of the surface and closes it.
    fn focusable(&self) -> bool {
        false
    }
    /// Whether keyboard traversal ([`Runtime::focus_next`](crate::Runtime::focus_next), Tab and Shift+Tab)
    /// stops at this component.
    ///
    /// Default is [`Self::focusable`]. A focusable component whose focus moves
    /// by other keys, such as menu-bar titles that arrow keys move between
    /// while menu mode is on, returns false: Tab then leaves it for the next
    /// tab stop after it in navigation order, while pointer presses, explicit
    /// focus and the component's own focus requests still reach it.
    fn tab_stop(&self) -> bool {
        self.focusable()
    }
    /// Whether this component's descendants take part in keyboard traversal
    /// ([`Runtime::focus_next`](crate::Runtime::focus_next), Tab and Shift+Tab).
    ///
    /// Default true. With false, traversal skips every descendant in this
    /// component's presentation subtree, at any depth, while the component
    /// itself stays a stop when [`Self::tab_stop`] holds. A surface (a popup,
    /// menu or dialog) starts a traversal scope of its own, as does a detached
    /// native window's root, so a dialog opened from inside this component
    /// keeps its stops. Pointer presses, explicit focus and the descendants'
    /// own focus requests still reach them, and focus restoration after hiding
    /// or removal is unaffected. Traversal from a focused descendant continues
    /// from its place in navigation order, which visits this component's
    /// ordinary descendants right after it: Tab moves past them and Shift+Tab
    /// reaches this component or the stop before it. A collection that keeps
    /// its items' content out of traversal, as
    /// `VirtualList::item_tab_stops`
    /// does, provides another keyboard route to that content.
    fn descendant_tab_stops(&self) -> bool {
        true
    }
    /// Offered an unmodified Tab ([`FocusDirection::Forward`](crate::FocusDirection::Forward))
    /// or Shift+Tab ([`FocusDirection::Backward`](crate::FocusDirection::Backward))
    /// press or repeat that has reached default keyboard traversal, before the
    /// runtime moves focus. Return [`InputOutcome::Handled`](crate::InputOutcome::Handled) to claim it: traversal
    /// does not run, and the component moves focus itself if it wants to, for
    /// example to the next cell of a table it is editing. Default `Ignored`.
    ///
    /// The offer goes to the focused component and then to each ancestor
    /// ordinary bubbling reaches, innermost first, stopping at an ancestor a
    /// modal surface does not admit. Keys owned before traversal keep their
    /// owner: on [`Runtime::command_key_input`](crate::Runtime::command_key_input), the native path, a key held
    /// by an earlier press or a command, the editing phase
    /// ([`Self::text_key_event`]), capture bindings and held-input
    /// registrations all come first; [`Runtime::key_input`](crate::Runtime::key_input) offers the key
    /// where it would traverse. Claiming does not take the key's release,
    /// which is dispatched as before to the component focused when it
    /// arrives. `transition` is [`KeyTransition::Pressed`](crate::KeyTransition::Pressed)
    /// for a press and [`KeyTransition::Repeated`](crate::KeyTransition::Repeated)
    /// for an operating-system repeat; a release is never offered.
    ///
    /// # Errors
    /// An implementation returns an error when handling the key fails. It
    /// propagates from the key entry point, the key reaches no other handler,
    /// nothing traverses and the components offered the key are cleaned up
    /// as after a failed [`Self::keyboard_event`]. Effects the implementation
    /// committed before failing, such as a signal write, are not undone;
    /// whether a request it queued, such as a focus request, survives follows
    /// the entry point's failure cleanup, as for `keyboard_event`: the native
    /// path cancels pending focus requests. The default never fails.
    fn tab_navigation(
        &mut self,
        _cx: &mut EventContext,
        _direction: crate::FocusDirection,
        _transition: crate::KeyTransition,
    ) -> Result<crate::InputOutcome, RuntimeError> {
        Ok(crate::InputOutcome::Ignored)
    }
    /// Whether focus passes to a sibling of the same type when this component is
    /// removed while it holds focus.
    ///
    /// Default is false: a removed focused component hands focus to its nearest
    /// shown, focusable presentation ancestor, as [`Self::focusable`] describes.
    /// With true, when the parent's new description no longer lists this
    /// component, focus first goes to the nearest following sibling of the same
    /// component type in the previous child order that survives the description
    /// and can take focus, then to the nearest such preceding sibling, and only
    /// then to the ancestors. Siblings removed by the same description are
    /// skipped. Removal through [`Runtime::unmount`](crate::Runtime::unmount) or
    /// [`UpdateContext::request_unmount`] keeps the default fallback. A focus
    /// request made in the same flush still takes precedence.
    ///
    /// Removable items in a row, such as `Chip`, use this so that removing the
    /// focused item from the keyboard leaves focus on its neighbor and a
    /// repeated Delete continues along the row.
    fn focus_siblings_on_removal(&self) -> bool {
        false
    }
    /// Whether this component receives keys while nothing in its window has focus.
    ///
    /// Default is false. Keys normally reach only the focused component and bubble
    /// from it through its ancestors. With no focus, [`Runtime::key_input`](crate::Runtime::key_input) and
    /// ordinary bubbling in [`Runtime::command_key_input`](crate::Runtime::command_key_input) offer a key other
    /// than Tab to the first visible component, in tree order, that
    /// returns true and is not blocked by a modal surface; the key then bubbles
    /// from there as usual. A component that returns true must ignore keys it does
    /// not own, because it cannot rely on having been focused. `MenuBar` uses this
    /// so F10 works before anything has been focused.
    ///
    /// The command path discovers opt-ins at layout and checks them again
    /// before dispatch. Request [`Invalidation::Layout`] when opting in
    /// dynamically. This query must be read-only and inexpensive.
    fn receives_unfocused_keys(&self) -> bool {
        false
    }
    /// Whether this component holds secret input, such as a password, that
    /// diagnostics must not record.
    ///
    /// Default is false. While it returns true, event history records no
    /// [`EventKind::KeyInput`](crate::EventKind::KeyInput) for a key delivered
    /// to this component, including the same key bubbling through its
    /// ancestors, so the physical keys typed into it cannot be read back.
    /// Committed text is never retained in history anyway; its byte count
    /// still is. A component that returns true should also report
    /// [`Semantics::protected`](crate::Semantics::protected) and keep its
    /// content out of [`Component::inspect`]. `TextField::concealed` uses it.
    fn conceals_input(&self) -> bool {
        false
    }
    /// Handles a pointer event, bubbling ignored events through logical ancestors.
    /// Captured events keep their owner even outside its clipped bounds.
    ///
    /// A move can arrive more than once at one position: after every layout or
    /// stacking change, or the end of a pointer capture, the runtime repeats the last position
    /// ([`PointerEvent::is_refresh`](crate::PointerEvent::is_refresh)), so that
    /// geometry that changed under a stationary pointer is followed. A handler
    /// must therefore converge: invalidate only when the state it derives from
    /// the event changed. Here a board moves its item by the drag's offset and
    /// requests layout only for a new offset; requesting it on every move would
    /// make each layout produce the next move until the flush fails with
    /// [`RuntimeError::UpdateLimit`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*, testing::Driver};
    /// use std::time::Duration;
    /// struct Item;
    /// impl Component for Item {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct Board { item: Vec<Element>, at: (f32, f32), drag: Option<(Point, (f32, f32))> }
    /// impl Component for Board {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn take_children(&mut self) -> Vec<Element> { std::mem::take(&mut self.item) }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
    ///         cx.place(0, Rect::new(self.at.0, self.at.1, 40.0, 20.0)?)
    ///     }
    ///     fn pointer_input(&mut self, cx: &mut EventContext, event: PointerEvent)
    ///         -> Result<InputOutcome, RuntimeError> {
    ///         let Some(local) = cx.to_local(event.position()) else {
    ///             return Ok(InputOutcome::Ignored);
    ///         };
    ///         match event.kind() {
    ///             PointerKind::Press(PointerButton::Primary) => {
    ///                 cx.capture_pointer()?;
    ///                 self.drag = Some((local, self.at));
    ///             }
    ///             PointerKind::Move => {
    ///                 let Some((start, from)) = self.drag else { return Ok(InputOutcome::Ignored) };
    ///                 let at = (from.0 + local.x() - start.x(), from.1 + local.y() - start.y());
    ///                 // A repeated position derives the same offset: nothing to do.
    ///                 if at != self.at {
    ///                     self.at = at;
    ///                     cx.invalidate(Invalidation::Layout);
    ///                 }
    ///             }
    ///             PointerKind::Release(PointerButton::Primary) => {
    ///                 self.drag = None;
    ///                 cx.release_pointer();
    ///             }
    ///             _ => return Ok(InputOutcome::Ignored),
    ///         }
    ///         Ok(InputOutcome::Handled)
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    /// let item = vec![Element::new("item", Item)];
    /// let board = ui.mount_tree(Element::new("board", Board { item, at: (0.0, 0.0), drag: None }))?;
    /// ui.flush(Duration::ZERO)?;
    /// // Each step settles: the repeated move changes nothing.
    /// Driver::new(&mut ui).drag(Point::new(10.0, 10.0)?, Point::new(60.0, 30.0)?)?;
    /// let moved = ui.find_descendant(&board, "item")?.expect("the item");
    /// assert_eq!(ui.bounds(&moved)?.map(|b| (b.x(), b.y())), Some((50.0, 20.0)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// An implementation returns an error when handling the event fails. It propagates from
    /// [`Runtime::pointer_input`](crate::Runtime::pointer_input); a component that held the pointer capture or a gesture
    /// then loses its input context through [`Self::cancel_input`]. The default never
    /// fails.
    fn pointer_input(
        &mut self,
        _: &mut EventContext,
        _: crate::PointerEvent,
    ) -> Result<crate::InputOutcome, RuntimeError> {
        Ok(crate::InputOutcome::Ignored)
    }
    /// Handles keyboard input with explicit propagation.
    ///
    /// Keys reach the focused component first and bubble through its ancestors
    /// until one returns `Handled`; a key nobody handles goes on to View, Window
    /// and Application commands. Return `Handled` only for a key this component
    /// acted on, and `Ignored` for the rest, so Escape, shortcuts and traversal
    /// keep working around it.
    ///
    /// The default calls [`Self::key_input`] and returns `Ignored`, so a
    /// component that only observes keys never swallows them. A component that
    /// consumes keys overrides this method and returns `Handled` for them.
    /// Use [`KeyboardState::control_key`](crate::KeyboardState::control_key)
    /// to interpret named actions such as Enter or navigation from the numpad;
    /// keep [`KeyEvent::code`](crate::KeyEvent::code) for gesture ownership and
    /// matching releases so simultaneous copies remain distinct.
    ///
    /// The runtime does not repaint for a key event: invalidate through the
    /// context when the key changes presentation.
    ///
    /// # Errors
    /// An implementation returns an error when handling the key fails; it propagates from
    /// [`Runtime::key_input`](crate::Runtime::key_input) and the key stops bubbling. The default forwards the error of
    /// [`Self::key_input`].
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: crate::KeyEvent,
        keyboard: &crate::KeyboardState,
    ) -> Result<crate::InputOutcome, RuntimeError> {
        self.key_input(cx, event, keyboard)?;
        Ok(crate::InputOutcome::Ignored)
    }

    /// Whether descendants clip to this allocation (default true).
    /// Flow/view/group containers return false so reported overflow can reach an
    /// enclosing scroll viewport. Their own drawing/hit box still clips to their
    /// allocation. Scroll viewports and explicit decorated Containers retain clipping.
    fn clips_children(&self) -> bool {
        true
    }
    /// Isolated group opacity applied to this component, its foreground, and
    /// its non-surface descendants during scene composition. Defaults to
    /// [`Opacity::OPAQUE`](crate::Opacity::OPAQUE) (no layer). Changing the
    /// value requires [`Invalidation::Paint`]; layout and hit testing are
    /// unaffected.
    fn opacity(&self) -> crate::Opacity {
        crate::Opacity::OPAQUE
    }
    /// Controls presentation of an immediate child by its stable sibling key.
    /// Hidden descendants retain state and suspend work. Defaults to true.
    /// Read bindings during update, then return retained state here; changes require
    /// layout invalidation. This combines with explicit runtime/ancestor visibility.
    ///
    /// The owner of a modal surface may answer `false` as soon as its session
    /// has ended, before the update that observes it. A dialog in another
    /// window asks this to learn whether the surface still blocks it, also
    /// while the surface's own window is hidden and gets no updates.
    fn child_visible(&self, _key: &str) -> bool {
        true
    }
    /// Whether this component can reveal clipped descendants by scrolling.
    /// Default is false. Automatic focus traversal includes clipped descendants
    /// only where an ancestor supports this public contract.
    fn can_reveal(&self) -> bool {
        false
    }
    /// Reveals a descendant's current window-coordinate rectangle, returning whether
    /// its placement changed. Called nearest ancestor first during focus transfer.
    /// Implementations clamp scrolling to content bounds and invalidate layout when
    /// returning true. Runtime lays out before asking the next ancestor.
    ///
    /// # Errors
    /// An implementation returns an error when scrolling fails, such as a rejected geometry
    /// value. It propagates from the focus operation that asked, such as
    /// [`Runtime::focus`](crate::Runtime::focus), after focus has moved. The default never fails.
    fn reveal(&mut self, _cx: &mut EventContext, _rect: crate::Rect) -> Result<bool, RuntimeError> {
        Ok(false)
    }
    /// Reveals a descendant through the immediate presentation child `key`.
    /// The runtime supplies the target's current window-coordinate bounds
    /// and walks from the nearest ancestor out during focus or explicit reveal.
    /// The default delegates to [`Self::reveal`]. Override this method when
    /// overlapping child bounds alone cannot identify which region to scroll.
    ///
    /// The key is local to this step of the walk. Return true after changing
    /// placement and invalidating layout. The runtime settles those changes
    /// before continuing along the target's current presentation path.
    /// [`Self::reveal_child`] separately opens hidden children.
    ///
    /// # Errors
    /// Propagate scroll or geometry errors as for [`Self::reveal`].
    fn reveal_through(
        &mut self,
        cx: &mut EventContext,
        _key: &str,
        rect: crate::Rect,
    ) -> Result<bool, RuntimeError> {
        self.reveal(cx, rect)
    }
    /// Opens the way to the immediate, mounted child `key` that
    /// [`Self::child_visible`] currently hides, for [`Runtime::reveal`](crate::Runtime::reveal),
    /// [`Runtime::reveal_and_focus`](crate::Runtime::reveal_and_focus), [`EventContext::request_reveal`],
    /// [`EventContext::request_reveal_and_focus`] and [`Runtime::reveal_child`](crate::Runtime::reveal_child).
    ///
    /// The runtime calls it in an event phase, never during update or layout, and
    /// only for a child this component hides. A container that hides children in
    /// state it owns changes that state through the same transition its own
    /// input uses, so workspace capture and inspection see an ordinary change:
    /// `Tabs` selects the tab, a collapsible section expands. It then returns
    /// [`ChildReveal::Changed`](crate::ChildReveal::Changed), after which `child_visible(key)` must return
    /// true; the runtime applies the visibility, settles update and layout, and
    /// continues with the next container on the path. Invalidate as for any
    /// other state change. The hook must not move focus or scroll: focus is
    /// [`Runtime::reveal_and_focus`](crate::Runtime::reveal_and_focus)'s choice, and scrolling follows through
    /// [`Self::reveal`].
    ///
    /// Return [`ChildReveal::ApplicationControlled`](crate::ChildReveal::ApplicationControlled) when the application owns
    /// the child's visibility, as for a `View` bound with `visible_signal`, and
    /// [`ChildReveal::Refused`](crate::ChildReveal::Refused) when the container will not show it. The default
    /// refuses, so a custom container opts in through this public hook exactly
    /// as the built-in ones do. [`ChildReveal::AlreadyVisible`](crate::ChildReveal::AlreadyVisible) reports a child
    /// that needs no change, such as a tab that lives in its own native window.
    ///
    /// # Errors
    /// An implementation returns an error when the change fails; it propagates from
    /// the reveal operation that asked, and containers opened before stay open.
    /// The default never fails.
    fn reveal_child(
        &mut self,
        _cx: &mut EventContext,
        _key: &str,
    ) -> Result<crate::ChildReveal, RuntimeError> {
        Ok(crate::ChildReveal::Refused)
    }
    /// Delivers the change notifications this component queued, after it asked
    /// for this call through a [`Notifier`](crate::Notifier).
    ///
    /// State that the user, a reveal, workspace restoration or a new
    /// description changes is often changed where no [`EventContext`] exists:
    /// [`Self::restore_workspace_state_with_children`] and [`Self::update`] cannot run
    /// application callbacks. A component that reports such changes records
    /// them, calls [`Notifier::request`](crate::Notifier::request), and runs its
    /// callbacks here, in an event phase, in the order it recorded them. The
    /// runtime calls this at the next event-phase point of the flush that
    /// follows the request, or of the flush in progress: after that flush's
    /// update and layout waves have settled, so the callbacks see the changed
    /// state and may write bindings, which the same flush then settles.
    ///
    /// Each request is one call, in the order of all components' requests, to
    /// a mounted component across visible presentation windows. Hidden native
    /// windows suspend requests until shown, without blocking visible windows;
    /// hidden components inside a visible window still receive callbacks. A
    /// component that requests once per change and delivers its oldest change
    /// per call, as `Tabs` does, keeps changes of several components in the
    /// order they happened. A component
    /// removed before delivery is not called. Requests made during delivery are
    /// delivered at the next settling wave of the same flush or in the next
    /// flush. The change itself is never undone by a failing callback.
    ///
    /// The default does nothing; `Tabs` uses this hook for
    /// `Tabs::on_select`, through the same public
    /// mechanism a custom component uses.
    ///
    /// # Errors
    /// An implementation consumes the notification belonging to this request
    /// even when its callback fails, and returns that callback error. The runtime
    /// continues the remaining ready requests in the captured frontier, settles
    /// callback writes across visible windows, then returns the first error.
    /// A presentation-preparation failure retains the undelivered request and
    /// remainder for a later flush. The default never fails.
    fn deliver_notifications(&mut self, _cx: &mut EventContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    /// Whether a `Row` stretches this component to its content height.
    ///
    /// Default is `false`: the row measures with the parent's offered height.
    /// Return `true` for a separator or other decoration that should contribute
    /// its unbounded natural height first, then fill the tallest row content,
    /// capped by the offered height. Hard minimums still apply. Vertical
    /// `Divider`s use this same public extension point.
    /// The query reads retained properties during layout; changing the answer
    /// requires layout invalidation. It must not write state or schedule work.
    /// Opting in requests two measurement constraints in each row layout pass,
    /// for both measurement and arrangement. The runtime keeps a component's
    /// four most recently used measurements (see [`Component::measure`]), so
    /// implementations should keep measurement cheap and retain expensive
    /// preparation by its actual inputs. Ordinary siblings keep their
    /// unchanged constraints and caches; a settled row schedules no work
    /// through this preference.
    /// When the row shrinks a fill child, its fill measurement uses its final
    /// width; its natural measurement stays the unbounded one, so it is still
    /// asked for two constraints. Whether the row shrinks, and by how much, is
    /// decided from the natural widths. A fill child the row did not shrink
    /// takes the width it reports at its fill height, and that width counts in
    /// the row's reported width, its overflow and the space
    /// `Justify` places; a fill child the row shrank keeps
    /// its final width whatever its fill measurement reports. When the natural
    /// widths fit, growing children share the space left after those widths,
    /// as before; after a shrink, no child grows back.
    /// Other containers can read this preference through
    /// [`MeasureContext::fills_row_height`](crate::MeasureContext::fills_row_height).
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{ArrangeContext, Component, Constraints, Element, MeasureContext,
    ///     Rect, Runtime, RuntimeError, Size, UpdateContext, Viewport};
    /// use std::time::Duration;
    /// struct Separator;
    /// impl Component for Separator {
    ///     fn fills_row_height(&self) -> bool { true }
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(1.0, space.height().unwrap_or(32.0))?)
    ///     }
    /// }
    /// struct Fixed(Size);
    /// impl Component for Fixed {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(self.0)
    ///     }
    /// }
    /// struct Strip(Vec<Element>);
    /// impl Component for Strip {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn take_children(&mut self) -> Vec<Element> { std::mem::take(&mut self.0) }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         let mut sizes = Vec::with_capacity(cx.len());
    ///         let mut height = 0.0_f32;
    ///         for i in 0..cx.len() {
    ///             let natural = cx.measure(i, Constraints::default())?;
    ///             height = height.max(natural.height());
    ///             sizes.push(natural);
    ///         }
    ///         let fill_height = height.min(size.height());
    ///         let mut x = 0.0;
    ///         for (i, mut measured) in sizes.into_iter().enumerate() {
    ///             if cx.measurement().fills_row_height(i)? {
    ///                 measured = cx.measure(i, Constraints::new(None, Some(fill_height))?)?;
    ///             }
    ///             cx.place(i, Rect::new(x, 0.0, measured.width(), measured.height())?)?;
    ///             x += measured.width();
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    /// let row = ui.mount_tree(Element::new("row", Strip(vec![
    ///     Element::new("content", Fixed(Size::from([40, 60]))),
    ///     Element::new("separator", Separator),
    /// ])))?;
    /// ui.flush(Duration::ZERO)?;
    /// let separator = ui.find_descendant(&row, "separator")?.unwrap();
    /// assert_eq!(ui.bounds(&separator)?.unwrap().height(), 60.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn fills_row_height(&self) -> bool {
        false
    }
    /// Whether this component has anything to show, given the presence of each
    /// of its children in order. One that [`Self::child_visible`] or
    /// [`Runtime::set_visible`](crate::Runtime::set_visible) hides counts as
    /// `Hidden`; popups and other surfaces, and views in windows of their own,
    /// are left out.
    ///
    /// The default is [`Presence::Shown`](crate::Presence::Shown): a component
    /// of its own always takes its place. One that only carries its children
    /// returns [`Presence::combined`](crate::Presence::combined) of `children`,
    /// so that a parent leaves no gap or divider for it while they show nothing, and one that hides them on the application's
    /// request, as `View::visible_signal` does, returns
    /// [`Presence::Hidden`](crate::Presence::Hidden) meanwhile. Containers read
    /// the answer through
    /// [`MeasureContext::presence`](crate::MeasureContext::presence).
    ///
    /// The runtime first asks with a single `Hidden` child, and takes an answer
    /// of `Shown` as the answer for any children, so that most descendants are
    /// never asked: accept a list of any length. Answer from retained state
    /// only, and invalidate layout when the component's own part of the answer
    /// changes.
    fn presence(&self, children: &[crate::Presence]) -> crate::Presence {
        let _ = children;
        crate::Presence::Shown
    }

    /// Hard outer limits applied to measurement and final allocation.
    /// Default permits any finite nonnegative size. Use retained values only;
    /// changes require layout invalidation. Overflow is clipped, never hidden by
    /// shrinking below a declared minimum. Spare space after a maximum stays empty.
    fn size_limits(&self) -> crate::SizeLimits {
        crate::SizeLimits::default()
    }
    /// Derives hard limits from visible children during layout. Default uses
    /// `size_limits`; composite controls override this to propagate descendant
    /// minimums before a parent allocates/clips them. Use the public child limits,
    /// retained state and validated geometry only.
    ///
    /// # Errors
    /// An implementation returns an error when its limits cannot be derived, such as a
    /// child measurement failure from the context or invalid geometry. Layout stays pending
    /// and the error propagates from [`Runtime::flush`](crate::Runtime::flush). The default never fails.
    fn measure_limits(
        &self,
        _cx: &crate::MeasureContext<'_>,
    ) -> Result<crate::SizeLimits, RuntimeError> {
        Ok(self.size_limits())
    }
    /// Keeps constructor-generated children when this component is described again.
    ///
    /// The default is `false`: incoming descendants are reconciled by key and
    /// type. Return `true` for a component whose initial parts belong to its
    /// retained controller. Initial children from [`Self::take_children`] mount
    /// normally, including while hidden. A compatible ancestor redescription
    /// applies this component's properties but discards its incoming descendants
    /// before their validation, metadata changes or mounting. Existing children
    /// keep their identities, bindings and state.
    ///
    /// The runtime captures this policy at mount; it cannot change during that
    /// incarnation. This query must be cheap, perform no I/O and mutate no
    /// application state. Implementations must reconcile replaceable properties
    /// themselves and regenerate parts from retained state through
    /// [`UpdateContext::request_children`]. Direct calls to
    /// [`Runtime::reconcile_children`](crate::Runtime::reconcile_children) on this component still explicitly replace
    /// its children. Ordinary components that have requested children continue
    /// to reject incoming descendants during ancestor redescription.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, Runtime, RuntimeError, UpdateContext};
    /// struct Part;
    /// impl Component for Part {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct OwnedParts(Vec<Element>);
    /// impl Component for OwnedParts {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn retain_initial_children(&self) -> bool { true }
    ///     fn take_children(&mut self) -> Vec<Element> { std::mem::take(&mut self.0) }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(Element::new("root", Part).children([
    ///     Element::new("owner", OwnedParts(vec![
    ///         Element::new("part", Part),
    ///     ])),
    /// ]))?;
    /// let part = ui.find_descendant(&root, "part")?.unwrap();
    /// ui.reconcile_children(&root, vec![Element::new("owner", OwnedParts(vec![
    ///     Element::new("ignored", Part),
    /// ]))])?;
    /// assert_eq!(ui.find_descendant(&root, "part")?, Some(part));
    /// assert_eq!(ui.find_descendant(&root, "ignored")?, None);
    /// # Ok::<(), RuntimeError>(())
    /// ```
    fn retain_initial_children(&self) -> bool {
        false
    }

    /// Transfers initial child descriptions into the common retained tree.
    ///
    /// Called once by `Element::new`, before mounting. Container builders keep
    /// their initial children until this call; subsequent structure changes use
    /// `Runtime::reconcile_children`. Default describes a leaf. This callback
    /// must not perform I/O or mutate application state.
    fn take_children(&mut self) -> Vec<crate::Element> {
        Vec::new()
    }
    /// Measures content in logical pixels under the available space.
    ///
    /// Default reports the largest child extent, or zero for a leaf. Implementations
    /// must use retained data, return validated finite sizes, and not write state.
    /// Measurements can exceed available space to preserve intrinsic minimums.
    ///
    /// A container may measure a child at several constraints in one layout
    /// pass, as a `Row` measures a child it shrinks at its natural
    /// and at its final width. The runtime keeps a component's four most
    /// recently used measurements until its layout is invalidated and reuses
    /// one for equal constraints, so a measurement must depend only on the
    /// constraints, retained data and the theme and font values it reads;
    /// every value any of its measurements read stays a dependency until the
    /// component's layout is invalidated. A component asked for more than four
    /// constraints is measured again, with the same result.
    ///
    /// # Errors
    /// An implementation returns an error when measuring fails; layout stays pending and
    /// the error propagates from [`Runtime::flush`](crate::Runtime::flush). The default forwards the errors of
    /// [`MeasureContext::measure`](crate::MeasureContext::measure) and returns
    /// [`RuntimeError::Geometry`] when the largest child extent is not a valid
    /// [`Size`](crate::Size).
    fn measure(
        &self,
        cx: &crate::MeasureContext<'_>,
        available: crate::Constraints,
    ) -> Result<crate::Size, RuntimeError> {
        let mut width: f32 = 0.0;
        let mut height: f32 = 0.0;
        for index in 0..cx.len() {
            let size = cx.measure(index, available)?;
            width = width.max(size.width());
            height = height.max(size.height());
        }
        Ok(crate::Size::new(width, height)?)
    }
    /// Places every visible child once, relative to this component's origin.
    ///
    /// Default fills the allocation with each child in order. Custom containers
    /// use the same public context as built-ins. No state writes or I/O are allowed.
    /// A component whose size, visible children and layout are unchanged is not
    /// arranged again when only its window position, view scale or ancestor clip
    /// changes, as scrolling, panning or a continuous zoom moves it: a leaf keeps
    /// its local arrangement and a container keeps the placements it gave its
    /// children, whose window geometry the runtime derives again. So an
    /// arrangement must depend only on the size, the measurement context and
    /// retained state; change retained state from an event or update and
    /// invalidate layout. Layout invalidation, including relevant font, scale or
    /// metric changes, arranges the component again.
    ///
    /// # Errors
    /// An implementation returns an error when it cannot place its children; layout stays
    /// pending and the error propagates from [`Runtime::flush`](crate::Runtime::flush). A child left unplaced is
    /// [`LayoutError::InvalidChild`](crate::LayoutError::InvalidChild). The default
    /// forwards the errors of [`ArrangeContext::place`](crate::ArrangeContext::place).
    fn arrange(
        &self,
        cx: &mut crate::ArrangeContext<'_>,
        size: crate::Size,
    ) -> Result<(), RuntimeError> {
        for index in 0..cx.len() {
            cx.place(index, crate::Rect::from_size(size))?;
        }
        Ok(())
    }

    /// Captures this component's restorable arrangement, or `None` to stay out
    /// of [workspace persistence](crate::Workspace) entirely, which is the
    /// default and right for almost every component.
    ///
    /// Return preferences the user arranged — a selected key, a proportion, an
    /// offset — never application data, focus, capture, gestures or drafts, and
    /// never a measured result: a restore writes the preference back and the
    /// next layout clamps it against the viewport it then has.
    ///
    /// The [`ViewState`](crate::ViewState) carries a short stable kind tag the
    /// component owns, such as `tabs`. It is matched against the document before
    /// anything is offered back, so a component of another kind at the same path
    /// is reported rather than misapplied. Called on the UI thread on explicit
    /// demand, never on a frame or timer; signal and parameter writes are
    /// rejected in this phase.
    ///
    /// Runtime invokes [`Self::workspace_state_with_children`], whose default
    /// delegates here. Child-dependent participants override that hook.
    ///
    /// [`Runtime::capture_workspace`](crate::Runtime::capture_workspace) and [`Runtime::restore_workspace`](crate::Runtime::restore_workspace) ask
    /// each component once per call and use that one answer both to decide
    /// whether it takes part and as its state, so an answer that would change
    /// between calls cannot leave a successful capture incomplete. A view that
    /// mounts later and takes a retained entry is asked once at that point.
    ///
    /// # Errors
    /// Returns the [`WorkspaceError`](crate::WorkspaceError) of the state it
    /// could not build, such as a key too long for workspace text or a signal
    /// that could not be read. Never turn such a failure into `None`: that
    /// would make a capture report success without this component. The
    /// failure fails the whole capture or restore with
    /// [`WorkspaceError::Participant`](crate::WorkspaceError::Participant),
    /// which names this component's path, so the application can fix the key
    /// or leave the component out of persistence.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, Element, Invalidation, RestoreRejection, Runtime, RuntimeError,
    ///     UpdateContext, ViewState, WorkspaceError, WorkspaceValue,
    /// };
    /// /// Remembers which of its named modes the user picked.
    /// struct ModePicker {
    ///     mode: String,
    /// }
    /// impl Component for ModePicker {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn workspace_state(&self) -> Result<Option<ViewState>, WorkspaceError> {
    ///         // `?` passes a mode name the document cannot hold on to the capture.
    ///         Ok(Some(
    ///             ViewState::new("mode-picker")?.with("mode", WorkspaceValue::text(&self.mode)?)?,
    ///         ))
    ///     }
    ///     fn restore_workspace_state(
    ///         &mut self,
    ///         state: &ViewState,
    ///     ) -> Result<Invalidation, RestoreRejection> {
    ///         state.expect_only(&["mode"])?;
    ///         self.mode = state.text("mode")?.to_owned();
    ///         Ok(Invalidation::Paint)
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("picker", ModePicker { mode: "wide".into() }))?;
    /// assert_eq!(ui.capture_workspace()?.len(), 1);
    ///
    /// // A mode the document cannot hold fails the capture and names the picker.
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("picker", ModePicker { mode: "a\tb".into() }))?;
    /// let Err(WorkspaceError::Participant { path, .. }) = ui.capture_workspace() else {
    ///     panic!("the capture should fail");
    /// };
    /// assert_eq!(path, "picker");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn workspace_state(&self) -> Result<Option<crate::ViewState>, crate::WorkspaceError> {
        Ok(None)
    }
    /// Captures arrangement preferences against the current mounted children.
    ///
    /// Runtime calls this hook on the UI thread under the inspection phase,
    /// without flushing updates, measuring children or dispatching events. The
    /// default delegates to [`Self::workspace_state`]. Override it when saved
    /// preferences depend on child identities. Snapshots include hidden and
    /// detached children in mounted order; use their current identities rather
    /// than cached layout rows. Handles are UI-local and must not be retained
    /// for another thread. Wrappers must forward this hook for child-dependent
    /// participants. See [`Self::restore_workspace_state_with_children`] for a
    /// complete public capture and restore example.
    ///
    /// # Errors
    /// As [`Self::workspace_state`]. Never conceal a failed capture as `None`.
    fn workspace_state_with_children(
        &self,
        _children: &[ChildInfo],
    ) -> Result<Option<crate::ViewState>, crate::WorkspaceError> {
        self.workspace_state()
    }
    /// Applies captured state this component produced earlier, returning the
    /// narrowest invalidation the change needs.
    ///
    /// The runtime invokes [`Self::restore_workspace_state_with_children`], whose
    /// default delegates here. Wrappers around child-dependent participants must
    /// forward that hook as well, so admission sees current mounted identities.
    ///
    /// Only called when [`workspace_state`](Self::workspace_state) returned a
    /// matching kind, so an implementation may expect its own fields. Validate
    /// before writing anything: a rejection must leave the component unchanged,
    /// and it is reported rather than silently dropped.
    /// [`ViewState::expect_only`](crate::ViewState::expect_only) keeps the field
    /// set closed, so a document from a newer build is refused instead of
    /// applied in part. The default refuses everything; participants override
    /// this hook or [`Self::restore_workspace_state_with_children`].
    ///
    /// # Errors
    /// Returns a [`RestoreRejection`](crate::RestoreRejection) for a missing,
    /// unknown, unresolvable or out-of-range value.
    fn restore_workspace_state(
        &mut self,
        _state: &crate::ViewState,
    ) -> Result<Invalidation, crate::RestoreRejection> {
        Err(crate::RestoreRejection::Unsupported)
    }
    /// Restores state using the current mounted children, before a pending update.
    ///
    /// The runtime calls this after checking the participant's kind. The default
    /// delegates to [`Self::restore_workspace_state`]. Override it when admission
    /// depends on child identities: these snapshots reflect committed child
    /// reconciliation even when this component's retained layout is still older.
    /// They include hidden and detached children in mounted order. Handles are
    /// UI-local; do not retain them for use from another thread. This callback
    /// neither measures children nor runs application events. Validate all state
    /// against the snapshot before changing local preferences. Apply arrangement
    /// preferences without dispatching input or measuring children.
    ///
    /// # Errors
    /// As [`Self::restore_workspace_state`]. A rejection leaves local state unchanged.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     ChildInfo, Component, Element, Invalidation, RestoreRejection, Runtime,
    ///     RuntimeError, UpdateContext, ViewState, WorkspaceError, WorkspaceValue,
    /// };
    /// struct Item;
    /// impl Component for Item {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct Selection(String);
    /// impl Component for Selection {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn workspace_state(&self) -> Result<Option<ViewState>, WorkspaceError> {
    ///         Ok(Some(ViewState::new("selection")?
    ///             .with("selected", WorkspaceValue::text(&self.0)?)?))
    ///     }
    ///     fn workspace_state_with_children(
    ///         &self, children: &[ChildInfo],
    ///     ) -> Result<Option<ViewState>, WorkspaceError> {
    ///         let selected = children.iter().find(|child| child.key() == self.0)
    ///             .or_else(|| children.first());
    ///         let state = ViewState::new("selection")?;
    ///         Ok(Some(match selected {
    ///             Some(child) => state.with("selected", WorkspaceValue::text(child.key())?)?,
    ///             None => state,
    ///         }))
    ///     }
    ///     fn restore_workspace_state_with_children(
    ///         &mut self, state: &ViewState, children: &[ChildInfo],
    ///     ) -> Result<Invalidation, RestoreRejection> {
    ///         state.expect_only(&["selected"])?;
    ///         if children.is_empty() && state.get("selected").is_none() {
    ///             self.0.clear();
    ///             return Ok(Invalidation::Layout);
    ///         }
    ///         let selected = state.text("selected")?;
    ///         if !children.iter().any(|child| child.key() == selected) {
    ///             return Err(RestoreRejection::Unresolved(selected.to_owned()));
    ///         }
    ///         self.0 = selected.to_owned();
    ///         Ok(Invalidation::Layout)
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let parent = ui.mount_tree(Element::new("picker", Selection("old".into())))?;
    /// ui.reconcile_children(&parent, vec![Element::new("new", Item)])?;
    /// // Capture and restore use the reconciled child without a flush.
    /// let saved = ui.capture_workspace()?;
    /// assert_eq!(saved.entries().next().unwrap().1.text("selected")?, "new");
    /// assert!(ui.restore_workspace(&saved)?.is_complete());
    /// ui.reconcile_children(&parent, vec![])?;
    /// assert!(ui.restore_workspace(&saved)?.rejected().any(|(_, reason)|
    ///     *reason == RestoreRejection::Unresolved("new".into())));
    /// let empty = ui.capture_workspace()?;
    /// assert!(empty.entries().next().unwrap().1.get("selected").is_none());
    /// assert!(ui.restore_workspace(&empty)?.is_complete());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn restore_workspace_state_with_children(
        &mut self,
        state: &crate::ViewState,
        _children: &[ChildInfo],
    ) -> Result<Invalidation, crate::RestoreRejection> {
        self.restore_workspace_state(state)
    }
    /// Returns explicitly exposed state and actual measured box/style information.
    ///
    /// Called on demand during inspection. Development builds also collect this
    /// after this component updates, to validate measured layout/input metadata.
    /// Release flushing never calls this method automatically.
    /// [`Runtime::paint_attributed`](crate::Runtime::paint_attributed) calls it
    /// once after an update or a layout, for the semantic role.
    /// Do not mutate application state or perform I/O. Signal/parameter writes
    /// are rejected in this phase. Unknown geometry must remain absent.
    ///
    /// A component that draws rows of its own, reported as
    /// [`Semantics::items`](crate::Semantics::items), may give each its
    /// rectangle with [`SemanticItem::local_bounds`](crate::SemanticItem::local_bounds),
    /// in its own local coordinates and from the geometry its painting and
    /// hit testing use: what its last `arrange` retained and state it changes
    /// outside layout, such as a scroll offset. The runtime transforms and
    /// clips that rectangle into the item's window
    /// [`bounds`](crate::SemanticItem::bounds); after a failed layout that
    /// arranged the component, its items have none until a layout succeeds.
    /// A component that gives its children a fixed height they must fit
    /// reports [`ValidationHints::fixed_height`](crate::ValidationHints::fixed_height).
    fn inspect(&self) -> crate::ComponentDetails {
        crate::ComponentDetails::default()
    }
    /// Searchable rows this collection offers to
    /// [content search](crate::Runtime::content_search) beyond its mounted children.
    ///
    /// Defaults to `None`: only mounted components are searched, through their
    /// semantics. `VirtualList` returns its rows, so `Table` and `Tree` offer
    /// theirs; a custom collection returns its own [`ContentRows`](crate::ContentRows).
    /// Called during a search under the inspection phase: answer from retained
    /// data, write no signal and perform no I/O. Runtime calls
    /// [`Self::try_content_rows`], whose default delegates here; collections
    /// with fallible reads override that method as well. VirtualList and Tree
    /// keep this optional hook for compatibility, returning `None` when rows
    /// cannot be read; use the fallible hook to distinguish that failure from
    /// a component that offers no rows.
    ///
    /// The returned rows are `'static`, like the component: they own their data
    /// or share it through an `Rc` that the component also holds. Rows that
    /// borrow from `&self` do not compile, and the `+ '_` bound rustc suggests
    /// then does not match this signature. Keep the data in an
    /// `Rc<RefCell<..>>` field and return rows holding a clone of that `Rc`.
    fn content_rows(&self) -> Option<Rc<dyn crate::ContentRows>> {
        None
    }
    /// Returns current searchable collection rows with read failures preserved.
    ///
    /// Content search and row jumps call this method. The default delegates to
    /// [`Self::content_rows`], preserving existing custom collections. Override
    /// this method when producing rows can fail, for example when a dirty
    /// derived binding cannot evaluate during inspection. Return `Ok(None)`
    /// only when the component offers no rows, never to conceal a read failure.
    /// Rows are owned UI-local handles retained by a search until it is dropped.
    /// Inspection must not evaluate dirty bindings, mutate state or perform I/O.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, ContentRows, ListRevealReceipt, ListRevealStatus,
    ///     ReadSignal, Runtime, RuntimeError, Signal, UpdateContext};
    /// use std::rc::Rc;
    /// struct Rows { items: Vec<String>, owner: Signal<()> }
    /// impl ContentRows for Rows {
    ///     fn len(&self) -> usize { self.items.len() }
    ///     fn key(&self, index: usize) -> Option<String> { self.items.get(index).cloned() }
    ///     fn text(&self, index: usize) -> Option<String> { self.items.get(index).cloned() }
    ///     fn revision(&self) -> u64 { self.items.len() as u64 }
    ///     fn reveal(&self, _: &str) -> Result<ListRevealReceipt, RuntimeError> {
    ///         let receipt = ListRevealReceipt::new_for(&self.owner);
    ///         receipt.finish(ListRevealStatus::NotFound);
    ///         Ok(receipt)
    ///     }
    /// }
    /// struct Catalog { items: ReadSignal<Vec<String>>, owner: Signal<()> }
    /// impl Component for Catalog {
    ///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         let _ = cx.read(&self.items)?;
    ///         Ok(())
    ///     }
    ///     fn try_content_rows(&self) -> Result<Option<Rc<dyn ContentRows>>, RuntimeError> {
    ///         let items = self.items.get()?;
    ///         Ok(Some(Rc::new(Rows { items, owner: self.owner.clone() })))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let source = ui.signal(vec!["alpha".to_owned(), "beta".to_owned()]);
    /// let catalog = Catalog { items: source.read_only(), owner: ui.signal(()) };
    /// let rows = catalog.try_content_rows()?.expect("the catalog offers its rows");
    /// assert_eq!(rows.len(), 2);
    /// assert_eq!(rows.text(0).as_deref(), Some("alpha"));
    /// ui.shutdown();
    /// assert_eq!(catalog.try_content_rows().err(), Some(RuntimeError::Closed));
    /// # Ok::<(), RuntimeError>(())
    /// ```
    ///
    /// # Errors
    /// Return the underlying read or state failure. Search forwards it as
    /// [`ContentSearchError::Runtime`](crate::ContentSearchError::Runtime);
    /// row jumps propagate it as [`RuntimeError`]. The default never fails.
    fn try_content_rows(&self) -> Result<Option<Rc<dyn crate::ContentRows>>, RuntimeError> {
        Ok(self.content_rows())
    }
    /// Records backend-independent drawing from retained data after an update.
    ///
    /// Defaults to no drawing. Unchanged components reuse their commands, even
    /// when another component animates or the OS requests the window again.
    /// Every component draws in its own local coordinates, within its
    /// allocation, `painter.size()`; the runtime places the commands in the
    /// window.
    /// Signal/parameter writes are rejected.
    ///
    /// # Errors
    /// An implementation returns a [`DrawError`](crate::DrawError), usually forwarded from
    /// a [`Painter`](crate::Painter) method; it propagates from [`Runtime::paint`](crate::Runtime::paint). The
    /// previous commands remain cached and the component stays pending for a later paint
    /// retry. The default never fails.
    fn paint(&self, _painter: &mut crate::Painter) -> Result<(), crate::DrawError> {
        Ok(())
    }
    /// Records decorations above this component's children, inside the same clip.
    /// Uses the same retained cache and restrictions as `paint`. Default draws nothing.
    /// Useful for scrollbars and focus outlines. Use `hit_test_foreground` to make
    /// foreground decorations interactive above children.
    ///
    /// # Errors
    /// As [`Self::paint`]. The default never fails.
    fn paint_foreground(&self, _painter: &mut crate::Painter) -> Result<(), crate::DrawError> {
        Ok(())
    }
    /// Tests this component's body at a component-local point in logical pixels.
    ///
    /// Default returns true throughout the already-clipped body. Return false
    /// over transparent gaps to let hit testing continue to lower drawing entries.
    /// This does not exclude children or interactive foreground decorations:
    /// they are tested independently in their drawing order. Ancestor clips,
    /// visibility and modal restrictions still apply. Pointer capture continues
    /// delivering events even outside the body. The result controls ordinary
    /// pointer input, hover, focus, cursor and drag-target selection. Surface
    /// outside-press dismissal uses the surface root's clipped bounding rectangle,
    /// including transparent body gaps; this query does not change its extent.
    ///
    /// This UI-thread query must be read-only: do not write signals, schedule
    /// work or mutate retained state. Use current arranged local geometry.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// struct Hollow;
    /// impl Component for Hollow {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn hit_test(&self, point: Point) -> bool {
    ///         point.x() < 20.0
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         painter.fill_rect(Rect::new(0.0, 0.0, 20.0, 80.0)?, Color::ACCENT);
    ///         Ok(())
    ///     }
    /// }
    /// let mut runtime = Runtime::with_fonts(pert_ui::FontSource::none());
    /// runtime.mount_tree(Element::new("hollow", Hollow))?;
    /// # Ok::<(), RuntimeError>(())
    /// ```
    fn hit_test(&self, _point: crate::Point) -> bool {
        true
    }
    /// Tests an interactive foreground decoration above this component's children.
    ///
    /// The point uses component-local logical pixels. Default returns false, so
    /// ordinary child hit testing is unchanged. Return true only over foreground
    /// controls drawn by [`Self::paint_foreground`]; those hits route pointer input,
    /// focus and cursor queries to this component before its children. Ancestor
    /// clipping, surfaces and modality still apply. This UI-thread query must be
    /// read-only, without signal writes, scheduling or changes to retained state.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// struct Overlay;
    /// impl Component for Overlay {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn hit_test_foreground(&self, point: Point) -> bool {
    ///         (0.0..20.0).contains(&point.x()) && (0.0..20.0).contains(&point.y())
    ///     }
    ///     fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         painter.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0)?, Color::ACCENT);
    ///         Ok(())
    ///     }
    ///     fn pointer_input(&mut self, _: &mut EventContext, _: PointerEvent)
    ///         -> Result<InputOutcome, RuntimeError> {
    ///         Ok(InputOutcome::Handled)
    ///     }
    /// }
    /// let mut runtime = Runtime::with_fonts(pert_ui::FontSource::none());
    /// runtime.mount_tree(Element::new("overlay", Overlay))?;
    /// # Ok::<(), RuntimeError>(())
    /// ```
    fn hit_test_foreground(&self, _point: crate::Point) -> bool {
        false
    }
    /// Classifies a direct hit on this component as a modal surface backdrop
    /// for [`Runtime::press_target`](crate::Runtime::press_target), in
    /// component-local logical pixels.
    ///
    /// The default returns `None`, so a direct hit reports
    /// [`PressTarget::Component`](crate::PressTarget::Component). A modal
    /// surface root that fills the window or owning view with a scrim returns
    /// `Some(ModalBackdrop::Blocks)` over its blocking scrim so
    /// [`Runtime::press_target`](crate::Runtime::press_target) reports
    /// [`PressTarget::Blocked`](crate::PressTarget::Blocked) while keeping the
    /// scrim as a real pointer barrier for hit testing, scroll and
    /// `HostIntegration::pointer_hits_ui`; a modal backdrop whose press closes
    /// the surface returns `Some(ModalBackdrop::Dismisses)` so
    /// [`Runtime::press_target`](crate::Runtime::press_target) reports
    /// [`PressTarget::Dismisses`](crate::PressTarget::Dismisses).
    ///
    /// Ignored unless this component is currently the root of an active modal
    /// surface. This UI-thread query must be read-only, without signal writes,
    /// scheduling or changes to retained state.
    fn modal_backdrop(&self, _point: crate::Point) -> Option<crate::ModalBackdrop> {
        None
    }
    /// Called once after a successful mount, before the first update.
    fn mounted(&mut self) {}
    /// Observes a physical key event after the window's pressed-key set is updated.
    ///
    /// Called by the default [`Self::keyboard_event`], which then lets the key
    /// bubble on to ancestors and commands; override `keyboard_event` instead
    /// to consume a key. All held keys are available together; ignore
    /// `Repeated` for one-shot actions. Signal/parameter writes are allowed
    /// here.
    ///
    /// # Errors
    /// An implementation returns an error when handling the key fails, such as a rejected
    /// binding write; it propagates from [`Runtime::key_input`](crate::Runtime::key_input). The default never fails.
    fn key_input(
        &mut self,
        _context: &mut EventContext,
        _event: crate::KeyEvent,
        _keyboard: &crate::KeyboardState,
    ) -> Result<(), RuntimeError> {
        Ok(())
    }
    /// Returns a local IME candidate anchor for an editable text recipient.
    /// Default disables native composition. Called read-only after layout/paint;
    /// implementations must use their current caret and never mutate bindings.
    /// Advance [`TextInputState::session`](crate::TextInputState::session) when
    /// canceling composition, replacing bound text or repositioning its caret
    /// during composition. Never reuse a session; return `None` on exhaustion.
    fn text_input_state(&self) -> Option<crate::TextInputState> {
        None
    }
    /// Receives temporary composition without committing it to the text binding.
    /// Empty preedit clears the composition shown; the commit of the same session
    /// may follow it. Clear temporary state on context loss.
    ///
    /// # Errors
    /// An implementation returns an error when composition cannot be applied; it propagates
    /// from [`HostIntegration::text_preedit`](crate::host::HostIntegration::text_preedit) and
    /// physical key state remains unchanged. The default
    /// never fails.
    fn text_preedit(
        &mut self,
        _cx: &mut EventContext,
        _preedit: &crate::TextPreedit,
    ) -> Result<(), RuntimeError> {
        Ok(())
    }
    /// Receives committed UTF-8 text independently of physical keys and repeats.
    ///
    /// The native adapter delivers composed text here after preedit.
    ///  This callback does not change held keys.
    ///
    /// # Errors
    /// An implementation returns an error when the text cannot be committed, such as text
    /// beyond its limit or a rejected binding write; it propagates from
    /// [`Runtime::text_input`](crate::Runtime::text_input). The default never fails.
    fn text_input(&mut self, _context: &mut EventContext, _text: &str) -> Result<(), RuntimeError> {
        Ok(())
    }
    /// Offers a drag session to this component, or tells it how its part ended.
    ///
    /// Default rejects, so a component is a drop target only by overriding this.
    /// While a session is active the runtime hit-tests the pointer with the
    /// ordinary rules (effective clip, drawing order, foreground regions, modal
    /// admission) although the source holds the capture, and asks each component
    /// from the hit one towards the root until one accepts. See
    /// [`DragPhase`](crate::DragPhase) for the four phases and
    /// [`DragRole`](crate::DragRole) for ancestors that are only told.
    ///
    /// - Read the payload with [`DragPayload::downcast_ref`](crate::DragPayload::downcast_ref) and
    ///   reject a type you do not recognize.
    /// - Accept with [`DragEvent::preferred`](crate::DragEvent::preferred) unless
    ///   the target has its own rule; an operation the source does not permit is
    ///   a `DropNotPermitted` error.
    /// - Compute the drop position from the latest event and the current layout.
    ///   `Over` is coalesced like pointer motion, and the collection may have
    ///   changed since the previous one; express the position against the
    ///   application's stable keys, never an index.
    /// - Answer `Rejected` for what is not yours, so an ancestor is asked, and
    ///   `Forbidden` to claim the drag and refuse it, which shows the no-drop
    ///   cursor. The target may change its answer on any `Over`; rejecting then
    ///   gives the drag up.
    /// - A component that claimed the drag receives exactly one `Leave` or `Drop`
    ///   afterwards, unless it is unmounted first. A new target's `Enter` may
    ///   precede the previous target's `Leave`; both arrive before any painting.
    /// - On `Drop`, perform the application edit now. **A move is one edit made
    ///   here**; the source does not delete what this target inserted. Answer
    ///   `Rejected` when the application refuses, and the source is told so.
    /// - The source may be its own target.
    ///
    /// Invalidate through the context when the indication changes. An observer
    /// that scrolls at its edge arms [`EventContext::set_timer`] and cancels it on
    /// `Leave`.
    ///
    /// # Errors
    /// An implementation returns an error when handling the phase fails, such as a failed
    /// application edit on `Drop`. Accepting an operation the source does not permit is
    /// [`RuntimeError::DropNotPermitted`], which the runtime raises itself. An error
    /// cancels the session, tells every participant, and propagates from the input call
    /// that delivered it. During shutdown, only the first error per cancelled
    /// operation is retained for
    /// [`HostIntegration::take_shutdown_errors`](crate::host::HostIntegration::take_shutdown_errors), whether from
    /// target, observer, preview or source. The default never fails.
    fn drag_event(
        &mut self,
        _cx: &mut EventContext,
        _event: &crate::DragEvent<'_>,
    ) -> Result<crate::DropResponse, RuntimeError> {
        Ok(crate::DropResponse::Rejected)
    }
    /// Tells the source how an accepted drag request or adopted session ended.
    /// Called exactly once while the source is mounted, including cancellation
    /// before adoption. An adopted session notifies its target/observers first,
    /// then releases capture and unmounts the preview before notifying the source.
    ///
    /// Restore presentation here, such as an emptied slot. Do not edit
    /// application data: a completed move was one edit on the target's side.
    /// Default does nothing.
    ///
    /// # Errors
    /// An implementation returns an error when restoring its presentation fails; it
    /// propagates from the input call or [`Runtime::flush`](crate::Runtime::flush) that ended the session.
    /// During shutdown, only the first error per cancelled operation is retained
    /// for
    /// [`HostIntegration::take_shutdown_errors`](crate::host::HostIntegration::take_shutdown_errors), whether from target, observer, preview
    /// or source. Cleanup still notifies every participant.
    /// The default never fails.
    fn drag_finished(
        &mut self,
        _cx: &mut EventContext,
        _outcome: crate::DragOutcome,
    ) -> Result<(), RuntimeError> {
        Ok(())
    }

    /// Reports when the frontmost pointer enters/leaves this logical subtree,
    /// including native focus loss. Default does nothing. Called at the runtime's
    /// delivered event time, independently of pressed-button gestures and pointer
    /// bubbling; use it for local hover timing, not host actions or I/O. A
    /// component that is hidden under the pointer is told that it left, before
    /// its [`Self::cancel_input`]. Removal only calls `cancel_input`.
    fn hover_changed(&mut self, _cx: &mut EventContext, _hovered: bool) {}

    /// Receives focus after the runtime has installed this recipient, at the
    /// event's elapsed time. Default does nothing. Use this infallible UI-thread
    /// lifecycle notification for local input/timing state; do not perform host
    /// actions or I/O. Physical held keys are not replayed. Fallible state work
    /// belongs in a subsequent update or explicit input callback.
    fn focus_gained(&mut self, _cx: &mut EventContext) {}

    /// Ends focus on an in-window transfer or window focus loss, after the runtime
    /// has released this component's pointer capture, edit sessions and deadlines.
    /// A transfer into this component's own subtree, such as into an embedded
    /// `DraftEditor`, keeps them: the component still owns
    /// the interaction it started.
    ///
    /// Default calls [`Self::cancel_input`]. Local editors may save a valid draft
    /// here using ordinary signals. Always release local input/composition even
    /// when returning an error.
    /// Hiding, removal, shutdown and other cancellation use `cancel_input`
    /// instead and must not implicitly save drafts. Escape's ordinary delivery
    /// calls neither; a surface it closes hides what it showed, which calls
    /// `cancel_input` (see [`Runtime::key_input`](crate::Runtime::key_input)). No host edit is committed by
    /// default. This UI-thread callback must not recursively dispatch runtime work.
    ///
    /// # Errors
    /// An implementation returns an error when saving its draft fails, after releasing its
    /// local input. Errors do not veto the focus change: [`Runtime::focus`](crate::Runtime::focus) returns them
    /// after transferring focus, and the infallible
    /// [`HostIntegration::clear_focus`](crate::host::HostIntegration::clear_focus) queues them
    /// for later [`Runtime::flush`](crate::Runtime::flush) calls, in order. The default never fails.
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.cancel_input(cx);
        Ok(())
    }
    /// Reports that keyboard focus entered (`within` true) or left (`within`
    /// false) this component's subtree while the component itself is not the
    /// focused recipient, which gets [`Self::focus_gained`] and
    /// [`Self::focus_lost`] instead. Default does nothing.
    ///
    /// It is how a composite control applies a focus policy to the whole
    /// subtree it owns: a row that embeds a `DraftEditor`
    /// saves or cancels its draft here when focus leaves the row, with its own
    /// `&mut self` and context, in which writes are allowed.
    ///
    /// Delivered on the same occasions as `focus_gained`/`focus_lost`: a focus
    /// transfer inside a window ([`Runtime::focus`](crate::Runtime::focus), a requested focus, Tab, a
    /// pointer press), native window focus loss
    /// ([`HostIntegration::clear_focus`](crate::host::HostIntegration::clear_focus),
    /// which hiding a native window with
    /// [`HostIntegration::set_window_visible`](crate::host::HostIntegration::set_window_visible)
    /// also
    /// performs), the focused component moving into a native window of its
    /// own, and [`Runtime::reparent`](crate::Runtime::reparent) moving a subtree that holds focus, which
    /// tells ancestors of the old position that lost focus-within, innermost
    /// first, then those of the new position that gained it, outermost first,
    /// and queues their errors for later [`Runtime::flush`](crate::Runtime::flush) calls. On a transfer the order is the old recipient's `focus_lost`, then
    /// ancestors that lost focus from the innermost outwards, then ancestors
    /// that gained it from the outermost inwards, then the new recipient's
    /// `focus_gained`. On native focus loss an ancestor is told before its own
    /// input is cancelled, so its policy still sees the state it applies to.
    ///
    /// The runtime remembers, per native window, which ancestors it last told
    /// that focus is within them, and tells a component only when that
    /// changes. Moving focus between two descendants, or from a descendant to
    /// the component itself, tells it nothing.
    ///
    /// Cancellation paths end focus without this notification, as they do
    /// without `focus_lost`, and must not save drafts: hiding a component with
    /// [`Runtime::set_visible`](crate::Runtime::set_visible) or its parent's visibility, removal, a modal
    /// surface taking focus, the focused component becoming non-focusable, and
    /// shutdown. An ancestor that such a path cancels, hides or removes is
    /// forgotten and is not told later. An ancestor it leaves alone keeps
    /// focus-within as far as notifications go: when focus returns inside it,
    /// as when a row takes focus back from an editor it just made
    /// non-focusable, it is told nothing; when focus next settles outside it,
    /// it is told `false` then. Notifications are therefore not guaranteed to
    /// alternate; read `within` rather than toggling local state.
    ///
    /// # Errors
    /// An implementation returns an error when applying its policy fails, such
    /// as a rejected binding write. Errors do not veto a focus transfer and do
    /// not stop the other notifications: [`Runtime::focus`](crate::Runtime::focus) returns the first
    /// error, from `focus_lost` or any notification, and queues the rest for
    /// later [`Runtime::flush`](crate::Runtime::flush) calls;
    /// [`HostIntegration::clear_focus`](crate::host::HostIntegration::clear_focus) queues each one.
    /// Moving the focused component into a native window treats an error like a
    /// `focus_lost` error there:
    /// [`HostIntegration::commit_detach`](crate::host::HostIntegration::commit_detach) and
    /// [`HostIntegration::redock`](crate::host::HostIntegration::redock) return the first one and
    /// do not move the
    /// presentation. The default never fails.
    fn focus_within_changed(
        &mut self,
        _cx: &mut EventContext,
        _within: bool,
    ) -> Result<(), RuntimeError> {
        Ok(())
    }
    /// Cancels component-owned input with access to its invalidation context.
    ///
    /// Runtime calls this on focus/context loss, hiding, removal and shutdown,
    /// and also while the component keeps focus, for example after a failed key
    /// operation or when it stops being focusable. Escape's ordinary delivery
    /// never calls it: an Escape press that reaches the focused component
    /// first ends its pointer capture, timer and edit sessions and then
    /// arrives as an ordinary key. An earlier consumer of Escape skips that
    /// cleanup, but closing a surface hides or removes what it showed, and
    /// that hiding or removal calls this method as it always does (see
    /// [`Runtime::key_input`](crate::Runtime::key_input)).
    /// Default invokes [`Self::input_reset`] and invalidates paint.
    ///
    /// It runs outside the evaluation phases, so an override may restore the
    /// component's own bindings here, such as a value it previewed during a
    /// drag; this is the only restore that also runs when the component is
    /// removed. It must not activate application actions: no callbacks,
    /// commands or user-write notifications. It returns nothing, because
    /// cancellation cannot be refused: a component whose restore write fails
    /// records the error and requests a [`Notifier`](crate::Notifier), so its
    /// [`Self::deliver_notifications`] returns the error from a later flush. A
    /// removed component is not called there, so its failure is not reported.
    ///
    /// **An override replaces that default, so it must release held-key actions
    /// itself**, by calling `input_reset` or doing the equivalent: the runtime
    /// does not call `input_reset` separately. An override may keep state it
    /// deliberately preserves, such as the draft of an editor that still owns
    /// focus (check [`EventContext::focused`]). Controls restoring layout
    /// preferences should override this and invalidate layout as well. Do not
    /// activate application actions from cancellation.
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.input_reset();
        cx.invalidate(Invalidation::Paint);
    }
    /// Releases component-owned held-key actions when its input context is lost.
    ///
    /// The default [`Self::cancel_input`] calls this, so without an override it
    /// runs on focus transfer/loss, hiding, unmount and runtime drop. A component
    /// that overrides `cancel_input` must call it from there (the runtime never
    /// calls it directly). A component starting sustained actions must release
    /// them here even without individual ups. Keep it idempotent: a component
    /// may reach it more than once for one loss of context.
    fn input_reset(&mut self) {}
    /// Runs a timed action whose deadline, set with [`EventContext::set_timer`],
    /// has elapsed.
    ///
    /// Called in the event phase of the first flush at or after the deadline,
    /// before that flush evaluates updates, so this callback may write bindings
    /// and commit parameter edits like ordinary input. `update` cannot: a timed
    /// repeat that must reach application state belongs here. The timer is
    /// one-shot; call `set_timer` again to continue a repeat. Hidden, unmounted
    /// and input-cancelled components never receive the call.
    ///  This UI-thread callback
    /// is not safe for time-critical producers and must return promptly. Default does nothing.
    ///
    /// # Errors
    /// An implementation returns an error when its timed action fails, such as a rejected
    /// edit; it propagates from [`Runtime::flush`](crate::Runtime::flush) and the timer is not rearmed. The
    /// default never fails.
    fn timer_elapsed(&mut self, _cx: &mut EventContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    /// Refreshes retained data according to the context's invalidation.
    ///
    /// Return read/scheduling errors to retain work for retry. This method must
    /// not perform recursive runtime updates or mutate signals during evaluation.
    ///
    /// # Errors
    /// An implementation returns an error when a read or scheduling request fails, such as
    /// `BorrowConflict` or `Exhausted`. The component stays pending so the work is retried,
    /// and the error propagates from [`Runtime::flush`](crate::Runtime::flush).
    fn update(&mut self, context: &mut UpdateContext) -> Result<(), RuntimeError>;
    /// Called on a visibility transition, after hidden editing has been cancelled.
    fn visibility_changed(&mut self, _visible: bool) {}
    /// Called once after subscriptions, deadlines and edit ownership are released.
    fn unmounted(&mut self) {}
}

/// Owned UI-local snapshot of an immediate child for update or restoration.
/// Identity remains incarnation-specific; this snapshot does not keep a child mounted.
#[derive(Clone)]
pub struct ChildInfo {
    pub(super) key: String,
    pub(super) label: crate::layout::LabelText,
    pub(super) id: WidgetId,
    pub(super) visible: bool,
    pub(super) detachable: crate::Permission,
    pub(super) focus_within: bool,
    pub(super) captures_pointer: bool,
}

/// Shows the child's identity and state, not its labels or detach permission.
impl std::fmt::Debug for ChildInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChildInfo")
            .field("key", &self.key)
            .field("id", &self.id)
            .field("visible", &self.visible)
            .field("focus_within", &self.focus_within)
            .field("captures_pointer", &self.captures_pointer)
            .finish_non_exhaustive()
    }
}
impl ChildInfo {
    /// Whether keyboard focus is on this child or inside it when captured.
    /// A container that mounts and unmounts children by position keeps
    /// such a child mounted, so focus, IME state and held keys are not lost.
    #[must_use]
    pub fn focus_within(&self) -> bool {
        self.focus_within
    }
    /// Whether this child or a descendant currently captures the pointer, so a
    /// gesture in progress is not cut short by unmounting its owner.
    #[must_use]
    pub fn captures_pointer(&self) -> bool {
        self.captures_pointer
    }
    /// Optional styled display metadata supplied by `Element::with_rich_label`.
    pub fn rich_label(&self) -> Option<&crate::RichText> {
        self.label.rich.as_ref()
    }
    /// Optional display label supplied by the child description, independent of its key.
    pub fn label(&self) -> Option<&str> {
        self.label.plain.as_deref()
    }
    /// Stable sibling key; independent of display labels and runtime incarnation.
    pub fn key(&self) -> &str {
        &self.key
    }
    /// Identity usable in later public runtime operations on the same UI thread.
    pub fn id(&self) -> &WidgetId {
        &self.id
    }
    /// Effective presentation visibility when this snapshot was captured.
    pub fn visible(&self) -> bool {
        self.visible
    }
    /// Whether this child's description permits moving it into its own native
    /// window now, from `Element::with_detachable`: the current value of its
    /// permission, read without subscribing; a binding that cannot be read
    /// counts as a refusal. True by default. A container that offers a detach
    /// gesture must not offer it for a child that returns false; to follow a
    /// bound permission, read [`Self::detach_permission`] in its update.
    pub fn detachable(&self) -> bool {
        self.detachable.get().unwrap_or(false)
    }
    /// The child's detach permission from `Element::with_detachable`, for a
    /// container that offers a detach gesture: reading it with
    /// [`Permission::read`](crate::Permission::read) in the container's update
    /// subscribes the container, so its affordance follows a bound
    /// permission without polling. The runtime evaluates the same permission
    /// when a detach is requested.
    pub fn detach_permission(&self) -> &crate::Permission {
        &self.detachable
    }
}
