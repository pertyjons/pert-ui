use pert_ui::*;
use std::sync::Arc;

#[derive(Clone, Debug)]
enum Brush {
    Literal(Paint),
    Relative(Gradient, Arc<GradientStops>),
    Role(ColorRole),
}

/// Shared mark appearance. Defaults to a theme accent selected by series
/// identity, a two logical pixel stroke and no shadow. Paint setters replace
/// each other. Relative gradients span the plot once, across all runs.
///
/// ```
/// use pert_ui::{Color,Gradient,Length,Point,Shadow};
/// use pert_ui_extras::plot::PlotStyle;
/// let ink = Color::from_srgb8(23, 112, 204, 255);
/// let fade = Gradient::linear(Point::new(0.,0.)?,Point::new(0.,1.)?,
///     [(0.,ink),(1.,ink.with_alpha(0.1)?)])?;
/// let style = PlotStyle::default().gradient(fade)?
///     .shadow(Shadow::new(Length::from(4)),ink.with_alpha(0.3)?);
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
#[must_use]
#[derive(Clone, Debug, Default)]
pub struct PlotStyle {
    brush: Option<Brush>,
    marker: Option<PlotMarker>,
    pub(super) width: Option<Length>,
    pub(super) shadow: Option<(Shadow, Color)>,
}
impl PlotStyle {
    /// Overrides the alternating circle and square defaults for point marks.
    pub fn marker(mut self, marker: PlotMarker) -> Self {
        self.marker = Some(marker);
        self
    }
    pub(super) fn shape(&self, slot: usize, radius: u16) -> Shape {
        match self.marker.unwrap_or(if slot.is_multiple_of(2) {
            PlotMarker::Circle
        } else {
            PlotMarker::Square
        }) {
            PlotMarker::Circle => Shape::rounded(Length::from(radius)),
            PlotMarker::Square => Shape::RECTANGLE,
        }
    }
    /// Sets a solid color or a literal gradient in component coordinates.
    pub fn paint(mut self, paint: impl Into<Paint>) -> Self {
        self.brush = Some(Brush::Literal(paint.into()));
        self
    }
    /// Resolves a theme role on each paint.
    pub fn role(mut self, role: ColorRole) -> Self {
        self.brush = Some(Brush::Role(role));
        self
    }
    /// Resolves gradient geometry in plot fractions. (0,0) is top left,
    /// (1,1) bottom right. Radial radii scale separately, sweep angles
    /// retain their clockwise orientation. The legend uses its own bounds.
    ///
    /// # Errors
    /// Propagates [GradientStops::new] validation errors.
    pub fn gradient(mut self, gradient: Gradient) -> Result<Self, GradientError> {
        let stops = GradientStops::new(gradient.stops(), gradient.space())?;
        self.brush = Some(Brush::Relative(gradient, stops));
        Ok(self)
    }
    /// Sets logical stroke width. Zero suppresses the stroke.
    pub fn width(mut self, width: Length) -> Self {
        self.width = Some(width);
        self
    }
    /// Adds a shadow immediately behind its caster.
    pub fn shadow(mut self, shadow: Shadow, color: Color) -> Self {
        self.shadow = Some((shadow, color));
        self
    }
    pub(super) fn reach(&self, scale: f64) -> f64 {
        let extra = self.shadow.map_or(0., |(s, _)| {
            let o = s.offset();
            f64::from(o.x().abs().max(o.y().abs()))
                + f64::from(s.spread().abs())
                + 4. * f64::from(s.blur_radius().get())
        });
        4. + extra + 1. / scale + self.width.map_or(2., |l| f64::from(l.get()))
    }
    pub(super) fn resolve(&self, p: &Painter, area: Rect, role: ColorRole, legend: bool) -> Paint {
        match &self.brush {
            None => p.color(role).into(),
            Some(Brush::Role(r)) => p.color(*r).into(),
            Some(Brush::Literal(Paint::Gradient(g))) if legend => g.stops()[0].1.into(),
            Some(Brush::Literal(paint)) => paint.clone(),
            Some(Brush::Relative(g, stops)) => {
                let [x, y, w, h] = area.values().map(f64::from);
                let at = |[a, b]: [f64; 2]| [x + a * w, y + b * h];
                let size = |[a, b]: [f64; 2]| [a * w, b * h];
                use GradientGeometry::*;
                let geometry = match g.geometry() {
                    Linear { start, axis } => Linear {
                        start: at(start),
                        axis: size(axis),
                    },
                    Radial {
                        center,
                        radii,
                        inner,
                    } => Radial {
                        center: at(center),
                        radii: size(radii),
                        inner,
                    },
                    Sweep {
                        center,
                        start_degrees,
                        sweep_degrees,
                    } => Sweep {
                        center: at(center),
                        start_degrees,
                        sweep_degrees,
                    },
                    _ => return g.clone().into(),
                };
                Gradient::from_stops(geometry, g.extend(), stops.clone())
                    .with_range_policy(g.range_policy())
                    .into()
            }
        }
    }
}

