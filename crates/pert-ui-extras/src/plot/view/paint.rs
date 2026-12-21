use super::*;
use crate::plot::reduce;

pub(super) struct Cache {
    data: PlotData,
    x: PlotAxis,
    y: PlotAxis,
    area: Rect,
    scale: f64,
    grid: Grid,
    marks: Vec<Option<Vec<Mark>>>,
}
#[derive(Default)]
struct Grid {
    rules: Vec<Rect>,
    labels: Vec<(TextLayout, Point, QuarterTurn)>,
}
mod fills;
enum Mark {
    Fill(Path),
    Bar(Rect),
    Line(Path),
    Dot(Rect),
}
fn role(index: usize) -> ColorRole {
    match index % 4 {
        0 => ColorRole::Primary,
        1 => ColorRole::Secondary,
        2 => ColorRole::Success,
        _ => ColorRole::Warning,
    }
}
type Pixel = (f64, f64);

// Clip in relative logical pixels before narrowing. A crossing with both
// endpoints outside the view must still contribute a segment.
fn clip(mut a: Pixel, mut b: Pixel, w: f64, h: f64, margin: f64) -> Option<(Pixel, Pixel)> {
    for (axis, limit) in [(0, w), (1, h)] {
        let project = |p: Pixel| if axis == 0 { p.0 } else { p.1 };
        for (edge, lower) in [(-margin, true), (limit + margin, false)] {
            let outside = |p: Pixel| {
                if lower {
                    project(p) < edge
                } else {
                    project(p) > edge
                }
            };
            match (outside(a), outside(b)) {
                (true, true) => return None,
                (false, false) => continue,
                _ => {
                    let t = (edge - project(a)) / (project(b) - project(a));
                    let hit = if axis == 0 {
                        (edge, a.1 + (b.1 - a.1) * t)
                    } else {
                        (a.0 + (b.0 - a.0) * t, edge)
                    };
                    if outside(a) {
                        a = hit;
                    } else {
                        b = hit;
                    }
                }
            }
        }
    }
    Some((a, b))
}

