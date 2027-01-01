//! A retained color sample, optionally activatable to open an editor.
use crate::shared::{
    access::Access,
    chrome::control_shape,
    name::OptionalName,
    press::{ActivateFn, Press},
    support::leaf,
    value_source::ValueSource,
};
use crate::*;

// Fixed neutral checkerboard behind translucent colors, as gamma-encoded
// #cccccc and #999999 in linear light. They do not follow the theme, so a
// translucent color looks the same over them in light and dark mode.
const CHECKER_LIGHT: Color = match Color::from_linear(0.603_8, 0.603_8, 0.603_8, 1.0) {
    Ok(color) => color,
    Err(_) => unreachable!(),
};
const CHECKER_DARK: Color = match Color::from_linear(0.318_5, 0.318_5, 0.318_5, 1.0) {
    Ok(color) => color,
    Err(_) => unreachable!(),
};

/// Most checker cells along either axis of one rectangle.
const MAX_CHECKER_CELLS: f32 = 64.0;

/// Fills `rect` with the fixed neutral checkerboard that shows translucency,
/// in cells half `MetricRole::IconSize` wide, aligned to the rectangle's
/// top-left corner. Cells grow so that neither axis holds more than
/// [`MAX_CHECKER_CELLS`], which bounds the work for any valid theme metric or
/// allocation, including a zero icon size.
pub(crate) fn paint_checkerboard(painter: &mut Painter, rect: Rect) -> Result<(), DrawError> {
    painter.fill_rect(rect, CHECKER_DARK);
    let [left, top, width, height] = rect.values();
    let cell =
        (painter.metric(MetricRole::IconSize) / 2.0).max(width.max(height) / MAX_CHECKER_CELLS);
    if !(cell > 0.0 && cell.is_finite()) {
        // An empty rectangle has no cells to draw.
        return Ok(());
    }
    let columns = (width / cell).ceil() as u32;
    let rows = (height / cell).ceil() as u32;
    for row in 0..rows {
        for column in (row % 2..columns).step_by(2) {
            let x = column as f32 * cell;
            let y = row as f32 * cell;
            let cell_rect =
                Rect::new(left + x, top + y, cell.min(width - x), cell.min(height - y))?;
            painter.fill_rect(cell_rect, CHECKER_LIGHT);
        }
    }
    Ok(())
}

