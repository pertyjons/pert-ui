use super::*;
use crate::plot::reduce;

/// What the prepared marks and grid depend on.
#[derive(PartialEq)]
struct View {
    data: PlotData,
    x: PlotAxis,
    y: PlotAxis,
    area: Rect,
    scale: f64,
}
pub(super) struct Cache {
    view: View,
    grid: Grid,
    marks: Vec<Option<Vec<Mark>>>,
}
#[derive(Default)]
struct Grid {
    rules: Vec<Rect>,
    labels: Vec<PlacedText>,
}
type PlacedText = (TextLayout, Point, QuarterTurn);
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

/// One side of what is drawn, in relative logical pixels. Clipping there comes
/// before narrowing to the scene's f32 coordinates.
#[derive(Clone, Copy)]
struct Edge {
    /// Whether it bounds x rather than y.
    across: bool,
    at: f64,
    /// Whether what is drawn lies above it rather than below.
    lower: bool,
}
impl Edge {
    fn coordinate(self, p: Pixel) -> f64 {
        if self.across { p.0 } else { p.1 }
    }
    fn holds(self, p: Pixel) -> bool {
        let value = self.coordinate(p);
        if self.lower {
            value >= self.at
        } else {
            value <= self.at
        }
    }
    /// Where a line between points on either side crosses it.
    fn crossing(self, a: Pixel, b: Pixel) -> Pixel {
        let from = self.coordinate(a);
        let t = (self.at - from) / (self.coordinate(b) - from);
        if self.across {
            (self.at, a.1 + (b.1 - a.1) * t)
        } else {
            (a.0 + (b.0 - a.0) * t, self.at)
        }
    }
}

/// The part of a line inside every edge. One with both ends outside can still
/// cross what is drawn.
fn clip(mut a: Pixel, mut b: Pixel, edges: [Edge; 4]) -> Option<(Pixel, Pixel)> {
    for edge in edges {
        match (edge.holds(a), edge.holds(b)) {
            (true, true) => {}
            (true, false) => b = edge.crossing(a, b),
            (false, true) => a = edge.crossing(a, b),
            (false, false) => return None,
        }
    }
    Some((a, b))
}

