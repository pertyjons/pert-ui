//! Checkboxes and toggles.

use crate::*;
use crate::{
    ActivationState,
    shared::{
        chrome::{focus_ring, rounded},
        control_binding::{Controlled, ValueBinding, same_binding},
        keys::{activation_key, key_result},
        support::centered,
    },
};
use std::{cell::RefCell, rc::Rc};

pub(crate) type BooleanHandler =
    Box<dyn FnMut(&mut EventContext, bool) -> Result<(), RuntimeError>>;

struct BooleanControl {
    on_change: Option<BooleanHandler>,
    /// The label and its icon slots.
    caption: Caption,
    /// The label shows the parameter's name until replaced explicitly.
    follows_name: bool,
    value: Rc<dyn ValueBinding<bool>>,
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
    switch: bool,
    input: ActivationState,
    cancel_pending: bool,
    text: RefCell<Option<TextLayout>>,
}
impl BooleanControl {
    fn new(label: impl Into<TextSource>, value: Rc<dyn ValueBinding<bool>>, switch: bool) -> Self {
        Self {
            on_change: None,
            caption: Caption::new(label),
            follows_name: false,
            value,
            checked: false,
            enabled: true,
            enablement: Permission::allowed(),
            editability: Permission::allowed(),
            editable: true,
            read_only: false,
            revision: Revision::INITIAL,
            switch,
            input: ActivationState::default(),
            cancel_pending: false,
            text: RefCell::new(None),
        }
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
impl Component for BooleanControl {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            on_change,
            caption,
            follows_name,
            value,
            enabled: _,
            enablement,
            editability,
            switch: _,
            checked: _,
            editable: _,
            read_only: _,
            revision: _,
            input: _,
            cancel_pending: _,
            text: _,
        } = next;
        self.on_change = on_change;
        let mut invalidation = None;
        if let Some(checked) = Controlled::described(&*value) {
            self.checked = checked;
        }
        if !same_binding(&self.value, &value) {
            // A pending activation belongs to the old target: cancel it rather
            // than let its release toggle the new one.
            if self.input.pressed() {
                self.cancel_pending = true;
            }
            self.input.reset();
            self.value = value;
            self.revision = Revision::INITIAL;
            invalidation = Some(Invalidation::Paint);
        }
        if !self.enablement.same_as(&enablement) {
            if let Some(enabled) = enablement.fixed() {
                self.enabled = enabled;
                if !enabled {
                    if self.input.pressed() {
                        self.cancel_pending = true;
                    }
                    self.input.reset();
                }
            }
            self.enablement = enablement;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        if !self.editability.same_as(&editability) {
            if editability.fixed() == Some(false) {
                // The binding's reading follows at update; a fixed denial
                // ends armed input now.
                self.read_only |= self.editable;
                self.editable = false;
                if self.input.pressed() {
                    self.cancel_pending = true;
                }
                self.input.reset();
            }
            self.editability = editability;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        let caption_changed = if follows_name && self.follows_name {
            // A label following the parameter's name is refreshed by update;
            // only the icon slots come from the description.
            let slots = self.caption.leading != caption.leading
                || self.caption.trailing != caption.trailing;
            self.caption.leading = caption.leading;
            self.caption.trailing = caption.trailing;
            slots
        } else if follows_name != self.follows_name {
            self.caption = caption;
            true
        } else {
            self.caption.reconcile(caption)
        };
        if caption_changed {
            invalidation = Some(Invalidation::Layout);
        }
        self.follows_name = follows_name;
        invalidation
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
        // A changed revision cancels a pending activation instead of retargeting it.
        if reading.revision != self.revision {
            self.revision = reading.revision;
            if self.input.pressed() {
                self.input.reset();
                cx.cancel_input();
            }
        }
        let relabeled = if self.follows_name {
            reading
                .name
                .is_some_and(|name| self.caption.set_content(name.into()))
        } else {
            self.caption.update(cx)?
        };
        if relabeled {
            cx.request_layout();
        }
        self.input.set_focused(cx.focused());
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let icon = cx.metric(MetricRole::IconSize) * if self.switch { 2.0 } else { 1.0 };
        Ok(SizeLimits::at_least(Size::new(
            icon + 2.0 * cx.metric(MetricRole::ControlPaddingX),
            cx.metric(MetricRole::ControlHeight),
        )?))
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let text = cx.rich_text(&self.caption.display(), None, TextStyle::Body)?;
        let icon = cx.metric(MetricRole::IconSize) * if self.switch { 2.0 } else { 1.0 };
        Ok(Size::new(
            crate::shared::caption::offered_width(
                icon + cx.metric(MetricRole::IconGap)
                    + text.size().width()
                    + 2.0 * cx.metric(MetricRole::ControlPaddingX),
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
        // What painting leaves the label beside the mark.
        let mark =
            m.metric(MetricRole::IconSize).min(size.height()) * if self.switch { 2.0 } else { 1.0 };
        let width = size.width()
            - 2.0 * m.metric(MetricRole::ControlPaddingX)
            - mark
            - m.metric(MetricRole::IconGap);
        *self.text.borrow_mut() = Some(self.caption.fit(m, width.max(0.0), TextStyle::Body)?);
        Ok(())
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
        {
            return Ok(InputOutcome::Ignored);
        }
        if self.input.pointer(cx, event)? {
            self.toggle(cx)?;
        }
        Ok(
            if matches!(
                event.kind(),
                PointerKind::Scroll(_)
                    | PointerKind::Pinch(_)
                    | PointerKind::Press(PointerButton::Secondary)
                    | PointerKind::Release(PointerButton::Secondary)
            ) {
                InputOutcome::Ignored
            } else {
                InputOutcome::Handled
            },
        )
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
        let enabled = self.interactive();
        let rect = Rect::from_size(size);
        if self.input.hovered() && enabled {
            p.fill_shape(
                rect,
                rounded(p.metric(MetricRole::CornerRadius))?,
                p.color(ColorRole::SurfaceHover),
            )?;
        }
        let side = p.metric(MetricRole::IconSize).min(size.height());
        let x = p.metric(MetricRole::ControlPaddingX);
        let y = (size.height() - side) / 2.0;
        let width = side * if self.switch { 2.0 } else { 1.0 };
        // A read-only mark keeps the text's contrast without the accent that
        // invites a click; an unavailable one is muted.
        let read_only = self.shows_read_only();
        let color = p.color(if read_only && self.checked {
            ColorRole::OnSurface
        } else if read_only {
            ColorRole::Outline
        } else if !enabled {
            ColorRole::Muted
        } else if self.checked {
            ColorRole::Primary
        } else {
            ColorRole::Outline
        });
        let stroke = (p.metric(MetricRole::BorderWidth) * 2.0).min(side / 2.0);
        if self.switch {
            p.fill_shape(Rect::new(x, y, width, side)?, rounded(side / 2.0)?, color)?;
            // The thumb reads as a raised knob on the accent and as a hole on the outline.
            p.fill_shape(
                Rect::new(
                    x + if self.checked { side + 2.0 } else { 2.0 },
                    y + 2.0,
                    (side - 4.0).max(0.0),
                    (side - 4.0).max(0.0),
                )?,
                rounded(side / 2.0)?,
                p.color(if self.checked && enabled {
                    ColorRole::OnPrimary
                } else {
                    ColorRole::Surface
                }),
            )?;
        } else {
            let square = Rect::new(x, y, side, side)?;
            let shape = rounded(p.metric(MetricRole::CornerRadius).min(side / 4.0))?;
            if self.checked {
                p.fill_shape(square, shape, color)?;
                p.icon(
                    Icon::Check,
                    Rect::new(
                        x + 1.0,
                        y + 1.0,
                        (side - 2.0).max(0.0),
                        (side - 2.0).max(0.0),
                    )?,
                    p.color(if enabled {
                        ColorRole::OnPrimary
                    } else {
                        ColorRole::Surface
                    }),
                )?;
            } else {
                p.stroke_shape(square, shape, Length::new(stroke)?, color)?;
            }
        }
        if let Some(text) = self.text.borrow().as_ref() {
            let text_x = x + width + p.metric(MetricRole::IconGap);
            let right = (size.width() - x).max(text_x);
            let clip = Rect::new(text_x, 0.0, (right - text_x).max(0.0), size.height())?;
            if clip.width() > 0.0 {
                p.with_clip(clip, |p| {
                    text.paint(
                        p,
                        crate::Point::new(text_x, centered(size.height(), text.size().height()))?,
                        p.color(if enabled || read_only {
                            ColorRole::OnSurface
                        } else {
                            ColorRole::Muted
                        }),
                    )
                })?;
            }
        }
        if self.input.focused() {
            focus_ring(p, rect)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties.insert(
            "text".into(),
            InspectValue::Text(self.caption.text().to_owned()),
        );
        self.caption.report_fit(&mut d);
        d.properties
            .insert("checked".into(), InspectValue::Bool(self.checked));
        d.properties
            .insert("enabled".into(), InspectValue::Bool(self.focusable()));
        d.properties.insert(
            "read_only".into(),
            InspectValue::Bool(self.shows_read_only()),
        );
        d.validation.interactive = self.interactive();
        d.semantics = Some(
            Semantics::new(if self.switch {
                SemanticRole::Switch
            } else {
                SemanticRole::Checkbox
            })
            .name(self.caption.text())
            .value(SemanticValue::Bool(self.checked))
            .read_only(self.shows_read_only())
            .disabled(!self.interactive() && !self.shows_read_only())
            .actions(self.interactive().then_some(SemanticAction::Toggle)),
        );
        d
    }
}
macro_rules! boolean_widget {
    ($name:ident, $switch:expr, $doc:literal) => {
        #[doc = $doc]
        ///
        /// Takes its value by the path its constructor chooses: a
        /// shared UI-local `Signal<bool>` it writes ([`Self::new`]), a boolean
        /// [`Parameter`] it edits through the parameter's host
        /// ([`Self::for_parameter`]), or a value the application owns and
        /// describes, which the control shows and never writes
        /// ([`Self::controlled`]). Enabled by default. The
        /// entire label activates on primary release inside or matched unmodified Enter/Space
        /// release; OS repeats do not toggle. Escape, focus loss, hiding and removal
        /// cancel pending activation; an idle control leaves Escape to View,
        /// Window and Application commands. External changes repaint only
        /// subscribed controls. Re-describing the control under the same key
        /// applies its label, binding and enabled state, cancelling a pending
        /// activation when the binding, the path or a controlled value changes.
        /// A plain label wider than the control ends in an ellipsis and keeps
        /// its full name.
        ///
        /// A control named by text shown elsewhere, such as a column header
        /// or a [`PropertyGrid`](crate::PropertyGrid) row's label, takes an
        /// empty label and goes in a [`Field`](crate::Field) with that text as
        /// the label and [`Field::hide_label`](crate::Field::hide_label): the
        /// text then names the control in inspection and accessibility without
        /// being drawn twice.
        ///
        #[doc = concat!(
            "```\n",
            "# use pert_ui_widgets as pert_ui;\n",
            "use pert_ui::{", stringify!($name), ", Element, KeyAction, KeyCode, Runtime};\n",
            "let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);\n",
            "let enabled = ui.signal(false);\n",
            "let control = ui.mount_tree(Element::new(\"enabled\", ",
            stringify!($name), "::new(enabled.clone(), \"Enabled\")))?;\n",
            "ui.focus(&control)?;\n",
            "ui.key_input(KeyCode::Space, KeyAction::Press)?;\n",
            "ui.key_input(KeyCode::Space, KeyAction::Release)?;\n",
            "assert!(enabled.get()?);\n",
            "# Ok::<(), Box<dyn std::error::Error>>(())\n",
            "```",
        )]
        #[must_use]
        pub struct $name(BooleanControl);
        description_debug!($name);
        impl $name {
            /// Creates a labeled control sharing the supplied local value.
            ///
            /// The label is a [`TextSource`]: fixed plain or rich content, or a
            /// binding the label follows, such as a translation.
            pub fn new(value: impl Into<Signal<bool>>, label: impl Into<TextSource>) -> Self {
                let value: Signal<bool> = value.into();
                Self(BooleanControl::new(label, Rc::new(value), $switch))
            }
            /// Creates a labeled control showing `checked`, which the application
            /// owns; each user toggle proposes the opposite value to `on_change`.
            ///
            /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
            ///
            /// The control writes nothing. It shows the described value only: a
            /// toggle leaves it as it is, and a new description with another
            /// value changes it. The application applies a proposal by changing
            /// its model so that the control is described again with the new
            /// value, as a list's rows, a table's cells or a [`Dynamic`](crate::Dynamic)
            /// are; the next successful flush then shows it, before layout and
            /// paint. It refuses by changing nothing. `on_change` is called at
            /// the moments a signal-bound control writes: a matched primary
            /// release inside and a matched unmodified Enter or Space release.
            /// Two activations before the next description propose the same
            /// value twice. A callback error propagates from the input call;
            /// nothing is rolled back or replayed.
            ///
            /// A description with the same value keeps a pending activation; a
            /// changed value, or another path under the same key, cancels it, so
            /// a press never releases into a proposal against another value. The
            /// callback follows each description, and a later
            /// [`on_change`](Self::on_change) replaces it. Inspection and
            /// semantics report the described value.
            ///
            #[doc = concat!(
                "```\n",
                "# use pert_ui_widgets as pert_ui;\n",
                "use pert_ui::{", stringify!($name), ", Dynamic, InspectValue, IntoElement, KeyAction, KeyCode, Runtime};\n",
                "use std::time::Duration;\n",
                "let checked = |ui: &Runtime, key: &str| ui.inspect().components.into_iter()\n",
                "    .find(|c| c.key == key).and_then(|c| c.details.properties.get(\"checked\").cloned());\n",
                "let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);\n",
                "// Refused: the callback changes nothing, so the box stays unchecked.\n",
                "let refused = ui.mount_tree(",
                stringify!($name), "::controlled(false, \"Locked\", |_, _| Ok(())).key(\"locked\"))?;\n",
                "ui.focus(&refused)?;\n",
                "ui.key_input(KeyCode::Space, KeyAction::Press)?;\n",
                "ui.key_input(KeyCode::Space, KeyAction::Release)?;\n",
                "ui.flush(Duration::ZERO)?;\n",
                "assert_eq!(checked(&ui, \"locked\"), Some(InspectValue::Bool(false)));\n",
                "// Applied: the model changes and describes the control again.\n",
                "let model = ui.signal(false);\n",
                "let store = model.clone();\n",
                "let root = ui.mount_tree(Dynamic::new(&model, move |_, &on| {\n",
                "    let store = store.clone();\n",
                "    ", stringify!($name), "::controlled(on, \"Enabled\", move |_, on| store.set(on)).key(\"box\")\n",
                "}).key(\"model\"))?;\n",
                "ui.flush(Duration::ZERO)?;\n",
                "let applied = ui.find(&root, &[\"box\"])?.ok_or(\"the control\")?;\n",
                "ui.focus(&applied)?;\n",
                "ui.key_input(KeyCode::Space, KeyAction::Press)?;\n",
                "ui.key_input(KeyCode::Space, KeyAction::Release)?;\n",
                "ui.flush(Duration::ZERO)?;\n",
                "assert!(model.get()?);\n",
                "assert_eq!(checked(&ui, \"box\"), Some(InspectValue::Bool(true)));\n",
                "# Ok::<(), Box<dyn std::error::Error>>(())\n",
                "```",
            )]
            pub fn controlled(
                checked: bool,
                label: impl Into<TextSource>,
                on_change: impl FnMut(&mut EventContext, bool) -> Result<(), RuntimeError> + 'static,
            ) -> Self {
                let mut control = BooleanControl::new(label, Rc::new(Controlled(checked)), $switch);
                control.checked = checked;
                control.on_change = Some(Box::new(on_change));
                Self(control)
            }
            /// Creates a control bound to a boolean parameter, labeled with the
            /// parameter's name until [`Self::label`] replaces it. The label
            /// follows a changed specification name; icon slots from
            /// [`Self::leading_icon`] and [`Self::trailing_icon`] decorate it
            /// without replacing it.
            ///
            /// Each activation that changes the value is one begin/commit pair at
            /// the revision observed when the press started; a revision change in
            /// between cancels the activation instead of retargeting it. The
            /// control shows a read-only parameter and takes focus without
            /// accepting edits; it is disabled while the parameter is unavailable
            /// or has a delivery fault, or while remote authority is pending, unknown
            /// or disconnected. Keep the `ParameterHost` alive for as
            /// long as editing is available.
            pub fn for_parameter(parameter: Parameter<bool>) -> Self {
                let mut control = BooleanControl::new("", Rc::new(parameter), $switch);
                control.follows_name = true;
                Self(control)
            }
            /// Replaces the label with a [`TextSource`]: fixed plain or rich
            /// content, or a binding the label follows. On a control made with
            /// [`Self::for_parameter`] the label then no longer follows the
            /// parameter's name; a bound replacement, such as an application
            /// translation, follows its binding instead. Icon slots are kept.
            pub fn label(mut self, label: impl Into<TextSource>) -> Self {
                self.0.caption.set_source(label.into());
                self.0.follows_name = false;
                self
            }
            /// Sets the leading icon with a themed gap between the box and the
            /// label. Repeated calls replace this slot; it stays when the label
            /// changes, including a parameter's name.
            pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
                self.0.caption.leading = Some(icon.into());
                self
            }
            /// Sets the trailing icon with a themed gap after the label.
            /// Repeated calls replace this slot; it stays when the label
            /// changes, including a parameter's name.
            pub fn trailing_icon(mut self, icon: impl Into<IconSource>) -> Self {
                self.0.caption.trailing = Some(icon.into());
                self
            }
            /// Reports each successful user write or remote proposal submission,
            /// synchronously after it occurs; on a [controlled](Self::controlled)
            /// control, which writes nothing, it receives each user proposal
            /// instead, where the other paths write. Application writes, refused
            /// edits and authority responses do not call it. Failure propagates
            /// without rollback or replay. Redescription replaces the handler,
            /// including removing it.
            ///
            /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
            pub fn on_change(mut self, handler: impl FnMut(&mut EventContext, bool)
                -> Result<(), RuntimeError> + 'static) -> Self {
                self.0.on_change = Some(Box::new(handler));
                self
            }
            /// Permanently disables user edits and automatic focus; external values remain visible.
            pub fn disabled(self) -> Self {
                self.enabled(false)
            }
            /// Restricts edits and focus with a fixed or reactive permission; allowed by default.
            /// Repeated calls combine restrictions. Revocation cancels armed input at update;
            /// parameter editability remains an additional restriction. Redescription replaces
            /// this description's permission. External values remain visible.
            /// A binding from another runtime fails the update with [`RuntimeError::ForeignRuntime`].
            pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
                self.0.enablement = self.0.enablement.and(permission);
                if let Some(enabled) = self.0.enablement.fixed() {
                    self.0.enabled = enabled;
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
                self.0.editability = self.0.editability.and(permission);
                if self.0.editability.fixed() == Some(false) {
                    self.0.editable = false;
                    self.0.read_only = true;
                }
                self
            }
        }
        impl Component for $name {
            fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
                self.0.reconcile(next.0)
            }
            fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
                self.0.hover_changed(cx, hovered);
            }
            fn focusable(&self) -> bool {
                self.0.focusable()
            }
            fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
                self.0.update(cx)
            }
            fn measure_limits(
                &self,
                cx: &MeasureContext<'_>,
            ) -> Result<SizeLimits, RuntimeError> {
                self.0.measure_limits(cx)
            }
            fn measure(
                &self,
                cx: &MeasureContext<'_>,
                a: Constraints,
            ) -> Result<Size, RuntimeError> {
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
    };
}
boolean_widget!(
    Checkbox,
    false,
    "A two-state checkbox with a clickable label and visible keyboard focus."
);
boolean_widget!(
    Toggle,
    true,
    "An on/off switch with a clickable label and visible keyboard focus."
);
