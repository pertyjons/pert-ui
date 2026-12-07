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
