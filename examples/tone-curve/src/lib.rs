//! A piecewise linear tone curve. The host owns the ordered input/output
//! pairs in the unit square. The view owns only a temporary drag preview.
use pert_ui::{GeometryError, component::*, prelude::*};
#[cfg(feature = "native")]
use pert_ui::{Viewport, testing::Driver};
#[cfg(feature = "native")]
use std::time::Duration;

const POINTS: usize = 5;
type Curve = [Point; POINTS];

fn plot(size: Size) -> Rect {
    Rect::from_size(size).inset(Length::from(48))
}

fn screen(r: Rect, p: Point) -> Result<Point, GeometryError> {
    Point::new(r.x() + p.x() * r.width(), r.y() + (1. - p.y()) * r.height())
}

struct Grab {
    index: usize,
    tracker: DragTracker,
    offset: Point,
    preview: Point,
}

impl Grab {
    fn preview_curve(&self, mut points: Curve) -> Curve {
        points[self.index] = self.preview;
        points
    }
}

struct ToneCurve {
    model: Signal<Curve>,
    points: Curve,
    grab: Option<Grab>,
}

impl ToneCurve {
    /// The closest point within reach of `local`, and where it is drawn.
    fn point_near(&self, r: Rect, local: Point) -> Result<Option<(usize, Point)>, GeometryError> {
        let mut hit = None;
        let mut radius = 10.;
        for (index, &point) in self.points.iter().enumerate() {
            let at = screen(r, point)?;
            let d = local.distance(at);
            if d <= radius {
                radius = d;
                hit = Some((index, at));
            }
        }
        Ok(hit)
    }

    fn cancel(&mut self, cx: &EventContext) {
        if self.grab.take().is_some() {
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
        }
    }

    fn move_to(
        &mut self,
        cx: &EventContext,
        window: Point,
        local: Point,
        r: Rect,
    ) -> Result<(), RuntimeError> {
        let Some(g) = &mut self.grab else {
            return Ok(());
        };
        if g.tracker.advance(window) == DragStep::Pending {
            return Ok(());
        }
        let at = local.offset(g.offset.x(), g.offset.y())?;
        let guides = SnapGuides::nearest(at, [r.center()], Length::from(4));
        let target = guides.apply(at);
        let x = if g.index == 0 || g.index == self.points.len() - 1 {
            self.points[g.index].x()
        } else {
            // Reserve room on each side so the input order stays strict.
            let min = self.points[g.index - 1].x() + 0.01;
            let max = self.points[g.index + 1].x() - 0.01;
            ((target.x() - r.x()) / r.width()).max(min).min(max)
        };
        let next = Point::new(x, (1. - (target.y() - r.y()) / r.height()).clamp(0., 1.))?;
        if next != g.preview {
            g.preview = next;
            cx.invalidate(Invalidation::Paint);
        }
        Ok(())
    }
}

