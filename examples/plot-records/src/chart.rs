//! A small plot for the record projection probe. Both fields share the
//! chronological view, so a series position addresses exactly one row.
use super::{Model, Snapshot};
use pert_ui::{Color, GeometryError, Gradient, Shadow, component::*};
use pert_ui_extras::plot::{PlotAxis as Window, PlotMapping as Mapping, PlotScale as Scale};
use pert_ui_extras::plot::{PlotData, PlotSeriesId};
use std::{collections::BTreeSet, rc::Rc};

pub(super) struct Axes {
    rect: Rect,
    x: Mapping,
    y: Mapping,
}

impl Axes {
    pub(super) fn new(size: Size, recent: bool) -> Result<Option<Self>, GeometryError> {
        let rect = Rect::from_size(size).inset(Length::from(42));
        if rect.is_empty() {
            return Ok(None);
        }
        let start = if recent {
            f64::from(super::RECENT_START)
        } else {
            0.
        };
        Ok(Some(Self {
            rect,
            x: Window::new(Scale::Linear, start, f64::from(super::HOURS - 1))?
                .map(rect.width().into())?,
            y: Window::new(Scale::Linear, 0., 30.)?.map(rect.height().into())?,
        }))
    }
    pub(super) fn at(&self, (hour, temp): (f64, f64)) -> Result<Point, GeometryError> {
        Point::new(
            self.rect.x() + self.x.pixel(hour)? as f32,
            self.rect.y() + self.rect.height() - self.y.pixel(temp)? as f32,
        )
    }
    fn grid(&self, p: &mut Painter) -> Result<(), DrawError> {
        let rule = Color::from_srgb8(163, 187, 217, 54);
        let muted = p.color(ColorRole::Muted);
        for temp in (0..=30).step_by(10) {
            let at = self.at((self.x.start(), temp.into()))?;
            p.fill_line(Rect::new(at.x(), at.y(), self.rect.width(), 1.)?, rule);
            p.text(&format!("{temp}°"), None, TextStyle::Body)?.paint(
                p,
                Point::new(6., at.y() - 9.)?,
                muted,
            )?;
        }
        for hour in self.x.ticks(66.)? {
            let at = self.at((hour, 0.))?;
            p.fill_line(
                Rect::new(at.x(), self.rect.y(), 1., self.rect.height())?,
                rule,
            );
            p.text(&format!("{hour} h"), None, TextStyle::Body)?.paint(
                p,
                at.offset(-10., 10.)?,
                muted,
            )?;
        }
        Ok(())
    }
}

#[derive(PartialEq)]
struct Hit {
    snapshot: PlotData,
    id: PlotSeriesId,
    position: usize,
}

pub(super) struct Chart {
    model: Rc<Model>,
    shown: Rc<Snapshot>,
    selected: Rc<BTreeSet<String>>,
    subset: bool,
    pressed: Option<Hit>,
}

impl Chart {
    pub(super) fn new(model: Rc<Model>, shown: Rc<Snapshot>) -> Self {
        Self {
            model,
            shown,
            selected: Rc::default(),
            subset: false,
            pressed: None,
        }
    }

    fn selected(&self, position: usize) -> bool {
        self.shown
            .rows
            .get(position)
            .is_some_and(|r| self.selected.contains(&r.key))
    }
    fn hit(&self, cx: &EventContext, point: Point) -> Result<Option<Hit>, RuntimeError> {
        let Some(local) = cx.to_local(point) else {
            return Ok(None);
        };
        let Some(axes) = Axes::new(cx.size().unwrap_or(Size::ZERO), self.shown.recent)? else {
            return Ok(None);
        };
        let mut closest = 8.;
        let mut hit = None;
        for series in self.shown.data.series() {
            for (position, &value) in series.runs().iter().flatten().enumerate() {
                if self.subset && !self.selected(position) {
                    continue;
                }
                let distance = axes.at(value)?.distance(local);
                if distance <= closest {
                    closest = distance;
                    hit = Some(Hit {
                        snapshot: self.shown.data.clone(),
                        id: series.id().clone(),
                        position,
                    });
                }
            }
        }
        Ok(hit)
    }
}

