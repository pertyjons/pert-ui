//! Hand-painted reference for horizontal navigation. The vertical scale
//! stays fixed so the reduced and original extrema can be compared.
use pert_ui::{Color, Gradient, Shadow, component::*, prelude::*};
use pert_ui_extras::plot::{PlotAxis as Window, PlotScale as Scale};
use pert_ui_extras::plot::{PlotSeries, PlotSeriesId};

struct Dense {
    series: PlotSeries,
    limits: Window,
    view: Signal<Window>,
    shown: Window,
}

fn bounds(size: Size) -> Rect {
    Rect::from_size(size).inset(Length::from(56))
}

impl Dense {
    fn navigate(
        &self,
        cx: &EventContext,
        pan: f64,
        factor: f64,
        anchor: Option<f64>,
    ) -> Result<InputOutcome, RuntimeError> {
        let rect = bounds(cx.size().unwrap_or(Size::ZERO));
        if rect.is_empty() {
            return Ok(InputOutcome::Ignored);
        }
        let current = self.view.get()?;
        let width = f64::from(rect.width());
        let next =
            current
                .map(width)?
                .navigate(self.limits, pan, factor, anchor.unwrap_or(width / 2.))?;
        Ok(if self.view.set_changed(next)? {
            InputOutcome::Handled
        } else {
            InputOutcome::Ignored
        })
    }
}

mod vertices;
use vertices::vertices;