impl Component for ToneCurve {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let points = cx.read_paint(&self.model.read_only())?;
        if self.points != points && self.grab.take().is_some() {
            cx.cancel_input();
        }
        self.points = points;
        Ok(())
    }
    fn focusable(&self) -> bool {
        true
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(600.),
            space.height().unwrap_or(480.),
        )?)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let r = plot(cx.size().unwrap_or(Size::ZERO));
        if r.is_empty() {
            self.cancel(cx);
            return Ok(InputOutcome::Ignored);
        }
        let Some(local) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) if self.grab.is_none() => {
                let Some((index, at)) = self.point_near(r, local)? else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.request_focus();
                cx.capture_pointer()?;
                self.grab = Some(Grab {
                    index,
                    tracker: DragTracker::new(event.position()),
                    offset: Point::new(at.x() - local.x(), at.y() - local.y())?,
                    preview: self.points[index],
                });
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Move if self.grab.is_some() => {
                self.move_to(cx, event.position(), local, r)?
            }
            PointerKind::Release(PointerButton::Primary) if self.grab.is_some() => {
                cx.release_pointer();
                cx.invalidate(Invalidation::Paint);
                if let Some(g) = self.grab.take()
                    && g.tracker.is_dragging()
                {
                    self.model.set(g.preview_curve(self.points))?;
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }

    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.grab.is_some()
            && event.transition == KeyTransition::Pressed
            && keys.control_key(event) == KeyCode::Escape
        {
            self.cancel(cx);
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.cancel(cx);
        Ok(())
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.cancel(cx);
    }
    fn input_reset(&mut self) {
        self.grab = None;
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let r = plot(p.size());
        let background = p.color(ColorRole::Background);
        p.fill_rect(Rect::from_size(p.size()), background);
        if r.is_empty() {
            return Ok(());
        }
        let grid = p.color(ColorRole::Outline);
        let line = p.color(ColorRole::Primary);
        let ink = p.color(ColorRole::OnSurface);
        let thin = StrokeStyle::new(Length::from(1));
        for n in 0..=4 {
            let ratio = n as f32 / 4.;
            let x = r.x() + r.width() * ratio;
            let y = r.y() + r.height() * ratio;
            p.fill_rect(Rect::new(x, r.y(), 1., r.height())?, grid);
            p.fill_rect(Rect::new(r.x(), y, r.width(), 1.)?, grid);
            let shade = (ratio * 255.).round() as u8;
            let grey = Color::from_srgb8(shade, shade, shade, 255);
            p.fill_rect(Rect::new(x - 5., r.y() + r.height() + 10., 10., 10.)?, grey);
            p.fill_rect(
                Rect::new(
                    r.x() - 20.,
                    r.y() + r.height() * (1. - ratio) - 5.,
                    10.,
                    10.,
                )?,
                grey,
            );
        }
        let points = self
            .grab
            .as_ref()
            .map_or(self.points, |grab| grab.preview_curve(self.points));
        let mut path = [Point::ZERO; POINTS];
        for (at, point) in path.iter_mut().zip(points) {
            *at = screen(r, point)?;
        }
        p.stroke_polyline(
            &[screen(r, Point::ZERO)?, screen(r, Point::new(1., 1.)?)?],
            thin,
            grid,
        )?;
        p.stroke_polyline(&path, StrokeStyle::new(Length::from(3)), line)?;
        for (i, at) in path.iter().enumerate() {
            let color = if self.grab.as_ref().is_some_and(|g| g.index == i) {
                ink
            } else {
                line
            };
            p.fill_ellipse(Rect::new(at.x() - 7., at.y() - 7., 14., 14.)?, color)?;
            p.fill_ellipse(Rect::new(at.x() - 3., at.y() - 3., 6., 6.)?, background)?;
        }
        let label = self.grab.as_ref().map_or_else(
            || "Tone curve   •   Drag a point to adjust contrast".to_owned(),
            |g| {
                format!(
                    "Input {:.0}    Output {:.0}    •    Esc to cancel",
                    255. * g.preview.x(),
                    255. * g.preview.y()
                )
            },
        );
        let title = p.text(&label, Some(r.width()), TextStyle::Body)?;
        title.paint(p, Point::new(r.x(), 14.)?, ink)
    }
}

/// Mounted tone curve state kept alive for the lifetime of a host runtime.
#[derive(Debug)]
pub struct MountedToneCurve {
    _model: Signal<Curve>,
}

fn mount_inner(ui: &mut Runtime) -> Result<Signal<Curve>, RuntimeError> {
    let points = [
        Point::ZERO,
        Point::new(0.25, 0.16)?,
        Point::new(0.5, 0.5)?,
        Point::new(0.75, 0.84)?,
        Point::new(1., 1.)?,
    ];
    let model = ui.signal(points);
    ui.mount_tree(
        ToneCurve {
            model: model.clone(),
            points,
            grab: None,
        }
        .key("curve"),
    )?;
    Ok(model)
}

/// Mounts the interactive tone curve into `ui`.
///
/// # Errors
/// Returns a [`RuntimeError`] if creating the curve signal or mounting the
/// widget tree fails.
pub fn mount(ui: &mut Runtime) -> Result<MountedToneCurve, RuntimeError> {
    Ok(MountedToneCurve {
        _model: mount_inner(ui)?,
    })
}

/// Drags points without a window and checks the curve after each gesture.
#[cfg(feature = "native")]
fn session() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
        pert_ui::FontData::from_static(pert_ui_noto::SANS),
        pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(496., 496., 1.)?)?;
    let model = mount_inner(&mut ui)?;
    ui.flush(Duration::ZERO)?;
    let original = model.get()?;
    let grab = Point::from_i16(252, 248);
    let mut driver = Driver::new(&mut ui);
    driver.click_at(grab)?;
    assert_eq!(model.get()?, original);
    let mut interrupted = driver.begin_drag(grab)?;
    interrupted.move_to(Point::from_i16(302, 208))?;
    let mut replacement = original;
    replacement[1] = Point::new(0.25, 0.2)?;
    model.set(replacement)?;
    let runtime = interrupted.runtime_mut();
    runtime.flush(runtime.now())?;
    interrupted.release()?;
    assert_eq!(model.get()?, replacement);
    model.set(original)?;
    driver.settle()?;
    let mut cancelled = driver.begin_drag(grab)?;
    cancelled.move_to(Point::from_i16(302, 208))?;
    cancelled.cancel()?;
    assert_eq!(model.get()?, original);
    let mut drag = driver.begin_drag(grab)?;
    drag.move_to(Point::from_i16(302, 208))?;
    assert_eq!(model.get()?, original);
    assert!(!drag.runtime_mut().paint()?.commands().is_empty());
    drag.release()?;
    let edited = model.get()?;
    assert!(edited[2].distance(Point::new(0.625, 0.6)?) < 1e-6);
    driver.drag(Point::from_i16(298, 208), Point::from_i16(450, 208))?;
    assert!((0.739..0.741).contains(&model.get()?[2].x()));
    driver.drag(Point::from_i16(344, 208), Point::from_i16(246, 250))?;
    assert_eq!(model.get()?[2], original[2]);
    driver.drag(Point::from_i16(48, 448), Point::from_i16(120, 400))?;
    assert_eq!(model.get()?[0].x(), 0.);
    assert!((model.get()?[0].y() - 0.12).abs() < 1e-6);
    driver.drag(Point::from_i16(148, 384), Point::from_i16(0, 350))?;
    assert!((0.009..0.011).contains(&model.get()?[1].x()));
    println!("Tone curve session passed");
    Ok(())
}

/// Runs the native CLI entry point (`--headless` or desktop window).
///
/// # Errors
/// Returns an error if the headless check or desktop session fails.
///
/// # Panics
/// Panics if any invariant assertion in the `--headless` verification session
/// fails.
#[cfg(feature = "native")]
pub fn run_cli() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|arg| arg == "--headless") {
        session()
    } else {
        App::new("Tone curve", |ui| Ok(mount_inner(ui)?))
            .size(Size::from([640, 520]))?
            .run()?;
        Ok(())
    }
}
