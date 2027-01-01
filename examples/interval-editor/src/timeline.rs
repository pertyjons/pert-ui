//! The time every view shares: the axis, the playhead and playback, and the
//! ruler that shows them.
//!
//! Playback writes nothing per frame. `State` says where it started, and each
//! view works out the same axis and position from the time of the frame.
//!
//! A timeline can be linked to a stretch of another one. It then has its own
//! axis, counted from the start of that stretch, and the other's playhead.
use crate::{
    geometry::GUTTER,
    model::{IntervalId, Snapshot, Target},
};
use pert_ui::{
    AxisMapping, GeometryError, MotionPreference, Orientation, ScrollbarGeometry, ScrollbarMetrics,
    Transition, component::*,
};
use std::{cell::Cell, collections::BTreeSet, rc::Rc, time::Duration};

/// Where the playhead stays while the content scrolls below it, as a part of
/// the view's width.
const LEAD: f64 = 0.35;
/// How fast the view catches up with a playhead elsewhere, in seconds.
const GLIDE: f64 = 0.12;
/// Duration of the playback light fading in or out.
const FADE: Duration = Duration::from_millis(350);
/// How near the end of the view the playhead takes it along again after it
/// was scrolled by hand, as a part of the width.
const NEAR_END: f64 = 0.9;
/// The space after a fitted stretch, in pixels.
const FITTED: f64 = 8.0;

/// A vertical line, with a label on the ruler when it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub tick: i64,
    pub strong: bool,
    pub label: Option<String>,
}

/// The axis and the playhead at the moment playback began, or for good.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub axis: AxisMapping,
    pub position: f64,
    run: Option<Run>,
    light: Transition,
    /// The linked stretch fills the width, whatever that is.
    pub fitted: bool,
    /// Identifies a new playback or seek, even if it happens in the same frame.
    seek: u64,
}

/// Applied once in the event phase when following starts, stops or changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Anchor {
    run: Option<Run>,
    seek: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    since: Duration,
    /// Ticks per second.
    rate: f64,
    /// Whether the axis follows the playhead.
    follow: bool,
}

impl State {
    pub fn new(axis: AxisMapping) -> Result<Self, GeometryError> {
        Ok(Self {
            axis,
            position: 0.0,
            run: None,
            light: Transition::new(0., FADE)?,
            fitted: false,
            seek: 0,
        })
    }
    /// A linked stretch opened as a whole.
    pub fn fitted(axis: AxisMapping) -> Result<Self, GeometryError> {
        Ok(Self {
            fitted: true,
            ..Self::new(axis)?
        })
    }
    /// For another stretch: from its start, at the scale chosen by hand.
    pub fn restart(&mut self) {
        let scale = self.axis.pixels_per_unit();
        // The scale is a valid one already.
        self.axis = AxisMapping::new(0.0, scale).unwrap_or(self.axis);
        self.run = None;
    }
}

/// What one frame shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub axis: AxisMapping,
    pub position: f64,
    pub playing: bool,
    /// Playback has reached the end of the content, and the view is there.
    ended: bool,
    /// How much of playback's light shows, from 0 to 1.
    pub light: f32,
    /// How far the views scroll, in ticks.
    pub extent: f64,
    /// Whether the light is still on its way.
    fading: bool,
    /// How far an interval's light reaches behind the playhead, in ticks.
    afterglow: f64,
    /// The length of a linked stretch.
    pub length: Option<i64>,
    /// How much playback elsewhere takes the color from this view.
    pub away: f32,
    /// The viewport needs a new playback anchor in the event phase.
    anchor: Option<Anchor>,
}

impl View {
    /// Whether the playhead is in this view's stretch of time at all. When it
    /// is not, showing it at an edge would be a wrong position.
    pub fn within(&self) -> bool {
        self.length
            .is_none_or(|length| (0.0..length as f64).contains(&self.position))
    }
    /// How far into its onset something is, from 0 to 1, and how much of that
    /// shows, which also goes out with the light when playback pauses.
    pub fn struck(&self, start: i64) -> Option<(f32, f32)> {
        let part = (self.position - start as f64) / self.afterglow.max(1.0);
        (self.light > 0.0 && self.within() && (0.0..1.0).contains(&part))
            .then_some((part as f32, self.light * (1.0 - part as f32)))
    }
    /// How lit a range is: fully under the playhead, and dimming after it.
    pub fn lit(&self, start: i64, end: i64) -> f32 {
        if self.length.is_some_and(|length| start >= length) {
            return 0.0;
        }
        let end = end.min(self.length.unwrap_or(end));
        let (start, past) = (start as f64, self.position - end as f64);
        if self.light == 0.0 || self.position < start {
            0.0
        } else if past < 0.0 {
            self.light
        } else {
            let left = (-past / self.afterglow.max(1.0)).exp() as f32;
            // The last of it is not worth drawing.
            if left < 0.02 { 0.0 } else { self.light * left }
        }
    }
}

