//! Finite scalar motion driven by runtime time.
use crate::{GeometryError, MotionPreference, RuntimeError, UpdateContext};
use std::time::Duration;

/// How a [`Transition`] progresses over one duration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Easing {
    /// Constant speed.
    #[default]
    Linear,
    /// Quadratic acceleration from rest.
    EaseIn,
    /// Quadratic deceleration to rest.
    EaseOut,
    /// Cubic smoothstep with zero speed at both ends.
    EaseInOut,
}

/// A finite scalar moving between targets. Keep one per animated property.
/// Values are unitless. Every changed target starts a full duration from
/// the current value, preserving position even on reversal. Repeating the
/// target leaves the start time alone. Zero duration snaps immediately.
///
/// Use [`Self::update`] in a component for automatic frame requests and
/// reduced motion. For a shared timeline use [`Self::set_target`] and
/// [`Self::value_at`] with the same monotonic runtime clock, scheduling
/// frames only in visible readers. Advance the host clock after idle before
/// changing targets. Sampling never starts a timer or mutates a signal.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Transition, Easing};
/// use std::time::Duration;
/// let mut glow = Transition::new(0.0, Duration::from_secs(1))?.easing(Easing::EaseOut);
/// glow.set_target(Duration::ZERO, 1.0)?;
/// let now = Duration::from_millis(500);
/// glow.set_target(now, 0.0)?;
/// assert_eq!(glow.value_at(now), 0.75);
/// # Ok::<(), pert_ui::GeometryError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Transition {
    from: f32,
    target: f32,
    start: Duration,
    duration: Duration,
    easing: Easing,
}

impl Transition {
    /// Starts at rest with linear easing.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] for a nonfinite initial value.
    pub fn new(value: f32, duration: Duration) -> Result<Self, GeometryError> {
        if !value.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        Ok(Self {
            from: value,
            target: value,
            start: Duration::ZERO,
            duration,
            easing: Easing::Linear,
        })
    }

    /// Replaces the curve, including for the current segment. Configure
    /// before the first target to avoid changing progress mid-flight.
    pub fn easing(mut self, easing: Easing) -> Self {
        self.easing = easing;
        self
    }

    /// Samples the current segment. Times before its start use the start
    /// value. At and after completion the result is exactly the target.
    #[must_use]
    pub fn value_at(&self, now: Duration) -> f32 {
        if !self.is_active(now) {
            return self.target;
        }
        let t = now.saturating_sub(self.start).as_secs_f64() / self.duration.as_secs_f64();
        let t = match self.easing {
            Easing::Linear => t,
            Easing::EaseIn => t * t,
            Easing::EaseOut => t * (2. - t),
            Easing::EaseInOut => t * t * (3. - 2. * t),
        };
        (f64::from(self.from) * (1. - t) + f64::from(self.target) * t) as f32
    }

    /// Whether this segment still needs frames at the supplied time.
    #[must_use]
    pub fn is_active(&self, now: Duration) -> bool {
        self.from != self.target && now.saturating_sub(self.start) < self.duration
    }

    /// Turns toward a new target at runtime time `now` without scheduling.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] without changing state for a
    /// nonfinite target.
    pub fn set_target(&mut self, now: Duration, target: f32) -> Result<(), GeometryError> {
        if !target.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if target != self.target {
            self.from = self.value_at(now);
            self.target = target;
            self.start = now;
        }
        Ok(())
    }

    /// Retargets and samples in a component update. Call on every update.
    /// Follows [`UpdateContext::motion`], finishing immediately under reduced
    /// motion. Requests [`UpdateContext::animate`] only while moving. Time
    /// spent hidden counts toward completion on reveal.
    ///
    /// # Errors
    /// Returns a geometry error for a nonfinite target or the scheduling
    /// error from [`UpdateContext::animate`] after adopting the target.
    pub fn update(&mut self, cx: &mut UpdateContext, target: f32) -> Result<f32, RuntimeError> {
        let now = cx.now();
        self.set_target(now, target)?;
        if cx.motion() == MotionPreference::Reduced {
            self.from = self.target;
        } else if self.is_active(now) {
            cx.animate()?;
        }
        Ok(self.value_at(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Component, Element, Signal};
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn reversal_idle_and_reduced_motion() -> Result<(), RuntimeError> {
        struct Glow(Transition, Signal<f32>, Rc<Cell<f32>>);
        impl Component for Glow {
            fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
                let target = cx.read_paint(&self.1)?;
                self.2.set(self.0.update(cx, target)?);
                Ok(())
            }
        }
        let mut ui = crate::text::fonts::test_runtime();
        ui.set_viewport(crate::Viewport::new(100., 100., 1.)?)?;
        let target = ui.signal(0.);
        let value = Rc::new(Cell::new(0.));
        let id = ui.mount_tree(Element::new(
            "glow",
            Glow(
                Transition::new(0., Duration::from_secs(1))?,
                target.clone(),
                value.clone(),
            ),
        ))?;
        ui.flush(Duration::ZERO)?;
        ui.flush(Duration::from_secs(10))?;
        target.set(1.)?;
        ui.flush(Duration::from_secs(10))?;
        assert!(ui.next_deadline().is_some());
        ui.flush(Duration::from_millis(10500))?;
        assert_eq!(value.get(), 0.5);
        target.set(0.)?;
        ui.flush(Duration::from_millis(10500))?;
        assert_eq!(value.get(), 0.5);
        ui.flush(Duration::from_millis(11000))?;
        assert_eq!(value.get(), 0.25);
        ui.flush(Duration::from_millis(11500))?;
        assert_eq!(value.get(), 0.);
        assert_eq!(ui.next_deadline(), None);
        target.set(1.)?;
        ui.flush(ui.now())?;
        ui.set_visible(&id, false)?;
        ui.flush(Duration::from_secs(14))?;
        assert_eq!(ui.next_deadline(), None);
        ui.set_visible(&id, true)?;
        ui.flush(ui.now())?;
        assert_eq!(value.get(), 1.);
        target.set(0.)?;
        ui.ui_settings().set_motion(MotionPreference::Reduced)?;
        ui.flush(ui.now())?;
        assert_eq!(value.get(), 0.);
        assert_eq!(ui.next_deadline(), None);
        Ok(())
    }

    #[test]
    fn eased_segments_use_time_since_target_change() {
        for (curve, expected) in [(Easing::EaseIn, 0.0625), (Easing::EaseInOut, 0.15625)] {
            let mut segment = Transition::new(0., Duration::from_secs(4))
                .unwrap()
                .easing(curve);
            segment.set_target(Duration::from_secs(2), 1.).unwrap();
            assert_eq!(segment.value_at(Duration::ZERO), 0.);
            assert_eq!(segment.value_at(Duration::from_secs(3)), expected);
        }
    }

    #[test]
    fn immediate_and_invalid_targets() {
        assert_eq!(
            Transition::new(f32::NAN, Duration::ZERO),
            Err(GeometryError::NonFinite)
        );
        let mut x = Transition::new(1., Duration::ZERO).unwrap();
        x.set_target(Duration::ZERO, -1.).unwrap();
        assert_eq!(
            x.set_target(Duration::ZERO, f32::NAN),
            Err(GeometryError::NonFinite)
        );
        assert_eq!(x.value_at(Duration::ZERO), -1.);
        assert!(!x.is_active(Duration::ZERO));
    }
}
