//! The hand-written trace and meter of the Static & live page.
use super::producer::RATE;
use super::{SAMPLE_COUNT, scope_colors};
use pert_ui::Gradient;
use pert_ui::component::*;
use pert_ui::live::*;

/// The synthetic time of the newest reading, and zero before the first.
fn latest_seconds(telemetry: &Telemetry<f32>) -> f64 {
    telemetry
        .latest
        .map_or(0.0, |sample| sample.timestamp.get() as f64 / RATE)
}

pub(super) enum VisualKind {
    Trace(SeriesSource<f32>),
    Meter(SeriesSource<f32>),
}
/// The Static & live page's own trace or meter over one live source.
pub(super) struct LiveVisual {
    running: ReadSignal<bool>,
    kind: VisualKind,
    updates: u64,
    latest_seconds: f64,
    freshness: Option<Freshness>,
    /// Retained copy of the window: the value and whether a break precedes it.
    pub(super) samples: Vec<(f32, bool)>,
    level: f32,
    /// The newest level sequence this meter has already folded.
    folded_through: Option<u64>,
}
impl LiveVisual {
    pub(super) fn new(running: ReadSignal<bool>, kind: VisualKind) -> Self {
        Self {
            running,
            kind,
            updates: 0,
            latest_seconds: 0.0,
            freshness: None,
            samples: Vec::with_capacity(SAMPLE_COUNT),
            level: 0.0,
            folded_through: None,
        }
    }
    /// The level as lit segments along a fixed color scale.
    fn paint_meter(&self, painter: &mut Painter, size: Size) -> Result<(), DrawError> {
        let (face, violet, cyan, mint) = scope_colors();
        let (w, h) = (size.width(), size.height());
        let end = w * self.level;
        painter.fill_rect(Rect::from_size(size), face);
        // Fix colors to the scale. Only the last lit segment can be partial.
        let marks = (w / 18.).clamp(1., 48.) as usize;
        let step = w / marks as f32;
        let rail = face.mix(cyan, 0.04)?;
        for i in 0..marks {
            let x = i as f32 * step;
            let width = (step - 2.).max(step * 0.5);
            let bar = Rect::new(x, 0., width, h)?;
            if x + width > end {
                painter.fill_rect(bar, rail);
            }
            if x < end {
                let t = i as f32 / marks as f32;
                let ink = if t < 0.4 {
                    violet.mix(cyan, t / 0.4)?
                } else if t < 0.7 {
                    cyan.mix(mint, (t - 0.4) / 0.3)?
                } else {
                    mint.mix(Color::from_srgb8(255, 157, 60, 255), (t - 0.7) / 0.3)?
                };
                painter.fill_rect(Rect::new(x, 0., width.min(end - x), h)?, ink);
            }
        }
        painter.fill_rect(Rect::new(0., 0., w, h.min(3.))?, face.with_alpha(0.35)?);
        Ok(())
    }
    /// The retained window as one line across the whole width.
    fn paint_trace(&self, painter: &mut Painter, size: Size) -> Result<(), DrawError> {
        // One stroke for at most SAMPLE_COUNT samples. Keep every peak
        // and start a fresh subpath at each gap in the stream.
        if self.samples.is_empty() {
            return Ok(());
        }
        let (_, violet, cyan, mint) = scope_colors();
        let width = size.width();
        let step = width / self.samples.len().saturating_sub(1).max(1) as f32;
        let mut path = PathBuilder::new();
        for (i, &(value, gap)) in self.samples.iter().enumerate() {
            let point = Point::new(i as f32 * step, (1. - value) * size.height() * 0.5)?;
            path = if i != 0 && !gap {
                path.line_to(point)
            } else if self.samples.get(i + 1).is_none_or(|next| next.1) {
                // A lone reading still needs a segment to paint its round cap.
                let x = point.x();
                path.move_to(Point::new((x - 0.5).max(0.), point.y())?)
                    .line_to(Point::new((x + 0.5).min(width), point.y())?)
            } else {
                path.move_to(point)
            };
        }
        let ink = Gradient::linear(
            Point::default(),
            Point::new(width, 0.)?,
            [(0., violet), (0.5, cyan), (1., mint)],
        )?;
        painter.stroke_path(
            &path.build()?,
            StrokeStyle::new(Length::new(2.5)?).with_cap(LineCap::Round),
            ink,
        )
    }
}
impl Component for LiveVisual {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // Not running: no read, so no subscription, so the source is not drained.
        if !cx.read_paint(&self.running)? {
            return Ok(());
        }
        // An inspection count only: the maximum keeps the maximum, as in `counter_of`.
        self.updates = self.updates.saturating_add(1);
        let (seconds, freshness) = match &self.kind {
            VisualKind::Trace(source) => {
                let samples = &mut self.samples;
                cx.read_series(source, |telemetry, window| {
                    samples.clear();
                    samples.extend(
                        window
                            .iter()
                            .map(|entry| (entry.sample.value, entry.discontinuity_before)),
                    );
                    (latest_seconds(telemetry), telemetry.freshness)
                })?
            }
            VisualKind::Meter(source) => {
                // Peak-hold is this widget's policy, not the bridge's: fold the
                // items that arrived since the previous read, and hold the
                // previous level when nothing did.
                let folded_through = self.folded_through;
                let (peak, seconds, freshness) = cx.read_series(source, |telemetry, window| {
                    let mut peak: Option<f32> = None;
                    let mut newest = None;
                    for entry in window.iter() {
                        let sequence = entry.sample.sequence.get();
                        if folded_through.is_some_and(|folded| sequence <= folded) {
                            continue;
                        }
                        let value = entry.sample.value;
                        peak = Some(peak.map_or(value, |high: f32| high.max(value)));
                        newest = Some(sequence);
                    }
                    (
                        peak.zip(newest),
                        latest_seconds(telemetry),
                        telemetry.freshness,
                    )
                })?;
                if let Some((level, newest)) = peak {
                    self.level = level;
                    self.folded_through = Some(newest);
                }
                (seconds, freshness)
            }
        };
        self.latest_seconds = seconds;
        self.freshness = Some(freshness);
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(match self.kind {
            VisualKind::Trace(_) => Size::from([480, 120]),
            VisualKind::Meter(_) => Size::from([480, 24]),
        })
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        if size.width() == 0.0 || size.height() == 0.0 {
            return Ok(());
        }
        match self.kind {
            VisualKind::Meter(_) => self.paint_meter(painter, size),
            VisualKind::Trace(_) => self.paint_trace(painter, size),
        }
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details
            .properties
            .insert("updates".into(), InspectValue::Number(self.updates as f64));
        details.properties.insert(
            "latest_seconds".into(),
            InspectValue::Number(self.latest_seconds),
        );
        details
            .properties
            .insert("level".into(), InspectValue::from(self.level));
        details.properties.insert(
            "freshness".into(),
            InspectValue::Text(format!("{:?}", self.freshness)),
        );
        details
    }
}