/// What a view draws, which decides whether a fade alone is worth a frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shows {
    Position,
    Light,
}

/// Counts the drags in views that share a timeline.
#[derive(Clone, Debug, Default)]
pub struct Held(Rc<Cell<u32>>);

/// One of them. Dropping it ends it, so no way out of a drag can miss that.
#[derive(Debug)]
pub struct Hold(Held);

impl Held {
    pub fn hold(&self) -> Hold {
        self.0.set(self.0.get() + 1);
        Hold(self.clone())
    }
    pub fn any(&self) -> bool {
        self.0.get() > 0
    }
}
impl Drop for Hold {
    fn drop(&mut self) {
        let count = &self.0.0;
        count.set(count.get().saturating_sub(1));
    }
}

/// The stretch of another timeline that a linked one shows.
#[derive(Clone)]
pub struct Link {
    pub clock: Rc<Timeline>,
    /// Its start and end there.
    pub range: Signal<(i64, i64)>,
}

/// Shared by every view through clones.
#[derive(Clone)]
pub struct Timeline {
    pub state: Signal<State>,
    /// Whether playback runs, for a control that shows it.
    pub playing: Signal<bool>,
    /// The end of the last interval, where playback stops.
    pub content: Signal<i64>,
    /// How far the views scroll past the content.
    pub margin: i64,
    /// Every other stretch of this many ticks is drawn a little lighter.
    pub group: i64,
    /// How fast an interval dims after the playhead has left it, in ticks,
    /// so that a new tempo does not light it again.
    pub afterglow: f64,
    /// Positions run from zero to this tick.
    pub end: i64,
    /// The smallest and largest scale, in pixels per tick.
    pub scale: (f64, f64),
    /// The application's lines for an axis and a width in pixels.
    pub marks: fn(AxisMapping, f64) -> Vec<Mark>,
    /// The pixels right of the gutter, equal in all views.
    pub width: Signal<f64>,
    pub link: Option<Link>,
    /// The drags going on in its views, which opening something else would
    /// end.
    pub held: Held,
}

impl Timeline {
    /// How far the views scroll, in ticks.
    fn extent(&self) -> Result<f64, RuntimeError> {
        Ok((self.content.get()? + self.margin).min(self.end) as f64)
    }
    /// Keeps the content in view, where its start wins.
    fn limited(&self, axis: AxisMapping) -> Result<AxisMapping, RuntimeError> {
        let shown = self.width.get()? / axis.pixels_per_unit();
        let last = (self.extent()? - shown).max(0.0);
        let start = axis.start().clamp(0.0, last);
        Ok(AxisMapping::new(start, axis.pixels_per_unit())?)
    }

    /// Both views use their own scale and anchor against the same clock.
    fn track(
        &self,
        axis: AxisMapping,
        from: f64,
        position: f64,
        run: &Run,
        elapsed: f64,
    ) -> Result<(AxisMapping, bool, bool), RuntimeError> {
        let mut arrived = true;
        let axis = if run.follow {
            let lead = self.width.get()? * LEAD;
            let reach = lead / axis.pixels_per_unit();
            let target = position - reach;
            let start = if (0.0..=lead).contains(&axis.pixel(from)) {
                // The playhead moves to its place, and then the content does.
                target.max(axis.start())
            } else {
                let distance = (axis.start() - (from - reach)) * (-elapsed / GLIDE).exp();
                arrived = (distance * axis.pixels_per_unit()).abs() < 0.5;
                target + distance
            };
            AxisMapping::new(start, axis.pixels_per_unit())?
        } else {
            axis
        };
        let axis = self.limited(axis)?;
        // Scrolled by hand, the view waits where it was put until the
        // playhead gets to its end. One that was beyond it never does.
        let width = self.width.get()?;
        let end = match axis.pixel(from) {
            before if before < NEAR_END * width => NEAR_END * width,
            _ => width,
        };
        let reached = axis.pixel(from) <= width && axis.pixel(position) >= end;
        Ok((
            axis,
            arrived,
            !run.follow && reached && width > 0.0 && !self.held.any(),
        ))
    }