impl Component for Dense {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = cx.read_paint(&self.view.read_only())?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(920.),
            space.height().unwrap_or(460.),
        )?)
    }
    fn focusable(&self) -> bool {
        true
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(at) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        let rect = bounds(cx.size().unwrap_or(Size::ZERO));
        if !rect.contains(at) {
            return Ok(InputOutcome::Ignored);
        }
        let anchor = Some(f64::from(at.x() - rect.x()));
        match event.kind() {
            PointerKind::Pinch(factor) => self.navigate(cx, 0., factor.get().into(), anchor),
            PointerKind::Scroll(delta) if cx.modifiers().primary() => self.navigate(
                cx,
                0.,
                (-f64::from(delta.y()) / 200.).clamp(-24., 24.).exp2(),
                anchor,
            ),
            PointerKind::Scroll(delta) => {
                let amount = if delta.x() == 0. && cx.modifiers().shift {
                    delta.y()
                } else {
                    delta.x()
                };
                self.navigate(cx, amount.into(), 1., None)
            }
            PointerKind::Press(PointerButton::Primary) => {
                cx.request_focus();
                Ok(InputOutcome::Handled)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let mods = cx.modifiers();
        if !cx.focused()
            || mods.control
            || mods.alt
            || mods.super_key
            || !matches!(
                event.transition,
                KeyTransition::Pressed | KeyTransition::Repeated
            )
        {
            return Ok(InputOutcome::Ignored);
        }
        match keys.control_key(event) {
            KeyCode::Home => Ok(if self.view.set_changed(self.limits)? {
                InputOutcome::Handled
            } else {
                InputOutcome::Ignored
            }),
            KeyCode::ArrowLeft => self.navigate(cx, -64., 1., None),
            KeyCode::ArrowRight => self.navigate(cx, 64., 1., None),
            KeyCode::Equal => self.navigate(cx, 0., 2., None),
            KeyCode::Minus => self.navigate(cx, 0., 0.5, None),
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let rect = bounds(p.size());
        if rect.is_empty() {
            return Ok(());
        }
        let x = self.shown.map(rect.width().into())?;
        let y = Window::new(Scale::Linear, -1., 1.)?.map(rect.height().into())?;
        let muted = p.color(ColorRole::Muted);
        let rule = Color::from_srgb8(176, 193, 221, 52);
        let [x0, y0, w, h] = rect.values();
        let ink = Gradient::linear(
            Point::new(x0, y0)?,
            Point::new(x0 + w, y0)?,
            [
                (0., Color::from_srgb8(68, 229, 199, 255)),
                (0.55, Color::from_srgb8(191, 232, 114, 255)),
                (1., Color::from_srgb8(255, 176, 77, 255)),
            ],
        )?;
        let sky = Gradient::radial(
            rect.center(),
            Size::new(w * 0.68, h * 0.8)?,
            0.,
            [
                (0., Color::from_srgb8(28, 66, 72, 255)),
                (1., Color::from_srgb8(15, 26, 43, 255)),
            ],
        )?;
        super::decoration::backdrop(p, rect, sky, Shadow::new(Length::from(10)))?;
        let title = "Frequency (Hz)  ·  Pinch or Ctrl/Cmd + wheel to zoom  ·  Shift + wheel to pan  ·  Home to reset";
        let heading = p.text(title, None, TextStyle::Body)?;
        if heading.size().width() <= rect.width() {
            heading.paint(p, Point::new(rect.x(), 18.)?, muted)?;
        } else {
            p.text("Frequency (Hz)", None, TextStyle::Body)?.paint(
                p,
                Point::new(rect.x(), 18.)?,
                muted,
            )?;
        }
        let mut next_label = 0.;
        for tick in x.ticks(92.)? {
            let at = Point::new(rect.x() + x.pixel(tick)? as f32, rect.y())?;
            p.fill_line(Rect::new(at.x(), at.y(), 1., rect.height())?, rule);
            let label = p.text(&tick.to_string(), None, TextStyle::Body)?;
            let width = label.size().width();
            let left = at.x() - width / 2.;
            if left >= next_label && left + width <= p.size().width() {
                label.paint(p, at.offset(-width / 2., rect.height() + 8.)?, muted)?;
                next_label = left + width + 6.;
            }
        }
        for tick in y.ticks(48.)? {
            let at = Point::new(rect.x(), rect.y() + rect.height() - y.pixel(tick)? as f32)?;
            p.fill_line(Rect::new(at.x(), at.y(), rect.width(), 1.)?, rule);
            p.text(&format!("{tick:.2}"), None, TextStyle::Body)?
                .paint(p, at.offset(-46., -9.)?, muted)?;
        }
        p.with_clip(rect, |p| -> Result<(), DrawError> {
            for samples in self.series.reduced_lines(x, p.pixel_scale(), 4.)? {
                let points = vertices(&samples, x, y, rect, 4.)?;
                if let [point] = points.as_slice() {
                    p.fill_ellipse(
                        Rect::new(point.x() - 3., point.y() - 3., 6., 6.)?,
                        ink.clone(),
                    )?;
                } else {
                    p.stroke_polyline(&points, StrokeStyle::new(Length::from(2)), ink.clone())?;
                }
            }
            Ok(())
        })
    }
}

fn mount(ui: &mut Runtime) -> Result<(WidgetId, Signal<Window>), RuntimeError> {
    let limits = Window::new(Scale::Log, 10., 10000.)?;
    let view = ui.signal(limits);
    let series = PlotSeries::line_runs(
        PlotSeriesId::new(),
        [0..46000, 50000..50001, 54000..100001].map(|run| {
            run.map(|i| {
                let u = f64::from(i) / 100000.;
                let frequency = match i {
                    0 => 10.,
                    100000 => 10000.,
                    _ => 10f64.powf(1. + 3. * u * u),
                };
                let level = match i % 9973 {
                    409 => 0.96,
                    410 => -0.96,
                    _ => 0.44 * (u * 90.).sin() + 0.12 * (u * 3000.).cos(),
                };
                (frequency, level)
            })
        }),
    )
    .map_err(super::failure)?;
    let plot = Dense {
        series,
        limits,
        view: view.clone(),
        shown: limits,
    };
    let root = ui.mount_tree(plot.key("spectrum").with_label("Frequency response"))?;
    Ok((root, view))
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|arg| arg == "--headless") {
        use pert_ui::testing::*;
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(920., 460., 1.25)?)?;
        let (_, view) = mount(&mut ui)?;
        Driver::new(&mut ui).settle()?;
        let full = view.get()?;
        assert!(!ui.paint()?.gradients().is_empty());
        let at = Point::new(258., 230.)?;
        let mut driver = Driver::new(&mut ui);
        driver.click_at(at)?;
        driver.pointer(at, PointerKind::Pinch(Magnification::new(2.)?))?;
        let zoom = view.get()?;
        assert_ne!(zoom, full);
        let anchor = full.map(808.)?.value(202.)?;
        assert!((zoom.map(808.)?.pixel(anchor)? - 202.).abs() < 1e-8);
        driver.pointer(at, PointerKind::Scroll(Point::new(32., 0.)?))?;
        let moved = view.get()?;
        assert_ne!(moved, zoom);
        ui.paint()?;
        ui.set_viewport(Viewport::new(700., 340., 2.)?)?;
        Driver::new(&mut ui).settle()?;
        ui.paint()?;
        assert_eq!(view.get()?, moved);
        Driver::new(&mut ui).key(KeyCode::Home)?;
        assert_eq!(view.get()?, full);
        let wheel = |by| Ok::<_, pert_ui::GeometryError>(PointerKind::Scroll(Point::new(0., by)?));
        assert_eq!(
            Driver::new(&mut ui).pointer(at, wheel(20.)?)?,
            InputOutcome::Ignored
        );
        ui.native_modifiers(KeyChord::primary('z').modifiers())?;
        assert_eq!(
            Driver::new(&mut ui).pointer(at, wheel(-200.)?)?,
            InputOutcome::Handled
        );
        let closer = view.get()?;
        assert_ne!(closer, full);
        ui.native_modifiers(Modifiers::default())?;
        let right = KeyChord::new(
            CommandKey::Named(KeyCode::ArrowRight),
            KeyChord::primary('z').modifiers(),
        );
        Driver::new(&mut ui).chord(right, KeyCode::ArrowRight)?;
        assert_eq!(view.get()?, closer);
        ui.native_modifiers(Modifiers {
            shift: true,
            ..Modifiers::default()
        })?;
        Driver::new(&mut ui).pointer(at, wheel(32.)?)?;
        let shifted = view.get()?;
        assert_ne!(shifted, closer);
        ui.native_modifiers(Modifiers::default())?;
        let mut driver = Driver::new(&mut ui);
        driver.key(KeyCode::ArrowLeft)?;
        assert_ne!(view.get()?, shifted);
        driver.key(KeyCode::Equal)?;
        let more = view.get()?;
        driver.key(KeyCode::Minus)?;
        assert_ne!(view.get()?, more);
    } else {
        App::new("Dense line reference", |ui| Ok(mount(ui)?))
            .size(Size::from([920, 460]))?
            .run()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipping_interpolates_in_screen_space_before_narrowing() -> Result<(), DrawError> {
        let x = Window::new(Scale::Log, 10., 100.)?.map(100.)?;
        let y = Window::new(Scale::Linear, -1., 1.)?.map(300.)?;
        let rect = Rect::new(0., 0., 100., 300.)?;
        let points = vertices(&[(1., -1.), (1000., 1.)], x, y, rect, 4.)?;
        assert_eq!(points, [Point::new(-4., 204.)?, Point::new(104., 96.)?]);
        let offset = Rect::new(20., 10., 100., 300.)?;
        let points = vertices(&[(1., -1.), (1000., 1.)], x, y, offset, 6.5)?;
        assert_eq!(
            points,
            [Point::new(13.5, 216.5)?, Point::new(126.5, 103.5)?]
        );
        Ok(())
    }
}
