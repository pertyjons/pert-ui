//! The level meter's zones, segments and falling bar.
use super::{LevelMeter, position};
use crate::shared::{axis::Axis, scale_gradient::color_at};
use crate::{
    ColorRole, DrawError, Gradient, Length, MotionPreference, PaintPart, Painter, Point, Rect,
    RuntimeError, ScaleGradient, Shape, Size, UpdateContext,
};
use std::time::Duration;

/// The shortest segment and gap together, in logical pixels.
const SHORTEST: f32 = 3.;

/// The bar of a falling meter.
#[derive(Clone, Copy)]
pub(super) struct Bar {
    place: f32,
    /// Where and when the fall under way began. The place follows from these,
    /// so no fall is too slow to add up.
    fall: Option<(f32, Duration)>,
}

impl LevelMeter {
    /// Where the bar ends: at the level, or above it while it falls.
    pub(super) fn end(&self) -> f32 {
        self.bar.map_or_else(|| self.place(), |bar| bar.place)
    }
    /// Where the level is on the scale.
    fn place(&self) -> f32 {
        position(&self.scale, self.shown()).unwrap_or(0.)
    }

    /// Moves the falling bar to the current time.
    pub(super) fn settle(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let Some(fall) = self.fall else {
            return Ok(());
        };
        let now = cx.now();
        if !self.available || cx.motion() != MotionPreference::Full {
            // The next level shows at once, as the first one does.
            self.bar = None;
            return Ok(());
        }
        let level = self.place();
        let bar = match self.bar {
            Some(bar) if bar.place > level => {
                // A bar at rest starts now, however long it has rested.
                let (from, since) = bar.fall.unwrap_or((bar.place, now));
                let passed = now.saturating_sub(since).as_secs_f64() / fall.as_secs_f64();
                let place = level.max((f64::from(from) - passed) as f32);
                Bar {
                    place,
                    fall: (place > level).then_some((from, since)),
                }
            }
            _ => Bar {
                place: level,
                fall: None,
            },
        };
        self.bar = Some(bar);
        if bar.fall.is_some() {
            cx.animate()?;
        }
        Ok(())
    }

    /// The role of the zone that holds `place`, or the meter's own below them.
    fn zone(&self, place: f32) -> ColorRole {
        self.bands
            .iter()
            .rev()
            .find(|(start, _)| start.get() <= place)
            .map_or(self.color, |&(_, role)| role)
    }

    /// The part of the meter between two places along it.
    pub(super) fn part(
        &self,
        size: Size,
        thickness: f32,
        [from, to]: [f32; 2],
    ) -> Result<Rect, crate::GeometryError> {
        // A vertical meter grows from its bottom edge.
        let start = match self.axis {
            Axis::Horizontal => from,
            Axis::Vertical => size.height() - to,
        };
        let across = (self.axis.across(size) - thickness) / 2.;
        self.axis.rect((start, across), (to - from, thickness))
    }

    /// The level as one bar that reveals the colors along the scale.
    pub(super) fn paint_gradient(
        &self,
        painter: &mut Painter,
        gradient: &ScaleGradient,
        level: f32,
        thickness: f32,
    ) -> Result<(), DrawError> {
        if level <= 0. {
            return Ok(());
        }
        let size = painter.size();
        let length = self.axis.along(size);
        let (start, end) = match self.axis {
            Axis::Horizontal => (Point::default(), Point::new(length, 0.)?),
            Axis::Vertical => (Point::new(0., length)?, Point::default()),
        };
        let paint = Gradient::linear(start, end, gradient.colors(painter))?;
        let part = self.part(size, thickness, [0., level * length])?;
        painter.fill_rect(part, paint);
        Ok(())
    }

    /// The level as one bar, in the color of each zone it passes.
    pub(super) fn paint_zones(
        &self,
        painter: &mut Painter,
        level: f32,
        thickness: f32,
    ) -> Result<(), DrawError> {
        let size = painter.size();
        let length = self.axis.along(size);
        let mut from = 0.;
        let mut role = self.color;
        let zones = self.bands.iter().map(|&(start, role)| (start.get(), role));
        for (start, next) in zones.chain([(1., self.color)]) {
            let to = start.min(level);
            if to > from {
                let part = self.part(size, thickness, [from * length, to * length])?;
                painter.fill_rect(part, painter.color(self.shown_role(role)));
                from = to;
            }
            role = next;
        }
        Ok(())
    }

    /// Lights whole segments up to the level and the one that holds the peak.
    pub(super) fn paint_segments(
        &self,
        painter: &mut Painter,
        count: u16,
        [level, held]: [f32; 2],
        thickness: f32,
    ) -> Result<(), DrawError> {
        let size = painter.size();
        let length = self.axis.along(size);
        let count = f32::from(count).min((length / SHORTEST).floor()).max(1.);
        let pitch = length / count;
        let gap = if count > 1. {
            (pitch * 0.3).min(2.)
        } else {
            0.
        };
        let round = Length::new(((pitch - gap) / 2.).min(thickness / 2.).min(2.))?;
        let gradient = self.gradient.as_ref().filter(|_| self.available);
        let colors = gradient.map_or_else(Vec::new, |gradient| gradient.colors(painter));
        for index in (0..count as u16).map(f32::from) {
            let start = index / count;
            let end = (index + 1.) / count;
            let color = color_at(&colors, start)?
                .unwrap_or_else(|| painter.color(self.shown_role(self.zone(start))));
            let lit = level > start || (held > start && held <= end);
            let color = if lit {
                color
            } else {
                color.with_alpha(color.alpha() * 0.2)?
            };
            let from = index * pitch + gap / 2.;
            let part = self.part(size, thickness, [from, from + pitch - gap])?;
            let paint_part = if lit {
                PaintPart::Fill
            } else {
                PaintPart::Track
            };
            painter.with_part(paint_part, |p| {
                p.fill_shape(part, Shape::rounded(round), color)
            })?;
        }
        Ok(())
    }
}
