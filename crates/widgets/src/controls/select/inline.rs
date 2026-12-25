//! A select drawn as inline text.

use super::Select;
use crate::*;

/// An inline dropdown: a caption, the current choice and a chevron on one
/// ControlHeight row without a field frame, opening the [`Select`] list.
///
/// The secondary caption uses [`TextStyle::Caption`]; the choice uses
/// [`TextStyle::Body`]. They share one text baseline.
///
/// The anchor reserves the widest option, or an explicit [`Self::width_hint`], so
/// changing the value never moves neighbors. Hover shows `SurfaceHover`; rest is
/// frameless like other toolbar content. Unmodified Enter/Space, an arrow, the Menu key
/// or Shift+F10 opens the list, as `Select` does; the closed anchor never
/// changes the committed value, so scrolling past a toolbar cannot change a
/// setting. Tentative highlight
/// versus committed selection, retained list scrolling, dynamic choices,
/// disabled entries and unknown-value placeholders follow [`Select`].
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Choice, Element, FocusDirection, InlineSelect, KeyAction, KeyCode, Runtime};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let snap = ui.signal("1/4");
/// let select = InlineSelect::new(&ui, snap.clone(),
///     [Choice::new("1/4", "1/4"), Choice::new("1/8", "1/8")])?.label("Snap");
/// ui.mount_tree(Element::new("snap", select))?;
/// ui.focus_next(FocusDirection::Forward)?; // the anchor is the first Tab stop
/// ui.key_input(KeyCode::ArrowDown, KeyAction::Press)?; // opens the list
/// assert_eq!(snap.get()?, "1/4"); // nothing committed until chosen
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the dropdown under the same key follows [`Select`].
/// `InlineSelect` shows no delayed tooltip help of its own; wrap it in
/// [`Tooltip`](crate::Tooltip) when help is needed.
#[must_use]
pub struct InlineSelect<T>(Select<T>);
description_debug!(InlineSelect<T>);
impl<T: Clone + Eq + 'static> InlineSelect<T> {
    /// Creates a closed inline dropdown.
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
        let mut select = Select::new(ui, value, options)?;
        if let Some(anchor) = &mut select.anchor {
            anchor.inline = true;
        }
        Ok(Self(select))
    }
    /// Sets the leading caption, empty by default. Its plain text is the
    /// anchor's accessible name; without a caption, or with an empty one, a
    /// dropdown made with [`Self::for_parameter`] is named after the parameter.
    ///
    /// The caption is a [`TextSource`]: fixed plain or rich text, or a binding
    /// the row follows. A binding is read in the anchor's update and
    /// remeasures it when it changes; describing the row again with the same
    /// binding keeps the text already read.
    pub fn label(mut self, label: impl Into<TextSource>) -> Self {
        if let Some(anchor) = &mut self.0.anchor {
            anchor.label = Caption::new(label);
        }
        self
    }
    /// Reserves width for this example text instead of the widest option.
    pub fn width_hint(mut self, hint: impl Into<String>) -> Self {
        if let Some(anchor) = &mut self.0.anchor {
            anchor.hint = Some(hint.into());
        }
        self
    }
    /// Creates a closed inline dropdown over reactive options, with the owner,
    /// validation and redescription rules of [`Select::bound`].
    pub fn bound(
        ui: &impl crate::StateOwner,
        value: impl Into<Signal<T>>,
        options: impl Into<ReadSignal<Vec<Choice<T>>>>,
    ) -> Self {
        let value: Signal<T> = value.into();
        let options: ReadSignal<Vec<Choice<T>>> = options.into();
        let mut select = Select::bound(ui, value, options);
        if let Some(anchor) = &mut select.anchor {
            anchor.inline = true;
        }
        Self(select)
    }
    /// Replaces the text shown for an unknown value, as [`Select::placeholder`]:
    /// fixed or rich text, a binding or a string-table role.
    pub fn placeholder(mut self, placeholder: impl Into<TextSource>) -> Self {
        self.0 = self.0.placeholder(placeholder);
        self
    }
    /// Excludes the anchor from automatic focus and user activation, with the
    /// open-list rules of [`Select::disabled`].
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Reports successful user writes or remote submissions as [`Select::on_change`].
    /// Runs after closing; errors do not undo the write. The callback context belongs
    /// to the closing list; work queued with [`EventContext::defer`] runs after it
    /// has closed.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_change(
        mut self,
        handler: impl FnMut(&mut EventContext, &T) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.0 = self.0.on_change(handler);
        self
    }
    /// Restricts activation and focus, using the permission composition,
    /// cancellation and open-list rules of [`Select::enabled`].
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.0 = self.0.enabled(permission);
        self
    }
    /// Shows the value without letting the user open the list. Equivalent
    /// to `editable(false)`; a later permission cannot lift it.
    pub fn read_only(self) -> Self {
        self.editable(false)
    }
    /// Restricts editing with a fixed or reactive permission, with the
    /// read-only presentation, composition, cancellation and open-list rules
    /// of [`Select::editable`].
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        self.0 = self.0.editable(permission);
        self
    }
}
impl InlineSelect<ChoiceId> {
    /// Creates a closed inline dropdown bound to a choice parameter, with the
    /// rules of [`Select::for_parameter`]. A caption from [`Self::label`]
    /// replaces the specification's name as the accessible name.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    pub fn for_parameter(ui: &impl crate::StateOwner, parameter: Parameter<ChoiceId>) -> Self {
        let mut select = Select::for_parameter(ui, parameter);
        if let Some(anchor) = &mut select.anchor {
            anchor.inline = true;
        }
        Self(select)
    }
}
impl<T: Clone + Eq + 'static> Component for InlineSelect<T> {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.0.reconcile(next.0)
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.0.take_children()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.0.update(cx)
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
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        self.0.measure(cx, a)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        self.0.measure_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        self.0.arrange(cx, s)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        k: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        self.0.keyboard_event(cx, e, k)
    }
    fn inspect(&self) -> ComponentDetails {
        self.0.inspect()
    }
}