/// Shape of point marks and isolated line samples, including their legend swatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlotMarker {
    /// Round dot.
    Circle,
    /// Square with the same bounding box as a dot.
    Square,
}

/// Presentation of one axis. Grid lines and numeric tick labels are visible
/// by default. Titles are empty and gutters reserve 52 logical pixels, or only
/// what is shown with [`Plot::fit_gutters`](super::Plot::fit_gutters).
/// Labels that do not fit are omitted. Presentation never changes data units.
///
/// ```
/// use pert_ui_extras::plot::{Plot, PlotAxis, PlotAxisStyle};
/// let axis = PlotAxis::linear(0., 10.)?;
/// let style = PlotAxisStyle::default().title("Time").format(|x| format!("{x} s"));
/// let plot = Plot::new(axis, axis, [])?.x_style(style);
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
#[must_use]
#[derive(Default)]
pub struct PlotAxisStyle {
    pub(super) title: String,
    pub(super) hide_ticks: bool,
    pub(super) hide_grid: bool,
    extra: Length,
    formatter: Option<Box<dyn Fn(f64) -> String>>,
}
impl std::fmt::Debug for PlotAxisStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlotAxisStyle")
            .field("title", &self.title)
            .field("ticks", &!self.hide_ticks)
            .field("grid", &!self.hide_grid)
            .field("fixed_gutter", &self.margin())
            .field("custom_format", &self.formatter.is_some())
            .finish()
    }
}
impl PlotAxisStyle {
    /// Adds a single-line title outside the tick labels, reserving 24 logical pixels.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// Shows or hides numeric tick labels independently of grid lines.
    pub fn ticks(mut self, visible: bool) -> Self {
        self.hide_ticks = !visible;
        self
    }
    /// Shows or hides grid lines for this axis.
    pub fn grid(mut self, visible: bool) -> Self {
        self.hide_grid = !visible;
        self
    }
    /// Reserves additional logical pixels below x or left of y for wider labels.
    pub fn extra_gutter(mut self, extra: Length) -> Self {
        self.extra = extra;
        self
    }
    /// Replaces numeric tick formatting. Use a pure UI-thread function returning
    /// one line. Layouts may be reused until data, layout or view changes.
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.formatter = Some(Box::new(format));
        self
    }
    /// The fitted gutter, with `ticks` pixels for tick labels if shown.
    pub(super) fn fitted(&self, ticks: f32) -> f32 {
        self.extra.get()
            + if self.title.is_empty() { 0. } else { 24. }
            + if self.hide_ticks { 0. } else { ticks }
    }
    /// The gutter of a plot that does not fit its gutters.
    pub(super) fn margin(&self) -> f32 {
        self.extra.get() + if self.title.is_empty() { 52. } else { 76. }
    }
    pub(super) fn label(&self, value: f64) -> String {
        if let Some(format) = &self.formatter {
            return format(value);
        }
        if value == 0. {
            return "0".into();
        }
        let short = format!("{value:.12e}");
        short
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (*v - value).abs() <= 4. * f64::EPSILON * value.abs())
            .unwrap_or(value)
            .to_string()
    }
}
