//! How strongly each note is played, as stems under the notes. Dragging one
//! changes it, or the whole selection by the same amount.
use crate::{
    geometry::GUTTER,
    look,
    model::{Interval, IntervalId, LEVEL_MAX, Snapshot},
    timeline::{Hold, Shows, Timeline, View},
};
use pert_ui::{Gradient, Permission, component::*};
use std::{cell::Cell, collections::BTreeSet, time::Duration};

type Selection = BTreeSet<IntervalId>;
/// Receives a finished drag once, with the snapshot it was made against.
type Finished = dyn Fn(&Snapshot, Vec<(IntervalId, u8)>) -> Result<(), RuntimeError>;

const HEIGHT: f32 = 56.0;
/// The space above the strongest and below the weakest.
const INSET: f32 = 7.0;
/// How far beside a stem a press still takes it.
const NEAR: f32 = 7.0;

#[derive(Debug)]
struct Drag {
    /// The document it was begun on.
    revision: u64,
    _hold: Hold,
    from: f32,
    /// What changes, as it was at the press.
    members: Vec<(IntervalId, u8)>,
    by: i64,
}

pub struct Levels {
    source: ReadSignal<Snapshot>,
    selection: Signal<Selection>,
    timeline: Timeline,
    permission: Permission,
    editable: bool,
    finished: Box<Finished>,
    shown: Snapshot,
    selected: Selection,
    view: View,
    drag: Option<Drag>,
    height: Cell<f32>,
}

fn height_of(level: u8, height: f32) -> f32 {
    let room = height - 2.0 * INSET;
    height - INSET - room * f32::from(level) / f32::from(LEVEL_MAX)
}

impl Levels {
    pub fn new(
        source: ReadSignal<Snapshot>,
        selection: Signal<Selection>,
        timeline: Timeline,
        permission: impl Into<Permission>,
        finished: impl Fn(&Snapshot, Vec<(IntervalId, u8)>) -> Result<(), RuntimeError> + 'static,
    ) -> Result<Self, RuntimeError> {
        Ok(Self {
            shown: source.get()?,
            source,
            selection,
            view: timeline.view(Duration::ZERO)?,
            timeline,
            editable: false,
            permission: permission.into(),
            finished: Box::new(finished),
            selected: Selection::new(),
            drag: None,
            height: Cell::new(HEIGHT),
        })
    }
    fn x(&self, note: &Interval) -> f32 {
        // Notes far outside the view stay outside as `f32`.
        let x = self.view.axis.pixel(note.start as f64);
        GUTTER + x.clamp(-1e6, 1e6) as f32
    }
    /// A note's level with a drag in progress.
    fn presented(&self, note: &Interval) -> u8 {
        let drag = self.drag.iter();
        let mut changes = drag.flat_map(|drag| drag.members.iter().map(|member| (member, drag.by)));
        changes
            .find(|((id, _), _)| *id == note.id)
            .map_or(note.level, |((_, from), by)| moved(*from, by))
    }
    /// The nearest stem; of several on one place a selected one, and then the
    /// one whose head is nearest.
    fn note_at(&self, at: Point) -> Option<&Interval> {
        let height = self.height.get();
        self.shown
            .sheet
            .intervals
            .iter()
            .filter(|_| at.x() >= GUTTER)
            .map(|note| {
                let beside = (self.x(note) - at.x()).abs();
                let off = (height_of(note.level, height) - at.y()).abs();
                (beside, !self.selected.contains(&note.id), off, note)
            })
            .filter(|(beside, ..)| *beside <= NEAR)
            .min_by(|a, b| {
                let sides = a.0.total_cmp(&b.0);
                sides.then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2))
            })
            .map(|(.., note)| note)
    }
    fn release(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        cx.release_pointer();
        cx.invalidate(Invalidation::Paint);
        let levels = drag.members.iter();
        let levels: Vec<_> = levels
            .filter(|(_, from)| moved(*from, drag.by) != *from)
            .map(|(id, from)| (*id, moved(*from, drag.by)))
            .collect();
        if levels.is_empty() || drag.revision != self.shown.revision {
            return Ok(());
        }
        (self.finished)(&self.shown, levels)
    }
}

fn moved(from: u8, by: i64) -> u8 {
    (i64::from(from) + by).clamp(1, i64::from(LEVEL_MAX)) as u8
}

