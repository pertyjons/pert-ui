//! The box every control sizes itself with: themed padding around its
//! content, a minimum height and the rule for when content makes it taller.
use crate::{
    ArrangeContext, GeometryError, MeasureContext, MetricRole, Painter, Rect, Size, ThemeMetrics,
};

mod sealed {
    pub trait Sealed {}
}

/// A place theme measurements are read from: a layout context, a painter or
/// a metrics table.
///
/// Reading through a context subscribes the component as that context's own
/// `metric` method does, so a [`ControlBox`] built during measurement follows
/// density and theme changes. The trait is sealed: the library implements it
/// for [`MeasureContext`], [`ArrangeContext`], [`Painter`] and
/// [`ThemeMetrics`], which resolve validated measurements.
pub trait MetricSource: sealed::Sealed {
    /// Resolves `role` in logical pixels.
    fn metric(&self, role: MetricRole) -> f32;
}
impl sealed::Sealed for MeasureContext<'_> {}
impl MetricSource for MeasureContext<'_> {
    fn metric(&self, role: MetricRole) -> f32 {
        MeasureContext::metric(self, role)
    }
}
impl sealed::Sealed for ArrangeContext<'_> {}
impl MetricSource for ArrangeContext<'_> {
    fn metric(&self, role: MetricRole) -> f32 {
        self.measurement().metric(role)
    }
}
impl sealed::Sealed for Painter {}
impl MetricSource for Painter {
    fn metric(&self, role: MetricRole) -> f32 {
        Painter::metric(self, role)
    }
}
impl sealed::Sealed for ThemeMetrics {}
impl MetricSource for ThemeMetrics {
    fn metric(&self, role: MetricRole) -> f32 {
        ThemeMetrics::metric(self, role)
    }
}

/// The geometry variant of a [`ControlBox`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlBoxKind {
    /// A standalone framed control, such as a button, a field or a dropdown:
    /// [`MetricRole::ControlPaddingX`] and [`MetricRole::ControlPaddingY`]
    /// around the content, at least [`MetricRole::ControlHeight`] tall.
    Framed,
    /// A control that sits in a dense strip, such as a toolbar or an editor
    /// header: half the horizontal padding of [`Self::Framed`], the same
    /// vertical padding and minimum height.
    Inline,
    /// A compact token inside another control or a wrapping row, such as a
    /// chip: the horizontal padding of [`Self::Framed`], half its vertical
    /// padding, and at least an icon tall. It has no control-height minimum,
    /// so a row of chips fits inside a framed control.
    Chip,
}

