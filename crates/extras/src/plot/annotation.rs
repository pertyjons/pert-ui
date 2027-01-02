//! Persistent annotations are painted content, so they never take focus or input.
use pert_ui::*;

/// Preferred side of a point. Placement tries other sides if necessary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlotPlacement {
    /// Prefer the space above the point.
    #[default]
    Above,
    /// Prefer the space below the point.
    Below,
    /// Prefer the left side.
    Left,
    /// Prefer the right side.
    Right,
}

/// Persistent noninteractive caption in domain units. Attach to an exact
/// sample with [super::PlotSeries::annotate] or to fixed coordinates using
/// [super::Plot::annotation]. Labels track navigation, disappear offscreen
/// and try alternate positions to avoid earlier labels. When none fits the
/// label is omitted. Uses theme colors and a leader by default.
///
/// ```
/// use pert_ui_extras::plot::{PlotAnnotation,PlotSeries,PlotSeriesId};
/// let label = PlotAnnotation::at(1000., -3.)?.label("Cutoff").value("-3 dB");
/// let line = PlotSeries::line(PlotSeriesId::new(), [(1000., -3.)])?.annotate(label)?;
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
#[must_use]
#[derive(Clone, Debug)]
pub struct PlotAnnotation {
    pub(super) x: f64,
    pub(super) y: f64,
    name: String,
    value: String,
    side: PlotPlacement,
    leader: bool,
    background: Option<Paint>,
    border: Option<Color>,
    shadow: Option<(Shadow, Color)>,
    ink: Option<Color>,
}
impl PlotAnnotation {
    /// Starts with the numeric y value, no caption, above the point.
    ///
    /// # Errors
    /// Rejects nonfinite coordinates.
    pub fn at(x: f64, y: f64) -> Result<Self, super::PlotError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(super::PlotError::InvalidAnnotation);
        }
        Ok(Self {
            x,
            y,
            name: String::new(),
            value: y.to_string(),
            side: PlotPlacement::Above,
            leader: true,
            background: None,
            border: None,
            shadow: None,
            ink: None,
        })
    }
    /// Replaces the optional caption.
    pub fn label(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
    /// Replaces the value with formatted text including any unit. Empty hides it.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }
    /// Chooses the preferred side before collision and edge handling.
    pub fn placement(mut self, side: PlotPlacement) -> Self {
        self.side = side;
        self
    }
    /// Controls the line from point to label. Defaults to visible.
    pub fn leader_line(mut self, visible: bool) -> Self {
        self.leader = visible;
        self
    }
    /// Overrides the theme surface with a local paint.
    pub fn background(mut self, paint: impl Into<Paint>) -> Self {
        self.background = Some(paint.into());
        self
    }
    /// Overrides the theme text and leader color.
    pub fn foreground(mut self, color: Color) -> Self {
        self.ink = Some(color);
        self
    }
    /// Adds a one logical pixel border. Defaults to none.
    pub fn border(mut self, color: Color) -> Self {
        self.border = Some(color);
        self
    }
    /// Adds an outer label shadow. Defaults to none.
    pub fn shadow(mut self, shadow: Shadow, color: Color) -> Self {
        self.shadow = Some((shadow, color));
        self
    }

    pub(super) fn draw(
        &self,
        p: &mut Painter,
        area: Rect,
        at: Point,
        used: &mut Vec<Rect>,
    ) -> Result<(), DrawError> {
        let text = format!("{} {}", self.name, self.value);
        if text.trim().is_empty() {
            return Ok(());
        }
        let layout = p.text(text.trim(), None, TextStyle::Body)?;
        let w = layout.size().width() + 14.;
        let h = layout.size().height() + 8.;
        if w > area.width() || h > area.height() {
            return Ok(());
        }
        let Some(rect) = self.place(w, h, area, at, used)? else {
            return Ok(());
        };
        let ink = self.ink.unwrap_or_else(|| p.color(ColorRole::OnSurface));
        if self.leader {
            let x = at.x().clamp(rect.x(), rect.x() + w);
            let y = at.y().clamp(rect.y(), rect.y() + h);
            let thin = StrokeStyle::new(Length::from(1));
            p.stroke_polyline(&[at, Point::new(x, y)?], thin, ink)?;
        }
        let shape = Shape::rounded(Length::from(4));
        let surface = || p.color(ColorRole::Surface).into();
        let background = self.background.clone().unwrap_or_else(surface);
        p.with_part(PaintPart::Frame, |p| -> Result<(), DrawError> {
            if let Some((shadow, color)) = self.shadow {
                p.shadow_shape(rect, shape, shadow, color);
            }
            p.fill_shape(rect, shape, background)?;
            if let Some(color) = self.border {
                p.stroke_shape(rect, shape, Length::from(1), color)?;
            }
            Ok(())
        })?;
        layout.paint(p, Point::new(rect.x() + 7., rect.y() + 4.)?, ink)?;
        used.push(rect);
        Ok(())
    }
    /// Where a box of this size is beside the point `at` within `area`, on the
    /// preferred side if it is free and otherwise on the first that is.
    fn place(
        &self,
        w: f32,
        h: f32,
        area: Rect,
        at: Point,
        used: &[Rect],
    ) -> Result<Option<Rect>, GeometryError> {
        use PlotPlacement::*;
        for side in [self.side, Above, Below, Left, Right] {
            let (dx, dy) = match side {
                Above => (-w / 2., -h - 12.),
                Below => (-w / 2., 12.),
                Left => (-w - 12., -h / 2.),
                Right => (12., -h / 2.),
            };
            let x = (at.x() + dx).clamp(area.x(), area.x() + (area.width() - w));
            let y = (at.y() + dy).clamp(area.y(), area.y() + (area.height() - h));
            let rect = Rect::new(x, y, w, h)?;
            if !rect.contains(at) && !used.iter().any(|r| r.intersects(rect)) {
                return Ok(Some(rect));
            }
        }
        Ok(None)
    }
}