impl Component for Levels {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let shown = cx.read_paint(&self.source)?;
        self.editable = self.permission.read_paint(cx)?;
        self.selected = cx.read_paint(&self.selection.read_only())?;
        self.view = self.timeline.read(cx, Shows::Light)?;
        let revised = (shown.target, shown.revision) != (self.shown.target, self.shown.revision);
        self.shown = shown;
        if self.drag.take_if(|_| revised || !self.editable).is_some() {
            // This releases the pointer, but does not reset the component.
            cx.cancel_input();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.timeline.finish(cx)
    }
    fn focusable(&self) -> bool {
        // For Escape during a drag.
        true
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(600.0), HEIGHT)?)
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.height.set(size.height());
        Ok(())
    }
    fn cursor(&self, at: Point) -> Option<CursorIcon> {
        (self.drag.is_some() || self.note_at(at).is_some()).then_some(CursorIcon::ResizeVertical)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(at) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        match event.kind() {
            PointerKind::Move => {
                let room = self.height.get() - 2.0 * INSET;
                let Some(drag) = &mut self.drag else {
                    return Ok(InputOutcome::Ignored);
                };
                let part = f64::from((drag.from - at.y()) / room);
                let by = (part * f64::from(LEVEL_MAX)).round() as i64;
                if by != drag.by {
                    drag.by = by;
                    cx.invalidate(Invalidation::Paint);
                }
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                self.release(cx)?;
            }
            _ if self.drag.is_some() => {}
            PointerKind::Press(PointerButton::Primary) => {
                cx.request_focus();
                let Some(pressed) = self.note_at(at).map(|note| note.id) else {
                    return Ok(InputOutcome::Handled);
                };
                let mut selection = self.selection.get()?;
                if !selection.contains(&pressed) {
                    selection = Selection::from([pressed]);
                    self.selection.set(selection.clone())?;
                }
                if !self.editable {
                    return Ok(InputOutcome::Handled);
                }
                self.timeline.hold(cx.now(), self.view.axis)?;
                cx.capture_pointer()?;
                let notes = self.shown.sheet.intervals.iter();
                self.drag = Some(Drag {
                    revision: self.shown.revision,
                    _hold: self.timeline.held.hold(),
                    from: at.y(),
                    members: notes
                        .filter(|note| selection.contains(&note.id))
                        .map(|note| (note.id, note.level))
                        .collect(),
                    by: 0,
                });
            }
            kind => {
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
        let escape = event.code == KeyCode::Escape && event.transition == KeyTransition::Pressed;
        if !escape || self.drag.is_none() {
            return Ok(InputOutcome::Ignored);
        }
        self.cancel_input(cx);
        Ok(InputOutcome::Handled)
    }
    fn input_reset(&mut self) {
        self.drag = None;
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let bounds = Rect::from_size(size);
        painter.fill_rect(bounds, painter.color(ColorRole::Background));
        let floor = size.height() - INSET;
        let accent = look::accent(painter, self.shown.lane, self.view.away)?;
        let ink = painter.color(ColorRole::OnSurface);
        let area = Rect::new(GUTTER, 0.0, (size.width() - GUTTER).max(0.0), size.height())?;
        painter.with_clip(area, |painter| {
            let line = painter.color(ColorRole::Divider);
            painter.fill_rect(Rect::new(GUTTER, floor, area.width(), 1.0)?, line);
            for note in &self.shown.sheet.intervals {
                let x = self.x(note);
                if x < GUTTER - NEAR || x > size.width() + NEAR {
                    continue;
                }
                let y = height_of(self.presented(note), size.height());
                let selected = self.selected.contains(&note.id);
                let silent = self.view.length.is_some_and(|length| note.start >= length);
                let lit = self.view.lit(note.start, note.end);
                let color = accent.mix(ink, if selected { 0.6 } else { 0.25 * lit })?;
                let color = color.scale_alpha(if silent { 0.35 } else { 1.0 })?;
                let stem = Gradient::linear(
                    Point::new(0.0, y)?,
                    Point::new(0.0, floor)?,
                    [(0.0, color), (1.0, color.scale_alpha(0.15)?)],
                );
                // The weakest stems have no length to speak of.
                if let Ok(stem) = stem {
                    let stem_area = Rect::new(x, y, 3.0, (floor - y).max(0.0))?;
                    painter.fill_rect(stem_area, stem);
                }
                let head = Rect::new(x - 2.0, y - 3.5, 7.0, 7.0)?;
                let round = Shape::rounded(Length::new(3.5)?);
                if lit > 0.0 {
                    let glow = Shadow::new(Length::new(7.0)?).with_spread(1.0)?;
                    painter.shadow_shape(head, round, glow, accent.with_alpha(0.7 * lit)?);
                }
                painter.fill_shape(head, round, color)?;
            }
            Ok::<(), DrawError>(())
        })?;
        painter.fill_rect(
            Rect::new(GUTTER - 1.0, 0.0, 1.0, size.height())?,
            painter.color(ColorRole::Outline),
        );
        let muted = painter.color(ColorRole::Muted);
        let text = painter.text("Velocity", None, TextStyle::Micro)?;
        let y = (size.height() - text.size().height()) / 2.0;
        text.paint(painter, Point::new(8.0, y)?, muted)?;
        if painter.focus_within() {
            painter.focus_ring(bounds, Shape::RECTANGLE)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Group).name("Velocity")),
            ..ComponentDetails::default()
        }
    }
}