/// The padding, minimum height and height rule of a control.
///
/// Built-in controls size themselves with one, and a custom control that
/// does the same lines up with them at every density, display scale and
/// zoom. Build it where the measurements are read, during measurement,
/// arrangement or painting; it holds resolved numbers and is not retained
/// across a theme change.
///
/// **Height rule.** A control is its minimum height while one line of body
/// text fits, and grows with taller content. Text is measured in whole
/// physical pixels, so at fractional scales a line can be a fraction taller
/// than the minimum height allows for. Such a line may use up to a quarter
/// of the padding above and below it before the control grows, which keeps
/// controls in a row the same height; [`Self::content_rect`] includes that
/// allowance.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::*;
///
/// #[derive(Debug)]
/// struct Tag(String);
/// impl Component for Tag {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
///         Ok(())
///     }
///     fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
///         let text = cx.rich_text(&RichText::from(self.0.as_str()), None, TextStyle::Body)?;
///         Ok(ControlBox::new(cx, ControlBoxKind::Framed).size(text.size())?)
///     }
///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
///         let inner = ControlBox::new(painter, ControlBoxKind::Framed)
///             .content_rect(painter.size())?;
///         let content = RichText::from(self.0.as_str());
///         let text = painter.rich_text(&content, Some(inner.width()), TextStyle::Body)?;
///         let y = inner.y() + (inner.height() - text.size().height()) / 2.0;
///         let color = painter.color(ColorRole::OnSurface);
///         text.paint(painter, Point::new(inner.x(), y)?, color)
///     }
/// }
///
/// let mut ui = Runtime::new();
/// ui.set_viewport(Viewport::new(320.0, 200.0, 1.0)?)?;
/// let root = ui.mount_tree(Row::new([
///     Element::new("tag", Tag("Draft".into())),
///     Element::new("save", Button::new("Save", |_| Ok(()))),
/// ]).key("row"))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// let height = |key: &str| -> Result<f32, Box<dyn std::error::Error>> {
///     let id = ui.find_descendant(&root, key)?.ok_or("mounted")?;
///     Ok(ui.bounds(&id)?.ok_or("arranged")?.height())
/// };
/// assert_eq!(height("tag")?, height("save")?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct ControlBox {
    padding_x: f32,
    padding_y: f32,
    min_height: f32,
    slack: f32,
}
impl ControlBox {
    /// Resolves the box of `kind` from the current theme measurements.
    pub fn new(metrics: &impl MetricSource, kind: ControlBoxKind) -> Self {
        let padding_x = metrics.metric(MetricRole::ControlPaddingX);
        let padding_y = metrics.metric(MetricRole::ControlPaddingY);
        match kind {
            ControlBoxKind::Framed => Self {
                padding_x,
                padding_y,
                min_height: metrics.metric(MetricRole::ControlHeight),
                slack: padding_y / 2.0,
            },
            ControlBoxKind::Inline => Self {
                padding_x: padding_x / 2.0,
                padding_y,
                min_height: metrics.metric(MetricRole::ControlHeight),
                slack: padding_y / 2.0,
            },
            ControlBoxKind::Chip => Self {
                padding_x,
                padding_y: padding_y / 2.0,
                min_height: metrics.metric(MetricRole::IconSize) + padding_y,
                slack: 0.0,
            },
        }
    }
    /// Replaces the minimum height, for a control whose strip has its own,
    /// such as a tab with [`MetricRole::TabHeight`]. The height rule is
    /// unchanged.
    pub fn min_height(mut self, height: crate::Length) -> Self {
        self.min_height = height.get();
        self
    }
    /// Space on the left and on the right of the content.
    #[must_use]
    pub const fn padding_x(&self) -> f32 {
        self.padding_x
    }
    /// Nominal space above and below the content. A single line may use part
    /// of it; see the [height rule](Self#height-rule).
    #[must_use]
    pub const fn padding_y(&self) -> f32 {
        self.padding_y
    }
    /// The minimum outer height.
    #[must_use]
    pub const fn minimum_height(&self) -> f32 {
        self.min_height
    }
    /// Outer height for content `content_height` tall: the minimum height
    /// while the content fits by the [height rule](Self#height-rule),
    /// otherwise the content plus the padding above and below.
    #[must_use]
    pub fn height(&self, content_height: f32) -> f32 {
        let natural = content_height + 2.0 * self.padding_y;
        if natural <= self.min_height + self.slack {
            self.min_height
        } else {
            natural
        }
    }
    /// Outer width for content `content_width` wide: the content plus the
    /// padding on both sides. A control applies its own minimum width.
    #[must_use]
    pub fn width(&self, content_width: f32) -> f32 {
        content_width + 2.0 * self.padding_x
    }
    /// Outer size for `content`: [`Self::width`] and [`Self::height`].
    ///
    /// # Errors
    /// [`GeometryError`] when the result is not a finite nonnegative size,
    /// which a valid `content` and theme do not produce.
    pub fn size(&self, content: Size) -> Result<Size, GeometryError> {
        Size::new(self.width(content.width()), self.height(content.height()))
    }
    /// The area content is laid out and clipped in, inside an allocation of
    /// `bounds`: inset by the horizontal padding, and by the vertical padding
    /// less the part a single line may use. Center content vertically in it.
    /// An allocation smaller than the padding gives an empty area inside it.
    ///
    /// # Errors
    /// [`GeometryError`] when `bounds` does not give a valid rectangle,
    /// which a valid size and theme do not produce.
    pub fn content_rect(&self, bounds: Size) -> Result<Rect, GeometryError> {
        let x = self.padding_x.min(bounds.width() / 2.0);
        let y = (self.padding_y - self.slack / 2.0)
            .max(0.0)
            .min(bounds.height() / 2.0);
        Rect::new(
            x,
            y,
            (bounds.width() - 2.0 * x).max(0.0),
            (bounds.height() - 2.0 * y).max(0.0),
        )
    }
}

