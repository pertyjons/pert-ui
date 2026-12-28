//! Boolean and typed discrete selection controls.

mod boolean;
mod inline;
mod segmented;

use crate::shared::caption::offered_width;
use crate::*;
use crate::{
    controls::choice::{Options, validate},
    shared::{
        access::Mode,
        bound::Bound,
        chrome::{LineAlign, control_shape, focus_ring, mark_role, paint_line, rounded, text_role},
        control_binding::ValueBinding,
        keys::{activation_key, wrapping_step},
        support::{invalidation, leaf},
        surface::{HelpTimer, arrange_help, shared_help_child},
    },
};
pub use boolean::{Checkbox, Toggle};
pub use inline::InlineChoice;
pub use segmented::SegmentedControl;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// How a group presents its choices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Look {
    /// One row each, with a radio mark.
    Rows,
    /// Joined segments of equal width.
    Segments,
    /// Compact segments as wide as their content, with help.
    InlineSegments,
}
impl Look {
    fn is_segmented(self) -> bool {
        self != Self::Rows
    }
    fn is_inline(self) -> bool {
        self == Self::InlineSegments
    }
}

/// A vertical, single-selection group using stable application values.
///
/// Binds a UI-local `Signal<T>` ([`Self::new`] or [`Self::bound`]) or a choice [`Parameter`]
/// ([`RadioGroup::for_parameter`]), whose specification supplies the options,
/// labels and order. One Tab stop covers the group. Arrows wrap through enabled options; Home/End
/// choose the first/last enabled option. Unmodified Space/Enter select the focused option on
/// matched release. Pointer activation requires release over the pressed value.
/// An external value absent from the choices leaves every option unchecked; the
/// framework never silently rewrites application state. Empty groups cannot focus.
/// A plain label wider than the group ends in an ellipsis and keeps its full name.
/// [`Self::new`] supplies fixed options; [`Self::bound`] follows a dynamic list;
/// [`RadioGroup::for_parameter`] uses the parameter specification exclusively.
/// Dynamic list changes cancel pending activation, so removal/recreation cannot retarget input.
/// Re-describing the group under the same key applies its options, binding,
/// [`on_change`](Self::on_change) handler and enabled state the same way.
/// Escape is consumed only while it cancels an armed activation.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Choice, Element, KeyAction, KeyCode, RadioGroup, Runtime};
/// use std::{cell::Cell, rc::Rc};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let size = ui.signal("m");
/// let changes = Rc::new(Cell::new(0));
/// let counted = changes.clone();
/// let group = RadioGroup::new(
///     size.clone(),
///     [Choice::new("s", "Small"), Choice::new("m", "Medium"), Choice::new("l", "Large")],
/// )?
/// .on_change(move |_, _| {
///     counted.set(counted.get() + 1);
///     Ok(())
/// });
/// let group = ui.mount_tree(Element::new("size", group))?;
/// ui.focus(&group)?;
/// ui.key_input(KeyCode::ArrowDown, KeyAction::Press)?;
/// assert_eq!(size.get()?, "l");
/// assert_eq!(changes.get(), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct RadioGroup<T> {
    look: Look,
    segments: RefCell<Vec<(f32, f32)>>,
    segment_height: Cell<f32>,
    help: HelpTimer,
    help_text: Rc<RefCell<String>>,
    /// The segment under the pointer when the help subject was last taken;
    /// each segment is its own anchor for help after a dismissal.
    help_part: Option<T>,
    /// Whether the pointer moved onto another segment since the last update,
    /// rather than a press or other event changing which one it is over.
    help_moved: bool,
    /// The choice the help anchors to: the one under the pointer, else the
    /// active one.
    help_anchor: Option<T>,
    hovered: Option<T>,
    on_change: Option<SelectionHandler<T>>,
    choices: Options<T>,
    /// Its press is on one of the choices.
    value: Bound<T, T>,
    /// The name and selection last read from a binding whose options
    /// validated: a rebind keeps them, as the last valid presentation, until
    /// the new binding's options validate.
    name: Option<String>,
    selected: Option<T>,
    /// The value binding was replaced and has not yet been read with valid
    /// options, so the active option follows its selection then.
    rebound: bool,
    active: Option<T>,
    row_height: Cell<f32>,
    texts: RefCell<Vec<TextLayout>>,
    /// What the shortened labels show.
    shortened: RefCell<Vec<String>>,
}
description_debug!(RadioGroup<T>);
impl<T: Clone + Eq + 'static> RadioGroup<T> {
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
        let choices: Vec<_> = choices.into_iter().collect();
        validate(&choices)?;
        Ok(Self::with_binding(Rc::new(value), choices.into()))
    }
    fn with_binding(value: Rc<dyn ValueBinding<T>>, choices: Options<T>) -> Self {
        Self {
            look: Look::Rows,
            segments: RefCell::new(Vec::new()),
            segment_height: Cell::new(0.0),
            help: HelpTimer::default(),
            help_text: Rc::new(RefCell::new(String::new())),
            help_part: None,
            help_moved: false,
            help_anchor: None,
            hovered: None,
            on_change: None,
            choices,
            value: Bound::new(value),
            name: None,
            selected: None,
            rebound: false,
            active: None,
            row_height: Cell::new(0.0),
            texts: RefCell::new(Vec::new()),
            shortened: RefCell::default(),
        }
    }
    /// Creates a group over a reactive choice list, read at update rather than construction.
    /// The value and list must belong to the mounted runtime; a foreign binding
    /// fails update with [`RuntimeError::ForeignRuntime`]. Duplicate values fail
    /// with [`RuntimeError::Choice`] holding [`ChoiceError::DuplicateValue`],
    /// preserving the last valid list (empty before the first valid update).
    /// Valid label/order changes retain selection by value and cancel armed input.
    /// Re-describing the same key replaces the binding and choice source.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, Element, RadioGroup, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let value = ui.signal(1);
    /// let choices = ui.signal(vec![Choice::new(1, "One")]);
    /// ui.mount_tree(Element::new("choice", RadioGroup::bound(value, choices.read_only())))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    pub fn bound(
        value: impl Into<Signal<T>>,
        choices: impl Into<ReadSignal<Vec<Choice<T>>>>,
    ) -> Self {
        let value: Signal<T> = value.into();
        let choices: ReadSignal<Vec<Choice<T>>> = choices.into();
        Self::with_binding(Rc::new(value), Options::follow(choices))
    }
    /// Disables editing and automatic focus for the entire group.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts activation and automatic focus with a fixed or reactive permission.
    /// Repeated calls combine restrictions; a fixed denial cannot be lifted on
    /// this description. Parameter editability and each option's availability
    /// remain additional restrictions. Revocation at update cancels armed input;
    /// same-key redescription replaces the permission and fixed denial cancels
    /// immediately. Bindings must belong to the mounted runtime.
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.value.access.enable(permission);
        self
    }
    /// Shows the value without letting the user change it. Equivalent to
    /// `editable(false)`; a later permission cannot lift it.
    pub fn read_only(self) -> Self {
        self.editable(false)
    }
    /// Restricts editing with a fixed or reactive permission; editable by
    /// default. Repeated calls combine restrictions; every condition must
    /// allow, and same-key redescription replaces the permission with the
    /// new description's.
    ///
    /// While editing is denied the control is read-only, exactly as a
    /// read-only parameter makes it: it stays a Tab stop, shows its value at
    /// the text's contrast without the accent, takes no hover or pressed
    /// state, refuses every choice, leaves its keys to the enclosing commands
    /// and reports `read_only` rather than `disabled`. Revoking it, observed
    /// at the next update, cancels armed input without choosing; a fixed
    /// denial in a redescription cancels at once. The binding's own
    /// editability remains an additional restriction, and an unavailable
    /// binding or revoked [`Self::enabled`] still makes the control
    /// unavailable. A binding from another runtime fails the update with
    /// [`RuntimeError::ForeignRuntime`].
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        self.value.access.permit_editing(permission);
        self
    }
    /// Calls a UI-thread handler after a local write or remote submission,
    /// with the rules of [`SegmentedControl::on_change`]. By default there is
    /// no handler.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_change(
        mut self,
        handler: impl FnMut(&mut EventContext, &T) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
    fn select_value(&mut self, cx: &mut EventContext, value: T) -> Result<(), RuntimeError> {
        if self.value.choose(cx, value.clone())?
            && let Some(handler) = &mut self.on_change
        {
            handler(cx, &value)?;
        }
        // A refused or pending choice leaves the value, and so the update that
        // would repaint, unchanged; the focused option still moves.
        if self.active.as_ref() != Some(&value) {
            self.active = Some(value);
            cx.invalidate(Invalidation::Paint);
        }
        Ok(())
    }
    /// The mode of the group. Without a choice to make, it is unavailable.
    fn mode(&self) -> Mode {
        if self.choices.any_enabled() {
            self.value.mode()
        } else {
            Mode::Unavailable
        }
    }
    fn choice_mode(&self, choice: &Choice<T>) -> Mode {
        if choice.enabled {
            self.value.mode()
        } else {
            Mode::Unavailable
        }
    }
    fn enabled_value(&self, value: &T) -> bool {
        self.choices.iter().any(|c| &c.value == value && c.enabled)
    }
    /// The space beside a segment's label at its preferred width. Inline
    /// segments take the inline control's half padding.
    fn segment_padding(&self, metrics: &impl crate::MetricSource) -> f32 {
        crate::ControlBox::new(
            metrics,
            if self.look.is_inline() {
                crate::ControlBoxKind::Inline
            } else {
                crate::ControlBoxKind::Framed
            },
        )
        .padding_x()
    }
    /// The space a segment narrower than its padded label still keeps on both
    /// sides of the text: never more than it has at its preferred width.
    fn segment_margin(&self, metrics: &impl crate::MetricSource) -> f32 {
        metrics
            .metric(MetricRole::IconGap)
            .min(self.segment_padding(metrics))
    }
    /// Preferred segment widths: inline squares for icon-only choices, padded
    /// text otherwise; ordinary segmented controls share the widest segment.
    fn segment_widths(&self, cx: &MeasureContext<'_>) -> Result<Vec<f32>, RuntimeError> {
        let band = cx.metric(MetricRole::ControlHeight);
        let pad = self.segment_padding(cx);
        let mut widths = Vec::with_capacity(self.choices.len());
        let mut widest: f32 = 0.0;
        for c in self.choices.iter() {
            let t = cx.rich_text(c.content(), None, TextStyle::Body)?;
            let width = if self.look.is_inline() && c.content().plain_text().trim().is_empty() {
                band
            } else {
                t.size().width() + 2.0 * pad
            };
            widest = widest.max(width);
            widths.push(width);
        }
        if !self.look.is_inline() {
            widths.iter_mut().for_each(|w| *w = widest);
        }
        Ok(widths)
    }
    fn help_subject(&self) -> String {
        let value = self.hovered.as_ref().or(self.active.as_ref());
        value
            .and_then(|v| self.choices.iter().find(|c| &c.value == v))
            .map(|c| c.label.clone())
            .unwrap_or_default()
    }
    /// Choice `index`'s rectangle, as [`Self::hit`] tests it and painting
    /// draws it since the last arrangement: a segment, or a full-width row.
    /// `None` before the first arrangement.
    fn choice_rect(&self, index: usize) -> Option<Rect> {
        let segments = self.segments.borrow();
        if self.look.is_segmented() {
            let (start, width) = *segments.get(index)?;
            Rect::new(start, 0.0, width, self.segment_height.get()).ok()
        } else {
            let height = self.row_height.get();
            let width = segments.last().map(|(start, width)| start + width)?;
            (height > 0.0)
                .then(|| Rect::new(0.0, index as f32 * height, width, height).ok())
                .flatten()
        }
    }
    fn hit(&self, cx: &EventContext, e: PointerEvent) -> Option<T> {
        if !cx.pointer_inside() || self.row_height.get() <= 0.0 {
            return None;
        }
        let local = cx.to_local(e.position())?;
        let index = if self.look.is_segmented() {
            self.segments
                .borrow()
                .iter()
                .position(|(start, width)| local.x() >= *start && local.x() < start + width)?
        } else {
            (local.y() / self.row_height.get()).floor() as usize
        };
        self.choices
            .get(index)
            .filter(|c| c.enabled)
            .map(|c| c.value.clone())
    }
}
impl RadioGroup<ChoiceId> {
    /// Creates a group bound to a choice parameter. The specification supplies
    /// the options, labels and order, and replacing it updates them, cancelling
    /// pending input; selection follows the identity, never an index.
    ///
    /// Choosing a different option is one begin/commit pair at the revision
    /// observed when the interaction started; a revision change in between
    /// cancels the activation instead of retargeting it. Choosing the selected
    /// option is a no-op. A read-only parameter is shown and takes focus
    /// without accepting edits; the group is disabled while the parameter is
    /// unavailable, faulted, or has pending/unknown/disconnected remote authority.
    /// The specification is the only option source. A parameter-bound control
    /// cannot be given a separate list; use [`Self::bound`] with a local signal
    /// for an application-owned dynamic list.
    ///
    /// ```compile_fail
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, ChoiceId, Parameter, RadioGroup, ReadSignal};
    /// fn conflicting(parameter: Parameter<ChoiceId>, options: ReadSignal<Vec<Choice<ChoiceId>>>) {
    ///     let _ = RadioGroup::for_parameter(parameter).choices(options);
    /// }
    /// ```
    pub fn for_parameter(parameter: Parameter<ChoiceId>) -> Self {
        Self::with_binding(Rc::new(parameter), Vec::new().into())
    }
}
impl<T: Clone + Eq + 'static> Component for RadioGroup<T> {
    fn presence(&self, _: &[crate::Presence]) -> crate::Presence {
        if self.choices.is_empty() {
            crate::Presence::Empty
        } else {
            crate::Presence::Shown
        }
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            look,
            on_change,
            choices,
            value,
            segments: _,
            segment_height: _,
            help: _,
            help_text: _,
            help_part: _,
            help_moved: _,
            help_anchor: _,
            hovered: _,
            name: _,
            selected: _,
            rebound: _,
            active: _,
            row_height: _,
            texts: _,
            shortened: _,
        } = next;
        // The wrapper type fixes the presentation; it never changes here.
        debug_assert_eq!(look, self.look);
        self.on_change = on_change;
        // Another binding supplies its option list and name at the next
        // update. Until that list validates, the old name and selection stay
        // shown.
        let change = self.value.reconcile(value);
        self.rebound |= change.rebound;
        let supplied = self.value.binding.supplies_options();
        let layout = self.choices.reconcile(choices, supplied) || change.rebound;
        if layout {
            self.value.press.end();
        }
        if layout || !self.value.mode().is_editable() {
            self.hovered = None;
        }
        invalidation(layout, change.access)
    }
    fn take_children(&mut self) -> Vec<Element> {
        if self.look.is_inline() {
            vec![shared_help_child(self.help_text.clone())]
        } else {
            Vec::new()
        }
    }
    fn child_visible(&self, key: &str) -> bool {
        key != "help" || self.help.shown()
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.help.dismiss();
        Ok(())
    }
    fn focus_within_changed(
        &mut self,
        _: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        if !within {
            self.help.focus_left();
        }
        Ok(())
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        // The focused recipient hears of its own exit here, not through
        // `focus_within_changed`.
        self.help.focus_left();
        self.cancel_input(cx);
        Ok(())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.hovered.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn focusable(&self) -> bool {
        self.mode().is_available()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let mut reading = self.value.read(cx)?;
        let same_choices = !self.choices.read(cx, reading.options.take())?;
        if !same_choices {
            cx.request_layout();
        }
        let same_revision = self.value.accept(cx, &reading)?;
        // A press is canceled rather than given another choice or revision.
        let editable = self.value.mode().is_editable();
        self.value
            .press
            .settle(cx, editable && same_revision && same_choices);
        if !editable || !same_choices {
            self.hovered = None;
        }
        self.name = reading.name;
        let selected = reading.value;
        if std::mem::take(&mut self.rebound) || self.selected.as_ref() != Some(&selected) {
            self.active = Some(selected.clone());
        }
        self.selected = Some(selected);
        if self.active.as_ref().is_none_or(|v| !self.enabled_value(v)) {
            self.active = self
                .choices
                .iter()
                .find(|c| c.enabled)
                .map(|c| c.value.clone());
        }
        if self.look.is_inline() {
            let subject = self.help_subject();
            // Segments are compared by value: two may share a label.
            let other_part = self.hovered.is_some() && self.hovered != self.help_part;
            if *self.help_text.borrow() != subject || other_part {
                *self.help_text.borrow_mut() = subject;
                if other_part && std::mem::take(&mut self.help_moved) {
                    // The pointer moved to another segment.
                    self.help.retarget();
                } else {
                    self.help.restart();
                }
            }
            self.help_moved = false;
            self.help_part.clone_from(&self.hovered);
            // Help anchors to the segment it names, which arrangement gives.
            let anchor = self.hovered.clone().or_else(|| self.active.clone());
            if anchor != self.help_anchor {
                self.help_anchor = anchor;
                cx.request_layout();
            }
            let (hovered, focused) = (cx.hovered(), cx.focus_within());
            self.help.update(cx, hovered, focused)?;
        }
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        if self.choices.is_empty() {
            return Ok(Size::ZERO);
        }
        let mut width: f32 = 0.0;
        let control = crate::ControlBox::new(cx, crate::ControlBoxKind::Framed);
        let mut height = control.minimum_height();
        for c in self.choices.iter() {
            let t = cx.rich_text(c.content(), None, TextStyle::Body)?;
            width = width.max(t.size().width());
            height = height.max(control.height(t.size().height()));
        }
        if self.look.is_segmented() {
            let widths = self.segment_widths(cx)?;
            return Ok(Size::new(
                offered_width(widths.iter().sum::<f32>(), available),
                height,
            )?);
        }
        Ok(Size::new(
            offered_width(
                width
                    + cx.metric(MetricRole::IconSize)
                    + cx.metric(MetricRole::IconGap)
                    + 2.0 * cx.metric(MetricRole::ControlPaddingX),
                available,
            ),
            height * self.choices.len() as f32,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if !self.look.is_inline() {
            leaf(cx)?;
        }
        let mut text: Vec<_> = self
            .choices
            .iter()
            .map(|c| {
                cx.measurement()
                    .rich_text(c.content(), None, TextStyle::Body)
            })
            .collect::<Result<_, _>>()?;
        let control = crate::ControlBox::new(cx.measurement(), crate::ControlBoxKind::Framed);
        self.row_height
            .set(text.iter().fold(control.minimum_height(), |h, t| {
                h.max(control.height(t.size().height()))
            }));
        let widths = if self.look.is_inline() {
            let mut widths = self.segment_widths(cx.measurement())?;
            share_width(&mut widths, size.width());
            widths
        } else {
            vec![size.width() / self.choices.len().max(1) as f32; self.choices.len()]
        };
        // What painting leaves each label.
        let m = cx.measurement();
        let around = if self.look.is_segmented() {
            2.0 * self.segment_margin(m)
        } else {
            2.0 * m.metric(MetricRole::ControlPaddingX)
                + m.metric(MetricRole::IconSize).min(self.row_height.get())
                + m.metric(MetricRole::IconGap)
        };
        let mut shortened = Vec::new();
        for ((text, choice), width) in text.iter_mut().zip(self.choices.iter()).zip(&widths) {
            let room = if self.look.is_segmented() {
                *width
            } else {
                size.width()
            };
            let (fitted, shown) = crate::shared::caption::fit_line(
                m,
                choice.content(),
                None,
                None,
                (room - around).max(0.0),
                TextStyle::Body,
            )?;
            *text = fitted;
            shortened.extend(shown);
        }
        self.shortened.replace(shortened);
        let mut x = 0.0;
        *self.segments.borrow_mut() = widths
            .into_iter()
            .map(|width| {
                let start = x;
                x += width;
                (start, width)
            })
            .collect();
        self.segment_height.set(size.height());
        *self.texts.borrow_mut() = text;
        if cx.is_empty() {
            return Ok(());
        }
        let anchor = self
            .help_anchor
            .as_ref()
            .and_then(|value| self.choices.iter().position(|c| &c.value == value))
            .and_then(|index| self.choice_rect(index));
        if let Some(anchor) = anchor {
            cx.set_help_anchor(anchor);
        }
        arrange_help(cx, size)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let usable = self.mode().is_editable();
        let over = self.hit(cx, e).filter(|_| e.kind() != PointerKind::Leave);
        if usable && self.look.is_segmented() && self.hovered != over {
            self.hovered.clone_from(&over);
            // A refresh after layout is not the pointer moving.
            self.help_moved |= e.kind() == PointerKind::Move && !e.is_refresh();
            cx.invalidate(Invalidation::Paint);
        }
        let (chosen, outcome) = self.value.press.pointer_on(cx, e, usable, over)?;
        if let Some(value) = chosen {
            self.select_value(cx, value)?;
        }
        Ok(outcome)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(e);
        if !self.mode().is_editable() {
            return Ok(InputOutcome::Ignored);
        }
        if activation_key(control) {
            let (activated, outcome) = self.value.press.keyboard(cx, e, keys, true);
            if activated && let Some(value) = self.active.clone() {
                self.select_value(cx, value)?;
            }
            return Ok(outcome);
        }
        // Modified navigation keys are left to command bindings.
        if !matches!(
            control,
            KeyCode::ArrowUp
                | KeyCode::ArrowLeft
                | KeyCode::ArrowDown
                | KeyCode::ArrowRight
                | KeyCode::Home
                | KeyCode::End
        ) || keys.chord_modifiers(e) != Modifiers::default()
        {
            return Ok(InputOutcome::Ignored);
        }
        if matches!(
            e.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            let enabled: Vec<_> = self
                .choices
                .iter()
                .filter(|c| c.enabled)
                .map(|c| c.value.clone())
                .collect();
            if enabled.is_empty() {
                return Ok(InputOutcome::Handled);
            }
            let index = self
                .active
                .as_ref()
                .and_then(|v| enabled.iter().position(|x| x == v))
                .unwrap_or(0);
            let next = match control {
                KeyCode::Home => 0,
                KeyCode::End => enabled.len() - 1,
                KeyCode::ArrowUp | KeyCode::ArrowLeft => wrapping_step(index, enabled.len(), false),
                _ => wrapping_step(index, enabled.len(), true),
            };
            self.select_value(cx, enabled[next].clone())?;
        }
        Ok(InputOutcome::Handled)
    }
    fn input_reset(&mut self) {
        self.value.press.reset();
        self.hovered = None;
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        if self.look.is_segmented() {
            return self.paint_segments(p);
        }
        let h = self.row_height.get();
        let side = p.metric(MetricRole::IconSize).min(h);
        let x = p.metric(MetricRole::ControlPaddingX);
        for (i, (c, text)) in self
            .choices
            .iter()
            .zip(self.texts.borrow().iter())
            .enumerate()
        {
            let top = i as f32 * h;
            let mode = self.choice_mode(c);
            let checked = self.selected.as_ref() == Some(&c.value);
            let rect = Rect::new(x, top + (h - side) / 2.0, side, side)?;
            let color = p.color(mark_role(mode, checked));
            let stroke = (p.metric(MetricRole::BorderWidth) * 2.0).min(side / 2.0);
            p.stroke_shape(rect, rounded(side / 2.0)?, Length::new(stroke)?, color)?;
            if checked {
                let dot = side / 2.0;
                p.fill_shape(
                    Rect::new(x + (side - dot) / 2.0, top + (h - dot) / 2.0, dot, dot)?,
                    rounded(dot / 2.0)?,
                    color,
                )?;
            }
            let text_x = x + side + p.metric(MetricRole::IconGap);
            let right = (size.width() - x).max(text_x);
            let clip = Rect::new(text_x, top, (right - text_x).max(0.0), h)?;
            paint_line(p, text, clip, LineAlign::Left, p.color(text_role(mode)))?;
            if self.value.press.focused() && self.active.as_ref() == Some(&c.value) {
                focus_ring(p, Rect::new(0.0, top, size.width(), h)?)?;
            }
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        let mode = self.mode();
        mode.report(&mut d);
        d.properties.insert(
            "options".into(),
            InspectValue::Number(self.choices.len() as f64),
        );
        crate::shared::caption::report_fits(&self.shortened.borrow(), &mut d);
        let chosen = self
            .choices
            .iter()
            .position(|c| self.selected.as_ref() == Some(&c.value));
        if let Some(c) = chosen.map(|index| &self.choices[index]) {
            d.properties
                .insert("selected".into(), InspectValue::Text(c.label.clone()));
        }
        d.semantics = Some(
            Semantics::new(if self.look.is_segmented() {
                SemanticRole::SegmentedChoice
            } else {
                SemanticRole::RadioGroup
            })
            .name(self.name.as_deref().unwrap_or_default())
            .value(SemanticValue::Choice {
                selected: chosen,
                count: self.choices.len(),
                label: chosen.map(|index| self.choices[index].label.clone()),
                // These controls show no group headings.
                group: None,
            })
            .items(self.choices.iter().enumerate().map(|(index, choice)| {
                let item = SemanticItem::new(choice.label.as_str())
                    .selected(chosen == Some(index))
                    .disabled(!self.choice_mode(choice).is_editable())
                    .action(SemanticAction::Select);
                match self.choice_rect(index) {
                    Some(rect) => item.local_bounds(rect),
                    None => item,
                }
            }))
            .read_only(mode.is_read_only())
            .disabled(!mode.is_available())
            .actions(mode.is_editable().then_some(SemanticAction::Select))
            .provides_help(self.look.is_inline()),
        );
        if self.look.is_inline() {
            d.properties
                .insert("help_open".into(), InspectValue::Bool(self.help.shown()));
            d.properties.insert(
                "help_text".into(),
                InspectValue::Text(self.help_text.borrow().clone()),
            );
        }
        d
    }
}

/// Narrows the widest of `widths` to one common width, so that together they
/// take no more than `total`. Narrower ones keep their width while they can.
fn share_width(widths: &mut [f32], total: f32) {
    if widths.iter().sum::<f32>() <= total {
        return;
    }
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut rest = total.max(0.0);
    let mut limit = 0.0;
    for (index, width) in sorted.iter().enumerate() {
        limit = rest / (sorted.len() - index) as f32;
        if *width > limit {
            break;
        }
        rest -= width;
    }
    widths
        .iter_mut()
        .for_each(|width| *width = width.min(limit));
}

type SelectionHandler<T> = Box<dyn FnMut(&mut EventContext, &T) -> Result<(), RuntimeError>>;

impl<T: Clone + Eq + 'static> RadioGroup<T> {
    fn paint_segments(&self, p: &mut Painter) -> Result<(), DrawError> {
        let segments = self.segments.borrow();
        let height = self.segment_height.get();
        let total = segments.last().map_or(0.0, |(x, w)| x + w);
        let group = Rect::new(0.0, 0.0, total, height)?;
        let shape = control_shape(p)?;
        // A read-only or disabled group takes the outlined frame of an
        // inactive Select; only the disabled one's text is muted.
        let inactive = !self.mode().is_editable();
        for (index, (choice, text)) in self
            .choices
            .iter()
            .zip(self.texts.borrow().iter())
            .enumerate()
        {
            let Some(&(x, width)) = segments.get(index) else {
                break;
            };
            let border = p.metric(MetricRole::BorderWidth).min(width).min(height);
            let rect = Rect::new(x, 0.0, width, height)?;
            let selected = self.selected.as_ref() == Some(&choice.value);
            let mode = self.choice_mode(choice);
            // Clip one shared rounded silhouette per segment: exterior corners
            // follow buttons while internal edges remain straight and joined.
            p.with_clip(rect, |p| -> Result<(), DrawError> {
                p.fill_shape(
                    group,
                    shape,
                    p.color(if selected {
                        ColorRole::TabSelected
                    } else if mode.is_editable() && self.hovered.as_ref() == Some(&choice.value) {
                        ColorRole::SurfaceHover
                    } else if inactive {
                        ColorRole::Surface
                    } else {
                        ColorRole::Tab
                    }),
                )?;
                if inactive {
                    p.stroke_shape(
                        group,
                        shape,
                        Length::new(p.metric(MetricRole::BorderWidth))?,
                        p.color(ColorRole::Outline),
                    )?;
                }
                if index > 0 {
                    p.with_clip(Rect::new(x, 0.0, border, height)?, |p| {
                        p.fill_shape(group, shape, p.color(ColorRole::Outline))
                    })?;
                }
                let color = p.color(if mode.is_available() {
                    ColorRole::OnTab
                } else {
                    ColorRole::Muted
                });
                // A label that does not fit keeps its start and leaves the
                // segment's edges clear.
                let margin = self.segment_margin(p).min(width / 2.0);
                let inner = Rect::new(x + margin, 0.0, width - 2.0 * margin, height)?;
                paint_line(p, text, inner, LineAlign::Center, color)?;
                if self.value.press.focused() && self.active.as_ref() == Some(&choice.value) {
                    let mut outline = shape;
                    if index > 0 {
                        outline = outline
                            .with_corner(crate::CornerPosition::TopLeft, crate::Corner::SQUARE)
                            .with_corner(crate::CornerPosition::BottomLeft, crate::Corner::SQUARE);
                    }
                    if index + 1 < segments.len() {
                        outline = outline
                            .with_corner(crate::CornerPosition::TopRight, crate::Corner::SQUARE)
                            .with_corner(crate::CornerPosition::BottomRight, crate::Corner::SQUARE);
                    }
                    p.focus_ring(rect, outline)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}
