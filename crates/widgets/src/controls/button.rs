//! A push button.

use crate::*;
use crate::{
    ActivationState,
    shared::{
        caption::adorned_content,
        chrome::{Painted, control_frame},
        keys::{activation_key, key_result, pointer_result},
        support::centered,
    },
};
use std::cell::RefCell;

pub(crate) type ActivateFn = Box<dyn FnMut(&mut EventContext) -> Result<(), RuntimeError>>;
/// A standard action button with pointer capture, visible focus and keyboard activation.
///
/// Default is enabled, at least 64×32 logical pixels at Standard density, with body text and themed
/// padding and a themed action surface distinct from panels/tabs while enabled.
/// A plain caption wider than the button ends in an ellipsis beside its icons;
/// styled text clips ([`TextOverflow`](crate::TextOverflow)). The name keeps the full text,
/// and inspection reports `truncated` and the text `shown`.
/// A disabled framed button uses the neutral inactive-control frame: `Surface`
/// fill, `Muted` content and an inward `Outline` at `BorderWidth`, with the same
/// size and corner radius. These roles are shared with fields and panels;
/// an override of the Button palette color also reaches other surfaces using that token. A zero border width omits
/// the outline; a width reaching half the smaller extent fills the shape, as
/// for an editable field's frame. Custom themes own their contrast choices.
/// Disabled [`Select`](crate::Select) and
/// [`MultiSelect`](crate::MultiSelect) anchors use the same frame.
///
/// Enabled frames inherit [`PaintGroup::ControlSurface`](crate::PaintGroup::ControlSurface).
/// Override a [`PaintRole`](crate::PaintRole) for one frame state. The disabled
/// frame accepts its own override and retains the inactive outline.
///
/// Inspection reports the paints the button last used in its box model:
/// `background` and `border` for a painted frame, `foreground` for its
/// caption. They are absent before the first paint and stay as painted until
/// the next paint replaces them; a frameless button reports a background only
/// while hover or a press paints its frame. Inspecting computes nothing.
/// Matching primary-button release inside activates once; release outside,
/// Escape or context loss cancels. Unmodified Enter/Space activate on matched release, ignoring
/// OS repeats. Whichever of the pointer and a key arms first owns the gesture and
/// the other is ignored until it ends, so one gesture activates at most once, as
/// for the choice controls. The UI-thread callback may write bindings; failures
/// propagate.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Button, Element, KeyAction, KeyCode, Runtime};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let saved = ui.signal(0);
/// let count = saved.clone();
/// let button = ui.mount_tree(Element::new(
///     "save",
///     Button::new("Save", move |_| count.set(count.get()? + 1)),
/// ))?;
/// ui.focus(&button)?;
/// // Enter activates on its matched release.
/// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
/// assert_eq!(saved.get()?, 0);
/// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
/// assert_eq!(saved.get()?, 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the button under the same key applies its text or text
/// binding, leading/trailing adornments, icon-only and frameless presentation,
/// enablement and action; hover
/// and an armed activation are retained while it stays enabled. Buttons show
/// no delayed tooltip help of their own; wrap them in [`Tooltip`](crate::Tooltip)
/// (or [`Tooltip::command`](crate::Tooltip::command)) when help is needed.
#[must_use]
pub struct Button {
    /// The caption, or an icon-only button's action name.
    caption: Caption,
    /// The icon of an icon-only button, shown instead of the caption.
    icon: Option<IconSource>,
    action: ActivateFn,
    enabled: bool,
    enablement: Permission,
    input: ActivationState,
    cancel_pending: bool,
    prepared: RefCell<Option<TextLayout>>,
    frameless: bool,
    /// The paints the last frame used, which inspection reports; `None`
    /// before the first paint.
    painted: RefCell<Option<Painted>>,
}
description_debug!(Button);