/// A square sample of one [`Color`], drawn over a checkerboard when the color
/// is translucent.
///
/// The swatch presents a value the application owns: a constant through
/// [`ColorSwatch::new`] or a binding through [`ColorSwatch::bound`], whose
/// changes repaint it without layout. It never writes the color.
///
/// By default it is static: not focusable, with no Tab stop, reported to
/// inspection as an [`SemanticRole::Image`]. [`ColorSwatch::on_activate`] makes
/// it an action with [`Button`]'s activation rules, for example to open a color
/// editor in a [`Popover`]: a primary press and release inside, or unmodified Enter or
/// Space released on the focused swatch, activates once; release outside,
/// Escape, focus loss, hiding and removal cancel. It is then reported as a
/// [`SemanticRole::Button`].
///
/// Either way the inspection name is the [`ColorSwatch::name`] text, or else the
/// element's label ([`Element::with_label`](crate::Element::with_label)), that of
/// a [`Field`](crate::Field) around it, or the color's [`Color::to_hex`] text,
/// and the semantic value is the hex text. The `color` property holds the same text and the box model's
/// `background` the linear channels.
///
/// Default size is a square of the theme's `MetricRole::ControlHeight`; a
/// parent may allocate more or less. Its corners follow
/// `MetricRole::CornerRadius`, as other controls' do. Translucent colors show the fixed neutral
/// checkerboard beneath them, in cells half `MetricRole::IconSize` wide; opaque
/// colors draw no checkerboard. The color itself is drawn unchanged when the
/// swatch is disabled, and only its outline turns muted.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
/// use pert_ui::{KeyAction, KeyCode};
/// use std::time::Duration;
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
/// let color = ui.signal(Color::from_hex("#2090a0cc")?);
/// let opened = ui.signal(false);
/// let open = opened.clone();
/// let swatch = ColorSwatch::bound(color.read_only())
///     .name("Track color")
///     .on_activate(move |_| open.set(true));
/// let id = ui.mount_tree(Element::new("swatch", swatch))?;
/// ui.flush(Duration::ZERO)?;
/// ui.focus(&id)?;
/// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
/// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
/// assert!(opened.get()?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the swatch under the same key applies its color or binding,
/// name, enablement and action; adding or removing the action cancels a pending
/// activation.
#[must_use]
pub struct ColorSwatch {
    painted: std::cell::Cell<Option<Color>>,
    color: Color,
    source: ValueSource<Color>,
    /// Without a name, the swatch is named after its color.
    name: OptionalName,
    action: Option<ActivateFn>,
    access: Access,
    press: Press,
}
description_debug!(ColorSwatch);
impl ColorSwatch {
    /// Creates a static swatch of a constant color.
    pub fn new(color: Color) -> Self {
        Self::with_source(ValueSource::Fixed(color), color)
    }
    fn with_source(source: ValueSource<Color>, color: Color) -> Self {
        Self {
            painted: std::cell::Cell::new(None),
            color,
            source,
            name: OptionalName::default(),
            action: None,
            access: Access::default(),
            press: Press::default(),
        }
    }
    /// Creates a static swatch that follows a color binding. Changes repaint
    /// the swatch without measuring it again.
    pub fn bound(color: impl Into<ReadSignal<Color>>) -> Self {
        Self::with_source(ValueSource::Bound(color.into()), Color::WHITE)
    }
    /// Names what the color is for, such as "Track color", for inspection and
    /// tools, as a [`TextSource`]: fixed text, a binding the name follows, or
    /// a [`StringRole`](crate::StringRole) of the installed
    /// [`UiStrings`](crate::UiStrings), which the swatch follows when another
    /// table is installed. Only the plain text is used. Without a name, and
    /// while the name is empty (fixed empty text, or a binding or role that
    /// reads empty), the element's label
    /// ([`Element::with_label`](crate::Element::with_label)) is used, or else the
    /// hex text of the color; fixed empty text
    /// therefore leaves the name unset. Redescription with the same binding or
    /// role keeps the name already read; another source is read at the next
    /// update.
    pub fn name(mut self, name: impl Into<TextSource>) -> Self {
        self.name.set(name);
        self
    }
    /// Makes the swatch an action: focusable, with one Tab stop, and running
    /// `action` on the UI thread once per completed activation. The callback
    /// may write bindings, such as one that opens a picker; its error
    /// propagates out of the input call.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_activate(
        mut self,
        action: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.action = Some(Box::new(action));
        self
    }
    /// Disables activation and removes the Tab stop. A static swatch is
    /// unaffected apart from its muted outline. Equivalent to
    /// `enabled(false)`; a later permission cannot lift the denial.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts activation with a fixed or reactive permission; allowed by
    /// default. Repeated calls combine restrictions; every condition must
    /// allow. Revocation cancels armed input and removes the Tab stop at the
    /// next update, so focus moves away; same-key redescription replaces the
    /// permission with the new description's. A static swatch only shows the
    /// muted outline. A binding from another runtime fails the update with
    /// [`RuntimeError::ForeignRuntime`].
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.access.enable(permission);
        self
    }
    fn interactive(&self) -> bool {
        self.action.is_some() && self.is_enabled()
    }
    fn is_enabled(&self) -> bool {
        self.access.mode().is_available()
    }
}
impl Component for ColorSwatch {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let paint = self.source.adopt(next.source, &mut self.color)
            | self.name.reconcile(next.name)
            | self.access.reconcile(next.access)
            | (self.action.is_some() != next.action.is_some());
        self.action = next.action;
        if !self.interactive() {
            self.press.end();
        }
        paint.then_some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.press.release_ended(cx);
        self.access.read(cx)?;
        self.press.settle(cx, self.interactive());
        self.color = self.source.read_paint(cx)?;
        self.name.update(cx)
    }
    fn focusable(&self) -> bool {
        self.interactive()
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        self.interactive().then_some(CursorIcon::Default)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        self.press.hover_changed(cx, hovered);
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let side = cx.metric(MetricRole::ControlHeight);
        Ok(Size::new(side, side)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        leaf(cx)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let (activated, outcome) = self.press.pointer(cx, event, self.interactive())?;
        if activated && let Some(action) = &mut self.action {
            action(cx)?;
        }
        Ok(outcome)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let (activated, outcome) = self.press.keyboard(cx, event, keys, self.interactive());
        if activated && let Some(action) = &mut self.action {
            action(cx)?;
        }
        Ok(outcome)
    }
    fn input_reset(&mut self) {
        self.press.reset();
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let rect = Rect::from_size(size);
        let shape = control_shape(painter)?;
        if self.color.alpha() < 1.0 {
            // One clip around both, so the edge is covered once.
            painter.with_part(PaintPart::Frame, |p| {
                p.with_shape_clip(rect, shape, |painter| -> Result<(), DrawError> {
                    paint_checkerboard(painter, rect)?;
                    if self.color.alpha() > 0.0 {
                        painter.fill_rect(rect, self.color);
                    }
                    Ok(())
                })
            })?;
        } else {
            painter.with_part(PaintPart::Frame, |p| p.fill_shape(rect, shape, self.color))?;
        }
        if self.press.focused() && self.interactive() {
            // Focus replaces the resting outline over any application color.
            painter.focus_ring(rect, shape)?;
        } else {
            let role = if self.press.pressed() {
                ColorRole::ButtonPressed
            } else if !self.is_enabled() {
                ColorRole::Muted
            } else if self.press.hovered() && self.interactive() {
                ColorRole::OnSurface
            } else {
                ColorRole::Outline
            };
            painter.with_part(PaintPart::Frame, |p| {
                p.stroke_shape(
                    rect,
                    shape,
                    Length::new(p.metric(MetricRole::BorderWidth))?,
                    p.color(role),
                )
            })?;
        }
        self.painted.set(
            (self.color.alpha() > 0. && size.width() > 0. && size.height() > 0.)
                .then_some(self.color),
        );
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        let hex = self.color.to_hex();
        details
            .properties
            .insert("color".into(), InspectValue::Text(hex.clone()));
        details.box_model.background = self.painted.get().map(Into::into);
        let semantics = if self.action.is_some() {
            details
                .properties
                .insert("enabled".into(), InspectValue::Bool(self.is_enabled()));
            details.validation.interactive = self.is_enabled();
            Semantics::new(SemanticRole::Button)
                .disabled(!self.is_enabled())
                .enabled_actions([SemanticAction::Activate])
        } else {
            Semantics::new(SemanticRole::Image)
        };
        let semantics = semantics
            .name(self.name.text().unwrap_or_default())
            .default_name(hex.as_str());
        details.semantics = Some(semantics.value(SemanticValue::Text(hex)));
        details
    }
}