/// Visual interaction state of a control, mapped to themed paint and foreground
/// roles.
///
/// Built-in framed controls and editable fields resolve their fills, borders,
/// focus rings and foregrounds from this state:
///
/// - [`Self::button_paint_role`] and [`Self::button_foreground`] read
///   `enabled`, `read_only`, `hovered` and `pressed`.
/// - [`Self::surface_foreground`] reads `enabled`.
/// - [`Painter::field_frame`] reads `enabled` and `hovered` for the fill and
///   `invalid` and `focused` for the border and focus ring (`pressed` and
///   `read_only` do not change an editable field's frame).
///
/// Starts enabled and at rest (`enabled = true`, all other flags `false`).
/// Read-only keeps full enabled contrast while suppressing hover/pressed
/// button fill transitions, matching the library's read-only contract.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{ColorRole, ControlState, PaintRole};
///
/// let rest = ControlState::new();
/// assert_eq!(rest.button_paint_role(), PaintRole::ButtonFrame);
/// assert_eq!(rest.button_foreground(), ColorRole::OnButton);
///
/// let pressed = ControlState::new().pressed(true);
/// assert_eq!(pressed.button_paint_role(), PaintRole::ButtonFramePressed);
/// assert_eq!(pressed.button_foreground(), ColorRole::OnButtonPressed);
///
/// let disabled = ControlState::new().enabled(false).pressed(true);
/// assert_eq!(disabled.button_paint_role(), PaintRole::ButtonFrameDisabled);
/// assert_eq!(disabled.button_foreground(), ColorRole::Muted);
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub struct ControlState {
    enabled: bool,
    read_only: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    invalid: bool,
}
impl Default for ControlState {
    fn default() -> Self {
        Self::new()
    }
}
impl ControlState {
    /// Enabled state at rest: not read-only, hovered, pressed, focused or
    /// invalid.
    pub const fn new() -> Self {
        Self {
            enabled: true,
            read_only: false,
            hovered: false,
            pressed: false,
            focused: false,
            invalid: false,
        }
    }
    /// Sets whether the control is available for interaction. Default `true`.
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    /// Sets whether the control shows a read-only value (focusable at full
    /// contrast, refusing edits). Default `false`.
    pub const fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
    /// Sets whether the pointer hovers over the control. Default `false`.
    pub const fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }
    /// Sets whether a pointer or keyboard activation is armed. Default `false`.
    pub const fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = pressed;
        self
    }
    /// Sets whether the control currently holds keyboard focus. Default `false`.
    pub const fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    /// Sets whether the control displays an invalid/error border. Default `false`.
    pub const fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    /// Whether the control is enabled.
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        self.enabled
    }
    /// Whether the control is read-only.
    #[must_use]
    pub const fn is_read_only(self) -> bool {
        self.read_only
    }
    /// Whether the control is hovered.
    #[must_use]
    pub const fn is_hovered(self) -> bool {
        self.hovered
    }
    /// Whether the control is pressed.
    #[must_use]
    pub const fn is_pressed(self) -> bool {
        self.pressed
    }
    /// Whether the control is focused.
    #[must_use]
    pub const fn is_focused(self) -> bool {
        self.focused
    }
    /// Whether the control is marked invalid.
    #[must_use]
    pub const fn is_invalid(self) -> bool {
        self.invalid
    }
    /// Whether the control accepts interactive state transitions: enabled and
    /// not read-only.
    #[must_use]
    pub const fn is_interactive(self) -> bool {
        self.enabled && !self.read_only
    }
    /// The button frame paint role for this state: disabled takes precedence,
    /// followed by pressed and hovered when interactive, then the resting role.
    #[must_use]
    pub const fn button_paint_role(self) -> crate::PaintRole {
        if !self.enabled {
            crate::PaintRole::ButtonFrameDisabled
        } else if self.pressed && !self.read_only {
            crate::PaintRole::ButtonFramePressed
        } else if self.hovered && !self.read_only {
            crate::PaintRole::ButtonFrameHover
        } else {
            crate::PaintRole::ButtonFrame
        }
    }
    /// The foreground color role paired with [`Self::button_paint_role`]:
    /// [`ColorRole::Muted`](crate::ColorRole::Muted) when disabled,
    /// [`ColorRole::OnButtonPressed`](crate::ColorRole::OnButtonPressed) while
    /// interactively pressed, and [`ColorRole::OnButton`](crate::ColorRole::OnButton)
    /// otherwise.
    #[must_use]
    pub const fn button_foreground(self) -> crate::ColorRole {
        if !self.enabled {
            crate::ColorRole::Muted
        } else if self.pressed && !self.read_only {
            crate::ColorRole::OnButtonPressed
        } else {
            crate::ColorRole::OnButton
        }
    }
    /// The foreground color role paired with a `Surface` or `SurfaceHover`
    /// fill: [`ColorRole::OnSurface`](crate::ColorRole::OnSurface) when enabled
    /// (including read-only) and [`ColorRole::Muted`](crate::ColorRole::Muted)
    /// when disabled.
    #[must_use]
    pub const fn surface_foreground(self) -> crate::ColorRole {
        if self.enabled {
            crate::ColorRole::OnSurface
        } else {
            crate::ColorRole::Muted
        }
    }
}