    /// The view of a linked stretch: its own axis under the other playhead.
    fn linked(&self, link: &Link, now: Duration) -> Result<View, RuntimeError> {
        let clock = link.clock.view(now)?;
        let (start, end) = link.range.get()?;
        let length = end - start;
        let state = self.state.get()?;
        let width = self.width.get()?;
        let axis = if state.fitted {
            // All of it is in view, also where zooming by hand would stop.
            let scale = (width - FITTED) / length as f64;
            let scale = if scale > 0.0 { scale } else { self.scale.0 };
            let scale = scale.min(self.scale.1);
            AxisMapping::new(0.0, scale)?
        } else {
            state.axis
        };
        let axis = self.limited(axis)?;
        let position = clock.position - start as f64;
        // Near either end the color comes and goes with the playhead.
        let outside = (-position).max(position - length as f64);
        let away = (outside / self.afterglow.max(1.0)).clamp(0.0, 1.0) as f32;
        let view = View {
            axis,
            position,
            extent: self.extent()?,
            length: Some(length),
            away: away * clock.light,
            afterglow: self.afterglow,
            ..clock
        };
        let source = link.clock.state.get()?;
        let active = clock.playing && view.within();
        let mut reset = active != state.run.is_some();
        let mut follow = true;
        let mut axis = axis;
        if let Some(run) = &state.run {
            let elapsed = now.saturating_sub(run.since).as_secs_f64();
            // On a seek, finish the previous motion before starting the glide
            // to the new playhead. Outside the stretch the last frame stays put.
            let seek = source.seek != state.seek;
            let at = if seek {
                state.position + run.rate * elapsed
            } else {
                position
            };
            let (tracked, _, resume) = self.track(
                axis,
                state.position,
                at.clamp(0.0, length as f64),
                run,
                elapsed,
            )?;
            if !state.fitted {
                axis = tracked;
            }
            reset |= seek || resume || source.run.is_some_and(|clock| clock.rate != run.rate);
            follow = run.follow || seek || resume;
        }
        let anchor = reset.then(|| Anchor {
            seek: source.seek,
            run: source.run.filter(|_| active).map(|clock| Run {
                since: now,
                rate: clock.rate,
                follow,
            }),
        });
        Ok(View {
            axis,
            anchor,
            ..view
        })
    }

    /// The axis and the playhead at a time.
    pub fn view(&self, now: Duration) -> Result<View, RuntimeError> {
        if let Some(link) = &self.link {
            return self.linked(link, now);
        }
        let State {
            axis,
            position: from,
            run,
            light: fade,
            seek,
            ..
        } = self.state.get()?;
        let (light, extent) = (fade.value_at(now), self.extent()?);
        let (fading, afterglow) = (fade.is_active(now), self.afterglow);
        let Some(run) = run else {
            return Ok(View {
                axis: self.limited(axis)?,
                position: from,
                playing: false,
                ended: false,
                light,
                extent,
                fading,
                afterglow,
                length: None,
                away: 0.0,
                anchor: None,
            });
        };
        let elapsed = now.saturating_sub(run.since).as_secs_f64();
        let stop = (self.content.get()? as f64).max(from);
        let position = (from + run.rate * elapsed).min(stop);
        let (axis, arrived, turn) = self.track(axis, from, position, &run, elapsed)?;
        Ok(View {
            axis,
            position,
            playing: true,
            ended: position >= stop && arrived,
            light,
            extent,
            fading,
            afterglow,
            length: None,
            away: 0.0,
            anchor: turn.then_some(Anchor {
                seek,
                run: Some(Run {
                    since: now,
                    follow: true,
                    ..run
                }),
            }),
        })
    }

    /// Reads the view of this frame in an update, and asks for the next
    /// frame while playing or while its light fades. Changes to the playback
    /// anchor request a notification, which the component answers with
    /// [`Timeline::finish`]: that writes signals, which an update must not.
    /// Any view may be the only one shown.
    pub fn read(&self, cx: &mut UpdateContext, shows: Shows) -> Result<View, RuntimeError> {
        cx.read_paint(&self.state.read_only())?;
        cx.read_paint(&self.content.read_only())?;
        cx.read_paint(&self.width.read_only())?;
        if let Some(Link { clock, range }) = &self.link {
            cx.read_paint(&range.read_only())?;
            cx.read_paint(&clock.state.read_only())?;
            cx.read_paint(&clock.content.read_only())?;
            cx.read_paint(&clock.width.read_only())?;
        }
        let view = self.view(cx.now())?;
        let finish_fade =
            shows == Shows::Light && cx.motion() == MotionPreference::Reduced && view.fading;
        if view.ended || view.anchor.is_some() || finish_fade {
            cx.notifier().request();
        }
        if !view.ended && (view.playing || (view.fading && shows == Shows::Light && !finish_fade)) {
            cx.animate()?;
        }
        Ok(view)
    }

