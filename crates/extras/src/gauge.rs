//! A latest-value companion to the peak meter.
use pert_ui::*;
use std::time::Duration;

mod dial;
mod readout;

/// How wide a mark is drawn. It is visible also in a theme without borders.
fn mark_width(p: &Painter) -> f32 {
    p.metric(MetricRole::BorderWidth).max(1.0)
}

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

/// How a [`Gauge`] lays out its scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GaugeStyle {
    /// A horizontal track with the main pointer above and the second below.
    #[default]
    Linear,
    /// A half circle from the lowest value at the left over the top to the
    /// highest at the right, with a needle for the main reading and a shorter
    /// one for the second.
    Dial,
}

/// A scale showing the latest delivered sample, even if an earlier
/// sample in the same drain was higher. Use [`LevelMeter`] for peak detection.
///
/// By default the scale is horizontal: the main pointer sits above it and the
/// optional second pointer below. [`style`](Self::style) can choose a dial. Finite readings outside the scale draw at the nearest endpoint.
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
    /// The needle of each [`Hand`].
    needles: [Needle; 2],
    scale: ParameterSpec<f32>,
    bands: Vec<(NormalizedValue, ColorRole)>,
    marks: Vec<NormalizedValue>,
    running: Option<ReadSignal<bool>>,
    limit: Option<Duration>,
    style: GaugeStyle,
    gradient: Option<ScaleGradient>,
    glide: Option<Duration>,
    readout: Option<readout::Format>,
    paused: bool,
}
/// Which of the two readings a gauge shows.
#[derive(Clone, Copy)]
enum Hand {
    Main,
    Secondary,
}
/// One of the readings a gauge shows.
#[derive(Default)]
struct Needle {
    source: Option<SeriesSource<f32>>,
    reading: Reading,
    /// Its glide, and where that is now.
    motion: Option<(Transition, f32)>,
}
impl std::fmt::Debug for Gauge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gauge")
            .field("main", &self.needles[0].reading)
            .finish_non_exhaustive()
    }
}
impl Gauge {
    /// Reads one series on the UI runtime. The scale supplies the mapping,
    /// endpoints and accessible name. Initially running with a plain track.
    pub fn new(source: SeriesSource<f32>, scale: ParameterSpec<f32>) -> Self {
        Self {
            needles: [Some(source), None].map(|source| Needle {
                source,
                ..Needle::default()
            }),
            scale,
            bands: vec![],
            marks: vec![],
            running: None,
            limit: None,
            style: GaugeStyle::Linear,
            gradient: None,
            glide: None,
            readout: None,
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
    /// Chooses the layout of the scale, [`GaugeStyle::Linear`] by default. Bands,
    /// ticks and readings mean the same in both. A dial prefers three themed
    /// ControlWidths by about half of that, and centers the largest half circle
    /// that fits what it is given.
    ///
    /// ```
    /// use pert_ui::{live::*, parameter::*, prelude::*};
    /// use pert_ui_extras::{Gauge, GaugeStyle};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let (_output, input) = series_bridge(SeriesConfig::new(Capacity::new(8)?));
    /// let source = ui.series_source(input, Delivery::Polled);
    /// let scale = ParameterSpec::new("Speed", 0., 200., 0.)?;
    /// let gauge = Gauge::new(source, scale).style(GaugeStyle::Dial);
    /// ui.mount_tree(gauge.key("speed"))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn style(mut self, style: GaugeStyle) -> Self {
        self.style = style;
        self
    }
    /// Colors the track along the scale instead of in bands. While set it takes
    /// the place of [`bands`](Self::bands). `None` is the default.
    pub fn gradient(mut self, colors: impl Into<Option<ScaleGradient>>) -> Self {
        self.gradient = colors.into();
        self
    }
    /// Lets a pointer glide to each new reading in this much time, slowing
    /// down as it arrives. Zero, the default, jumps.
    ///
    /// The first reading shows at once. A reading that changes before the
    /// pointer arrives starts a new glide from where it is, so a steady stream
    /// is smoothed and shown a little late. The gauge asks for frames only
    /// while a pointer moves, also to finish after
    /// [`running_signal`](Self::running_signal) turns false. Under
    /// [`MotionPreference::Reduced`] it jumps. Inspection and
    /// [`readout`](Self::readout) report the reading, not the pointer.
    pub fn glide(mut self, time: Duration) -> Self {
        self.glide = (!time.is_zero()).then_some(time);
        self
    }
    /// Adds a line of text below the scale: the latest reading of the main
    /// series in the middle and the ends of the scale at the sides. Without a
    /// call there is none.
    ///
    /// `format` runs on the UI thread for each paint and each inspection,
    /// queries for semantics included, and must be bounded and free of side
    /// effects. It gets the raw value, also one outside the
    /// scale. A missing or disconnected source shows a dash, and a quiet one a
    /// muted value. The ends are left out where they would touch the value.
    /// The line adds the height of its text to the preferred size. The
    /// accessible value uses the same text.
    ///
    /// The text uses the monospace font, so changing digits do not move it. Give
    /// a value that changes sign a sign on both sides of zero for the same reason.
    ///
    /// ```
    /// use pert_ui::{live::*, parameter::*, prelude::*};
    /// use pert_ui_extras::{Gauge, GaugeStyle};
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let (_output, input) = series_bridge(SeriesConfig::new(Capacity::new(8)?));
    /// let source = ui.series_source(input, Delivery::Polled);
    /// let scale = ParameterSpec::new("Tank", 0., 1., 0.)?;
    /// let colors = ScaleGradient::new([
    ///     (NormalizedValue::MIN, ColorRole::Error),
    ///     (NormalizedValue::MAX, ColorRole::Success),
    /// ])?;
    /// let gauge = Gauge::new(source, scale)
    ///     .style(GaugeStyle::Dial)
    ///     .gradient(colors)
    ///     .glide(Duration::from_millis(200))
    ///     .readout(|value| format!("{:.0} %", value * 100.));
    /// ui.mount_tree(gauge.key("tank"))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn readout(mut self, format: impl Fn(f32) -> String + 'static) -> Self {
        self.readout = Some(Box::new(format));
        self
    }
    /// Replaces the second series, absent by default. Both use the same
    /// scale. Samples retain independent ages and are not time-aligned.
    pub fn secondary(mut self, source: SeriesSource<f32>) -> Self {
        self.needles[1].source = Some(source);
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
/// The stops in the current theme.
fn colors(gradient: &ScaleGradient, p: &Painter) -> Vec<(f32, Color)> {
    let stops = gradient.stops().iter();
    stops
        .map(|&(place, role)| (place.get(), p.color(role)))
        .collect()
}
impl Gauge {
    fn place(&self, reading: Reading) -> Option<(f32, bool)> {
        let Reading::Sample { value, quiet } = reading else {
            return None;
        };
        let value = value.clamp(self.scale.minimum(), self.scale.maximum());
        let place = self.scale.normalize(&value).ok()?;
        Some((place.get(), quiet))
    }
    /// The scale from start to end as `(from, to, role)`: quiet up to the first
    /// band, and each band up to the next.
    fn zones(&self) -> impl Iterator<Item = (f32, f32, ColorRole)> + '_ {
        let ends = self.bands.iter().map(|(start, _)| start.get()).chain([1.]);
        std::iter::once((0., ColorRole::Outline))
            .chain(self.bands.iter().map(|&(start, role)| (start.get(), role)))
            .zip(ends)
            .map(|((from, role), to)| (from, to, role))
    }
    /// Where a hand's pointer is and its color, muted while it is quiet.
    fn pointer(&self, hand: Hand) -> Option<(f32, ColorRole)> {
        let Needle {
            reading, motion, ..
        } = &self.needles[hand as usize];
        let (place, quiet) = self.place(*reading)?;
        let role = match hand {
            _ if quiet => ColorRole::Muted,
            Hand::Main => ColorRole::Primary,
            Hand::Secondary => ColorRole::Secondary,
        };
        Some((motion.map_or(place, |(_, now)| now), role))
    }
    fn glide_pointers(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let targets = [0, 1].map(|index| self.place(self.needles[index].reading));
        for (needle, target) in self.needles.iter_mut().zip(targets) {
            needle.motion = match (self.glide, target) {
                (Some(time), Some((place, _))) => {
                    let mut motion = match needle.motion {
                        Some((motion, _)) => motion,
                        None => Transition::new(place, time)?.easing(Easing::EaseOut),
                    };
                    let now = motion.update(cx, place)?;
                    Some((motion, now))
                }
                _ => None,
            };
        }
        Ok(())
    }
}
/// Whether two optional sources are the same one or both missing.
fn same<S>(a: &Option<S>, b: &Option<S>, same_source: fn(&S, &S) -> bool) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same_source(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}
impl Component for Gauge {
    fn reconcile(&mut self, mut next: Self) -> Option<Invalidation> {
        let kept = [0, 1].map(|index| {
            let [old, new] = [&*self, &next].map(|gauge| &gauge.needles[index].source);
            same(old, new, SeriesSource::same_source)
        });
        let running = same(&self.running, &next.running, ReadSignal::same_source);
        if kept == [true; 2]
            && running
            && self.scale == next.scale
            && self.marks == next.marks
            && self.bands == next.bands
            && self.limit == next.limit
            && self.style == next.style
            && self.gradient == next.gradient
            && self.glide == next.glide
            && self.readout.is_none()
            && next.readout.is_none()
        {
            return None;
        }
        // A needle keeps gliding only where its places still mean the same.
        let glides = self.scale == next.scale && self.glide == next.glide;
        for index in [0, 1].into_iter().filter(|index| kept[*index]) {
            let (old, new) = (&self.needles[index], &mut next.needles[index]);
            new.reading = old.reading;
            new.motion = old.motion.filter(|_| glides);
        }
        if running {
            next.paused = self.paused;
        }
        let resized = self.style != next.style || self.readout.is_some() != next.readout.is_some();
        *self = next;
        Some(if resized {
            Invalidation::Layout
        } else {
            Invalidation::Paint
        })
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let running = self
            .running
            .as_ref()
            .map(|s| cx.read_paint(s))
            .transpose()?
            .unwrap_or(true);
        if running {
            let mut readings = [Reading::Missing; 2];
            for (needle, reading) in self.needles.iter().zip(&mut readings) {
                if let Some(source) = &needle.source {
                    *reading = Reading::read(cx, source, self.limit)?;
                }
            }
            for (needle, reading) in self.needles.iter_mut().zip(readings) {
                needle.reading = reading;
            }
        }
        self.paused = !running;
        self.glide_pointers(cx)
    }
    fn measure(&self, cx: &MeasureContext<'_>, c: Constraints) -> Result<Size, RuntimeError> {
        let w = 3. * cx.metric(MetricRole::ControlWidth);
        let width = c.width().map_or(w, |limit| limit.min(w));
        let line = readout::height(self.readout.is_some(), |text, style| {
            cx.text(text, None, style)
        })?;
        let h = line
            + match self.style {
                GaugeStyle::Linear => cx.metric(MetricRole::ControlHeight),
                GaugeStyle::Dial => width / 2. + cx.metric(MetricRole::MeterThickness),
            };
        Ok(Size::new(width, c.height().unwrap_or(h).min(h))?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        if self.style == GaugeStyle::Dial {
            return self.paint_dial(p);
        }
        let size = self.face(p)?;
        let d = size
            .width()
            .min(size.height() / 3.)
            .min(p.metric(MetricRole::MeterThickness));
        if d <= 0. {
            return Ok(());
        }
        let y = size.height() / 2.;
        let x = |n: f32| d / 2. + (size.width() - d) * n;
        if let Some(gradient) = &self.gradient {
            let ends = [Point::new(x(0.), 0.)?, Point::new(x(1.), 0.)?];
            let track = Rect::new(x(0.), y - d / 4., size.width() - d, d / 2.)?;
            if !track.is_empty() {
                let stops = colors(gradient, p);
                let gradient = Gradient::linear(ends[0], ends[1], stops)?;
                p.with_part(PaintPart::Track, |p| p.fill_rect(track, gradient));
            }
        } else {
            p.with_part(PaintPart::Track, |p| -> Result<(), DrawError> {
                for (from, to, role) in self.zones() {
                    let (left, right) = (x(from), x(to));
                    if right > left {
                        p.fill_rect(
                            Rect::new(left, y - d / 4., right - left, d / 2.)?,
                            p.color(role),
                        );
                    }
                }
                Ok(())
            })?;
        }
        let width = d.min(mark_width(p));
        for mark in &self.marks {
            p.fill_rect(
                Rect::new(x(mark.get()) - width / 2., y - d * 0.4, width, d * 0.8)?,
                p.color(ColorRole::OnSurface),
            );
        }
        for (hand, top) in [(Hand::Main, y - 1.5 * d), (Hand::Secondary, y + 0.5 * d)] {
            if let Some((place, role)) = self.pointer(hand) {
                p.fill_ellipse(Rect::new(x(place) - d / 2., top, d, d)?, p.color(role))?;
            }
        }
        self.paint_readout(p, size.height(), [x(0.), x(1.)])
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties
            .insert("paused".into(), InspectValue::Bool(self.paused));
        let names = [("value", "status"), ("secondary", "secondary_status")];
        for (Needle { reading, .. }, (name, status)) in self.needles.iter().zip(names) {
            d.properties
                .insert(status.into(), InspectValue::Text(reading.status().into()));
            if let Reading::Sample { value, .. } = reading {
                // The decimal it is shown as, without the digits an `f64` adds.
                let value = value.to_string().parse().unwrap_or(f64::from(*value));
                d.properties
                    .insert(name.into(), InspectValue::Number(value));
            }
        }
        let main = self.needles[0].reading;
        let text = match main {
            Reading::Sample { value, .. } => {
                let format = self.readout.as_ref();
                let value = format.map_or_else(|| value.to_string(), |format| format(value));
                format!("{value} ({})", main.status())
            }
            _ => main.status().into(),
        };
        d.semantics = Some(
            Semantics::new(SemanticRole::Readout)
                .name(self.scale.name())
                .value(SemanticValue::Text(text)),
        );
        d
    }
}
