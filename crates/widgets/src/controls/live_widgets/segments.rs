//! The level meter's zones, segments and falling bar.
use super::{LevelMeter, position};
use crate::shared::scale_gradient::color_at;
use crate::{
    ColorRole, DrawError, Gradient, Length, MotionPreference, Orientation, Painter, Point, Rect,
    RuntimeError, Shape, Size, UpdateContext,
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
        let level = || position(&self.scale, self.shown()).unwrap_or(0.);
        self.bar.map_or_else(level, |bar| bar.place)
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
        let level = position(&self.scale, self.shown()).unwrap_or(0.);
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
        match self.axis {
            Orientation::Horizontal => {
                let y = (size.height() - thickness) / 2.;
                Rect::new(from, y, to - from, thickness)
            }
            Orientation::Vertical => {
                let x = (size.width() - thickness) / 2.;
                Rect::new(x, size.height() - to, thickness, to - from)
            }
        }
    }

    /// The level as one bar, in the color of each zone it passes.
    pub(super) fn paint_zones(
        &self,
        painter: &mut Painter,
        level: f32,
        thickness: f32,
    ) -> Result<(), DrawError> {
        let size = painter.size();
        let length = self.length(size);
        if let Some(gradient) = self.gradient.as_ref().filter(|_| self.available) {
            if level > 0. {
                let end = match self.axis {
                    Orientation::Horizontal => [Point::default(), Point::new(length, 0.)?],
                    Orientation::Vertical => [Point::new(0., length)?, Point::default()],
                };
                let paint = Gradient::linear(end[0], end[1], gradient.colors(painter))?;
                let part = self.part(size, thickness, [0., level * length])?;
                painter.fill_rect(part, paint);
            }
            return Ok(());
        }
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
        let length = self.length(size);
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
        let mut index = 0.;
        while index < count {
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
            painter.fill_shape(part, Shape::rounded(round), color)?;
            index += 1.;
        }
        Ok(())
    }
}
