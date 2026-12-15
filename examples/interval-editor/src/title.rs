//! Which interval is open, and when it is played. While it follows playback,
//! it opens what its lane plays next.
use crate::{
    look,
    model::{IntervalId, RowId},
    timebase::BAR,
    timeline::{Shows, Timeline, View},
};
use pert_ui::{Gradient, component::*};
use std::rc::Rc;

/// The open interval and the others of its lane.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub id: IntervalId,
    pub lane: RowId,
    pub label: String,
    /// The lane, the bars and the number of notes.
    pub detail: String,
    pub start: i64,
    pub siblings: Rc<Vec<(IntervalId, i64, i64)>>,
}

pub struct Title {
    opened: ReadSignal<Opened>,
    timeline: Timeline,
    follow: ReadSignal<bool>,
    open: Box<dyn Fn(IntervalId) -> Result<(), RuntimeError>>,
    shown: Option<(Opened, View)>,
    state: String,
    /// The lane, and what the playhead was last seen on in it. Only entering
    /// another interval opens it, so that a choice made by hand stands.
    last: Option<(RowId, Option<IntervalId>)>,
    next: Option<IntervalId>,
}

impl Title {
    pub fn new(
        opened: ReadSignal<Opened>,
        timeline: Timeline,
        follow: ReadSignal<bool>,
        open: impl Fn(IntervalId) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            opened,
            timeline,
            follow,
            open: Box::new(open),
            shown: None,
            state: String::new(),
            last: None,
            next: None,
        }
    }
    /// What to open, when the playhead has entered something else.
    fn entered(&mut self, opened: &Opened, view: View) -> Option<IntervalId> {
        let at = view.position + opened.start as f64;
        let mut siblings = opened.siblings.iter().rev();
        let under = siblings
            .find(|(_, start, end)| (*start as f64..*end as f64).contains(&at))
            .map(|(id, ..)| *id);
        // A lane opened by hand is entered only with its next interval.
        let before = match self.last {
            Some((lane, _)) if lane != opened.lane => Some((opened.lane, under)),
            last => last,
        };
        self.last = Some((opened.lane, under));
        let entered = under.filter(|_| before != Some((opened.lane, under)));
        entered.filter(|id| *id != opened.id)
    }
}

/// When the interval is played, seen from the playhead.
fn state(view: View) -> String {
    if !view.playing {
        return String::new();
    }
    let ahead = -view.position;
    if view.within() {
        "Playing".into()
    } else if ahead > 0.0 {
        match (ahead / BAR as f64).ceil() as i64 {
            1 => "Plays in 1 bar".into(),
            bars => format!("Plays in {bars} bars"),
        }
    } else {
        "Played".into()
    }
}

impl Component for Title {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let opened = cx.read_paint(&self.opened)?;
        let follow = cx.read_paint(&self.follow)?;
        let view = self.timeline.read(cx, Shows::Light)?;
        self.state = state(view);
        if !follow || !view.playing {
            self.last = None;
        } else if !self.timeline.held.any() {
            // A drag in the open notes comes first; this looks again then.
            self.next = self.entered(&opened, view);
            if self.next.is_some() {
                cx.notifier().request();
            }
        }
        self.shown = Some((opened, view));
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(next) = self.next.take() {
            (self.open)(next)?;
        }
        self.timeline.finish(cx)
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(300.0), 28.0)?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let Some((opened, view)) = &self.shown else {
            return Ok(());
        };
        let size = painter.size();
        let accent = look::accent(painter, Some(opened.lane), view.away)?;
        // The lane's color washes in from the left, as a heading for it.
        let wash = Gradient::linear(
            Point::new(0.0, 0.0)?,
            Point::new(280.0, 0.0)?,
            [
                (0.0, accent.with_alpha(0.28)?),
                (1.0, accent.with_alpha(0.0)?),
            ],
        )?;
        let wide = size.width().min(280.0);
        painter.fill_rect(Rect::new(0.0, 0.0, wide, size.height())?, wash);
        let chip = Rect::new(10.0, (size.height() - 10.0) / 2.0, 10.0, 10.0)?;
        let round = Shape::rounded(Length::new(5.0)?);
        if view.playing && view.within() {
            let glow = Shadow::new(Length::new(8.0)?).with_spread(1.0)?;
            painter.shadow_shape(chip, round, glow, accent.with_alpha(0.8 * view.light)?);
        }
        painter.fill_shape(chip, round, accent)?;
        let (ink, muted) = (
            painter.color(ColorRole::OnSurface),
            painter.color(ColorRole::Muted),
        );
        let mut x = 28.0;
        let texts = [
            (opened.label.as_str(), TextStyle::Body, ink),
            (opened.detail.as_str(), TextStyle::Caption, muted),
            (self.state.as_str(), TextStyle::Caption, ink),
        ];
        painter.with_clip(Rect::from_size(size), |painter| {
            for (text, style, color) in texts {
                let text = painter.text(text, None, style)?;
                let y = (size.height() - text.size().height()) / 2.0;
                text.paint(painter, Point::new(x, y)?, color)?;
                x += text.size().width() + 14.0;
            }
            Ok(())
        })
    }
    fn inspect(&self) -> ComponentDetails {
        let shown = self.shown.as_ref();
        let text = shown.map_or_else(String::new, |(opened, _)| {
            format!("{}, {} {}", opened.label, opened.detail, self.state)
        });
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Readout)
                    .name("Open pattern")
                    .description(text.trim_end().to_owned()),
            ),
            ..ComponentDetails::default()
        }
    }
}