impl Button {
    /// Creates an enabled button showing `text`; the callback expresses
    /// application intent.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// The text is a [`TextSource`]: fixed plain or rich content, or a
    /// binding the caption follows, for example a translated caption. Explicit
    /// [`Self::leading_icon`] and [`Self::trailing_icon`] slots stay when the
    /// caption changes; icons inside rich content are part of the caption.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Button, Icon, RichText, Runtime};
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let caption = ui.signal(String::from("Save"));
    /// let save = Button::new(caption.read_only(), |_| Ok(())).leading_icon(Icon::Check);
    /// let rich = Button::new(RichText::from("Undo").trailing_icon(Icon::Undo), |_| Ok(()));
    /// ```
    pub fn new(
        text: impl Into<TextSource>,
        action: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            caption: Caption::new(text),
            icon: None,
            action: Box::new(action),
            enabled: true,
            enablement: Permission::allowed(),
            input: ActivationState::default(),
            cancel_pending: false,
            prepared: RefCell::new(None),
            frameless: false,
            painted: RefCell::new(None),
        }
    }
    /// Creates an icon-only button with a human-readable action name for inspection.
    /// It measures a ControlHeight square; a leading or trailing icon added
    /// to it widens it by the icons and the control's padding. Wrap in `Tooltip` to also show the
    /// action name on hover/focus; the name is independent of the icon's appearance.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// The name is a [`TextSource`]; a binding keeps the name current, for
    /// example when the application installs translated strings, and only its
    /// plain text is used. Re-describing the button can change its icon while
    /// keeping the same name binding.
    pub fn icon(
        icon: impl Into<IconSource>,
        name: impl Into<TextSource>,
        action: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            icon: Some(icon.into()),
            ..Self::new(name, action)
        }
    }
    /// Creates a button that invokes a registered command, showing the command's
    /// name and, when set through
    /// [`Runtime::set_command_icon`](crate::Runtime::set_command_icon), its icon
    /// in the leading icon slot, as [`MenuItem::command`](crate::MenuItem::command)
    /// does for a menu row. A later [`Self::leading_icon`] replaces that slot.
    ///
    /// Timing class of `on_receipt`: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input); the command itself runs at its invocation.
    ///
    /// A command whose availability is a simple binding from
    /// [`Runtime::command_enabled_signal`](crate::Runtime::command_enabled_signal)
    /// disables the button with it, and a later [`Self::enabled`] combines with
    /// that binding through [`Permission::and`]. The binding and icon are the
    /// ones the command has when the button is built: describe the button again
    /// after replacing them. A contextual predicate from
    /// [`Runtime::command_enabled`](crate::Runtime::command_enabled) depends on
    /// the target, so such a button stays enabled and a refusal arrives in the
    /// receipt as [`CommandOutcome::Disabled`](crate::CommandOutcome::Disabled).
    ///
    /// Activation, by pointer release or keyboard, captures
    /// [`EventContext::command_context`] with [`CommandSource::Button`](crate::CommandSource::Button)
    /// at that moment and queues the command through
    /// [`EventContext::invoke_command`]; the next flush revalidates the target,
    /// scope, modality and enabled state before the command runs once.
    /// `on_receipt` receives each invocation's [`CommandReceipt`](crate::CommandReceipt) on the
    /// UI thread, so a refusal or failure is reported rather than lost; a full
    /// command queue is the activation's error. Neither the command nor the
    /// handler is replayed after a failure. Same-key redescription replaces the
    /// command, the handler and this description's restrictions, as for any
    /// button. [`Self::command_icon`] builds the same button with an icon in
    /// place of the name, and [`Tooltip::command`](crate::Tooltip::command)
    /// shows the command's name and shortcut on hover or focus.
    ///
    /// # Errors
    /// `StaleCommand` if the command is no longer registered.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Button, CommandScope, Element, KeyChord, KeyCode, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let play = ui.register_command("Play", CommandScope::Application,
    ///     vec![KeyChord::named(KeyCode::Space)], |_, _| Ok(()))?;
    /// let button = Button::command(&ui, &play, |_, receipt| {
    ///     let _status = receipt.status(); // pending until the next flush
    ///     Ok(())
    /// })?;
    /// ui.mount_tree(Element::new("play", button))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn command(
        ui: &crate::Runtime,
        command: &crate::CommandId,
        on_receipt: impl FnMut(&mut EventContext, crate::CommandReceipt) -> Result<(), RuntimeError>
        + 'static,
    ) -> Result<Self, RuntimeError> {
        let mut button = Self::command_base(ui, command, on_receipt)?;
        if let Some(icon) = ui.command_icon(command)? {
            button = button.leading_icon(icon);
        }
        Ok(button)
    }
    fn command_base(
        ui: &crate::Runtime,
        command: &crate::CommandId,
        mut on_receipt: impl FnMut(&mut EventContext, crate::CommandReceipt) -> Result<(), RuntimeError>
        + 'static,
    ) -> Result<Self, RuntimeError> {
        let id = command.clone();
        let mut button = Self::new(ui.command_name(command)?, move |cx| {
            let context = cx.command_context(crate::CommandSource::Button);
            let receipt = cx.invoke_command(&id, context)?;
            on_receipt(cx, receipt)
        });
        if let Some(enabled) = ui.command_enabled_binding(command)? {
            button = button.enabled(enabled);
        }
        Ok(button)
    }
    /// Creates an icon-only button that invokes a registered command: the
    /// button of [`Self::command`], with its activation, enabled binding,
    /// receipts and errors, showing `icon` instead of the command's name. The
    /// name remains the button's accessible name, as for [`Self::icon`], and
    /// any icon set with
    /// [`Runtime::set_command_icon`](crate::Runtime::set_command_icon) is not
    /// added as a second leading icon. Wrap it in
    /// [`Tooltip::command`](crate::Tooltip::command) to show the name and the
    /// command's shortcut as help.
    ///
    /// Timing class of `on_receipt`: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input); the command itself runs at its invocation.
    ///
    /// # Errors
    /// `StaleCommand` if the command is no longer registered.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Button, CommandScope, Element, Icon, KeyChord, Runtime, Tooltip};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let undo = ui.register_command("Undo", CommandScope::Application,
    ///     vec![KeyChord::primary('z')], |_, _| Ok(()))?;
    /// let can_undo = ui.signal(false);
    /// ui.command_enabled_signal(&undo, can_undo.read_only())?;
    /// let button = Button::command_icon(&ui, &undo, Icon::Undo, |_, _| Ok(()))?.frameless();
    /// let help = Tooltip::command(&ui, Element::new("undo", button), &undo)?;
    /// ui.mount_tree(Element::new("undo-help", help))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn command_icon(
        ui: &crate::Runtime,
        command: &crate::CommandId,
        icon: impl Into<IconSource>,
        on_receipt: impl FnMut(&mut EventContext, crate::CommandReceipt) -> Result<(), RuntimeError>
        + 'static,
    ) -> Result<Self, RuntimeError> {
        Ok(Self {
            icon: Some(icon.into()),
            ..Self::command_base(ui, command, on_receipt)?
        })
    }
    /// Removes the resting fill so this button sits directly on its parent surface.
    /// Text/icon padding, minimum size, input and focus behavior remain unchanged.
    /// Hover and press use the normal transient fills; keyboard focus remains
    /// outlined. Useful for icon actions in title bars and toolbars. Default false.
    /// A disabled frameless button keeps only its `Muted` content, without the
    /// neutral fill or outline of a disabled framed button.
    pub fn frameless(mut self) -> Self {
        self.frameless = true;
        self
    }
    /// Sets the leading icon with a themed gap, preserved across caption updates.
    /// Repeated calls replace this slot; compose multiple icons in [`RichText`].
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.leading = Some(icon.into());
        self
    }
    /// Sets the trailing icon with a themed gap, preserved across caption updates.
    /// Repeated calls replace this slot; compose multiple icons in [`RichText`].
    pub fn trailing_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.trailing = Some(icon.into());
        self
    }
    fn display_content(&self) -> std::borrow::Cow<'_, RichText> {
        match &self.icon {
            Some(icon) => std::borrow::Cow::Owned(
                adorned_content(
                    &RichText::new().icon(icon.clone()),
                    self.caption.leading.as_ref(),
                    self.caption.trailing.as_ref(),
                )
                .into_owned(),
            ),
            None => self.caption.display(),
        }
    }
    fn minimum_width(&self, cx: &MeasureContext<'_>) -> f32 {
        cx.metric(if self.icon.is_some() {
            MetricRole::ControlHeight
        } else {
            MetricRole::ControlWidth
        })
    }
    /// Disables activation and automatic focus for this description.
    /// Equivalent to `enabled(false)`; later permissions cannot lift the denial.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts activation with a fixed or reactive permission. Enabled by default.
    /// Repeated calls combine restrictions; every condition must allow.
    /// Revocation cancels armed input and releases focus at the next update.
    /// Same-key redescription replaces the permission with the new description's.
    /// A binding from another runtime fails the update with [`RuntimeError::ForeignRuntime`].
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.enablement = self.enablement.and(permission);
        if let Some(enabled) = self.enablement.fixed() {
            self.enabled = enabled;
        }
        self
    }
}
impl Component for Button {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let drawn_changed = self.icon != next.icon
            || self.caption.leading != next.caption.leading
            || self.caption.trailing != next.caption.trailing;
        let caption_changed = self.caption.reconcile(next.caption);
        // An icon button's caption is its name, which is not drawn.
        let layout = drawn_changed || (caption_changed && next.icon.is_none());
        let paint = self.frameless != next.frameless
            || !self.enablement.same_as(&next.enablement)
            || caption_changed;
        self.icon = next.icon;
        self.action = next.action;
        self.enablement = next.enablement;
        if let Some(enabled) = self.enablement.fixed() {
            if self.enabled && !enabled {
                if self.input.pressed() {
                    self.cancel_pending = true;
                }
                self.input.reset();
            }
            self.enabled = enabled;
        }
        self.frameless = next.frameless;
        if layout {
            Some(Invalidation::Layout)
        } else if paint {
            Some(Invalidation::Paint)
        } else {
            None
        }
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        // Enabled buttons own activation; disabled ones allow ancestor dragging.
        self.enabled.then_some(CursorIcon::Default)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.input.hovered() {
            self.input.set_hovered(false);
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn focusable(&self) -> bool {
        self.enabled
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        Ok(SizeLimits::at_least(Size::new(
            self.minimum_width(cx),
            cx.metric(MetricRole::ControlHeight),
        )?))
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.enabled = self.enablement.read_paint(cx)?;
        if std::mem::take(&mut self.cancel_pending) || (!self.enabled && self.input.pressed()) {
            self.input.reset();
            cx.cancel_input();
        }
        if self.icon.is_some() {
            // An icon button's binding names it and keeps its icon.
            self.caption.update_paint(cx)?;
        } else if self.caption.update_paint(cx)? {
            cx.request_layout();
        }
        self.input.set_focused(cx.focused());
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let text = cx.rich_text(&self.display_content(), None, TextStyle::Body)?;
        // An icon alone needs no text padding: its box is the square the
        // minimum width states. An adorned icon button keeps the padding.
        let padding = if self.icon.is_some()
            && self.caption.leading.is_none()
            && self.caption.trailing.is_none()
        {
            0.0
        } else {
            2.0 * cx.metric(MetricRole::ControlPaddingX)
        };
        Ok(Size::new(
            crate::shared::caption::offered_width(
                (text.size().width() + padding).max(self.minimum_width(cx)),
                available,
            ),
            crate::ControlBox::new(cx, crate::ControlBoxKind::Framed).height(text.size().height()),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        let m = cx.measurement();
        let text = if self.icon.is_some() {
            m.rich_text(&self.display_content(), None, TextStyle::Body)?
        } else {
            let inner =
                crate::ControlBox::new(m, crate::ControlBoxKind::Framed).content_rect(size)?;
            self.caption.fit(m, inner.width(), TextStyle::Body)?
        };
        *self.prepared.borrow_mut() = Some(text);
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.enabled {
            return Ok(InputOutcome::Ignored);
        }
        // Every event updates hover; only the primary button and motion are handled.
        if self.input.pointer(cx, event)? {
            (self.action)(cx)?;
        }
        Ok(pointer_result(event.kind()))
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if !self.enabled || !activation_key(control) {
            return Ok(InputOutcome::Ignored);
        }
        let result = key_result(control, self.input.pressed(), cx.modifiers());
        if self.input.keyboard(cx, event, control) {
            (self.action)(cx)?;
        }
        Ok(result)
    }
    fn input_reset(&mut self) {
        self.input.reset();
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let rect = Rect::from_size(size);
        let state = crate::ControlState::new()
            .enabled(self.enabled)
            .hovered(self.input.hovered())
            .pressed(self.input.pressed())
            .focused(self.input.focused());
        let framed =
            !self.frameless || (self.enabled && (state.is_hovered() || state.is_pressed()));
        // Every paint replaces the whole record, so a frame or border the
        // new state does not paint is no longer reported.
        let mut painted = Painted::default();
        if framed {
            painted = control_frame(painter, rect, state.button_paint_role(), state.is_focused())?;
        } else if state.is_focused() {
            let shape = Shape::rounded(Length::new(painter.metric(MetricRole::CornerRadius))?);
            painter.focus_ring(rect, shape)?;
        }
        if let Some(text) = self.prepared.borrow().as_ref() {
            let foreground = painter.color(state.button_foreground());
            let pure_icon = self.icon.is_some()
                && self.caption.leading.is_none()
                && self.caption.trailing.is_none();
            let clip = if pure_icon {
                rect
            } else {
                let inner = crate::ControlBox::new(painter, crate::ControlBoxKind::Framed)
                    .content_rect(size)?;
                // Clip horizontally at the control's padding while keeping full
                // vertical room so an under-height allocation does not slice
                // glyphs at the top and bottom.
                Rect::new(inner.x(), 0.0, inner.width(), size.height())?
            };
            let x = if text.size().width() <= clip.width() {
                centered(size.width(), text.size().width())
            } else {
                clip.x()
            };
            painter.with_clip(clip, |painter| {
                text.paint(
                    painter,
                    crate::Point::new(x, centered(size.height(), text.size().height()))?,
                    foreground,
                )
            })?;
            painted.foreground = Some(foreground);
        }
        self.painted.replace(Some(painted));
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "text".into(),
            InspectValue::Text(self.caption.text().to_owned()),
        );
        details
            .properties
            .insert("enabled".into(), InspectValue::Bool(self.enabled));
        if self.icon.is_none() {
            self.caption.report_fit(&mut details);
        }
        details.validation.interactive = self.enabled;
        // The colors of the last paint: absent before the first, and as
        // painted until the next paint replaces them.
        Painted::report(self.painted.borrow().as_ref(), &mut details.box_model);
        details.semantics = Some(
            Semantics::new(SemanticRole::Button)
                .name(self.caption.text())
                .disabled(!self.enabled)
                .enabled_actions([SemanticAction::Activate]),
        );
        details
    }
}