    /// Settles shared light, end of playback and following in the event
    /// phase. Every view can request this, but only the clock writes light.
    pub fn finish(&self, cx: &EventContext) -> Result<(), RuntimeError> {
        let now = cx.now();
        let view = self.view(now)?;
        if view.anchor.is_some() {
            self.change(now, |_| Ok(()))?;
        }
        if let Some(link) = &self.link {
            return link.clock.finish(cx);
        }
        if view.fading && cx.ui_settings().motion()? == MotionPreference::Reduced {
            // Complete the segment for all readers. Switching back to full
            // motion cannot revive a fade partway through.
            let light = Transition::new(if view.playing { 1. } else { 0. }, FADE)?;
            self.state.update(|state| state.light = light)?;
        }
        if view.ended {
            self.pause(now)?;
        }
        Ok(())
    }

    /// Changes the state from what is shown now, so that playback goes on
    /// from there.
    fn change(
        &self,
        now: Duration,
        change: impl FnOnce(&mut State) -> Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        let view = self.view(now)?;
        let mut state = self.state.get()?;
        // Input can arrive before the first notification of a new run.
        // Apply its anchor first so manual scrolling wins in that frame.
        if let Some(anchor) = view.anchor {
            state.run = anchor.run;
            state.seek = anchor.seek;
        }
        state.axis = view.axis;
        state.position = view.position;
        if let Some(run) = &mut state.run {
            run.since = now;
        }
        change(&mut state)?;
        state.axis = self.limited(state.axis)?;
        let playing = state.run.is_some();
        self.state.set(state)?;
        if self.link.is_none() {
            self.playing.set(playing)?;
        }
        Ok(())
    }

    /// Adopts the width of the views. Following goes on from what is shown.
    fn set_width(&self, now: Duration, width: f64) -> Result<(), RuntimeError> {
        self.change(now, |_| self.width.set(width))
    }
    /// Brings the playhead into view at once.
    fn reveal(&self, state: &mut State) -> Result<(), RuntimeError> {
        let width = self.width.get()?;
        if !(0.0..=width).contains(&state.axis.pixel(state.position)) {
            let scale = state.axis.pixels_per_unit();
            state.axis = AxisMapping::new(state.position - width * LEAD / scale, scale)?;
        }
        Ok(())
    }

    /// Zooms around a pixel right of the gutter. At either end of the
    /// content the anchor gives way.
    pub fn zoom(&self, now: Duration, factor: f64, anchor: f64) -> Result<(), RuntimeError> {
        self.change(now, |state| {
            let scale = state.axis.pixels_per_unit() * factor;
            let scale = scale.clamp(self.scale.0, self.scale.1);
            state.axis = state.axis.zoomed_at(scale, anchor)?;
            state.fitted = false;
            Ok(())
        })
    }
    /// Starts the view at a position. Playback goes on without moving it.
    pub fn scroll_to(&self, now: Duration, start: f64) -> Result<(), RuntimeError> {
        self.change(now, |state| {
            state.axis = AxisMapping::new(start, state.axis.pixels_per_unit())?;
            state.fitted = false;
            if let Some(run) = &mut state.run {
                run.follow = false;
            }
            Ok(())
        })
    }
    /// Shows a linked stretch as a whole again.
    pub fn fit(&self, now: Duration) -> Result<(), RuntimeError> {
        self.change(now, |state| {
            state.fitted = true;
            if let Some(run) = &mut state.run {
                run.follow = true;
            }
            Ok(())
        })
    }
    /// Shows the content `pixels` further along.
    pub fn pan(&self, now: Duration, pixels: f64) -> Result<(), RuntimeError> {
        let axis = self.view(now)?.axis;
        self.scroll_to(now, axis.value(pixels))
    }
    /// Stops following at the axis a drag was begun against, so that the
    /// content rests under it. A fitted view already rests.
    pub fn hold(&self, now: Duration, axis: AxisMapping) -> Result<(), RuntimeError> {
        if self.state.get()?.fitted {
            return Ok(());
        }
        self.scroll_to(now, axis.start())
    }

