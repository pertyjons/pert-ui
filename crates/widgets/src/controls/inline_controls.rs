//! Inline family members that are not numeric: latched toggles with their own
//! accessible name and delayed help.

use crate::*;
use crate::{
    ActivationState,
    shared::{
        chrome::{focus_ring, rounded},
        control_binding::{Controlled, ValueBinding, same_binding},
        keys::{activation_key, key_result},
        support::centered,
        surface::{HelpTimer, arrange_help, shared_help_child},
    },
    text::text_fields::{InlineField, unhandled_text_key},
};
use std::cell::RefCell;
use std::rc::Rc;

/// How far the accent of a toggle that is on moves away from its
/// foreground under the pointer, and while pressed: enough to see beside the resting accent in
/// both built-in palettes.
const HOVER_STEP: f32 = 0.2;
const PRESS_STEP: f32 = 0.4;

/// A latched square toggle for toolbars and channel strips, showing an icon or
/// a glyph of at most two characters. Bind it to a UI-local `Signal<bool>` or
/// boolean [`Parameter`], or supply the value with [`Self::controlled`].
///
/// The control is `ControlHeight` square for icon content; text content adds
/// `ControlPaddingX`. It rests frameless like title-bar actions, fills with
/// `SurfaceHover` on hover, `ButtonPressed` with `OnButtonPressed` content
/// while pressed and, when on, `Primary` with `OnPrimary` content like a
/// checked checkbox. While on, the fill moves a step from `Primary` toward
/// `OnSurface` or `Surface`, whichever keeps its content easier to read, on
/// hover and a longer one while pressed; a palette whose
/// `ButtonPressed` differs from `Primary` shows that color for the press
/// instead. Primary release inside or a
/// matched unmodified Enter/Space release toggles the value once or
/// proposes the change on a controlled toggle. OS repeats do not activate it.
/// Escape, focus loss, hiding and removal cancel pending activation; an idle
/// toggle leaves Escape to View, Window and Application commands. External
/// writes repaint only subscribed controls. Re-describing the toggle under the
/// same key applies its binding, name, content and enablement, cancelling a pending
/// activation when the binding or controlled value changes.
///
/// The accessible name given at construction, or by [`Self::name`], feeds
/// inspection and a delayed help surface on hover or keyboard focus, using the
/// shared 500 ms tooltip timing. The name is never drawn inside the control;
/// without an icon or glyph the control shows its first character, which suits
/// a dense strip of one-letter toggles (such as mute and solo) but reads as an
/// unfinished control on its own. In a [`Toolbar`](crate::Toolbar) give it
/// [`Self::icon`], or [`Self::glyph`] for a short abbreviation, and use the
/// standard [`Toggle`], which keeps its switch and visible label, where the name
/// must be read. A momentary action is [`Button::icon`].
/// Inspection reports the name as the `text` property and shown text content
/// as `glyph`.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, Icon, InlineToggle, KeyAction, KeyCode, Runtime};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let muted = ui.signal(false);
/// let toggle = ui.mount_tree(Element::new("mute",
///     InlineToggle::new(muted.clone(), "Mute").icon(Icon::VolumeOff)))?;
/// ui.focus(&toggle)?;
/// ui.key_input(KeyCode::Space, KeyAction::Press)?;
/// ui.key_input(KeyCode::Space, KeyAction::Release)?;
/// assert!(muted.get()?);
/// # Ok::<(), pert_ui::RuntimeError>(())
/// ```
#[must_use]
pub struct InlineToggle {
    on_change: Option<crate::controls::choice_controls::BooleanHandler>,
    value: Rc<dyn ValueBinding<bool>>,
    /// The described name, unless it follows the parameter's.
    name_source: TextSource,
    /// The plain name shown by inspection and the help child.
    name: Rc<RefCell<String>>,
    /// The name follows the parameter's name. The glyph follows the shown name
    /// unless an icon or glyph was chosen.
    follows_name: bool,
    explicit_content: bool,
    content: RichText,
    icon_only: bool,
    checked: bool,
    enabled: bool,
    enablement: Permission,
    /// The description's own restriction on editing.
    editability: Permission,
    editable: bool,
    /// Shown and focusable, never edited: the bound parameter is read-only
    /// or `editability` denies.
    read_only: bool,
    revision: Revision,
    input: ActivationState,
    /// A press that reconciliation ended, whose pointer the next update
    /// releases.
    cancel_pending: bool,
    help: HelpTimer,
    prepared: RefCell<Option<TextLayout>>,
    /// What a glyph of two characters shows when it was shortened.
    shortened: RefCell<Option<String>>,
}
description_debug!(InlineToggle);
/// The first `count` grapheme clusters of `text`, so an emoji or a letter
/// with combining marks stays whole.
fn leading_clusters(text: &str, count: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    text.graphemes(true).take(count).collect()
}
fn first_glyph(name: &str) -> RichText {
    RichText::from(leading_clusters(name, 1))
}
impl InlineToggle {
    /// The fill of a toggle that is on, moved by `step` toward the neutral that
    /// leaves its foreground easiest to read. Readability comes first: the fill
    /// does not move where the accent equals that neutral, nor where both steps
    /// would take the foreground below the text minimum. Contrast is undefined
    /// for a translucent color, so such a fill or foreground keeps it in place.
    fn stepped(&self, p: &Painter, fill: Color, step: f32) -> Result<Color, DrawError> {
        let content = p.color(if self.input.pressed() {
            ColorRole::OnButtonPressed
        } else {
            ColorRole::OnPrimary
        });
        let contrast = |fill| match (OpaqueColor::try_from(content), OpaqueColor::try_from(fill)) {
            (Ok(content), Ok(fill)) => content.contrast_ratio(fill),
            _ => 0.0,
        };
        let text = fill.mix(p.color(ColorRole::OnSurface), step)?;
        let surface = fill.mix(p.color(ColorRole::Surface), step)?;
        let moved = if contrast(surface) > contrast(text) {
            surface
        } else {
            text
        };
        let rest = contrast(fill);
        let readable = rest > 0.0 && contrast(moved) >= rest.min(4.5);
        Ok(if readable { moved } else { fill })
    }
    /// Creates an enabled toggle named `name`, showing the name's first
    /// character (grapheme cluster) until [`Self::icon`] or [`Self::glyph`] replaces it.
    ///
    /// The name is a [`TextSource`]; a binding keeps the name, the help and an
    /// undecorated glyph current, for example for a translated name. Only its
    /// plain text is used.
    pub fn new(value: impl Into<Signal<bool>>, name: impl Into<TextSource>) -> Self {
        let value: Signal<bool> = value.into();
        Self::bound(Rc::new(value), name.into())
    }
    /// Shows the application's `checked` value with the same accessible name
    /// and default glyph as [`Self::new`].
    ///
    /// Each activation calls `on_change` synchronously with `!checked`. Only a
    /// new description changes the displayed value. To refuse, keep the old
    /// value. Repeated activations then propose the same change. A changed
    /// value cancels a pending press. Callback errors propagate to the input
    /// caller without rollback or replay. [`Self::on_change`] replaces the callback.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// Use [`Dynamic`] to follow a read-only source such as
    /// [`ToolWindowController::expanded_binding`] without mirroring its state.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Dynamic, Element, Icon, InlineToggle, Label, Runtime, ToolWindow,
    ///     ToolWindowController, ToolWindowLayout, Viewport, testing::Driver};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    /// let tools = ToolWindowController::new();
    /// let open = tools.expanded_binding(&ui, "files")?;
    /// let controller = tools.clone();
    /// let toggle = Dynamic::new(open, move |_, &expanded| {
    ///     let tools = controller.clone();
    ///     Element::new("show-files", InlineToggle::controlled(expanded, "Files", move |_, next| {
    ///         if next { tools.expand("files")?; } else { tools.collapse("files")?; }
    ///         Ok(())
    ///     }).icon(Icon::Folder))
    /// });
    /// let layout = ToolWindowLayout::new(Element::new("center", toggle))
    ///     .window(ToolWindow::new("files", "Files", Element::new("tree", Label::new("Files")))
    ///         .icon(Icon::Folder).expanded(false))
    ///     .controller(&tools);
    /// let root = ui.mount_tree(Element::new("workspace", layout))?;
    /// ui.flush(ui.now())?;
    /// let button = ui.find_descendant(&root, "show-files")?.unwrap();
    /// Driver::new(&mut ui).click(&button)?;
    /// assert!(tools.is_expanded("files")?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn controlled(
        checked: bool,
        name: impl Into<TextSource>,
        on_change: impl FnMut(&mut EventContext, bool) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        let mut toggle = Self::bound(Rc::new(Controlled(checked)), name.into());
        toggle.checked = checked;
        toggle.on_change = Some(Box::new(on_change));
        toggle
    }
    /// Creates a toggle bound to a boolean parameter and named by it.
    ///
    /// The parameter's name feeds inspection, the delayed help and, unless an
    /// icon or glyph is set, the shown character. Activation follows
    /// [`Toggle::for_parameter`]: one begin/commit pair per changed value at the
    /// revision observed at press. A read-only parameter is shown and takes
    /// focus without accepting edits; the toggle is disabled while the
    /// parameter is unavailable, faulted, or has pending/unknown/disconnected
    /// remote authority.
    /// [`Self::name`] replaces the parameter's name, and [`Self::icon`] or
    /// [`Self::glyph`] decorates the control without replacing it.
    pub fn for_parameter(parameter: Parameter<bool>) -> Self {
        let mut toggle = Self::bound(Rc::new(parameter), TextSource::default());
        toggle.follows_name = true;
        toggle
    }
    fn bound(value: Rc<dyn ValueBinding<bool>>, name_source: TextSource) -> Self {
        let name = name_source
            .fixed()
            .map(RichText::plain_text)
            .unwrap_or_default();
        Self {
            on_change: None,
            value,
            content: first_glyph(&name),
            name_source,
            name: Rc::new(RefCell::new(name)),
            follows_name: false,
            explicit_content: false,
            icon_only: false,
            checked: false,
            enabled: true,
            enablement: Permission::allowed(),
            editability: Permission::allowed(),
            editable: true,
            read_only: false,
            revision: Revision::INITIAL,
            input: ActivationState::default(),
            cancel_pending: false,
            help: HelpTimer::default(),
            prepared: RefCell::new(None),
            shortened: RefCell::default(),
        }
    }
    /// Replaces the accessible name with a [`TextSource`]: fixed text or a
    /// binding the name follows; only its plain text is used. On a toggle made
    /// with [`Self::for_parameter`] the name then no longer follows the
    /// parameter's name. Without an icon or glyph the shown character follows
    /// the new name.
    pub fn name(mut self, name: impl Into<TextSource>) -> Self {
        let name = name.into();
        let text = name.fixed().map(RichText::plain_text).unwrap_or_default();
        if !self.explicit_content {
            self.content = first_glyph(&text);
        }
        *self.name.borrow_mut() = text;
        self.name_source = name;
        self.follows_name = false;
        self
    }
    /// Shows an icon instead of text; the control becomes ControlHeight square.
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.content = RichText::new().icon(icon);
        self.icon_only = true;
        self.explicit_content = true;
        self
    }
    /// Shows up to two characters of text; longer input keeps its first two.
    /// A character is a grapheme cluster, so an emoji or an accented letter
    /// built from several code points counts once and is never cut.
    pub fn glyph(mut self, glyph: impl Into<String>) -> Self {
        let glyph = leading_clusters(&glyph.into(), 2);
        self.content = RichText::from(glyph);
        self.icon_only = false;
        self.explicit_content = true;
        self
    }
    /// Disables user edits and automatic focus; the external value remains visible.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts edits and focus with a fixed or reactive permission; allowed by default.
    /// Repeated calls combine restrictions. Revocation cancels armed input at update;
    /// parameter editability remains an additional restriction. Redescription replaces
    /// this description's permission. External values remain visible.
    /// A binding from another runtime fails the update with [`RuntimeError::ForeignRuntime`].
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.enablement = self.enablement.and(permission);
        if let Some(enabled) = self.enablement.fixed() {
            self.enabled = enabled;
        }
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
    /// While editing is denied the toggle is read-only, exactly as a
    /// read-only parameter makes it: it stays a Tab stop, shows its value
    /// without the accent, takes no hover or pressed state, refuses the
    /// toggle, leaves its keys to the enclosing commands and reports
    /// `read_only` rather than `disabled`. Revoking it, observed at the next
    /// update, cancels armed input without toggling; a fixed denial in a
    /// redescription cancels at once. The binding's own editability remains
    /// an additional restriction, and an unavailable binding or revoked
    /// [`Self::enabled`] still makes the toggle unavailable. A binding from
    /// another runtime fails the update with [`RuntimeError::ForeignRuntime`].
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        self.editability = self.editability.and(permission);
        if self.editability.fixed() == Some(false) {
            self.editable = false;
            self.read_only = true;
        }
        self
    }
    /// Reports successful user writes or remote submissions as [`Toggle::on_change`].
    /// On a [controlled](Self::controlled) toggle this replaces the constructor
    /// callback and receives the proposed value without a write.
    /// Application writes and authority responses do not call it. Failures do not
    /// roll back or replay the write; redescription replaces the handler.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_change(
        mut self,
        handler: impl FnMut(&mut EventContext, bool) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
    fn interactive(&self) -> bool {
        self.enabled && self.editable
    }
    /// Enabled and showing a read-only parameter.
    fn shows_read_only(&self) -> bool {
        self.enabled && self.read_only
    }
    fn toggle(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let next = !self.value.current()?;
        if self.value.choose(cx, next, self.revision)?
            && let Some(handler) = &mut self.on_change
        {
            handler(cx, next)?;
        }
        Ok(())
    }
}
impl Component for InlineToggle {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            on_change,
            value,
            name_source,
            name: _,
            follows_name,
            explicit_content,
            content,
            icon_only,
            enabled: _,
            enablement,
            editability,
            checked: _,
            editable: _,
            read_only: _,
            revision: _,
            input: _,
            cancel_pending: _,
            help: _,
            prepared: _,
            shortened: _,
        } = next;
        self.on_change = on_change;
        let mut invalidation = None;
        if let Some(checked) = Controlled::described(&*value) {
            self.checked = checked;
        }
        if !same_binding(&self.value, &value) {
            // A pending activation belongs to the old target: cancel it rather
            // than let its release toggle the new one.
            self.cancel_pending |= self.input.pressed();
            self.input.reset();
            self.value = value;
            self.revision = Revision::INITIAL;
            invalidation = Some(Invalidation::Paint);
        }
        if !self.enablement.same_as(&enablement) {
            if let Some(enabled) = enablement.fixed() {
                self.enabled = enabled;
                if !enabled {
                    // The update this schedules releases a held pointer.
                    self.cancel_pending |= self.input.pressed();
                    self.input.reset();
                }
            }
            self.enablement = enablement;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        if !self.editability.same_as(&editability) {
            if editability.fixed() == Some(false) {
                // The binding's reading follows at update; a fixed denial
                // ends armed input now, and that update releases its pointer.
                self.read_only |= self.editable;
                self.editable = false;
                self.cancel_pending |= self.input.pressed();
                self.input.reset();
            }
            self.editability = editability;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        // The help child reads the retained name cell, so write into it. A name
        // following the parameter or a binding is refreshed by update.
        let name_changed =
            follows_name != self.follows_name || !self.name_source.same_as(&name_source);
        self.name_source = name_source;
        if !follows_name && name_changed {
            // A new binding is empty until the coming update reads it.
            let name = self
                .name_source
                .fixed()
                .map(RichText::plain_text)
                .unwrap_or_default();
            if *self.name.borrow() != name {
                *self.name.borrow_mut() = name;
                self.help.restart();
                invalidation = invalidation.max(Some(Invalidation::Paint));
            }
        }
        // Without explicit content the glyph follows the shown name.
        let content = if explicit_content {
            content
        } else {
            first_glyph(&self.name.borrow())
        };
        if content != self.content || icon_only != self.icon_only {
            self.content = content;
            self.icon_only = icon_only;
            invalidation = Some(Invalidation::Layout);
        }
        self.follows_name = follows_name;
        self.explicit_content = explicit_content;
        invalidation
    }
    fn take_children(&mut self) -> Vec<Element> {
        vec![shared_help_child(self.name.clone())]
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
        if !hovered && self.input.hovered() {
            self.input.set_hovered(false);
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn focusable(&self) -> bool {
        self.interactive() || self.shows_read_only()
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        self.interactive().then_some(CursorIcon::Default)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let enabled = self.enablement.read_paint(cx)?;
        let editable = self.editability.read_paint(cx)?;
        let reading = self.value.read(cx)?.restricted(editable);
        self.enabled = enabled;
        self.checked = reading.value;
        self.editable = reading.editable;
        self.read_only = reading.read_only;
        if std::mem::take(&mut self.cancel_pending) || (!self.interactive() && self.input.pressed())
        {
            self.input.reset();
            cx.cancel_input();
        }
        if reading.revision != self.revision {
            self.revision = reading.revision;
            if self.input.pressed() {
                self.input.reset();
                cx.cancel_input();
            }
        }
        let name = if self.follows_name {
            reading.name
        } else if self.name_source.is_bound() {
            // The name is not drawn; a changed glyph requests layout below.
            Some(self.name_source.read_paint(cx)?.plain_text())
        } else {
            None
        };
        if let Some(name) = name
            && *self.name.borrow() != name
        {
            if !self.explicit_content {
                self.content = first_glyph(&name);
                cx.request_layout();
            }
            *self.name.borrow_mut() = name;
            self.help.restart();
        }
        self.input.set_focused(cx.focused());
        let (hovered, focused) = (cx.hovered(), cx.focus_within());
        self.help.update(cx, hovered, focused)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let control = crate::ControlBox::new(cx, crate::ControlBoxKind::Inline);
        let text = cx.rich_text(&self.content, None, TextStyle::Body)?;
        // At least square, so a letter and an icon are the same button.
        let band = control.height(text.size().height());
        let width = if self.icon_only {
            band
        } else {
            let natural = control.width(text.size().width());
            crate::shared::caption::offered_width(natural.max(band), available)
        };
        Ok(Size::new(width, band)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let m = cx.measurement();
        let plain = self.content.as_plain();
        let (text, shown) = if plain.is_some_and(|glyph| leading_clusters(glyph, 1) != glyph) {
            let control = crate::ControlBox::new(m, crate::ControlBoxKind::Inline);
            crate::shared::caption::fit_line(
                m,
                &self.content,
                None,
                None,
                (size.width() - 2.0 * control.padding_x()).max(0.0),
                TextStyle::Body,
            )?
        } else {
            // An icon or one character has nothing to shorten.
            (m.rich_text(&self.content, None, TextStyle::Body)?, None)
        };
        self.shortened.replace(shown);
        self.prepared.replace(Some(text));
        if cx.is_empty() {
            return Ok(());
        }
        arrange_help(cx, size)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.interactive() {
            return Ok(InputOutcome::Ignored);
        }
        if matches!(event.kind(), PointerKind::Press(b) | PointerKind::Release(b) if b != PointerButton::Primary)
            || matches!(event.kind(), PointerKind::Scroll(_) | PointerKind::Pinch(_))
        {
            return Ok(InputOutcome::Ignored);
        }
        if self.input.pointer(cx, event)? {
            self.toggle(cx)?;
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if !self.interactive() || !activation_key(control) {
            return Ok(InputOutcome::Ignored);
        }
        let result = key_result(control, self.input.pressed(), cx.modifiers());
        if self.input.keyboard(cx, event, control) {
            self.toggle(cx)?;
        }
        Ok(result)
    }
    fn input_reset(&mut self) {
        self.input.reset();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let rect = Rect::from_size(size);
        let shape = rounded(p.metric(MetricRole::CornerRadius))?;
        let pressed = self.input.pressed();
        let enabled = self.interactive();
        // A read-only toggle that is on takes the selected-tab pair: it
        // reads as chosen without the accent that invites a click.
        let read_only = self.shows_read_only();
        let fill = if pressed {
            Some(ColorRole::ButtonPressed)
        } else if self.checked {
            Some(if enabled {
                ColorRole::Primary
            } else if read_only {
                ColorRole::TabSelected
            } else {
                ColorRole::Muted
            })
        } else if self.input.hovered() && enabled {
            Some(ColorRole::SurfaceHover)
        } else {
            None
        };
        if let Some(role) = fill {
            let color = p.color(role);
            // A toggle that is on already has the accent, so it answers the
            // pointer by a step away from its own foreground. A press color of
            // its own is kept as it is.
            let step = if !(self.checked && enabled) {
                0.0
            } else if !pressed {
                if self.input.hovered() {
                    HOVER_STEP
                } else {
                    0.0
                }
            } else if color == p.color(ColorRole::Primary) {
                PRESS_STEP
            } else {
                0.0
            };
            let mut style = ShapeStyle::fill(color);
            if step > 0.0 {
                let stepped = self.stepped(p, color, step)?;
                style = ShapeStyle::fill(stepped);
                let ring = p.metric(MetricRole::FocusWidth);
                if self.input.focused() && ring > 0.0 && stepped != color {
                    // The step may come close to the focus ring's color, so the
                    // resting fill stays as a band beside the ring, twice the
                    // ring across, or of a one-pixel one if it is thinner.
                    let half = 0.5 * size.width().min(size.height());
                    let band = (2.0 * ring.max(1.0)).min(half);
                    style = style.with_border(Length::new(band)?, color);
                }
            }
            p.draw_shape(rect, shape, style)?;
        }
        if let Some(text) = self.prepared.borrow().as_ref() {
            let color = p.color(if read_only {
                if self.checked {
                    ColorRole::OnTab
                } else {
                    ColorRole::OnSurface
                }
            } else if !enabled {
                if self.checked {
                    ColorRole::Surface
                } else {
                    ColorRole::Muted
                }
            } else if pressed {
                ColorRole::OnButtonPressed
            } else if self.checked {
                ColorRole::OnPrimary
            } else {
                ColorRole::OnSurface
            });
            text.paint(
                p,
                crate::Point::new(
                    centered(size.width(), text.size().width()),
                    centered(size.height(), text.size().height()),
                )?,
                color,
            )?;
        }
        if self.input.focused() {
            focus_ring(p, rect)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        let name = self.name.borrow().clone();
        d.properties
            .insert("text".into(), InspectValue::Text(name.clone()));
        if let Some(glyph) = self.content.as_plain().filter(|_| !self.icon_only) {
            d.properties
                .insert("glyph".into(), InspectValue::Text(glyph.to_owned()));
            crate::shared::caption::report_fit(self.shortened.borrow().as_deref(), &mut d);
        }
        d.properties
            .insert("checked".into(), InspectValue::Bool(self.checked));
        d.properties
            .insert("enabled".into(), InspectValue::Bool(self.focusable()));
        d.properties.insert(
            "read_only".into(),
            InspectValue::Bool(self.shows_read_only()),
        );
        d.properties
            .insert("help_open".into(), InspectValue::Bool(self.help.shown()));
        d.validation.interactive = self.interactive();
        let provides_help = !name.trim().is_empty();
        d.semantics = Some(
            Semantics::new(SemanticRole::Switch)
                .name(name)
                .value(SemanticValue::Bool(self.checked))
                .read_only(self.shows_read_only())
                .disabled(!self.interactive() && !self.shows_read_only())
                .actions(self.interactive().then_some(SemanticAction::Toggle))
                .provides_help(provides_help),
        );
        d
    }
}

type Reader = Box<dyn FnMut(&mut UpdateContext) -> Result<(String, Option<String>), RuntimeError>>;

/// What an [`InlineReadout`] shows: text from a [`TextSource`], or a typed
/// value formatted by a reader.
enum ReadoutSource {
    Text(TextSource),
    Formatted(Reader),
}

/// A read-only caption/value/unit row for status bars and toolbars, showing
/// fixed or bound text, or a formatted typed value.
///
/// The row shares the inline numeric presentation: a secondary
/// [`TextStyle::Caption`] label, a [`TextStyle::Monospace`] value and a literal
/// unit in the value style on one baseline, at ControlHeight.
/// The slot reserves the width of [`Self::width_hint`], or of the current text
/// when no hint is given, so live values do not move their neighbors. Clicking
/// the value or pressing Enter/F2 opens read-only text mode for selection and
/// copy, as read-only inline numbers do; nothing else interacts and nothing is
/// written. In text mode [`TextCommand::Copy`] through
/// [`Runtime::text_command`](crate::Runtime::text_command) copies the
/// selection like the chord, and the other commands are unavailable. Keys that
/// type text are claimed in text mode, as a read-only [`TextField`] claims
/// them, so a command bound to a plain character key does not run there. Text
/// mode also stops unmodified Enter, Up/Down and Page keys at the row, while
/// their modified chords reach command bindings. Outside text mode the row is
/// not a text editor, except that [`TextCommand::BeginEdit`] opens read-only
/// text mode as Enter/F2 does, requesting focus for it, and answers
/// [`TextCommandOutcome::Handled`]; in text mode `BeginEdit` answers
/// [`TextCommandOutcome::Unavailable`]. Inspection reports text mode as the
/// `text_editing` property. Resting focus schedules no caret work.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, InlineReadout, NumberFormat, NumberInputError, Runtime};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let position = ui.signal(String::from("001:01:000"));
/// let load = ui.signal(0.42_f64);
/// let percent = NumberFormat::new("100",
///     |v: f64| format!("{:.0}", v * 100.0),
///     |_| Err(NumberInputError::InvalidNumber)).unit(|_| "%".into());
/// ui.mount_tree(Element::new("status", pert_ui::Row::new([
///     Element::new("position", InlineReadout::new(position.read_only())
///         .label("Pos").width_hint("000:00:000")),
///     Element::new("load", InlineReadout::formatted(load.read_only(), percent).label("CPU")),
/// ])))?;
/// # Ok::<(), pert_ui::RuntimeError>(())
/// ```
///
/// Re-describing the readout under the same key adopts its source, hint,
/// style, label and literal unit: a fixed text applies when the description is
/// adopted; a binding, role or format is read again in the next update. Text
/// mode ends only if the shown text changes. Text or a unit that cannot be
/// shown (over [`TextEditError::MAX_TEXT_BYTES`] or holding a control
/// character) is refused before anything changes: the readout keeps its last
/// valid text and unit, in inspection and semantics too, and its update
/// returns the [`TextEditError`] in every flush until a valid description or
/// value replaces it. Fixed text is checked together with the description's
/// unit.
#[must_use]
pub struct InlineReadout {
    field: InlineField<()>,
    source: ReadoutSource,
    literal_unit: String,
    text: String,
    /// A fixed text refused at adoption, reported by every update until a
    /// valid description replaces it.
    refused: Option<TextEditError>,
    /// A fixed text adopted while text mode was open changed the shown text:
    /// the next update ends text mode, which ends the editor's draft slot.
    end_text: bool,
    hint: Option<String>,
    /// The value typography chosen with [`Self::style`], if any.
    style: Option<TextStyle>,
    focused: bool,
}
description_debug!(InlineReadout);
impl InlineReadout {
    fn with_source(source: ReadoutSource) -> Self {
        let mut field = InlineField::new(true);
        field.set_read_only();
        let mut readout = Self {
            field,
            source: ReadoutSource::Text(TextSource::default()),
            literal_unit: String::new(),
            text: String::new(),
            refused: None,
            end_text: false,
            hint: None,
            style: None,
            focused: false,
        };
        readout.adopt(source);
        readout
    }
    /// Shows text verbatim: fixed text, a [`StringRole`] of the installed
    /// string table or a binding, as a [`TextSource`] (a `&str`, `String`,
    /// [`RichText`], or a `Signal` or `ReadSignal` of `String` or
    /// [`RichText`]).
    ///
    /// The readout shows the source's plain text in its value style; spans,
    /// colors and embedded icons of rich content are not drawn, and text mode
    /// selects and copies the plain text. Fixed text applies when the
    /// description is adopted, at mount or when the mounted readout is
    /// described again, and is refused there, keeping the last valid text,
    /// when it cannot be shown; a binding or role is read in the update, and
    /// a refused read likewise keeps the last valid text.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::InspectValue;
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let position = ui.signal(String::from("001:01:000"));
    /// ui.mount_tree(Row::new([
    ///     InlineReadout::new("Ready").label("State").key("state"),
    ///     InlineReadout::new(position.read_only()).label("Pos").key("position"),
    /// ]).key("status"))?;
    /// let text = |ui: &Runtime, key: &str| {
    ///     let readout = ui.inspect().components.into_iter().find(|c| c.key == key).unwrap();
    ///     readout.details.properties["text"].clone()
    /// };
    /// // Fixed text shows as soon as it is described, before any flush.
    /// assert_eq!(text(&ui, "state"), InspectValue::Text("Ready".into()));
    /// ui.flush(Duration::ZERO)?;
    /// position.set("002:01:000".into())?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(text(&ui, "position"), InspectValue::Text("002:01:000".into()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(text: impl Into<TextSource>) -> Self {
        Self::with_source(ReadoutSource::Text(text.into()))
    }
    /// Shows a bound value through a [`NumberFormat`]'s display callback and
    /// optional dynamic unit; the format's width example reserves the slot
    /// unless [`Self::width_hint`] overrides it. Parsing is never invoked.
    pub fn formatted<T: Copy + 'static>(
        source: impl Into<ReadSignal<T>>,
        format: NumberFormat<T>,
    ) -> Self {
        let source: ReadSignal<T> = source.into();
        let hint = format.hint.clone();
        let mut readout = Self::with_source(ReadoutSource::Formatted(Box::new(move |cx| {
            let value = cx.read_paint(&source)?;
            Ok(format.display_parts(value))
        })));
        readout.hint = Some(hint);
        readout
    }
    /// Adopts a described source and returns whether the shown text changed.
    /// Fixed text is checked and applied here, as [`TextSource`] promises
    /// ([`Self::apply_fixed`]). A binding, role or reader is read in the
    /// update.
    fn adopt(&mut self, source: ReadoutSource) -> bool {
        self.source = source;
        self.apply_fixed()
    }
    /// Checks a fixed source's text together with the configured literal
    /// unit, the description's whole presentation, and shows both, returning
    /// whether the shown text changed. A refused pair changes nothing: the
    /// shown text and unit stay, and the next update reports the refusal.
    /// Other sources clear an earlier refusal; their text and unit are
    /// checked in the update.
    fn apply_fixed(&mut self) -> bool {
        self.refused = None;
        let ReadoutSource::Text(source) = &self.source else {
            return false;
        };
        let Some(text) = source.fixed().map(RichText::plain_text) else {
            return false;
        };
        if let Err(error) = self.field.check_display(&text, &self.literal_unit) {
            self.refused = Some(error);
            return false;
        }
        self.field.unit = self.literal_unit.clone();
        // The check above is the one `display_value` applies, so this cannot
        // fail; ending an open text mode is left to the update.
        if self.field.display_value((), text.clone()).is_err() {
            self.refused = Some(TextEditError::InvalidText);
            return false;
        }
        if text == self.text {
            return false;
        }
        self.end_text |= self.field.editing;
        self.text = text;
        true
    }
    /// Whether the source is fixed text, applied at adoption.
    fn is_fixed(&self) -> bool {
        matches!(&self.source, ReadoutSource::Text(source) if !source.is_bound())
    }
    /// Sets the leading caption, empty by default; its plain text is the
    /// readout's accessible name.
    ///
    /// The caption is a [`TextSource`]: fixed plain or rich text, or a
    /// binding the row follows. A binding is read in the row's update and
    /// remeasures the row when it changes; describing the row again with the
    /// same binding keeps the text already read. Preserves any
    /// [`Self::leading_icon`] slot.
    pub fn label(mut self, label: impl Into<TextSource>) -> Self {
        self.field.caption.set_source(label.into());
        self
    }
    /// Sets a leading icon before the caption, or alone before the value when
    /// no caption text is set, with a themed gap. Repeated calls replace this
    /// slot; it stays when [`Self::label`] changes. A custom
    /// [`IconGlyph`](crate::IconGlyph) from another runtime fails layout with
    /// [`FontError::ForeignFont`](crate::FontError::ForeignFont).
    ///
    /// When no caption text is shown, give the readout a human-readable name
    /// with [`Element::with_label`] so inspection and assistive technology
    /// still name it, including when a [`Toolbar`](crate::Toolbar) moves it
    /// into its overflow surface.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let tempo = ui.signal(String::from("120.0"));
    /// let readout = InlineReadout::new(tempo.read_only())
    ///     .leading_icon(Icon::Refresh)
    ///     .width_hint("999.9")
    ///     .unit("BPM")
    ///     .key("tempo")
    ///     .with_label("Tempo");
    /// ui.mount_tree(readout)?;
    /// let item = ui.inspect().components.into_iter().find(|c| c.key == "tempo").unwrap();
    /// assert_eq!(item.details.semantics.unwrap().name.as_deref(), Some("Tempo"));
    /// # Ok::<(), RuntimeError>(())
    /// ```
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.field.caption.leading = Some(icon.into());
        self
    }
    /// Sets a literal unit after the value; a formatted dynamic unit overrides
    /// it even when that callback returns an empty suffix. With fixed text,
    /// the text and the unit are checked together when the description is
    /// adopted, and a unit that cannot be shown refuses both.
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.literal_unit = unit.into();
        if self.is_fixed() {
            // A description that is not mounted has shown nothing yet, so the
            // final pair is checked from an empty presentation: an earlier
            // unit builder's unit leaves nothing behind.
            self.text.clear();
            self.field.display.clear();
            self.field.unit.clear();
            self.field.suffix.clear();
            self.end_text = false;
            self.apply_fixed();
        } else {
            self.field.unit = self.literal_unit.clone();
        }
        self
    }
    /// Reserves the value slot for this example text instead of the current text.
    pub fn width_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    /// Overrides the value and unit typography, including read-only text mode.
    /// Defaults to [`TextStyle::Monospace`]; the caption keeps
    /// [`TextStyle::Caption`].
    pub fn style(mut self, style: TextStyle) -> Self {
        self.field.set_style(style);
        self.style = Some(style);
        self
    }
    fn hint(&self) -> String {
        self.hint.clone().unwrap_or_else(|| self.text.clone())
    }
    fn begin(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if !self.field.editing {
            let text = self.text.clone();
            self.field.begin_text(cx, (), text)?;
        }
        Ok(())
    }
}
impl Component for InlineReadout {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            field,
            source,
            literal_unit,
            hint,
            style,
            text: _,
            refused: _,
            end_text: _,
            focused: _,
        } = next;
        let mut invalidation = None;
        let unit_changed = literal_unit != self.literal_unit;
        let caption_changed = self.field.caption.reconcile(field.caption);
        if caption_changed
            || hint != self.hint
            || style != self.style
            || literal_unit != self.literal_unit
        {
            self.hint = hint;
            self.style = style;
            self.field.set_style(style.unwrap_or(TextStyle::Monospace));
            self.literal_unit = literal_unit;
            invalidation = Some(Invalidation::Layout);
        }
        // A reader is a callback without identity: adopt it and let update
        // re-read. A text source is kept when it shows the same text; another
        // one is adopted, fixed text at once.
        let same = match (&self.source, &source) {
            (ReadoutSource::Text(mine), ReadoutSource::Text(theirs)) => mine.same_as(theirs),
            _ => false,
        };
        // Fixed text is checked with the incoming unit, so a new unit alone
        // checks the kept text again, and a valid pair ends an earlier refusal.
        let adopted = if !same {
            Some(self.adopt(source))
        } else if unit_changed && self.is_fixed() {
            Some(self.apply_fixed())
        } else {
            None
        };
        if let Some(changed) = adopted {
            let relayout = changed && self.hint.is_none();
            invalidation = invalidation.max(Some(if relayout {
                Invalidation::Layout
            } else {
                Invalidation::Paint
            }));
        }
        invalidation
    }
    fn focusable(&self) -> bool {
        // In text mode focus belongs to the row's child editor.
        !self.field.drafting()
    }
    fn child_visible(&self, key: &str) -> bool {
        self.field.child_visible(key)
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        (!self.field.drafting() && self.field.local_value(point)).then_some(CursorIcon::Text)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if let Some(error) = self.refused {
            return Err(error.into());
        }
        let (text, unit) = match &mut self.source {
            // Fixed text was applied when it was adopted.
            ReadoutSource::Text(source) if !source.is_bound() => (self.text.clone(), None),
            ReadoutSource::Text(source) => (source.read_paint(cx)?.plain_text(), None),
            ReadoutSource::Formatted(reader) => reader(cx)?,
        };
        let unit = unit.unwrap_or_else(|| self.literal_unit.clone());
        // Refused text changes nothing: not the text, the unit, inspection,
        // the layout request or text mode.
        self.field.check_display(&text, &unit)?;
        if unit != self.field.unit {
            self.field.unit = unit;
            cx.request_layout();
        }
        if text != self.text || self.end_text {
            if self.field.editing {
                self.field.stop_text();
            }
            if text != self.text && self.hint.is_none() {
                cx.request_layout();
            }
            self.end_text = false;
            self.text = text;
        }
        self.field.display_value((), self.text.clone())?;
        self.focused = cx.focused();
        self.field.update(cx)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        self.field
            .measure(cx, available, &self.field.hint(&self.hint()), false)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let hint = self.field.hint(&self.hint());
        self.field.arrange(cx.measurement(), size, &hint, false)?;
        self.field.place(cx)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.field.editing {
            return self.field.text_pointer(cx, e);
        }
        if e.kind() == PointerKind::Press(PointerButton::Primary)
            && self.field.hit_value(cx, e.position())
        {
            self.begin(cx)?;
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        self.field.set_hover(cx, hovered);
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(e);
        if control == KeyCode::Escape && e.transition == KeyTransition::Pressed {
            // Only text mode has something to cancel; an idle readout leaves
            // Escape to View, Window and Application commands.
            if !self.field.editing {
                return Ok(InputOutcome::Ignored);
            }
            self.field.stop_text();
            cx.release_pointer();
            cx.request_focus();
            cx.invalidate(Invalidation::Paint);
            return Ok(InputOutcome::Handled);
        }
        if self.field.editing {
            // The read-only editor leaves Enter and the vertical keys here;
            // there is nothing to confirm or step, so the unmodified keys stop
            // at the row and modified chords go on to command bindings.
            return Ok(
                if keys.chord_modifiers(e) == Modifiers::default()
                    && matches!(
                        control,
                        KeyCode::Enter
                            | KeyCode::ArrowUp
                            | KeyCode::ArrowDown
                            | KeyCode::PageUp
                            | KeyCode::PageDown
                    )
                {
                    InputOutcome::Handled
                } else {
                    InputOutcome::Ignored
                },
            );
        }
        if e.transition == KeyTransition::Pressed
            && keys.chord_modifiers(e) == Modifiers::default()
            && matches!(control, KeyCode::Enter | KeyCode::F2)
        {
            self.begin(cx)?;
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn text_key_event(
        &mut self,
        cx: &mut EventContext,
        input: CommandKeyInput,
        transition: KeyTransition,
        keys: &KeyboardState,
    ) -> Result<TextKeyOutcome, RuntimeError> {
        if self.field.drafting() {
            // The keys the row's editor leaves to it, answered in the text
            // phase so capture bindings never take them.
            let handled = self.keyboard_event(cx, input.editing_event(transition), keys)?
                == InputOutcome::Handled;
            return Ok(if handled {
                TextKeyOutcome::Handled
            } else {
                TextKeyOutcome::Ignored
            });
        }
        if !self.field.editing {
            return Ok(TextKeyOutcome::NotAnEditor);
        }
        if self.keyboard_event(cx, input.editing_event(transition), keys)? == InputOutcome::Handled
        {
            Ok(TextKeyOutcome::Handled)
        } else {
            // Read-only text mode claims typed keys as a read-only TextField does.
            Ok(unhandled_text_key(cx, input, transition))
        }
    }
    fn text_command(
        &mut self,
        cx: &mut EventContext,
        command: TextCommand,
    ) -> Result<TextCommandOutcome, RuntimeError> {
        if command == TextCommand::BeginEdit {
            // As Enter and F2: a resting readout enters read-only text mode.
            if self.field.editing {
                return Ok(TextCommandOutcome::Unavailable);
            }
            self.begin(cx)?;
            return Ok(TextCommandOutcome::Handled);
        }
        self.field.command(cx, command)
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if !self.field.drafting() {
            self.field.stop_text();
            cx.invalidate(Invalidation::Paint);
        }
        Ok(())
    }
    fn focus_within_changed(
        &mut self,
        cx: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        if !within && self.field.drafting() {
            self.field.stop_text();
            cx.invalidate(Invalidation::Paint);
        }
        Ok(())
    }
    fn input_reset(&mut self) {
        self.field.stop_text();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.field.paint(p)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        self.field.inspect(&mut d);
        d.properties
            .insert("text".into(), InspectValue::Text(self.text.clone()));
        d.validation.interactive = true;
        d.semantics = Some(
            Semantics::new(SemanticRole::Readout)
                .name(self.field.label())
                .value(SemanticValue::Text(self.text.clone()))
                .read_only(true),
        );
        self.field.name_editor(&mut d);
        d
    }
}
