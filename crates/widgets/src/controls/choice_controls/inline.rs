//! A radio group drawn as inline text.

use super::RadioGroup;
use crate::*;

/// An inline exclusive selection with square icon segments for tool modes and
/// editor views, sharing the [`SegmentedControl`] contract.
///
/// Each choice without text, such as one created with [`Choice::icon`], becomes
/// a ControlHeight square; choices with text keep their padded width. Segments
/// are joined without gaps and exterior corners only, the whole group is one Tab
/// stop, arrows wrap over enabled choices, Home/End select endpoints and pointer
/// selection requires release over the pressed value. Every choice carries a
/// name: the hovered choice's name, or the active one's under keyboard focus, is
/// presented as delayed help with the shared tooltip timing, anchored to that
/// segment, so icon-only segments remain nameable. Values, uniqueness, dynamic choices, `on_change`
/// and external-write rules follow [`SegmentedControl`].
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Choice, Element, Icon, InlineChoice, KeyAction, KeyCode, Runtime};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let tool = ui.signal("select");
/// let group = ui.mount_tree(Element::new("tools", InlineChoice::new(
///     tool.clone(),
///     [
///         Choice::icon("select", Icon::Edit, "Select"),
///         Choice::icon("erase", Icon::Delete, "Erase"),
///     ],
/// )?))?;
/// ui.focus(&group)?;
/// ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
/// assert_eq!(tool.get()?, "erase");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the group under the same key follows [`RadioGroup`].
#[must_use]
pub struct InlineChoice<T>(RadioGroup<T>);
description_debug!(InlineChoice<T>);
impl<T: Clone + Eq + 'static> InlineChoice<T> {
    /// Creates an enabled inline group.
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
        group.segmented = true;
        group.inline = true;
        Ok(Self(group))
    }
    /// Creates an inline group over reactive choices, with the validation,
    /// ownership, cancellation and redescription rules of [`RadioGroup::bound`].
    pub fn bound(
        value: impl Into<Signal<T>>,
        choices: impl Into<ReadSignal<Vec<Choice<T>>>>,
    ) -> Self {
        let value: Signal<T> = value.into();
        let choices: ReadSignal<Vec<Choice<T>>> = choices.into();
        let mut group = RadioGroup::bound(value, choices);
        group.segmented = true;
        group.inline = true;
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
    /// Calls a UI-thread handler after a local write or remote submission,
    /// with the rules of [`SegmentedControl::on_change`].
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
impl InlineChoice<ChoiceId> {
    /// Creates an inline group bound to a choice parameter, with the rules of
    /// [`RadioGroup::for_parameter`]. Option labels name the segments and their
    /// help; icon-only presentation needs the signal-bound constructor.
    pub fn for_parameter(parameter: Parameter<ChoiceId>) -> Self {
        let mut group = RadioGroup::for_parameter(parameter);
        group.segmented = true;
        group.inline = true;
        Self(group)
    }
}
impl<T: Clone + Eq + 'static> Component for InlineChoice<T> {
    fn presence(&self, children: &[crate::Presence]) -> crate::Presence {
        self.0.presence(children)
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.0.reconcile(next.0)
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.0.take_children()
    }
    fn child_visible(&self, key: &str) -> bool {
        self.0.child_visible(key)
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        self.0.child_surface(key)
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        r: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.0.dismiss_surface(cx, r)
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