    /// Plays from the playhead, or from the start when it is at the end.
    pub fn play(&self, now: Duration, rate: f64) -> Result<(), RuntimeError> {
        let content = self.content.get()? as f64;
        self.change(now, |state| {
            if state.position >= content {
                state.position = 0.0;
            }
            state.seek = state.seek.wrapping_add(1);
            state.light.set_target(now, 1.0)?;
            state.run = Some(Run {
                since: now,
                rate,
                follow: true,
            });
            Ok(())
        })
    }
    pub fn pause(&self, now: Duration) -> Result<(), RuntimeError> {
        self.change(now, |state| {
            state.light.set_target(now, 0.0)?;
            match state.run.take() {
                // It may still be on its way to a distant playhead.
                Some(run) if run.follow => self.reveal(state),
                _ => Ok(()),
            }
        })
    }
    /// Plays on at another rate, from where the playhead is.
    pub fn set_rate(&self, now: Duration, rate: f64) -> Result<(), RuntimeError> {
        self.change(now, |state| {
            if let Some(run) = &mut state.run {
                run.rate = rate;
            }
            Ok(())
        })
    }
    /// Moves the playhead and brings it into view. Playback follows it again.
    pub fn locate(&self, now: Duration, position: f64) -> Result<(), RuntimeError> {
        if let Some(Link { clock, range }) = &self.link {
            let (start, end) = range.get()?;
            let position = position.clamp(0.0, (end - start - 1) as f64);
            return clock.locate(now, start as f64 + position);
        }
        self.change(now, |state| {
            state.seek = state.seek.wrapping_add(1);
            state.position = position.clamp(0.0, self.end as f64);
            if let Some(run) = &mut state.run {
                run.follow = true;
                return Ok(());
            }
            self.reveal(state)
        })
    }

    /// The bar for the time axis at the lower edge of an area.
    pub fn scrollbar(
        View { axis, extent, .. }: View,
        extents: ScrollbarMetrics,
        area: Rect,
    ) -> Result<Option<ScrollbarGeometry>, GeometryError> {
        let total = extent * axis.pixels_per_unit();
        let offset = axis.start() * axis.pixels_per_unit();
        ScrollbarGeometry::new(
            extents,
            area,
            Orientation::Horizontal,
            total,
            offset,
            extents.lane(),
        )
    }

