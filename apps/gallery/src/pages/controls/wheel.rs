//! Compare step policies on identical input without changing production controls.
use crate::gallery::{intro, section};
use pert_ui::component::*;
use pert_ui::prelude::*;

#[derive(Clone, Copy, PartialEq)]
struct Comparison {
    // Tenths of one percent, so Shift can step exactly.
    events: i32,
    distance: i32,
    remainder: f64,
    fine: bool,
}
impl Comparison {
    const START: Self = Self {
        events: 500,
        distance: 500,
        remainder: 0.,
        fine: false,
    };
    fn scroll(mut self, y: f32, fine: bool) -> Self {
        if self.fine != fine {
            self.remainder = 0.;
            self.fine = fine;
        }
        let step = if fine { 1 } else { 10 };
        self.events = (self.events + if y < 0. { step } else { -step }).clamp(0, 1000);
        let total = self.remainder - f64::from(y);
        // Consume a whole burst in one calculation. Never queue work
        // proportional to the magnitude of an external scroll event.
        let steps = (total / 40.).trunc().clamp(-1000., 1000.) as i32;
        self.distance = (self.distance + step * steps).clamp(0, 1000);
        self.remainder =
            if (self.distance == 0 && total < 0.) || (self.distance == 1000 && total > 0.) {
                0.
            } else {
                total % 40.
            };
        self
    }
}

struct WheelComparison {
    sample: Comparison,
    output: Signal<(i32, i32)>,
    focused: bool,
}
impl WheelComparison {
    fn apply(&mut self, cx: &EventContext, next: Comparison) -> Result<(), RuntimeError> {
        if self.output.set_changed((next.events, next.distance))? {
            cx.invalidate(Invalidation::Paint);
        }
        self.sample = next;
        Ok(())
    }
}
impl Component for WheelComparison {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.focused = cx.focused();
        Ok(())
    }
    fn focusable(&self) -> bool {
        true
    }
    fn focus_lost(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        self.input_reset();
        Ok(())
    }
    fn input_reset(&mut self) {
        self.sample.remainder = 0.;
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let w = 5. * cx.metric(MetricRole::ControlWidth);
        let h = cx.metric(MetricRole::ControlHeight);
        Ok(Size::new(
            space.width().map_or(w, |limit| limit.min(w)),
            space.height().map_or(h, |limit| limit.min(h)),
        )?)
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match e.kind() {
            PointerKind::Press(PointerButton::Primary) => cx.request_focus(),
            PointerKind::Scroll(delta) if cx.focused() && delta.y() != 0. => {
                self.apply(cx, self.sample.scroll(delta.y(), cx.modifiers().shift))?;
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if keys.control_key(e) == KeyCode::Home
            && e.transition == KeyTransition::Pressed
            && keys.chord_modifiers(e) == Modifiers::default()
        {
            self.apply(cx, Comparison::START)?;
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let h = size.height() / 5.;
        for (v, y, role) in [
            (self.sample.events, h, ColorRole::Primary),
            (self.sample.distance, 3. * h, ColorRole::Secondary),
        ] {
            p.fill_rect(
                Rect::new(0., y, size.width(), h)?,
                p.color(ColorRole::SurfaceContainer),
            );
            p.fill_rect(
                Rect::new(0., y, size.width() * (v as f32 / 1000.), h)?,
                p.color(role),
            );
        }
        if self.focused {
            let shape = Shape::rounded(Length::new(p.metric(MetricRole::CornerRadius))?);
            p.focus_ring(Rect::from_size(size), shape)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Group)
                    .name("Wheel comparison")
                    .description("Scroll to compare steps. Home resets both readings."),
            ),
            ..ComponentDetails::default()
        }
    }
}
pub(super) fn trial(ui: &Runtime) -> Result<Element, RuntimeError> {
    let output = ui.signal((500, 500));
    let caption = output.map(|&(events, distance)| {
        format!(
            "Per event {:.1}% · Per 40 px {:.1}%",
            f64::from(events) / 10.,
            f64::from(distance) / 10.
        )
    })?;
    Ok(section(
        "wheel-comparison",
        "Wheel and touchpad experiment",
        [
            intro(
                "wheel-help",
                "Click the bars to focus, then scroll over them. The upper bar steps per event. The lower bar accumulates 40 logical pixels per step. Hold Shift for tenths. Home resets both. Move focus away to scroll the page.",
            ),
            WheelComparison {
                sample: Comparison::START,
                output,
                focused: false,
            }
            .key("wheel-trial"),
            Label::new(caption).key("wheel-result"),
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_deltas_reverse_and_bursts_stop_at_the_limit() {
        let one = Comparison::START.scroll(-40., false);
        let many = (0..8).fold(Comparison::START, |s, _| s.scroll(-5., false));
        assert_eq!(many.distance, one.distance);
        assert_eq!((many.events, one.events), (580, 510));
        let reversed = Comparison::START.scroll(-30., false).scroll(20., false);
        assert_eq!(reversed.remainder, 10.);
        let fine = reversed.scroll(-30., true);
        assert_eq!(fine.distance, 500);
        assert_eq!(fine.scroll(-10., true).distance, 501);
        let edge = one.scroll(-f32::MAX, false);
        assert_eq!((edge.distance, edge.remainder), (1000, 0.));
        assert_eq!(edge.scroll(40., false).distance, 990);
    }
}
