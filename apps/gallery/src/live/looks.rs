//! One live source drawn in three ways by an application's own component.
use super::TWO;
use crate::card::frame;
use pert_ui::component::*;
use pert_ui::live::*;
use pert_ui::prelude::*;
use pert_ui::{FillRule, Gradient};

/// Bars across the narrowest and the widest bar view.
const BARS: (usize, usize) = (12, 64);

/// How a [`LiveWave`] draws its window.
#[derive(Clone, Copy)]
enum Look {
    /// A glowing line with light falling to the zero line, in fixed colors.
    Ember,
    /// The peak of each part of the window, in the theme's colors.
    Bars,
    /// The window laid around a circle, in the theme's colors.
    Ring,
}

/// Draws the retained window of a source whose values lie in −1 to 1.
///
/// Before the first reading it draws silence, muted.
struct LiveWave {
    look: Look,
    source: SeriesSource<f32>,
    running: ReadSignal<bool>,
    /// Each value and whether a break precedes it.
    samples: Vec<(f32, bool)>,
}

pub(super) fn looks(
    run: [Element; 3],
    source: &SeriesSource<f32>,
    running: &ReadSignal<bool>,
) -> Result<Element, RuntimeError> {
    let wave = |look| LiveWave {
        look,
        source: source.clone(),
        running: running.clone(),
        samples: Vec::new(),
    };
    let titled = |key: &str, title: &str, wave: LiveWave| {
        Column::new([
            Label::new(title).style(TextStyle::Caption).key("title"),
            wave.key("wave"),
        ])
        .align(Align::Stretch)
        .key(key)
    };
    let pair = Grid::equal(
        TWO,
        Length::from(140),
        [
            titled(
                "bars",
                "Peaks as bars, in the theme's colors",
                wave(Look::Bars),
            ),
            titled("ring", "One window around a circle", wave(Look::Ring)),
        ],
    )?
    .align(Align::Start);
    Ok(frame(
        "wave-looks",
        "One signal, three looks",
        run.into_iter().chain([
            titled("ember", "A glowing line in fixed colors", wave(Look::Ember)),
            pair.key("pair"),
        ]),
    ))
}

impl LiveWave {
    /// The window in unbroken runs of (place from 0 to 1, value).
    fn runs(&self) -> Vec<Vec<(f32, f32)>> {
        if self.samples.is_empty() {
            return vec![(0..=64).map(|i| (i as f32 / 64., 0.)).collect()];
        }
        let last = self.samples.len().saturating_sub(1).max(1) as f32;
        let mut runs: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
        for (i, &(value, gap)) in self.samples.iter().enumerate() {
            if gap {
                runs.push(Vec::new());
            }
            if let Some(run) = runs.last_mut() {
                run.push((i as f32 / last, value));
            }
        }
        runs.retain(|run| run.len() > 1);
        runs
    }

    fn ember(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let night = Color::from_srgb8(27, 16, 32, 255);
        let dusk = Color::from_srgb8(58, 24, 48, 255);
        let rose = Color::from_srgb8(240, 74, 108, 255);
        let amber = Color::from_srgb8(255, 183, 77, 255);
        let cream = Color::from_srgb8(255, 243, 214, 255);
        let size = painter.size();
        let (w, h) = (size.width(), size.height());
        let down = |stops: &[(f32, Color)]| -> Result<Gradient, DrawError> {
            Ok(Gradient::linear(
                Point::default(),
                Point::new(0., h)?,
                stops,
            )?)
        };
        let back = down(&[(0., night), (0.5, dusk), (1., night)])?;
        painter.fill_rect(Rect::from_size(size), back);
        let middle = h / 2.;
        let zero = Rect::new(0., middle, w, 1.)?;
        painter.fill_line(zero, amber.with_alpha(0.25)?);
        let quiet = self.samples.is_empty();
        let light = down(&[
            (0., rose.with_alpha(0.55)?),
            (0.5, rose.with_alpha(0.04)?),
            (1., rose.with_alpha(0.55)?),
        ])?;
        // Older readings fade toward the left edge.
        let ink = |strength: f32| -> Result<Gradient, DrawError> {
            Ok(Gradient::linear(
                Point::default(),
                Point::new(w, 0.)?,
                [
                    (0., rose.with_alpha(0.15 * strength)?),
                    (0.35, rose.with_alpha(strength)?),
                    (1., amber.with_alpha(strength)?),
                ],
            )?)
        };
        // The newest reading's light stays inside the panel.
        let end = (w - 18.).max(1.);
        let place = |&(x, value): &(f32, f32)| Point::new(x * end, middle - value * h * 0.44);
        for run in self.runs() {
            let points = run.iter().map(place).collect::<Result<Vec<_>, _>>()?;
            let line = Path::polyline(points.iter().copied())?;
            if let (false, Some(first), Some(last)) = (quiet, points.first(), points.last()) {
                let ends = [
                    Point::new(last.x(), middle)?,
                    Point::new(first.x(), middle)?,
                ];
                let area = Path::polygon(points.iter().copied().chain(ends))?;
                painter.fill_path(&area, FillRule::NonZero, light.clone())?;
            }
            // Wide faint strokes below a thin bright one read as a glow, and
            // cost no blur in a frame.
            let strokes: &[(u16, f32)] = if quiet {
                &[(2, 0.5)]
            } else {
                &[(16, 0.05), (11, 0.08), (7, 0.14), (3, 1.)]
            };
            for &(width, strength) in strokes {
                let stroke = StrokeStyle::new(Length::from(width)).with_cap(LineCap::Round);
                painter.stroke_path(&line, stroke, ink(strength)?)?;
            }
        }
        if let Some(&(value, _)) = self.samples.last() {
            let at = place(&(1., value))?;
            for (radius, color) in [(12., amber.with_alpha(0.25)?), (4., cream)] {
                let x = at.x() - radius;
                let dot = Rect::new(x, at.y() - radius, 2. * radius, 2. * radius)?;
                painter.fill_shape(dot, Shape::rounded(Length::new(radius)?), color)?;
            }
        }
        Ok(())
    }

