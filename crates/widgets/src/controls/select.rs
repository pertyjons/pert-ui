//! Selection lists use the shared anchored surface machinery. The option list
//! here also presents the rows of the menus in [`crate::menu`].

mod anchor;
mod inline;

use crate::*;
use crate::{
    ActivationState, controls::choice::validate, overlays::option_list::OptionList,
    shared::control_binding::ValueBinding,
};
use anchor::{SelectAnchor, SelectTarget};
pub use inline::InlineSelect;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// A typed dropdown selector with retained options and standard popup ownership.
///
/// A plain option wider than the control or its list ends in an ellipsis and
/// keeps its full text in inspection.
///
/// Unmodified Enter/Space, an unmodified Up/Down arrow, the ContextMenu (Menu) key or
/// Shift+F10 opens the list; the last two are the keyboard context-menu request
/// ([`KeyEvent::requests_context_menu`]), which the control consumes instead of
/// letting it bubble to an enclosing `ContextMenu`. Unmodified arrows/Home/End/Page
/// keys move the highlight without changing the value; modified chords of these
/// keys are left to command bindings; matched unmodified Enter/Space release or a primary
/// click commits once and closes. Escape/outside press cancel. Disabled options
/// are skipped. Values are stable application identities, never display indices.
/// The list's preferred height holds its first eight options, or all of
/// fewer, with the group headings and dividers before them, and the list
/// scrolls beyond that; since headings and dividers take room, the number of
/// whole options in view varies as it scrolls. Unknown external values show a
/// placeholder without rewriting state. [`Self::new`] binds a local signal;
/// [`Select::for_parameter`] binds a choice parameter, whose specification
/// supplies the options. The tentative highlight is local navigation, never
/// host audition: choosing a different option is one begin/commit pair at the
/// revision observed when the list opened, so a revision change while the list
/// is open refuses the choice instead of retargeting it. Choosing the current
/// option only closes the list. Re-describing the dropdown under the same key
/// applies its options and binding; a list opened before the binding changed
/// only closes when chosen from. Escape is consumed only while it cancels an
/// armed activation.
///
/// The highlight follows the [`Menu`](crate::Menu) rules for which input owns
/// it. The list opens on the selected option even beneath a stationary
/// pointer. Actual pointer motion over it, including over a disabled option,
/// a primary press on a row or a wheel that scrolls it hands the highlight to
/// the pointer. Each handled press or OS repeat of Up, Down, Home, End or a
/// Page key takes it back. Key releases, modified navigation and ignored keys do
/// not, so motion while a navigation key is still held takes it again until
/// that key's next repeat. An Enter or Space press that arms activation also
/// takes it; until that key's release or a cancellation such as Escape,
/// pointer input only hovers and only the keyboard moves the highlight, so
/// the release chooses the keyboard's option. While a primary pointer press is
/// armed, Enter and Space neither arm nor take the highlight. A repeated
/// report of the pointer's window position, compared exactly in logical
/// coordinates and including re-entry into the window exactly where it left,
/// is no motion; after the window's scale factor changes, the first native
/// report of an unmoved pointer can count as motion. New options from a
/// redescription return the highlight to the selection once they validate, so
/// invalid ones keep the last valid highlight, while options a bound source
/// changes keep a pointer-owned highlight on the row under the pointer. Page
/// keys step by the options wholly in view, counted in the list's order with
/// disabled ones; a disabled option at the end of the step gives way to the
/// next enabled one beyond it, or the last one before it.
///
/// The list is an anchored surface and follows the popover placement rule: it
/// needs room above or below the control. Mounted directly as a root the control
/// is allocated the whole viewport, so the list is refused with
/// [`SurfaceDismissal::NoSpace`]; mount it inside a layout container.
///
/// # Inspection and tests
///
/// This composite exposes `control` (the ComboBox anchor) and `options` (the
/// ListBox) through [`Runtime::find_exposed_part`] and
/// [`Driver::exposed_part`](crate::testing::Driver::exposed_part). The anchor's
/// choice value describes the selection it shows: after a binding whose options
/// fail validation it keeps the last valid one, as its caption does. The open
/// list's items have visible pointer rectangles, clipped to its viewport and
/// ending where the scrollbar's lane begins; offscreen options have no bounds. Wheel input, keyboard navigation or the list's overlay
/// scrollbar, shown while the options overflow and dragged by its thumb,
/// scrolls them into view; a press in the bar's lane chooses nothing.
/// Querying a closed list does not open it, and reveal refuses it. These names
/// leave application and workspace paths unchanged. [`InlineSelect`] follows
/// the same contract.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
/// let value = ui.signal(0_u8);
/// let root = ui.mount_tree(Column::new([
///     Select::new(&ui, value.clone(), [Choice::new(0, "A"), Choice::new(1, "B")])?
///         .key("mode"),
/// ]).key("root"))?;
/// let mut driver = Driver::new(&mut ui);
/// driver.settle()?;
/// let select = driver.find(&root, &["mode"])?;
/// let control = driver.exposed_part(&select, "control")?;
/// let options = driver.exposed_part(&select, "options")?;
/// driver.click(&control)?;
/// driver.click_item(&options, 1)?;
/// assert_eq!(value.get()?, 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Select<T> {
    popover: Popover,
    /// Shared with the anchor and the list's choose callback.
    target: Rc<SelectTarget<T>>,
    anchor: Option<SelectAnchor<T>>,
    list: Option<OptionList<T>>,
}
description_debug!(Select<T>);
impl<T: Clone + Eq + 'static> Select<T> {
    /// Creates a closed dropdown. `ui` supplies
    /// internal UI-local open state; the selection must belong to the same runtime.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    ///
    /// # Errors
    /// Returns [`ChoiceError::DuplicateValue`] when two options have equal values.
    pub fn new(
        ui: &impl crate::StateOwner,
        value: impl Into<Signal<T>>,
        options: impl IntoIterator<Item = Choice<T>>,
    ) -> Result<Self, ChoiceError> {
        let value: Signal<T> = value.into();
        let options: Vec<_> = options.into_iter().collect();
        validate(&options)?;
        Ok(Self::with_binding(ui, Rc::new(value), options))
    }
    fn with_binding(
        ui: &impl crate::StateOwner,
        value: Rc<dyn ValueBinding<T>>,
        options: Vec<Choice<T>>,
    ) -> Self {
        let open = ui.signal(false);
        let close = open.clone();
        let target = Rc::new(SelectTarget {
            on_change: RefCell::new(None),
            session: RefCell::new(None),
            opened: RefCell::new(None),
            parameter: Cell::new(false),
            binding: RefCell::new(value.clone()),
            observed: Cell::new(Some(Revision::INITIAL)),
        });
        let chooser = target.clone();
        let list = OptionList::new(
            options.clone(),
            Some(value.clone()),
            Box::new(move |value, cx| {
                // Release the borrow before application code can run.
                let binding = chooser.binding.borrow().clone();
                let changed = match chooser.observed.get() {
                    Some(observed) => binding.choose(cx, value.clone(), observed)?,
                    None => false,
                };
                close.set(false)?;
                // Reported before the application's callback runs, so a
                // failing callback cannot lose the completion.
                let opened = chooser.opened.borrow_mut().take();
                if let Some(session) = opened {
                    session.report(
                        EditorTrigger::Choice,
                        if changed {
                            EditorOutcome::Saved
                        } else {
                            EditorOutcome::Unchanged
                        },
                    );
                }
                if changed {
                    let handler = chooser.on_change.borrow_mut().take();
                    if let Some(mut handler) = handler {
                        let result = handler(cx, value);
                        chooser.on_change.borrow_mut().get_or_insert(handler);
                        result?;
                    }
                }
                Ok(())
            }),
        );
        let anchor = SelectAnchor {
            value,
            editability: Permission::allowed(),
            editable: true,
            read_only: false,
            revision: Revision::INITIAL,
            target,
            options,
            source: None,
            open: open.clone(),
            enabled: true,
            availability: Permission::allowed(),
            input: ActivationState::default(),
            cancel_pending: false,
            prepared: RefCell::new(None),
            text: RichText::new(),
            shown: RichText::new(),
            presented: None,
            inline: false,
            label: Caption::new(""),
            hint: None,
            placeholder: TextSource::from(crate::StringRole::SelectPlaceholder),
            caption: RefCell::new(None),
            shortened: RefCell::new(None),
            chevron: RefCell::new(None),
            painted: RefCell::new(None),
            parameter_name: None,
        };
        Self {
            popover: Popover::empty(open),
            target: anchor.target.clone(),
            anchor: Some(anchor),
            list: Some(list),
        }
    }
    /// Reports a successful user write or remote proposal submission immediately
    /// after closing the list. Same-value choices, refused edits, application writes
    /// and authority responses do not call it. Failure propagates without rollback
    /// or replay. Redescription replaces the handler without closing the list.
    /// The context belongs to the closing list; work queued with
    /// [`EventContext::defer`] runs after the list has closed.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, Select, Runtime};
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let chosen = ui.signal("a");
    /// let submitted = ui.signal("a");
    /// let control = Select::new(&ui, chosen, [Choice::new("a", "A"), Choice::new("b", "B")])?
    ///     .on_change(move |_, value| submitted.set(*value));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_change(
        self,
        handler: impl FnMut(&mut EventContext, &T) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        if let Some(anchor) = &self.anchor {
            *anchor.target.on_change.borrow_mut() = Some(Box::new(handler));
        }
        self
    }
    /// Makes this dropdown the editor of a host's
    /// [`EditorSession`](crate::EditorSession), such as a table cell's: it
    /// attaches to the edit open now, so the host calls
    /// [`EditorSession::begin`](crate::EditorSession::begin) first, and
    /// reports each completion once. The edit's start does not apply to a
    /// dropdown.
    ///
    /// - A choice in the open list, by key or click, reports
    ///   [`EditorTrigger::Choice`](crate::EditorTrigger::Choice) with
    ///   `Saved`, or `Unchanged` for the current option, before `on_change`
    ///   runs.
    /// - On the closed trigger Escape reports `Cancelled` and an unmodified
    ///   Tab or Shift+Tab reports `Unchanged`; the dropdown keeps both keys,
    ///   ahead of surfaces and capture bindings. Enter, Space and the arrows
    ///   open the list as without a session.
    /// - In the open list Escape closes the list only, and Tab keeps its
    ///   behavior there.
    /// - Focus leaving the dropdown and its list reports `FocusLeft`,
    ///   `Unchanged`; moving between them is no departure.
    ///
    /// A choice completes the edit that was open when the list opened, so
    /// a list left open across a new edit cannot end that edit.
    ///
    /// A dropdown made with [`Self::for_parameter`] ignores the session and
    /// keeps its ordinary keys: its refused submission cannot be told from
    /// an unchanged choice. Replaces an earlier session.
    pub fn session(self, session: &crate::EditorSession) -> Self {
        if !self.target.parameter.get() {
            *self.target.session.borrow_mut() = Some(session.attach());
        }
        self
    }
    /// Creates a closed dropdown over reactive options; `ui` owns its open state.
    /// The value, options and owner must belong to the mounted runtime. Bindings
    /// are read during update, not construction; foreign bindings fail with
    /// [`RuntimeError::ForeignRuntime`]. Duplicate options fail with
    /// [`RuntimeError::Choice`] holding [`crate::ChoiceError::DuplicateValue`],
    /// preserving the last valid list (initially empty). Changed options cancel
    /// list activation and retain selection by value. Redescription replaces
    /// the value binding and option source, with the usual dropdown lifecycle.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, Element, Runtime, Select};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let value = ui.signal(1);
    /// let options = ui.signal(vec![Choice::new(1, "One")]);
    /// ui.mount_tree(Element::new("choice", Select::bound(&ui, value, options.read_only())))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    pub fn bound(
        ui: &impl crate::StateOwner,
        value: impl Into<Signal<T>>,
        options: impl Into<ReadSignal<Vec<Choice<T>>>>,
    ) -> Self {
        let value: Signal<T> = value.into();
        let options: ReadSignal<Vec<Choice<T>>> = options.into();
        let mut select = Self::with_binding(ui, Rc::new(value), Vec::new());
        if let Some(anchor) = &mut select.anchor {
            anchor.source = Some(options.clone());
        }
        if let Some(list) = &mut select.list {
            list.source = Some(options);
        }
        select
    }
    /// Excludes the anchor from automatic focus and user activation. A list
    /// that is open when a redescription disables the dropdown stays open but
    /// refuses choices and shows its rows disabled, as it does for a read-only
    /// binding; Escape and an outside press still close it.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts activation and automatic focus with a fixed or reactive permission.
    /// Repeated calls combine restrictions, and parameter editability remains an
    /// additional restriction. Bound revocation cancels armed input at update;
    /// an open list remains visible but refuses choices until reenabled or dismissed.
    /// Same-key redescription replaces the permission; fixed denial cancels
    /// immediately. Bindings must belong to the mounted runtime.
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        let permission = permission.into();
        if let Some(anchor) = &mut self.anchor {
            anchor.availability = anchor.availability.clone().and(permission.clone());
            if let Some(enabled) = anchor.availability.fixed() {
                anchor.enabled = enabled;
            }
        }
        if let Some(list) = &mut self.list {
            list.availability = list.availability.clone().and(permission);
            if let Some(enabled) = list.availability.fixed() {
                list.enabled = enabled;
                list.editable &= enabled;
                list.read_only &= enabled;
            }
        }
        self
    }
    /// Shows the value without letting the user open the list. Equivalent
    /// to `editable(false)`; a later permission cannot lift it.
    pub fn read_only(self) -> Self {
        self.editable(false)
    }
    /// Restricts editing with a fixed or reactive permission; editable by
    /// default. Repeated calls combine restrictions; every condition must
    /// allow, and same-key redescription replaces the permission with the
    /// new description's.
    ///
    /// While editing is denied the dropdown is read-only, exactly as a
    /// read-only parameter makes it: the anchor stays a Tab stop, shows its
    /// value at the text's contrast, takes no hover or pressed state, does
    /// not open, leaves its keys to the enclosing commands and reports
    /// `read_only` rather than `disabled`. Revoking it, observed at the next
    /// update, cancels armed input; a fixed denial in a redescription
    /// cancels at once. A list that is open then stays open and keeps the
    /// focus, shows its rows disabled and refuses choices until editing is
    /// allowed again or it is dismissed. The binding's own editability
    /// remains an additional restriction, and an unavailable binding or
    /// revoked [`Self::enabled`] still makes the dropdown unavailable. A
    /// binding from another runtime fails the update with
    /// [`RuntimeError::ForeignRuntime`].
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        let permission = permission.into();
        if let Some(anchor) = &mut self.anchor {
            anchor.editability = anchor.editability.clone().and(permission.clone());
            if anchor.editability.fixed() == Some(false) {
                anchor.editable = false;
                anchor.read_only = true;
            }
        }
        if let Some(list) = &mut self.list {
            list.editability = list.editability.clone().and(permission);
            if list.editability.fixed() == Some(false) {
                list.editable = false;
                list.read_only = list.enabled;
            }
        }
        self
    }
    /// Replaces the text shown for a value that none of the options holds,
    /// for example with a prompt of the application's own. Without it the
    /// installed [`UiStrings`](crate::UiStrings) supply
    /// [`StringRole::SelectPlaceholder`](crate::StringRole::SelectPlaceholder),
    /// `"Select…"` in English. The value
    /// itself is never rewritten. Re-describing the dropdown applies a changed
    /// placeholder.
    ///
    /// The placeholder is a [`TextSource`]: fixed plain or rich text, a
    /// binding the anchor follows, or a [`StringRole`](crate::StringRole) that
    /// follows the installed string table, as the default does. It is read in
    /// the anchor's update while it is shown; describing the dropdown again
    /// with the same source keeps the text already read.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, Column, Element, Runtime, Select};
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let unit = ui.signal("none");
    /// let select = Select::new(&ui, unit, [Choice::new("ms", "Millisekunder")])?
    ///     .placeholder("Välj…");
    /// ui.mount_tree(Element::new("form", Column::new([Element::new("unit", select)])))?;
    /// ui.flush(Duration::ZERO)?;
    /// let text = ui.inspect().components.into_iter().find(|c| c.key == "select")
    ///     .and_then(|c| c.details.properties.get("text").cloned());
    /// assert_eq!(text, Some(pert_ui::InspectValue::Text("Välj…".into())));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn placeholder(mut self, placeholder: impl Into<TextSource>) -> Self {
        if let Some(anchor) = &mut self.anchor {
            anchor.placeholder = placeholder.into();
        }
        self
    }
}
impl Select<ChoiceId> {
    /// Creates a closed dropdown bound to a choice parameter; the specification
    /// supplies options, labels and order, and replacing it updates the list.
    /// A read-only parameter is shown and takes focus, and its list does not
    /// open. The anchor is disabled while the parameter is unavailable or
    /// has a delivery fault, or its remote authority is pending, unknown or
    /// disconnected. `ui` supplies internal UI-local open state and must
    /// own the parameter. The specification's name is the anchor's
    /// accessible name and follows a replaced specification, as for
    /// [`RadioGroup::for_parameter`](crate::RadioGroup::for_parameter).
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    pub fn for_parameter(ui: &impl crate::StateOwner, parameter: Parameter<ChoiceId>) -> Self {
        let select = Self::with_binding(ui, Rc::new(parameter), Vec::new());
        select.target.parameter.set(true);
        select
    }
}
impl<T: Clone + Eq + 'static> Component for Select<T> {
    fn reconcile(&mut self, _next: Self) -> Option<Invalidation> {
        // The anchor and the list carry the description and reconcile as
        // children; the retained popover keeps whether the list is open.
        None
    }
    fn take_children(&mut self) -> Vec<Element> {
        if let (Some(anchor), Some(list)) = (self.anchor.take(), self.list.take()) {
            self.popover.set_list_content(
                Element::new("select", anchor)
                    .structural()
                    .expose_part("control"),
                Element::new("options", list)
                    .structural()
                    .expose_part("options"),
            );
        }
        self.popover.take_children()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.popover.update(cx)
    }
    fn focus_within_changed(
        &mut self,
        _: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        // Moving between the trigger and its own list stays within.
        if !within && let Some(session) = self.target.session.borrow().as_ref() {
            session.report(EditorTrigger::FocusLeft, EditorOutcome::Unchanged);
        }
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        self.popover.child_visible(key)
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        self.popover.child_surface(key)
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        r: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.popover.dismiss_surface(cx, r)
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        self.popover.measure(cx, a)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        self.popover.measure_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        crate::shared::surface::arrange_select(cx, s)
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        _: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        Ok(InputOutcome::Ignored)
    }
    fn inspect(&self) -> ComponentDetails {
        // The anchor is the combo box; this owner only hosts its surface.
        let mut details = self.popover.inspect();
        details.semantics = None;
        details
    }
}

#[cfg(test)]
mod inline_typography_tests;

#[cfg(test)]
mod paint_failure_tests;
