//! A radio group drawn as joined segments.

use super::{Look, RadioGroup};
use crate::*;

/// A horizontal group of joined buttons with one selected application value.
///
/// Equal-width segments share straight internal edges with no gap. The group's
/// exterior corners use the button theme's radius. Selection is the tab
/// palette's selected fill alone; the group carries no underline or baseline,
/// unlike [`Tabs`](crate::Tabs), whose selected title does. Preferred width
/// fits the widest label in every segment; constrained labels end in an
/// ellipsis within their segment and keep their full names. The entire group is one Tab stop. Arrows wrap over enabled choices;
/// Home/End select endpoints. Pointer selection requires release over the pressed
/// value; unmodified Space/Enter activate on matched release. Escape/focus loss/hiding/removal
/// cancel pending activation. [`Self::new`] binds UI-local selection;
/// [`SegmentedControl::for_parameter`] binds a choice parameter's edit protocol.
///
/// Values must be unique. An absent external value leaves all segments unselected;
/// disabled choices may remain selected externally. Empty/all-disabled groups do
/// not focus. Dynamic choice changes cancel pending input before replacing labels
/// or order. Like other retained controls, bindings update only their dependents;
/// no polling or timers are added. Handles and callbacks stay on the UI thread.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Choice, Element, KeyAction, KeyCode, Runtime, SegmentedControl};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let mode = ui.signal("dark");
/// let group = ui.mount_tree(Element::new("mode", SegmentedControl::new(
///     mode.clone(), [Choice::new("dark", "Dark"), Choice::new("light", "Light")],
/// )?))?;
/// ui.focus(&group)?;
/// ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
/// assert_eq!(mode.get()?, "light");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the control under the same key follows [`RadioGroup`].
#[must_use]
pub struct SegmentedControl<T>(RadioGroup<T>);
description_debug!(SegmentedControl<T>);
impl<T: Clone + Eq + 'static> SegmentedControl<T> {
    /// Creates an enabled group.
    ///
    /// # Errors
    /// Returns [`ChoiceError::DuplicateValue`] when two choices have equal values,
    /// including disabled ones.
    pub fn new(
        value: impl Into<Signal<T>>,
        choices: impl IntoIterator<Item = Choice<T>>,
    ) -> Result<Self, ChoiceError> {
        let value: Signal<T> = value.into();
        let mut group = RadioGroup::new(value, choices)?;
        group.look = Look::Segments;
        Ok(Self(group))
    }
    /// Creates joined segments over reactive choices, with the validation,
    /// ownership, cancellation and redescription rules of [`RadioGroup::bound`].
    pub fn bound(
        value: impl Into<Signal<T>>,
        choices: impl Into<ReadSignal<Vec<Choice<T>>>>,
    ) -> Self {
        let value: Signal<T> = value.into();
        let choices: ReadSignal<Vec<Choice<T>>> = choices.into();
        let mut group = RadioGroup::bound(value, choices);
        group.look = Look::Segments;
        Self(group)
    }
    /// Disables input/focus for the group while still displaying external selection.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts activation and automatic focus with the composition,
    /// cancellation and redescription rules of [`RadioGroup::enabled`].
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.0 = self.0.enabled(permission);
        self
    }
    /// Shows the selection without letting the user change it. Equivalent
    /// to `editable(false)`; a later permission cannot lift it.
    pub fn read_only(self) -> Self {
        self.editable(false)
    }
    /// Restricts editing with a fixed or reactive permission, with the
    /// read-only presentation, composition, cancellation and redescription
    /// rules of [`RadioGroup::editable`].
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        self.0 = self.0.editable(permission);
        self
    }
    /// Calls a UI-thread handler after a local write or remote submission.
    /// A remote submission keeps the proposed selection visible and disables
    /// editing until its outcome. Its base stays unchanged; submission does not
    /// prove external acceptance. The handler runs once with the proposal, not
    /// again for authority correction or rejection. External writes and reselecting
    /// the same value do not call it. A failing handler cannot roll back an already
    /// written value or retained proposal; its error propagates through normal
    /// input recovery, without rollback or event replay. The borrowed value lives
    /// for this call only. The callback must return promptly and may update local
    /// application settings; it is not safe for time-critical producers. By
    /// default there is no handler.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_change(
        mut self,
        handler: impl FnMut(&mut EventContext, &T) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.0.on_change = Some(Box::new(handler));
        self
    }
}
impl SegmentedControl<ChoiceId> {
    /// Creates joined segments bound to a choice parameter, with the rules of
    /// [`RadioGroup::for_parameter`]. `on_change` follows
    /// [`Self::on_change`]: local commit or remote submission.
    pub fn for_parameter(parameter: Parameter<ChoiceId>) -> Self {
        let mut group = RadioGroup::for_parameter(parameter);
        group.look = Look::Segments;
        Self(group)
    }
}
impl<T: Clone + Eq + 'static> Component for SegmentedControl<T> {
    fn presence(&self, children: &[crate::Presence]) -> crate::Presence {
        self.0.presence(children)
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.0.reconcile(next.0)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        self.0.hover_changed(cx, hovered);
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.0.focus_lost(cx)
    }
    fn focus_within_changed(
        &mut self,
        cx: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        self.0.focus_within_changed(cx, within)
    }
    fn focusable(&self) -> bool {
        self.0.focusable()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.0.update(cx)
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        self.0.measure(cx, a)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        self.0.arrange(cx, s)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        self.0.pointer_input(cx, e)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        k: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        self.0.keyboard_event(cx, e, k)
    }
    fn input_reset(&mut self) {
        self.0.input_reset();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.0.paint(p)
    }
    fn inspect(&self) -> ComponentDetails {
        self.0.inspect()
    }
}
