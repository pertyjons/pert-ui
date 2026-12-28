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
mod labels;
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

fn line_within(p: &mut Painter, clip: Option<Rect>, rect: Rect, color: Color) {
    match clip {
        Some(clip) => p.with_clip(clip, |p| p.fill_line(rect, color)),
        None => p.fill_line(rect, color),
    }
}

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
    /// A line across the data at `at` pixels from its left or, for a
    /// horizontal line, its top. It stays inside also at the far end, where
    /// fitted gutters leave no room beside the data.
    fn rule(&self, horizontal: bool, at: f32) -> Result<Rect, GeometryError> {
        let r = self.area;
        let span = if horizontal { r.height() } else { r.width() };
        let thickness = span.min(1.);
        let at = at.clamp(0., span - thickness);
        if horizontal {
            Rect::new(r.x(), r.y() + at, r.width(), thickness)
        } else {
            Rect::new(r.x() + at, r.y(), thickness, r.height())
        }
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
            let mut fitted = Vec::new();
            for value in axis.ticks(if vertical { 42. } else { 82. })? {
                let pos = axis.pixel(value)? as f32;
                let x = r.x() + pos;
                let y = r.y() + r.height() - pos;
                if !style.hide_grid {
                    grid.rules.push(if plot.fit_gutters {
                        let at = if vertical { r.height() - pos } else { pos };
                        self.rule(vertical, at)?
                    } else if vertical {
                        Rect::new(r.x(), y, r.width(), 1.)?
                    } else {
                        Rect::new(x, r.y(), 1., r.height())?
                    });
                }
                if style.hide_ticks {
                    continue;
                }
                let label = p.text(&style.label(value), None, TextStyle::Body)?;
                let size = label.size();
                let width = size.width();
                let left = r.x() - width - 6.;
                let too_large = if vertical {
                    left < if style.title.is_empty() { 0. } else { 24. } || size.height() > 42.
                } else {
                    size.height() > 23.
                };
                if too_large {
                    continue;
                }
                if plot.fit_gutters {
                    fitted.push(if vertical {
                        (r.height() - pos, size.height(), label)
                    } else {
                        (pos, width, label)
                    });
                    continue;
                }
                let origin = if vertical {
                    Point::new(left, y - size.height() / 2.)?
                } else {
                    let left = x - width / 2.;
                    if left < next || left + width > p.size().width() {
                        continue;
                    }
                    next = left + width + 6.;
                    Point::new(left, r.y() + r.height() + 4.)?
                };
                grid.labels.push((label, origin, QuarterTurn::None));
            }
            let extents: Vec<_> = fitted
                .iter()
                .map(|(at, length, _)| (*at, *length))
                .collect();
            for (offset, (_, _, label)) in labels::place(&extents, span).into_iter().zip(fitted) {
                let Some(offset) = offset else {
                    continue;
                };
                let origin = if vertical {
                    Point::new(r.x() - label.size().width() - 6., r.y() + offset)?
                } else {
                    Point::new(r.x() + offset, r.y() + r.height() + 4.)?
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
        // Snapping to physical pixels keeps an edge line inside the clip.
        let lines = self.fit_gutters.then_some(area);
        for rect in &c.grid.rules {
            line_within(p, lines, *rect, rule);
        }
        for (layout, origin, turn) in &c.grid.labels {
            layout.paint_turned(p, *origin, *turn, muted)?;
        }
        let mut used = Vec::new();
        let cursor = self.cursor.filter(|&x| self.horizontal.contains(x));
        let mut readout = cursor
            .filter(|_| self.show_readout)
            .map(|x| format!("x {x:.3}"));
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
                        let start = swatch.x() + side + 6.;
                        let room = (content.x() + content.width() - start).max(0.);
                        let text =
                            p.fitted_text(&name, room, TextStyle::Body, TextOverflow::Ellipsis)?;
                        let text = text.layout();
                        text.paint(
                            p,
                            Point::new(start, content.center().y() - text.size().height() / 2.)?,
                            ink,
                        )?;
                        Ok(())
                    })?;
                }
            }
            if !visible {
                continue;
            }
            if let (Some(x), Some(readout)) = (cursor, &mut readout) {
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
            let pos = a.x.pixel(x)? as f32;
            let rect = if self.fit_gutters {
                a.rule(false, pos)?
            } else {
                Rect::new(area.x() + pos, area.y(), 1., area.height())?
            };
            line_within(p, lines, rect, ink);
        }
        if let Some(readout) = readout {
            let text = p.fitted_text(
                &readout,
                area.width(),
                TextStyle::Body,
                TextOverflow::Ellipsis,
            )?;
            let text = text.layout();
            let (top, inset) = if self.fit_gutters && self.x_style.hide_ticks {
                (0., ((READOUT - text.size().height()) / 2.).max(0.))
            } else {
                (TICKS_BELOW, 0.)
            };
            let line = Rect::new(
                area.x(),
                area.y() + area.height() + top,
                area.width(),
                READOUT,
            )?;
            p.with_clip(line, |p| {
                text.paint(p, Point::new(line.x(), line.y() + inset)?, ink)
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
mod tests;