impl Component for Chart {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let next = cx.read_paint(&self.model.current.read_only())?;
        let subset = cx.read_paint(&self.model.only_selected.read_only())?;
        let selected = cx.read_paint(&self.model.table.selection().selected())?;
        if (next != self.shown || subset != self.subset || (subset && selected != self.selected))
            && self.pressed.take().is_some()
        {
            cx.cancel_input();
        }
        self.shown = next;
        self.subset = subset;
        self.selected = selected;
        Ok(())
    }
    fn size_limits(&self) -> SizeLimits {
        SizeLimits::at_least(Size::from([240, 260]))
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(600.),
            space.height().unwrap_or(280.),
        )?)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                let Some(hit) = self.hit(cx, event.position())? else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.capture_pointer()?;
                self.pressed = Some(hit);
            }
            PointerKind::Release(PointerButton::Primary) if self.pressed.is_some() => {
                cx.release_pointer();
                let current = self.model.current.get()?;
                if let Some(pressed) = self.pressed.take()
                    && pressed.snapshot == current.data
                    && self.hit(cx, event.position())?.as_ref() == Some(&pressed)
                    && let Some(row) = current.rows.get(pressed.position)
                {
                    let selection = self.model.table.selection();
                    selection.select([row.key.clone()])?;
                    selection.set_active(Some(row.key.clone()))?;
                    let _table = self.model.table.reveal(row.key.clone())?;
                    let _list = self.model.list.reveal(row.key.clone())?;
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, _: &mut EventContext) {
        self.pressed = None;
    }
    fn input_reset(&mut self) {
        self.pressed = None;
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let bounds = Rect::from_size(p.size());
        p.fill_rect(bounds, p.color(ColorRole::SurfaceContainer));
        let Some(axes) = Axes::new(p.size(), self.shown.recent)? else {
            return Ok(());
        };
        p.with_clip(bounds, |p| -> Result<(), DrawError> {
            let [x, y, w, h] = axes.rect.values();
            let top = Point::new(x, y)?;
            let bottom = Point::new(x, y + h)?;
            super::decoration::backdrop(
                p,
                axes.rect,
                Gradient::linear(
                    top,
                    bottom,
                    [
                        (0., Color::from_srgb8(32, 53, 79, 255)),
                        (1., Color::from_srgb8(18, 30, 49, 255)),
                    ],
                )?,
                Shadow::new(Length::from(6)).with_offset(Point::new(0., 3.)?),
            )?;
            axes.grid(p)?;
            let wash = Gradient::linear(
                top,
                bottom,
                [
                    (0., Color::from_srgb8(47, 213, 233, 128)),
                    (1., Color::from_srgb8(45, 133, 250, 6)),
                ],
            )?;
            for series in self.shown.data.series() {
                let observed = series.id() == &self.model.ids.observed;
                let (name, left, start, end) = if observed {
                    (
                        "Observed",
                        42.,
                        Color::from_srgb8(65, 226, 217, 255),
                        Color::from_srgb8(94, 159, 255, 255),
                    )
                } else {
                    (
                        "Forecast",
                        166.,
                        Color::from_srgb8(255, 190, 103, 255),
                        Color::from_srgb8(250, 128, 169, 255),
                    )
                };
                let ink = Gradient::linear(top, Point::new(x + w, y)?, [(0., start), (1., end)])?;
                let key = Rect::new(left, 16., 8., 8.)?;
                if observed {
                    p.fill_ellipse(key, start)?;
                } else {
                    p.fill_rect(key, start);
                }
                p.text(name, None, TextStyle::Body)?.paint(
                    p,
                    Point::new(left + 15., 10.)?,
                    p.color(ColorRole::OnSurface),
                )?;
                let samples = series
                    .runs()
                    .iter()
                    .flatten()
                    .enumerate()
                    .map(|(i, &sample)| {
                        let selected = self.selected(i);
                        if self.subset && !selected {
                            Ok(None)
                        } else {
                            Ok(Some((axes.at(sample)?, selected)))
                        }
                    })
                    .collect::<Result<Vec<_>, GeometryError>>()?;
                // Filtering must break both the stroke and its fill at skipped hours.
                for run in samples.split(Option::is_none) {
                    let points = run.iter().flatten().map(|(at, _)| *at);
                    let [Some((first, _)), .., Some((last, _))] = run else {
                        continue;
                    };
                    let path = Path::polyline(points.clone())?;
                    let stroke = StrokeStyle::new(Length::from(if observed { 3 } else { 2 }));
                    if observed {
                        let area =
                            Path::polygon(points.chain([
                                Point::new(last.x(), y + h)?,
                                Point::new(first.x(), y + h)?,
                            ]))?;
                        p.fill_path(&area, FillRule::NonZero, wash.clone())?;
                        p.shadow_path(
                            &path,
                            VectorStyle::Stroke(stroke),
                            Shadow::new(Length::from(3)).with_offset(Point::new(0., 2.)?),
                            Color::from_srgb8(4, 15, 37, 160),
                        )?;
                    }
                    p.stroke_path(&path, stroke, ink.clone())?;
                }
                for (at, selected) in samples.into_iter().flatten() {
                    if selected {
                        p.fill_ellipse(
                            Rect::new(at.x() - 7., at.y() - 7., 14., 14.)?,
                            p.color(ColorRole::OnSurface),
                        )?;
                    }
                    let marker = Rect::new(at.x() - 3., at.y() - 3., 6., 6.)?;
                    if observed {
                        p.fill_ellipse(marker, ink.clone())?;
                    } else {
                        p.fill_rect(marker, ink.clone());
                    }
                }
            }
            Ok(())
        })
    }
}