impl Axes {
    fn pixel(&self, (x, y): (f64, f64)) -> Result<Pixel, GeometryError> {
        Ok((self.x.pixel(x)?, self.y.pixel(y)?))
    }
    fn local(&self, (x, y): Pixel) -> Result<Point, GeometryError> {
        Point::new(
            self.area.x() + x as f32,
            self.area.y() + self.area.height() - y as f32,
        )
    }
    fn line(&self, s: &PlotSeries, scale: f64) -> Result<Vec<Mark>, DrawError> {
        let mut marks = Vec::new();
        let reach = s.style.reach(scale);
        let runs = reduce::reduced_runs(s, self.x, scale, reach)?;
        for run in runs {
            if let [point] = run.as_ref() {
                let v = self.pixel(*point)?;
                if v.1 >= -reach && v.1 <= self.y.extent() + reach {
                    let at = self.local(v)?;
                    marks.push(Mark::Dot(Rect::new(at.x() - 3., at.y() - 3., 6., 6.)?));
                }
                continue;
            }
            let Some((&start, rest)) = run.split_first() else {
                continue;
            };
            let mut path = Vec::with_capacity(run.len());
            let mut previous = self.pixel(start)?;
            for &point in rest {
                let current = self.pixel(point)?;
                let segment = clip(previous, current, self.x.extent(), self.y.extent(), reach);
                previous = current;
                if let Some((first, last)) = segment {
                    let first = self.local(first)?;
                    if path.last() != Some(&first) {
                        if !path.is_empty() {
                            marks.push(Mark::Line(Path::polyline(path.drain(..))?));
                        }
                        path.push(first);
                    }
                    path.push(self.local(last)?);
                }
            }
            if !path.is_empty() {
                marks.push(Mark::Line(Path::polyline(path)?));
            }
        }
        Ok(marks)
    }
    fn grid(&self, p: &Painter, plot: &Plot) -> Result<Grid, DrawError> {
        let mut grid = Grid::default();
        let r = self.area;
        for vertical in [true, false] {
            let (axis, style, span, turn) = if vertical {
                (self.y, &plot.y_style, r.height(), QuarterTurn::Left)
            } else {
                (self.x, &plot.x_style, r.width(), QuarterTurn::None)
            };
            if !style.title.is_empty() {
                let title = p.text(&style.title, None, TextStyle::Body)?;
                let offset = (span - title.size().width()) / 2.;
                if offset >= 0. && title.size().height() <= 24. {
                    let origin = if vertical {
                        Point::new(0., r.y() + offset)?
                    } else {
                        Point::new(r.x() + offset, p.size().height() - 24.)?
                    };
                    grid.labels.push((title, origin, turn));
                }
            }
            if style.hide_grid && style.hide_ticks {
                continue;
            }
            let mut next = 0.;
            for value in axis.ticks(if vertical { 42. } else { 82. })? {
                let pos = axis.pixel(value)? as f32;
                let x = r.x() + pos;
                let y = r.y() + r.height() - pos;
                if !style.hide_grid {
                    grid.rules.push(if vertical {
                        Rect::new(r.x(), y, r.width(), 1.)?
                    } else {
                        Rect::new(x, r.y(), 1., r.height())?
                    });
                }
                if style.hide_ticks {
                    continue;
                }
                let label = p.text(&style.label(value), None, TextStyle::Body)?;
                let width = label.size().width();
                let origin = if vertical {
                    let left = r.x() - width - 6.;
                    if left < if style.title.is_empty() { 0. } else { 24. }
                        || label.size().height() > 42.
                    {
                        continue;
                    }
                    Point::new(left, y - label.size().height() / 2.)?
                } else {
                    let left = x - width / 2.;
                    if left < next || left + width > p.size().width() || label.size().height() > 23.
                    {
                        continue;
                    }
                    next = left + width + 6.;
                    Point::new(left, r.y() + r.height() + 4.)?
                };
                grid.labels.push((label, origin, QuarterTurn::None));
            }
        }
        Ok(grid)
    }
    fn reading(&self, s: &PlotSeries, x: f64) -> Result<String, GeometryError> {
        match &s.kind {
            Kind::Horizontal(y) => return Ok(y.to_string()),
            Kind::Vertical(v) => return Ok(if x == *v { v.to_string() } else { "—".into() }),
            Kind::Bars(_, bars) => {
                let i = bars.partition_point(|b| b.1 <= x);
                return Ok(bars
                    .get(i)
                    .filter(|b| b.0 <= x)
                    .map_or_else(|| "—".into(), |b| b.2.to_string()));
            }
            _ => {}
        }
        let runs = s.runs();
        let i = runs.partition_point(|r| r[r.len() - 1].0 < x);
        if let Some(r) = runs.get(i) {
            let j = r.partition_point(|p| p.0 < x);
            if let Some(&(b, y)) = r.get(j) {
                if b == x {
                    if let Kind::Band(top) = &s.kind {
                        return Ok(format!("{}–{}", y, top[i][j]));
                    }
                    return Ok(y.to_string());
                }
                if j > 0 && !matches!(s.kind, Kind::Points) {
                    let (a, v) = r[j - 1];
                    let left = self.x.pixel(a)?;
                    let width = self.x.pixel(b)? - left;
                    if width > 0. {
                        let t = (self.x.pixel(x)? - left) / width;
                        let py = self.y.pixel(v)? * (1. - t) + self.y.pixel(y)? * t;
                        if let Kind::Band(top) = &s.kind {
                            let upper = self.y.pixel(top[i][j - 1])? * (1. - t)
                                + self.y.pixel(top[i][j])? * t;
                            return Ok(format!(
                                "≈{:.3}–{:.3}",
                                self.y.value(py)?,
                                self.y.value(upper)?
                            ));
                        }
                        return Ok(format!("≈{:.3}", self.y.value(py)?));
                    }
                }
            }
        }
        Ok("—".into())
    }
}
impl Plot {
    pub(super) fn draw(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some(a) = self.axes(p.size())? else {
            return Ok(());
        };
        let area = a.area;
        let scale = p.pixel_scale();
        let ink = p.color(ColorRole::OnSurface);
        p.fill_rect(area, p.color(ColorRole::SurfaceContainer));

        let mut cache = self.cache.borrow_mut();
        if !cache.as_ref().is_some_and(|c| {
            c.data == self.data
                && c.x == self.horizontal
                && c.y == self.vertical
                && c.area == area
                && c.scale == scale
        }) {
            let marks = self.data.series().iter().map(|_| None).collect();
            *cache = Some(Cache {
                data: self.data.clone(),
                x: self.horizontal,
                y: self.vertical,
                area,
                scale,
                grid: a.grid(p, self)?,
                marks,
            });
        }
        let Some(c) = cache.as_mut() else {
            return Ok(());
        };
        let rule = p.color(ColorRole::Outline);
        let muted = p.color(ColorRole::Muted);
        for rect in &c.grid.rules {
            p.fill_line(*rect, rule);
        }
        for (layout, origin, turn) in &c.grid.labels {
            layout.paint_turned(p, *origin, *turn, muted)?;
        }
        let mut used = Vec::new();
        let cursor = self.cursor.filter(|&x| self.horizontal.contains(x));
        let mut readout = cursor.map(|x| format!("x {x:.3}")).unwrap_or_default();
        for (i, s) in self.data.series().iter().enumerate() {
            let slot = self.slots.get(s.id()).copied().unwrap_or(i);
            let visible = !self.hidden.contains(s.id());
            let name = self.label(s);
            if let Some(rect) = self.entry(area, i)? {
                if self.focused && self.legend_focus.as_ref() == Some(s.id()) {
                    p.focus_ring(rect, Shape::RECTANGLE)?;
                }
                // Focus is drawn inward with extra clearance. Keep the same content
                // bounds on focus changes and leave the full entry clickable.
                let inset = p.metric(MetricRole::FocusWidth) + Painter::FOCUS_CONTRAST_WIDTH;
                let content = rect.inset(Length::new(inset)?);
                if !content.is_empty() {
                    p.with_clip(content, |p| -> Result<(), DrawError> {
                        let side = 14_f32
                            .min(content.height())
                            .min((content.width() - 6.).max(0.));
                        if side == 0. {
                            return Ok(());
                        }
                        let swatch = Rect::new(
                            content.x() + 3.,
                            content.center().y() - side / 2.,
                            side,
                            side,
                        )?;
                        let symbol = if matches!(s.kind, Kind::Points) {
                            s.style.shape(slot, 7)
                        } else {
                            Shape::RECTANGLE
                        };
                        if visible {
                            p.fill_shape(
                                swatch,
                                symbol,
                                s.style.resolve(p, swatch, role(slot), true),
                            )?;
                        } else {
                            p.stroke_shape(swatch, symbol, Length::from(1), ink)?;
                        }
                        let text = p.text(&name, None, TextStyle::Body)?;
                        text.paint(
                            p,
                            Point::new(
                                swatch.x() + side + 6.,
                                content.center().y() - text.size().height() / 2.,
                            )?,
                            ink,
                        )?;
                        Ok(())
                    })?;
                }
            }
            if !visible {
                continue;
            }
            if let Some(x) = cursor {
                readout.push_str(&format!("   {name} {}", a.reading(s, x)?));
            }
            if c.marks[i].is_none() {
                c.marks[i] = Some(a.marks(s, scale)?);
            }
            let paint = s.style.resolve(p, area, role(slot), false);
            let stroke = StrokeStyle::new(s.style.width.unwrap_or(Length::from(2)));
            p.with_clip(area, |p| -> Result<(), DrawError> {
                for mark in c.marks[i].iter().flatten() {
                    match mark {
                        Mark::Line(path) => {
                            if let Some((shadow, color)) = s.style.shadow {
                                p.shadow_path(path, VectorStyle::Stroke(stroke), shadow, color)?;
                            }
                            p.stroke_path(path, stroke, paint.clone())?;
                        }
                        Mark::Fill(path) => {
                            if let Some((shadow, color)) = s.style.shadow {
                                p.shadow_path(
                                    path,
                                    VectorStyle::Fill(FillRule::NonZero),
                                    shadow,
                                    color,
                                )?;
                            }
                            p.fill_path(path, FillRule::NonZero, paint.clone())?;
                        }
                        Mark::Bar(rect) => {
                            if let Some((shadow, color)) = s.style.shadow {
                                p.shadow_shape(*rect, Shape::RECTANGLE, shadow, color);
                            }
                            p.fill_rect(*rect, paint.clone());
                        }
                        Mark::Dot(rect) => {
                            let shape = s.style.shape(slot, 3);
                            if let Some((shadow, color)) = s.style.shadow {
                                p.shadow_shape(*rect, shape, shadow, color);
                            }
                            p.fill_shape(*rect, shape, paint.clone())?;
                        }
                    }
                }
                Ok(())
            })?;
        }
        if let Some(x) = cursor {
            let pos = area.x() + a.x.pixel(x)? as f32;
            p.fill_line(Rect::new(pos, area.y(), 1., area.height())?, ink);
            let line = Rect::new(area.x(), area.y() + area.height() + 27., area.width(), 25.)?;
            p.with_clip(line, |p| {
                p.text(&readout, None, TextStyle::Body)?.paint(
                    p,
                    Point::new(line.x(), line.y())?,
                    ink,
                )
            })?;
        }
        p.with_clip(area, |p| -> Result<(), DrawError> {
            for label in self.annotations.iter().chain(
                self.data
                    .series()
                    .iter()
                    .filter(|s| !self.hidden.contains(s.id()))
                    .flat_map(|s| &s.annotations),
            ) {
                if self.horizontal.contains(label.x) && self.vertical.contains(label.y) {
                    label.draw(p, area, a.point(label.x, label.y)?, &mut used)?;
                }
            }
            if let Some(point) = self.hover
                && area.contains(point)
                && let Some((s, x, y)) = self.nearest(&a, point)?
            {
                PlotAnnotation::at(x, y)
                    .map_err(|e| RuntimeError::from(ApplicationError::new(e)))?
                    .label(format!("{} ({x})", self.label(s)))
                    .draw(p, area, a.point(x, y)?, &mut used)?;
            }
            Ok(())
        })?;
        if self.focused && self.legend_focus.is_none() {
            p.focus_ring(area, Shape::RECTANGLE)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipped_runs_resume_at_the_reentry_edge() -> Result<(), Box<dyn std::error::Error>> {
        let map = PlotAxis::linear(0., 100.)?.map(100.)?;
        let axes = Axes {
            area: Rect::new(0., 0., 100., 100.)?,
            x: map,
            y: map,
        };
        let line = PlotSeries::line(
            PlotSeriesId::new(),
            [(10., 50.), (30., 164.), (60., 164.), (80., 50.), (90., 40.)],
        )?;
        assert_eq!(line.style.reach(1.), 7.);
        let marks = axes.line(&line, 1.)?;
        let [Mark::Line(first), Mark::Line(last)] = marks.as_slice() else {
            panic!("outside samples must split the visible path");
        };
        assert_eq!(
            first.elements(),
            &[
                PathElement::Move(Point::new(10., 50.)?),
                PathElement::Line(Point::new(20., -7.)?)
            ]
        );
        assert_eq!(
            last.elements(),
            &[
                PathElement::Move(Point::new(70., -7.)?),
                PathElement::Line(Point::new(80., 50.)?),
                PathElement::Line(Point::new(90., 60.)?)
            ]
        );
        Ok(())
    }

    #[test]
    fn singleton_band_keeps_both_edges_and_skips_offscreen_runs()
    -> Result<(), Box<dyn std::error::Error>> {
        let map = PlotAxis::linear(0., 100.)?.map(100.)?;
        let axes = Axes {
            area: Rect::new(0., 0., 100., 100.)?,
            x: map,
            y: map,
        };
        let band = PlotSeries::band(
            PlotSeriesId::new(),
            [[(-10., 10., 20.)], [(50., 20., 90.)], [(110., 30., 70.)]],
        )?;
        let marks = axes.marks(&band, 1.)?;
        let [Mark::Line(path)] = marks.as_slice() else {
            panic!("expected a single visible band interval");
        };
        assert_eq!(
            path.elements(),
            &[
                PathElement::Move(Point::new(50., 80.)?),
                PathElement::Line(Point::new(50., 10.)?)
            ]
        );
        Ok(())
    }

    #[test]
    fn cursor_uses_original_data_and_transformed_interpolation()
    -> Result<(), Box<dyn std::error::Error>> {
        let id = PlotSeriesId::new;
        let axis = PlotAxis::log(1., 100.)?.map(600.)?;
        let axes = Axes {
            x: axis,
            y: axis,
            area: Rect::new(0., 0., 600., 600.)?,
        };
        let line = PlotSeries::line(id(), [(1., 1.), (100., 100.)])?;
        assert_eq!(axes.reading(&line, 10.)?, "≈10.000");
        let gap = PlotSeries::line_runs(id(), [[(1., 1.)], [(100., 100.)]])?;
        assert_eq!(axes.reading(&gap, 10.)?, "—");
        let points = PlotSeries::points(id(), [(1., 1.), (100., 100.)])?;
        assert_eq!(axes.reading(&points, 10.)?, "—");
        let bars = PlotSeries::bars(id(), 1., [(1., 5., 3.), (5., 10., 4.)])?;
        assert_eq!(axes.reading(&bars, 5.)?, "4");
        assert_eq!(axes.reading(&bars, 10.)?, "—");
        let band = PlotSeries::band(id(), [[(1., 1., 4.), (100., 25., 100.)]])?;
        assert_eq!(axes.reading(&band, 10.)?, "≈5.000–20.000");
        assert_eq!(axes.reading(&PlotSeries::horizontal(id(), 7.)?, 10.)?, "7");
        assert_eq!(axes.reading(&PlotSeries::vertical(id(), 7.)?, 10.)?, "—");
        Ok(())
    }
    #[test]
    fn split_lobes_and_keep_both_band_extrema() -> Result<(), Box<dyn std::error::Error>> {
        let axis = PlotAxis::linear(0., 10.)?.map(100.)?;
        let axes = Axes {
            x: axis,
            y: axis,
            area: Rect::new(0., 0., 100., 100.)?,
        };
        let isolated = PlotSeries::area(PlotSeriesId::new(), 5., [[(5., 5.)]])?;
        assert!(matches!(
            axes.marks(&isolated, 1.)?.as_slice(),
            [Mark::Dot(_)]
        ));
        let area = PlotSeries::area(
            PlotSeriesId::new(),
            5.,
            [[(1., 1.), (1.01, 8.), (1.02, 1.)]],
        )?;
        assert_eq!(axes.marks(&area, 1.)?.len(), 3);
        let band = PlotSeries::band(
            PlotSeriesId::new(),
            [[
                (1., 2., 8.),
                (1.01, 0., 8.),
                (1.02, 2., 10.),
                (1.03, 2., 8.),
            ]],
        )?;
        assert_eq!(band.reduced_lines(axis, 1., 0.)?, band.runs());
        Ok(())
    }
}
