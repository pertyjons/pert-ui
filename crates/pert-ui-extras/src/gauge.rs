//! A latest-value companion to the peak meter.
use pert_ui::*;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
enum Reading {
    #[default]
    Missing,
    Disconnected,
    Sample {
        value: f32,
        quiet: bool,
    },
}
impl Reading {
    fn read(
        cx: &mut UpdateContext,
        source: &SeriesSource<f32>,
        limit: Option<Duration>,
    ) -> Result<Self, RuntimeError> {
        let status = cx.read_series(source, |status, _| *status)?;
        if status.disconnected {
            return Ok(Self::Disconnected);
        }
        let Some(sample) = status.latest else {
            return Ok(Self::Missing);
        };
        let mut quiet = false;
        if let (Some(limit), Some(time)) = (limit, status.received) {
            let age = cx.now().saturating_sub(time);
            if age >= limit {
                quiet = true;
            } else {
                cx.wake_after(limit - age)?;
            }
        }
        Ok(Self::Sample {
            value: sample.value,
            quiet,
        })
    }
    fn status(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Disconnected => "disconnected",
            Self::Sample { quiet: true, .. } => "quiet",
            Self::Sample { .. } => "current",
        }
    }
}

/// A horizontal scale showing the latest delivered sample, even if an earlier
/// sample in the same drain was higher. Use [`LevelMeter`] for peak detection.
///
/// The main pointer sits above the scale and the optional second pointer
/// below. Finite readings outside the scale draw at the nearest endpoint.
/// Inspection preserves the raw values and distinguishes missing,
/// disconnected and quiet signals. Missing or disconnected sources have
/// no pointer. The series rejects nonfinite inputs before delivery, so
/// they neither replace the last reading nor refresh it. Lost samples are
/// never reconstructed. The UI reads the same retained telemetry as other
/// consumers without draining independently.
///
/// ```
/// use pert_ui::{live::*, parameter::*, prelude::*};
/// use pert_ui_extras::Gauge;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let (_output, input) = series_bridge(SeriesConfig::new(Capacity::new(8)?));
/// let source = ui.series_source(input, Delivery::Polled);
/// let scale = ParameterSpec::new("Temperature",0.,100.,20.)?;
/// let warm = scale.normalize(&70.)?;
/// let gauge = Gauge::new(source,scale)
///     .bands([(warm,ColorRole::Error)]).markers([warm]);
/// ui.mount_tree(gauge.key("temperature"))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Gauge {
    source: SeriesSource<f32>,
    secondary: Option<SeriesSource<f32>>,
    scale: ParameterSpec<f32>,
    bands: Vec<(NormalizedValue, ColorRole)>,
    marks: Vec<NormalizedValue>,
    running: Option<ReadSignal<bool>>,
    limit: Option<Duration>,
    main: Reading,
    other: Reading,
    paused: bool,
}
impl std::fmt::Debug for Gauge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gauge")
            .field("main", &self.main)
            .finish_non_exhaustive()
    }
}
impl Gauge {
    /// Reads one series on the UI runtime. The scale supplies the mapping,
    /// endpoints and accessible name. Initially running with a plain track.
    pub fn new(source: SeriesSource<f32>, scale: ParameterSpec<f32>) -> Self {
        Self {
            source,
            secondary: None,
            scale,
            bands: vec![],
            marks: vec![],
            running: None,
            limit: None,
            main: Reading::Missing,
            other: Reading::Missing,
            paused: false,
        }
    }
    /// Replaces all colored bands. Each normalized start sets the track color
    /// up to the next start or the end. The last duplicate wins. A start at
    /// one covers no area. Before the first band the track uses Outline.
    pub fn bands(mut self, starts: impl IntoIterator<Item = (NormalizedValue, ColorRole)>) -> Self {
        self.bands = starts
            .into_iter()
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_iter()
            .collect();
        self
    }
    /// Replaces the reference ticks. They stay at fixed scale positions
    /// independent of the readings. Painting is linear in distinct ticks and bands.
    pub fn markers(mut self, marks: impl IntoIterator<Item = NormalizedValue>) -> Self {
        self.marks = crate::reference_marks(marks);
        self
    }
    /// Replaces the second series, absent by default. Both use the same
    /// scale. Samples retain independent ages and are not time-aligned.
    pub fn secondary(mut self, source: SeriesSource<f32>) -> Self {
        self.secondary = Some(source);
        self
    }
    /// Mutes each pointer after this much runtime time since its last
    /// accepted drain. Zero mutes immediately. Without a limit the last
    /// connected reading stays current. Each pending expiry requests one
    /// wake, with no polling. An unrepresentable deadline fails update.
    pub fn quiet_after(mut self, limit: Duration) -> Self {
        self.limit = Some(limit);
        self
    }
    /// Replaces the running condition. While false, freezes readings and
    /// unsubscribes from both sources. A replaced source starts empty.
    pub fn running_signal(mut self, running: impl Into<ReadSignal<bool>>) -> Self {
        self.running = Some(running.into());
        self
    }
}
impl Component for Gauge {
    fn reconcile(&mut self, mut next: Self) -> Option<Invalidation> {
        let primary = self.source.same_source(&next.source);
        let secondary = match (&self.secondary, &next.secondary) {
            (Some(a), Some(b)) => a.same_source(b),
            (None, None) => true,
            _ => false,
        };
        let running = match (&self.running, &next.running) {
            (Some(a), Some(b)) => a.same_source(b),
            (None, None) => true,
            _ => false,
        };
        if primary
            && secondary
            && running
            && self.scale == next.scale
            && self.marks == next.marks
            && self.bands == next.bands
            && self.limit == next.limit
        {
            return None;
        }
        if primary {
            next.main = self.main;
        }
        if secondary {
            next.other = self.other;
        }
        *self = next;
        Some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let running = self
            .running
            .as_ref()
            .map(|s| cx.read_paint(s))
            .transpose()?
            .unwrap_or(true);
        if running {
            let main = Reading::read(cx, &self.source, self.limit)?;
            let other = self
                .secondary
                .as_ref()
                .map(|s| Reading::read(cx, s, self.limit))
                .transpose()?
                .unwrap_or_default();
            self.main = main;
            self.other = other;
        }
        self.paused = !running;
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, c: Constraints) -> Result<Size, RuntimeError> {
        let h = cx.metric(MetricRole::ControlHeight);
        let w = 3. * cx.metric(MetricRole::ControlWidth);
        Ok(Size::new(
            c.width().map_or(w, |limit| limit.min(w)),
            c.height().unwrap_or(h).min(h),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let d = size
            .width()
            .min(size.height() / 3.)
            .min(p.metric(MetricRole::MeterThickness));
        if d <= 0. {
            return Ok(());
        }
        let y = size.height() / 2.;
        let x = |n: f32| d / 2. + (size.width() - d) * n;
        let mut left = x(0.);
        let mut role = ColorRole::Outline;
        for (start, color) in self
            .bands
            .iter()
            .copied()
            .chain([(NormalizedValue::MAX, ColorRole::Outline)])
        {
            let right = x(start.get());
            if right > left {
                p.fill_rect(
                    Rect::new(left, y - d / 4., right - left, d / 2.)?,
                    p.color(role),
                );
            }
            left = right;
            role = color;
        }
        if !self.marks.is_empty() {
            let width = d.min(p.metric(MetricRole::BorderWidth));
            for mark in &self.marks {
                p.fill_rect(
                    Rect::new(x(mark.get()) - width / 2., y - d * 0.4, width, d * 0.8)?,
                    p.color(ColorRole::OnSurface),
                );
            }
        }
        for (reading, top, role) in [
            (self.main, y - 1.5 * d, ColorRole::Primary),
            (self.other, y + 0.5 * d, ColorRole::Secondary),
        ] {
            if let Reading::Sample { value, quiet } = reading {
                let v = value.clamp(self.scale.minimum(), self.scale.maximum());
                if let Ok(n) = self.scale.normalize(&v) {
                    let color = p.color(if quiet { ColorRole::Muted } else { role });
                    p.fill_ellipse(Rect::new(x(n.get()) - d / 2., top, d, d)?, color)?;
                }
            }
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties
            .insert("paused".into(), InspectValue::Bool(self.paused));
        for (reading, name, status) in [
            (self.main, "value", "status"),
            (self.other, "secondary", "secondary_status"),
        ] {
            d.properties
                .insert(status.into(), InspectValue::Text(reading.status().into()));
            if let Reading::Sample { value, .. } = reading {
                d.properties
                    .insert(name.into(), InspectValue::Number(value.into()));
            }
        }
        let text = match self.main {
            Reading::Sample { value, .. } => format!("{value} ({})", self.main.status()),
            _ => self.main.status().into(),
        };
        d.semantics = Some(
            Semantics::new(SemanticRole::Readout)
                .name(self.scale.name())
                .value(SemanticValue::Text(text)),
        );
        d
    }
}