    fn bars(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let (w, h) = (size.width(), size.height());
        let (low, high) = (
            painter.color(ColorRole::Secondary),
            painter.color(ColorRole::Primary),
        );
        let muted = painter.color(ColorRole::Muted).with_alpha(0.45)?;
        let count = ((w / 9.) as usize).clamp(BARS.0, BARS.1);
        let step = w / count as f32;
        let width = step * 0.62;
        for bar in 0..count {
            let part = |i: usize| i * self.samples.len() / count;
            let peak = self.samples[part(bar)..part(bar + 1)]
                .iter()
                .fold(0_f32, |peak, (value, _)| peak.max(value.abs()))
                .min(1.);
            let color = if self.samples.is_empty() {
                muted
            } else {
                low.mix(high, peak)?
            };
            // A silent part keeps a round dot.
            let height = (peak * h).max(width);
            let x = bar as f32 * step + (step - width) / 2.;
            let rect = Rect::new(x, (h - height) / 2., width, height)?;
            painter.fill_shape(rect, Shape::rounded(Length::new(width / 2.)?), color)?;
        }
        Ok(())
    }

    fn ring(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let center = Point::new(size.width() / 2., size.height() / 2.)?;
        let outer = size.width().min(size.height()) / 2. - 4.;
        if outer <= 0. {
            return Ok(());
        }
        let rest = outer * 0.64;
        let guide = painter.color(ColorRole::Outline).with_alpha(0.5)?;
        for radius in [outer, rest, outer * 0.28] {
            let around = Path::circle(center, Length::new(radius)?)?;
            painter.stroke_path(&around, StrokeStyle::new(Length::from(1)), guide)?;
        }
        let [first, second, third] = [ColorRole::Primary, ColorRole::Secondary, ColorRole::Success]
            .map(|role| painter.color(role));
        let stops = [(0., first), (0.33, second), (0.67, third), (1., first)];
        let ink = Gradient::sweep(center, 0., 360., stops)?;
        for run in self.runs() {
            let points = run.iter().map(|&(place, value)| {
                let (sin, cos) = (place * std::f32::consts::TAU).sin_cos();
                let radius = rest + value * outer * 0.36;
                Point::new(center.x() + radius * sin, center.y() - radius * cos)
            });
            let line = Path::polyline(points.collect::<Result<Vec<_>, _>>()?)?;
            let stroke = StrokeStyle::new(Length::from(3)).with_cap(LineCap::Round);
            if self.samples.is_empty() {
                let muted = painter.color(ColorRole::Muted);
                painter.stroke_path(&line, stroke, muted)?;
            } else {
                painter.stroke_path(&line, stroke, ink.clone())?;
            }
        }
        Ok(())
    }
}

impl Component for LiveWave {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // Stopped, the source is not read and so not drained.
        if !cx.read_paint(&self.running)? {
            return Ok(());
        }
        let samples = &mut self.samples;
        cx.read_series(&self.source, |_, window| {
            samples.clear();
            samples.extend(
                window
                    .iter()
                    .map(|entry| (entry.sample.value, entry.discontinuity_before)),
            );
        })
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let width = space.width().unwrap_or(480.);
        Ok(Size::new(width, 180.)?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        if size.width() < 1. || size.height() < 1. {
            return Ok(());
        }
        match self.look {
            Look::Ember => {
                let round = Shape::rounded(Length::from(10));
                painter.with_shape_clip(Rect::from_size(size), round, |p| self.ember(p))
            }
            Look::Bars => self.bars(painter),
            Look::Ring => self.ring(painter),
        }
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        let name = match self.look {
            Look::Ember => "Waveform as a glowing line",
            Look::Bars => "Waveform peaks as bars",
            Look::Ring => "Waveform around a circle",
        };
        details.semantics = Some(Semantics::new(SemanticRole::Image).name(name));
        details
    }
}