impl Axes {
    /// The sides of what is drawn, `reach` outside the area.
    fn edges(&self, reach: f64) -> [Edge; 4] {
        let edge = |across, at, lower| Edge { across, at, lower };
        [
            edge(true, -reach, true),
            edge(true, self.x.extent() + reach, false),
            edge(false, -reach, true),
            edge(false, self.y.extent() + reach, false),
        ]
    }
    /// The dot of a sample, unless it is above or below what is drawn.
    fn dot(&self, sample: (f64, f64), reach: f64) -> Result<Option<Mark>, DrawError> {
        let at = self.pixel(sample)?;
        if !(-reach..=self.y.extent() + reach).contains(&at.1) {
            return Ok(None);
        }
        let at = self.local(at)?;
        Ok(Some(Mark::Dot(Rect::new(
            at.x() - 3.,
            at.y() - 3.,
            6.,
            6.,
        )?)))
    }
    fn line(&self, s: &PlotSeries, scale: f64) -> Result<Vec<Mark>, DrawError> {
        let mut marks = Vec::new();
        let reach = s.style.reach(scale);
        let runs = reduce::reduced_runs(s, self.x, scale, reach)?;
        let edges = self.edges(reach);
        for run in runs {
            if let [point] = run.as_ref() {
                marks.extend(self.dot(*point, reach)?);
                continue;
            }
            let Some((&start, rest)) = run.split_first() else {
                continue;
            };
            let mut path = Vec::with_capacity(run.len());
            let mut previous = self.pixel(start)?;
            for &point in rest {
                let current = self.pixel(point)?;
                let segment = clip(previous, current, edges);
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
    /// A line across the area, `at` pixels from its left or, for a horizontal
    /// line, its top. A `fitted` one stays inside also at the far end, where
    /// fitted gutters leave no room beside the data.
    fn rule(&self, horizontal: bool, at: f32, fitted: bool) -> Result<Rect, GeometryError> {
        let r = self.area;
        let span = if horizontal { r.height() } else { r.width() };
        let (at, thickness) = if fitted {
            let thickness = span.min(1.);
            (at.clamp(0., span - thickness), thickness)
        } else {
            (at, 1.)
        };
        if horizontal {
            Rect::new(r.x(), r.y() + at, r.width(), thickness)
        } else {
            Rect::new(r.x() + at, r.y(), thickness, r.height())
        }
    }
    fn grid(&self, p: &Painter, plot: &Plot) -> Result<Grid, DrawError> {
        let mut grid = Grid::default();
        for (vertical, style) in [(true, &plot.y_style), (false, &plot.x_style)] {
            grid.labels.extend(self.title(p, style, vertical)?);
            if !style.hide_grid || !style.hide_ticks {
                self.ticks(p, style, vertical, plot.fit_gutters, &mut grid)?;
            }
        }
        Ok(grid)
    }
    /// An axis's title, centered outside the tick labels, if it has one that
    /// fits.
    fn title(
        &self,
        p: &Painter,
        style: &PlotAxisStyle,
        vertical: bool,
    ) -> Result<Option<PlacedText>, DrawError> {
        if style.title.is_empty() {
            return Ok(None);
        }
        let r = self.area;
        let span = if vertical { r.height() } else { r.width() };
        let title = p.text(&style.title, None, TextStyle::Body)?;
        let offset = (span - title.size().width()) / 2.;
        if offset < 0. || title.size().height() > 24. {
            return Ok(None);
        }
        Ok(Some(if vertical {
            let origin = Point::new(0., r.y() + offset)?;
            (title, origin, QuarterTurn::Left)
        } else {
            let origin = Point::new(r.x() + offset, p.size().height() - 24.)?;
            (title, origin, QuarterTurn::None)
        }))
    }
    /// An axis's grid lines and tick labels, as far as they are shown.
    fn ticks(
        &self,
        p: &Painter,
        style: &PlotAxisStyle,
        vertical: bool,
        fitted: bool,
        grid: &mut Grid,
    ) -> Result<(), DrawError> {
        let r = self.area;
        let (axis, gap) = if vertical {
            (self.y, 42.)
        } else {
            (self.x, 82.)
        };
        let mut fitting = Vec::new();
        for value in axis.ticks(gap)? {
            let pos = axis.pixel(value)? as f32;
            let at = if vertical { r.height() - pos } else { pos };
            if !style.hide_grid {
                grid.rules.push(self.rule(vertical, at, fitted)?);
            }
            if style.hide_ticks {
                continue;
            }
            let label = p.text(&style.label(value), None, TextStyle::Body)?;
            let size = label.size();
            let fits = if vertical {
                let title = if style.title.is_empty() { 0. } else { 24. };
                r.x() - size.width() - 6. >= title && size.height() <= 42.
            } else {
                size.height() <= 23.
            };
            if fits {
                fitting.push((at, label));
            }
        }
        let extent = |label: &TextLayout| {
            if vertical {
                label.size().height()
            } else {
                label.size().width()
            }
        };
        let extents: Vec<_> = fitting
            .iter()
            .map(|(at, label)| (*at, extent(label)))
            .collect();
        let offsets = if fitted {
            labels::place(&extents, if vertical { r.height() } else { r.width() })
        } else if vertical {
            labels::centered(&extents)
        } else {
            labels::in_order(&extents, -r.x(), p.size().width() - r.x())
        };
        for (offset, (_, label)) in offsets.into_iter().zip(fitting) {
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
        Ok(())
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
        let band = |low: String, high: Option<String>| match high {
            Some(high) => format!("{low}–{high}"),
            None => low,
        };
        let i = s.run_from(x);
        let missing = Ok("—".into());
        let Some(r) = s.runs().get(i) else {
            return missing;
        };
        // The run reaches x, so it has a sample there or after it.
        let j = r.partition_point(|p| p.0 < x);
        let (b, y) = r[j];
        if b == x {
            return Ok(band(y.to_string(), s.upper(i, j).map(|y| y.to_string())));
        }
        if j == 0 || matches!(s.kind, Kind::Points) {
            return missing;
        }
        let (a, v) = r[j - 1];
        let left = self.x.pixel(a)?;
        let width = self.x.pixel(b)? - left;
        if width <= 0. {
            return missing;
        }
        // Read off the drawn line, which is straight between the samples.
        let t = (self.x.pixel(x)? - left) / width;
        let between = |from, to| -> Result<String, GeometryError> {
            let pixel = self.y.pixel(from)? * (1. - t) + self.y.pixel(to)? * t;
            Ok(format!("{:.3}", self.y.value(pixel)?))
        };
        let upper = s.upper(i, j - 1).zip(s.upper(i, j));
        let upper = upper.map(|(from, to)| between(from, to)).transpose()?;
        Ok(format!("≈{}", band(between(v, y)?, upper)))
    }
}
impl Plot {
    /// A series' legend entry: its swatch, outlined while the series is hidden,
    /// and its name.
    fn draw_entry(
        &self,
        p: &mut Painter,
        rect: Rect,
        s: &PlotSeries,
        slot: usize,
        name: &str,
    ) -> Result<(), DrawError> {
        if self.focused && self.legend_focus.as_ref() == Some(s.id()) {
            p.focus_ring(rect, Shape::RECTANGLE)?;
        }
        // Focus is drawn inward with extra clearance. Keep the same content
        // bounds on focus changes and leave the full entry clickable.
        let content = rect.inset(Length::new(crate::focus_clearance(p))?);
        let side = 14_f32.min(content.height()).min(content.width() - 6.);
        if side <= 0. {
            return Ok(());
        }
        let ink = p.color(ColorRole::OnSurface);
        let middle = content.center().y();
        let swatch = Rect::new(content.x() + 3., middle - side / 2., side, side)?;
        let symbol = if matches!(s.kind, Kind::Points) {
            s.style.shape(slot, 7)
        } else {
            Shape::RECTANGLE
        };
        p.with_clip(content, |p| {
            if self.hidden.contains(s.id()) {
                p.stroke_shape(swatch, symbol, Length::from(1), ink)?;
            } else {
                let paint = s.style.resolve(p, swatch, role(slot), true);
                p.fill_shape(swatch, symbol, paint)?;
            }
            let start = swatch.x() + side + 6.;
            let room = (content.x() + content.width() - start).max(0.);
            let text = p.fitted_text(name, room, TextStyle::Body, TextOverflow::Ellipsis)?;
            let text = text.layout();
            let top = middle - text.size().height() / 2.;
            text.paint(p, Point::new(start, top)?, ink)
        })
    }
    /// The grid for this view and the marks prepared for it so far, kept from
    /// the last paint unless something they depend on has changed.
    /// An error keeps them too: the view they belong to may come back.
    fn prepared<'c>(
        &self,
        p: &Painter,
        a: &Axes,
        cache: &'c mut Option<Cache>,
    ) -> Result<&'c mut Cache, DrawError> {
        let view = View {
            data: self.data.clone(),
            x: self.horizontal,
            y: self.vertical,
            area: a.area,
            scale: p.pixel_scale(),
        };
        let current = cache.as_ref().is_some_and(|last| last.view == view);
        match (current, cache) {
            (true, Some(last)) => Ok(last),
            (_, slot) => {
                let grid = a.grid(p, self)?;
                let marks = self.data.series().iter().map(|_| None).collect();
                Ok(slot.insert(Cache { view, grid, marks }))
            }
        }
    }
    pub(super) fn draw(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some(a) = self.axes(p.size())? else {
            return Ok(());
        };
        let area = a.area;
        p.with_part(PaintPart::Frame, |p| {
            p.fill_rect(area, p.color(ColorRole::SurfaceContainer));
        });

        let mut cache = self.cache.borrow_mut();
        let c = self.prepared(p, &a, &mut cache)?;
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
        let legend = self.legend_in(area)?;
        let cursor = self.cursor.filter(|&x| self.horizontal.contains(x));
        let mut readout = cursor
            .filter(|_| self.show_readout)
            .map(|x| format!("x {x:.3}"));
        for (i, s) in self.data.series().iter().enumerate() {
            let slot = self.slots.get(s.id()).copied().unwrap_or(i);
            let name = self.label(s);
            if let Some(rect) = legend.entry(i) {
                self.draw_entry(p, rect, s, slot, &name)?;
            }
            if self.hidden.contains(s.id()) {
                continue;
            }
            if let (Some(x), Some(readout)) = (cursor, &mut readout) {
                readout.push_str(&format!("   {name} {}", a.reading(s, x)?));
            }
            let marks = match &mut c.marks[i] {
                Some(marks) => marks,
                unprepared => unprepared.insert(a.marks(s, p.pixel_scale())?),
            };
            draw_marks(p, area, s, slot, marks)?;
        }
        if let Some(x) = cursor {
            let pos = a.x.pixel(x)? as f32;
            let rect = a.rule(false, pos, self.fit_gutters)?;
            line_within(p, lines, rect, p.color(ColorRole::OnSurface));
        }
        if let Some(readout) = readout {
            self.draw_readout(p, area, &readout)?;
        }
        p.with_clip(area, |p| self.draw_labels(p, &a))?;
        if self.focused && self.legend_focus.is_none() {
            p.focus_ring(area, Shape::RECTANGLE)?;
        }
        Ok(())
    }
    /// The line of text below the data with the values at the cursor.
    fn draw_readout(&self, p: &mut Painter, area: Rect, readout: &str) -> Result<(), DrawError> {
        let (style, overflow) = (TextStyle::Body, TextOverflow::Ellipsis);
        let text = p.fitted_text(readout, area.width(), style, overflow)?;
        let text = text.layout();
        let (top, inset) = if self.fit_gutters && self.x_style.hide_ticks {
            (0., ((READOUT - text.size().height()) / 2.).max(0.))
        } else {
            (TICKS_BELOW, 0.)
        };
        let y = area.y() + area.height() + top;
        let line = Rect::new(area.x(), y, area.width(), READOUT)?;
        let ink = p.color(ColorRole::OnSurface);
        p.with_clip(line, |p| {
            text.paint(p, Point::new(line.x(), line.y() + inset)?, ink)
        })
    }
    /// The annotations in view and a label at the sample under the pointer,
    /// each where the earlier ones leave room.
    fn draw_labels(&self, p: &mut Painter, a: &Axes) -> Result<(), DrawError> {
        let mut used = Vec::new();
        let annotations = self.shown().flat_map(|s| &s.annotations);
        for label in self.annotations.iter().chain(annotations) {
            if self.horizontal.contains(label.x) && self.vertical.contains(label.y) {
                label.draw(p, a.area, a.point(label.x, label.y)?, &mut used)?;
            }
        }
        if let Some(point) = self.hover
            && a.area.contains(point)
            && let Some((s, x, y)) = self.nearest(a, point)?
        {
            PlotAnnotation::at(x, y)
                .map_err(|e| RuntimeError::from(ApplicationError::new(e)))?
                .label(format!("{} ({x})", self.label(s)))
                .draw(p, a.area, a.point(x, y)?, &mut used)?;
        }
        Ok(())
    }
}

/// Draws a series' marks, each over its shadow.
fn draw_marks(
    p: &mut Painter,
    area: Rect,
    s: &PlotSeries,
    slot: usize,
    marks: &[Mark],
) -> Result<(), DrawError> {
    let paint = s.style.resolve(p, area, role(slot), false);
    let stroke = StrokeStyle::new(s.style.width.unwrap_or(Length::from(2)));
    p.with_clip(area, |p| {
        for mark in marks {
            match mark {
                Mark::Line(path) | Mark::Fill(path) => {
                    let style = match mark {
                        Mark::Line(_) => VectorStyle::Stroke(stroke),
                        _ => VectorStyle::Fill(FillRule::NonZero),
                    };
                    if let Some((shadow, color)) = s.style.shadow {
                        p.shadow_path(path, style, shadow, color)?;
                    }
                    match style {
                        VectorStyle::Stroke(stroke) => {
                            p.stroke_path(path, stroke, paint.clone())?
                        }
                        VectorStyle::Fill(rule) => p.fill_path(path, rule, paint.clone())?,
                    }
                }
                Mark::Bar(rect) | Mark::Dot(rect) => {
                    let shape = match mark {
                        Mark::Dot(_) => s.style.shape(slot, 3),
                        _ => Shape::RECTANGLE,
                    };
                    if let Some((shadow, color)) = s.style.shadow {
                        p.shadow_shape(*rect, shape, shadow, color);
                    }
                    p.fill_shape(*rect, shape, paint.clone())?;
                }
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests;