    /// Handles the wheel and pinch input that moves along the axis: a pinch
    /// or a wheel with the primary modifier zooms at the pointer, a mostly
    /// horizontal wheel or a wheel with Shift pans. Returns whether it was
    /// one of them.
    pub fn navigate(
        &self,
        cx: &EventContext,
        kind: PointerKind,
        x: f32,
    ) -> Result<bool, RuntimeError> {
        let now = cx.now();
        let anchor = f64::from((x - GUTTER).max(0.0));
        match kind {
            PointerKind::Pinch(factor) => self.zoom(now, f64::from(factor.get()), anchor)?,
            PointerKind::Scroll(delta) if cx.modifiers().primary() => {
                self.zoom(now, (-f64::from(delta.y()) / 200.0).exp2(), anchor)?;
            }
            PointerKind::Scroll(delta) if delta.x().abs() > delta.y().abs() => {
                self.pan(now, f64::from(delta.x()))?;
            }
            PointerKind::Scroll(delta) if cx.modifiers().shift => {
                self.pan(now, f64::from(delta.y()))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// Rows and positions are projected from the same snapshot as the grid.
/// Recompute on snapshot or selection changes, never per playback frame.
#[derive(PartialEq)]
struct Summary {
    target: Target,
    revision: u64,
    rows: usize,
    spans: Vec<(usize, i64, i64, bool)>,
}

const MAP_HEIGHT: f32 = 26.;

#[derive(Clone, Copy)]
struct Overview {
    axis: AxisMapping,
    start: f64,
    span: f64,
}

impl Overview {
    fn new(view: View, width: f64) -> Result<Option<Self>, GeometryError> {
        if width <= 0. || view.extent <= 0. {
            return Ok(None);
        }
        let axis = AxisMapping::new(0., width / view.extent)?;
        let span = (width / view.axis.pixels_per_unit()).min(view.extent);
        Ok(Some(Self {
            axis,
            start: view.axis.start(),
            span,
        }))
    }
    fn paint(
        self,
        p: &mut Painter,
        area: Rect,
        summary: &Summary,
        view: View,
    ) -> Result<(), DrawError> {
        let background = p.color(ColorRole::SurfaceContainer);
        let ink = p.color(ColorRole::Muted);
        let accent = p.color(ColorRole::Primary);
        let map = Rect::new(GUTTER, 0., area.width(), MAP_HEIGHT)?;
        p.fill_rect(map, background);
        let x = |t: f64| GUTTER + self.axis.pixel(t) as f32;
        let h = (MAP_HEIGHT - 6.) / summary.rows.max(1) as f32;
        p.with_clip(map, |p| {
            for &(row, start, end, selected) in &summary.spans {
                let left = x(start as f64);
                p.fill_rect(
                    Rect::new(
                        left,
                        3. + row as f32 * h,
                        (x(end as f64) - left).max(1.),
                        (h - 0.5).max(1.),
                    )?,
                    if selected { accent } else { ink },
                );
            }
            let window = Rect::new(
                x(self.start),
                0.,
                (self.axis.pixel(self.span) as f32).max(1.),
                MAP_HEIGHT,
            )?;
            p.draw_shape(
                window,
                Shape::RECTANGLE,
                ShapeStyle::fill(accent.scale_alpha(0.14)?).with_border(Length::from(1), accent),
            )?;
            if view.within() {
                p.fill_rect(
                    Rect::new(x(view.position), 0., 1., MAP_HEIGHT)?,
                    p.color(ColorRole::Error),
                );
            }
            Ok::<(), DrawError>(())
        })?;
        let title = p.text("Overview", None, TextStyle::Micro)?;
        title.paint(
            p,
            Point::new(5., (MAP_HEIGHT - title.size().height()) / 2.)?,
            ink,
        )?;
        Ok(())
    }
}

/// What a press on the ruler does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Locate,
    Overview {
        grab: f64,
        before: AxisMapping,
        fitted: bool,
        follow: Option<bool>,
        seek: u64,
    },
    Pan {
        last: f32,
    },
}

/// The overview pans, the labelled scale seeks, and layout reports the
/// shared width of the timeline views.
pub struct Ruler {
    summary: ReadSignal<Rc<Summary>>,
    shown: Option<Rc<Summary>>,
    timeline: Timeline,
    view: Option<View>,
    drag: Option<Drag>,
    hold: Option<Hold>,
    notifier: Option<Notifier>,
    restore_error: Option<RuntimeError>,
    /// The width of the last layout, for the next notification.
    width: Cell<f64>,
}

impl Ruler {
    const HEIGHT: f32 = 24.0 + MAP_HEIGHT;

    pub fn new(
        timeline: Timeline,
        source: &Signal<Snapshot>,
        selected: &Signal<BTreeSet<IntervalId>>,
    ) -> Result<Self, RuntimeError> {
        let summary = ReadSignal::combine((source, selected), |(doc, selection)| {
            let sheet = &doc.sheet;
            let spans = sheet
                .intervals
                .iter()
                .filter_map(|i| {
                    Some((
                        sheet.row_index(i.row)?,
                        i.start,
                        i.end,
                        selection.contains(&i.id),
                    ))
                })
                .collect();
            Rc::new(Summary {
                target: doc.target,
                revision: doc.revision,
                rows: sheet.rows.len(),
                spans,
            })
        })?;
        Ok(Self {
            summary,
            shown: None,
            timeline,
            view: None,
            drag: None,
            hold: None,
            notifier: None,
            restore_error: None,
            width: Cell::new(0.0),
        })
    }
    fn restore_navigation(&mut self, cx: &EventContext) -> Result<(), RuntimeError> {
        let prior = self.drag;
        self.input_reset();
        cx.invalidate(Invalidation::Paint);
        if let Some(Drag::Overview {
            before,
            fitted,
            follow,
            seek,
            ..
        }) = prior
        {
            // Restore navigation, never rewind the clock or restart playback.
            self.timeline.change(cx.now(), |state| {
                state.axis = before;
                state.fitted = fitted;
                if state.seek == seek
                    && let (Some(run), Some(follow)) = (&mut state.run, follow)
                {
                    run.follow = follow;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
    /// Grabs the part of the overview the views show, or brings it under the
    /// pointer first.
    fn press_overview(
        &mut self,
        cx: &mut EventContext,
        at: Point,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(view) = self.view else {
            return Ok(InputOutcome::Ignored);
        };
        let Some(map) = Overview::new(view, self.width.get())? else {
            return Ok(InputOutcome::Ignored);
        };
        if map.span >= view.extent {
            return Ok(InputOutcome::Handled);
        }
        let tick = map.axis.value(f64::from(at.x() - GUTTER));
        let inside = (map.start..=map.start + map.span).contains(&tick);
        let grab = if inside {
            tick - map.start
        } else {
            map.span / 2.
        };
        let state = self.timeline.state.get()?;
        let anchor = view.anchor.unwrap_or(Anchor {
            run: state.run,
            seek: state.seek,
        });
        cx.request_focus();
        cx.capture_pointer()?;
        let hold = self.timeline.held.hold();
        let result = if inside {
            self.timeline.hold(cx.now(), view.axis)
        } else {
            self.timeline.scroll_to(cx.now(), tick - grab)
        };
        if let Err(error) = result {
            cx.release_pointer();
            return Err(error);
        }
        self.drag = Some(Drag::Overview {
            grab,
            before: view.axis,
            fitted: state.fitted,
            follow: anchor.run.map(|run| run.follow),
            seek: anchor.seek,
        });
        self.hold = Some(hold);
        Ok(InputOutcome::Handled)
    }
    fn locate(&self, cx: &EventContext, x: f32) -> Result<(), RuntimeError> {
        // Against the marks that are shown.
        let Some(View { axis, .. }) = self.view else {
            return Ok(());
        };
        let position = axis.value(f64::from(x - GUTTER)).round();
        self.timeline.locate(cx.now(), position)
    }
}

impl Component for Ruler {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let next = cx.read_paint(&self.summary)?;
        if matches!(self.drag, Some(Drag::Overview { .. }))
            && self
                .shown
                .as_ref()
                .is_some_and(|s| s.target != next.target || s.revision != next.revision)
        {
            self.input_reset();
            cx.cancel_input();
        }
        self.shown = Some(next);
        self.notifier.get_or_insert_with(|| cx.notifier());
        self.view = Some(self.timeline.read(cx, Shows::Position)?);
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(error) = self.restore_error.take() {
            return Err(error);
        }
        if self.width.get() != self.timeline.width.get()? {
            self.timeline.set_width(cx.now(), self.width.get())?;
        }
        self.timeline.finish(cx)
    }
    fn focusable(&self) -> bool {
        // For Escape during a drag.
        true
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(600.0), Self::HEIGHT)?)
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        // Every view scrolls by this width, so it must not change between
        // them: layout only asks, and the notification writes it.
        let width = f64::from((size.width() - GUTTER).max(0.0));
        if self.width.replace(width) != width
            && let Some(notifier) = &self.notifier
        {
            notifier.request();
        }
        Ok(())
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        matches!(self.drag, Some(Drag::Pan { .. } | Drag::Overview { .. }))
            .then_some(CursorIcon::Grabbing)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(at) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        match (event.kind(), self.drag) {
            (PointerKind::Press(PointerButton::Primary), None)
                if at.x() >= GUTTER && at.y() < MAP_HEIGHT =>
            {
                return self.press_overview(cx, at);
            }
            (PointerKind::Move, Some(Drag::Overview { grab, .. })) if !event.is_refresh() => {
                if let Some(view) = self.view
                    && let Some(map) = Overview::new(view, self.width.get())?
                {
                    let tick = map.axis.value(f64::from(at.x() - GUTTER));
                    self.timeline.scroll_to(cx.now(), tick - grab)?;
                }
            }
            (PointerKind::Press(PointerButton::Primary), None) if at.x() >= GUTTER => {
                cx.request_focus();
                cx.capture_pointer()?;
                self.drag = Some(Drag::Locate);
                self.hold = Some(self.timeline.held.hold());
                self.locate(cx, at.x())?;
            }
            (PointerKind::Press(PointerButton::Middle), None) => {
                cx.request_focus();
                cx.capture_pointer()?;
                self.drag = Some(Drag::Pan { last: at.x() });
                self.hold = Some(self.timeline.held.hold());
            }
            // Repeated after a layout, so not for a refresh.
            (PointerKind::Move, Some(Drag::Locate)) if !event.is_refresh() => {
                self.locate(cx, at.x())?;
            }
            (PointerKind::Move, Some(Drag::Pan { last })) if at.x() != last => {
                self.drag = Some(Drag::Pan { last: at.x() });
                self.timeline.pan(cx.now(), f64::from(last - at.x()))?;
            }
            (
                PointerKind::Release(PointerButton::Primary),
                Some(Drag::Locate | Drag::Overview { .. }),
            )
            | (PointerKind::Release(PointerButton::Middle), Some(Drag::Pan { .. })) => {
                self.input_reset();
                cx.release_pointer();
            }
            (_, Some(_)) => {}
            (kind, None) => {
                if !self.timeline.navigate(cx, kind, at.x())? {
                    return Ok(InputOutcome::Ignored);
                }
            }
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.code != KeyCode::Escape
            || event.transition != KeyTransition::Pressed
            || self.drag.is_none()
        {
            return Ok(InputOutcome::Ignored);
        }
        self.restore_navigation(cx)?;
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        if let Err(error) = self.restore_navigation(cx) {
            self.restore_error.get_or_insert(error);
            if let Some(notifier) = &self.notifier {
                notifier.request();
            }
        }
    }
    fn input_reset(&mut self) {
        (self.drag, self.hold) = (None, None);
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let Some(view) = self.view else {
            return Ok(());
        };
        let View { axis, position, .. } = view;
        let (width, height) = (painter.size().width(), painter.size().height());
        let area = Rect::new(GUTTER, 0.0, (width - GUTTER).max(0.0), height)?;
        let ink = painter.color(ColorRole::Muted);
        if let Some(summary) = &self.shown
            && let Some(map) = Overview::new(view, f64::from(area.width()))?
        {
            map.paint(painter, area, summary, view)?;
        }
        painter.with_clip(area, |painter| {
            if let Some(summary) = &self.shown {
                for &(_, start, end, selected) in &summary.spans {
                    if !selected {
                        continue;
                    }
                    let left = axis.pixel(start as f64).max(0.);
                    let right = axis.pixel(end as f64).min(f64::from(area.width()));
                    if right > left {
                        painter.fill_rect(
                            Rect::new(
                                GUTTER + left as f32,
                                height - 3.,
                                (right - left) as f32,
                                3.,
                            )?,
                            painter.color(ColorRole::Primary),
                        );
                    }
                }
            }
            for mark in (self.timeline.marks)(axis, f64::from(area.width())) {
                let x = GUTTER + axis.pixel(mark.tick as f64) as f32;
                let Some(label) = &mark.label else {
                    let h = if mark.strong { 6. } else { 3. };
                    painter.fill_rect(Rect::new(x, height - h, 1., h)?, ink);
                    continue;
                };
                painter.fill_rect(Rect::new(x, height - 8.0, 1.0, 8.0)?, ink);
                let text = painter.text(label, None, TextStyle::Caption)?;
                text.paint(painter, Point::new(x + 4.0, MAP_HEIGHT + 3.0)?, ink)?;
            }
            Ok::<(), DrawError>(())
        })?;
        // The head may reach over the gutter at the very start.
        let x = axis.pixel(position);
        if view.within() && (0.0..=f64::from(area.width())).contains(&x) {
            let x = GUTTER + x as f32;
            painter.fill_triangle(
                [
                    Point::new(x - 6.0, height - 9.0)?,
                    Point::new(x + 6.0, height - 9.0)?,
                    Point::new(x, height)?,
                ],
                painter.color(ColorRole::Error),
            )?;
        }
        if painter.focus_within() {
            let bounds = Rect::from_size(painter.size());
            painter.focus_ring(bounds, Shape::RECTANGLE)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Group)
                    .name("Ruler")
                    .description("Pan in the overview above the scale. Drag on the scale to seek."),
            ),
            ..ComponentDetails::default()
        }
    }
}

/// The playhead's position in the application's own words, live.
pub struct PositionReadout {
    timeline: Timeline,
    format: fn(i64) -> String,
    text: String,
}

impl PositionReadout {
    pub fn new(timeline: Timeline, format: fn(i64) -> String) -> Self {
        Self {
            timeline,
            format,
            text: String::new(),
        }
    }
}

impl Component for PositionReadout {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // The last tick passed: the exact one, not the nearest.
        let position = self.timeline.read(cx, Shows::Position)?.position.floor() as i64;
        self.text = (self.format)(position);
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.timeline.finish(cx)
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([96, 20]))
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let text = painter.text(&self.text, None, TextStyle::MonospaceCaption)?;
        let at = Point::new(4.0, (size.height() - text.size().height()) / 2.0)?;
        text.paint(painter, at, painter.color(ColorRole::OnSurface))
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Readout)
                    .name("Position")
                    .description(self.text.clone()),
            ),
            ..ComponentDetails::default()
        }
    }
}
