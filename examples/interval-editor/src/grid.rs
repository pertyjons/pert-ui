//! A view of intervals on rows along the shared axis, written only against
//! the public extension points. It owns scrolling and gestures. What a
//! position means, how an interval looks, where positions snap and whether an
//! edit is accepted belong to the application, which passes them in.
use crate::{
    geometry::{GUTTER, Geometry, Hit, Zone},
    model::{Change, Edit, Ghost, Interval, IntervalId, Row, RowId, Sheet, Snapshot, Target},
    timeline::{Hold, Shows, Timeline, View},
};
use pert_ui::{
    GeometryError, Gradient, Orientation, Permission, ScrollbarGeometry, ScrollbarGrab,
    ScrollbarMetrics, component::*,
};
use std::{cell::Cell, collections::BTreeSet, rc::Rc, time::Duration};

/// The opacity of lines between rows and between labelled positions, which
/// should stay behind the intervals.
const FAINT: f32 = 0.35;
/// How far the content fades at an edge with more behind it, in pixels.
const EDGE: f32 = 18.0;
/// How far the playhead's light reaches behind it, in pixels.
const TRAIL: f64 = 96.0;

type Selection = BTreeSet<IntervalId>;

/// Whether text is lighter than what it stands on. Light is added in linear
/// terms, so the same amount shows far more in a dark theme.
pub fn is_dark(painter: &mut Painter) -> bool {
    painter.color(ColorRole::Background).green() < painter.color(ColorRole::OnSurface).green()
}

/// An interval is drawn in stages, each for all intervals before the next,
/// so that no shadow falls on a neighbour. Intervals being dragged come after
/// the others, and do cast theirs on them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    /// Where a dragged interval came from.
    Origin,
    /// Shadow and light around the interval.
    Below,
    Body,
    /// What briefly leaves an interval, over the others.
    Above,
}

/// An interval for the application to draw.
pub struct Content<'a> {
    pub interval: &'a Interval,
    /// Where it is shown, which a drag in progress changes.
    pub row: RowId,
    pub start: i64,
    pub end: i64,
    /// The whole interval, which may reach a little outside the view.
    pub rect: Rect,
    /// The part in view, for content that should stay readable.
    pub visible: Rect,
    /// Where `start` is, in view or not, and the pixels per tick after it.
    pub origin: f64,
    pub scale: f64,
    pub selected: bool,
    /// The interval that is open elsewhere.
    pub marked: bool,
    /// The lane of the whole sheet, when it belongs to one.
    pub lane: Option<RowId>,
    /// Past the end of what is played.
    pub silent: bool,
    /// Held by a drag.
    pub lifted: bool,
    /// How much playback lights it, from 0 to 1.
    pub lit: f32,
    /// How far into its onset playback is, and how much of that shows, both
    /// from 0 to 1.
    pub struck: Option<(f32, f32)>,
    /// How much playback elsewhere takes the color, from 0 to 1.
    pub away: f32,
}

/// A row for the application to draw beside the grid.
pub struct Header<'a> {
    pub row: &'a Row,
    pub lane: Option<RowId>,
    pub rect: Rect,
    /// The most that any interval on the row is lit.
    pub lit: f32,
    pub away: f32,
}

type Open = dyn Fn(IntervalId) -> Result<(), RuntimeError>;
type PaintInterval = dyn Fn(&mut Painter, Stage, &Content<'_>) -> Result<(), DrawError>;

/// What the application supplies to a grid.
pub struct Host {
    pub snap: Box<dyn Fn(i64) -> Result<i64, RuntimeError>>,
    /// Draws one interval, clipped to the view but not to the interval.
    pub paint: Box<PaintInterval>,
    /// Draws a row's name, left of the grid.
    pub header: fn(&mut Painter, &Header<'_>) -> Result<(), DrawError>,
    /// Draws an interval that is only shown for orientation.
    pub ghost: fn(&mut Painter, &Ghost, Rect) -> Result<(), DrawError>,
    /// Says what an interval is, for its help.
    pub help: fn(&Snapshot, &Interval) -> String,
    /// Opens an interval, by a double click or Enter.
    pub open: Option<Box<Open>>,
    /// Reports what a primary press hit.
    pub pressed: Box<dyn Fn(Hit) -> Result<(), RuntimeError>>,
    /// Receives a finished gesture's changes once, never an empty edit. A
    /// cancelled gesture does not call it.
    pub edit: Box<dyn Fn(Edit) -> Result<(), RuntimeError>>,
}

/// A primary press on an interval, and the drag it becomes.
#[derive(Debug)]
struct Gesture {
    revision: u64,
    zone: Zone,
    from: Point,
    /// The position and row grabbed, so that the grab offset is kept.
    tick: f64,
    row: i64,
    /// What moves, as it was at the press; the pressed interval is first.
    members: Vec<Interval>,
    tracker: DragTracker,
    /// Pressed while editing was not permitted: nothing moves, but releasing
    /// still decides the selection.
    locked: bool,
    /// Releasing without a drag selects only the pressed interval.
    collapse: bool,
    /// What releasing now would propose.
    changes: Vec<Change>,
}

/// Scrolling by hand, with a bar or by dragging the content.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scroll {
    Bar {
        along: Orientation,
        grab: ScrollbarGrab,
    },
    Pan {
        last: Point,
    },
}

/// Only a preview until primary release. Empty cells also allow selection
/// when document editing is locked.
struct Band {
    size: Size,
    offset: f64,
    axis: pert_ui::AxisMapping,
    tracker: DragTracker,
    from: Point,
    rect: Option<Rect>,
    add: bool,
    before: Selection,
}

pub struct IntervalGrid {
    name: &'static str,
    source: ReadSignal<Snapshot>,
    selection: Signal<Selection>,
    timeline: Timeline,
    permission: Permission,
    host: Host,
    row_height: f32,
    minimum: i64,
    // Presentation, as of the last update and arrangement.
    shown: Snapshot,
    selected: Selection,
    view: View,
    editable: bool,
    size: Cell<Size>,
    offset: Cell<f64>,
    shared_rows: Option<Signal<Length>>,
    extents: Cell<ScrollbarMetrics>,
    gesture: Option<Gesture>,
    band: Option<Band>,
    scroll: Option<Scroll>,
    /// The bar under the pointer.
    hovered: Option<Orientation>,
    marked: Option<(ReadSignal<IntervalId>, IntervalId)>,
    clicks: ClickCounter,
    /// What the last press was on: a double click is two on one interval.
    clicked: Option<IntervalId>,
    hold: Option<Hold>,
    help: PartTooltip<IntervalId>,
    pointer_at: Option<Point>,
    /// A new sheet is scrolled to its intervals when the size is known.
    reveal: Cell<bool>,
}

impl IntervalGrid {
    /// `minimum` is the shortest an interval can be made; one that is already
    /// shorter keeps its length.
    pub fn new(
        name: &'static str,
        source: ReadSignal<Snapshot>,
        selection: Signal<Selection>,
        timeline: Timeline,
        (row_height, minimum): (f32, i64),
        host: Host,
    ) -> Result<Self, RuntimeError> {
        Ok(Self {
            name,
            source,
            selection,
            permission: Permission::allowed(),
            host,
            row_height,
            minimum,
            shown: Snapshot {
                target: Target::Lanes,
                revision: 0,
                sheet: Rc::default(),
                lane: None,
                ghosts: Rc::default(),
            },
            selected: Selection::new(),
            view: timeline.view(Duration::ZERO)?,
            timeline,
            editable: false,
            size: Cell::new(Size::ZERO),
            offset: Cell::new(0.0),
            shared_rows: None,
            extents: Cell::new(ScrollbarMetrics::STANDARD),
            gesture: None,
            band: None,
            scroll: None,
            hovered: None,
            marked: None,
            clicks: ClickCounter::new(),
            clicked: None,
            hold: None,
            help: PartTooltip::new(),
            pointer_at: None,
            reveal: Cell::new(false),
        })
    }
    /// A sibling viewport shares this requested offset. Both clamp locally
    /// on resize, leaving the request intact until the next movement.
    pub fn vertical_position(mut self, offset: Signal<Length>) -> Self {
        self.shared_rows = Some(offset);
        self
    }

    /// Whether intervals can be changed; selecting and scrolling always can.
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        self.permission = self.permission.and(permission);
        self
    }
    /// Marks the interval that is open elsewhere.
    pub fn marked(mut self, marked: ReadSignal<IntervalId>) -> Result<Self, RuntimeError> {
        let id = marked.get()?;
        self.marked = Some((marked, id));
        Ok(self)
    }

    fn pointer(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
        at: Point,
    ) -> Result<InputOutcome, RuntimeError> {
        if matches!(
            event.kind(),
            PointerKind::Move | PointerKind::Press(_) | PointerKind::Release(_)
        ) {
            self.pointer_at = cx.pointer_inside().then_some(at);
            self.help.point(cx, self.helped_at(self.pointer_at)?);
            if matches!(event.kind(), PointerKind::Press(_)) {
                self.help.dismiss(cx);
            }
        }
        match event.kind() {
            // A drag owns the pointer: other buttons and the wheel wait.
            PointerKind::Press(_) | PointerKind::Scroll(_) | PointerKind::Pinch(_)
                if self.busy() => {}
            PointerKind::Press(PointerButton::Primary) => self.press(cx, event.position(), at)?,
            PointerKind::Press(PointerButton::Middle) => {
                cx.capture_pointer()?;
                self.scroll = Some(Scroll::Pan { last: at });
            }
            PointerKind::Move if self.band.is_some() => {
                self.extend_band(cx, event.position(), at)?
            }
            PointerKind::Release(button) if self.band.is_some() => {
                if button == PointerButton::Primary {
                    self.finish_band(cx)?;
                }
            }
            PointerKind::Move if self.gesture.is_some() => self.drag(cx, event.position(), at)?,
            PointerKind::Move if self.scroll.is_some() => self.scroll(cx, at)?,
            PointerKind::Move => {
                let hovered = self.bar_at(at)?.map(|(along, _)| along);
                self.set_hovered(cx, hovered);
                return Ok(InputOutcome::Ignored);
            }
            PointerKind::Release(button) if self.gesture.is_some() => {
                if button == PointerButton::Primary {
                    self.finish(cx)?;
                }
            }
            PointerKind::Release(button) if self.scroll.is_some() => {
                let owner = match self.scroll {
                    Some(Scroll::Pan { .. }) => PointerButton::Middle,
                    _ => PointerButton::Primary,
                };
                if button == owner {
                    self.scroll = None;
                    cx.release_pointer();
                    cx.invalidate(Invalidation::Paint);
                }
            }
            kind => {
                if self.timeline.navigate(cx, kind, at.x())? {
                    return Ok(InputOutcome::Handled);
                }
                let PointerKind::Scroll(delta) = kind else {
                    return Ok(InputOutcome::Ignored);
                };
                if !self.scroll_rows(cx, self.geometry()?.offset() + f64::from(delta.y()))? {
                    return Ok(InputOutcome::Ignored);
                }
            }
        }
        Ok(InputOutcome::Handled)
    }

    fn busy(&self) -> bool {
        self.gesture.is_some() || self.band.is_some() || self.scroll.is_some()
    }

    fn extend_band(
        &mut self,
        cx: &EventContext,
        window: Point,
        at: Point,
    ) -> Result<(), RuntimeError> {
        let geometry = self.geometry()?;
        let Some(band) = &mut self.band else {
            return Ok(());
        };
        let mut tracker = band.tracker;
        match tracker.advance(window) {
            DragStep::Pending => return Ok(()),
            DragStep::Started => {
                self.timeline.hold(cx.now(), self.view.axis)?;
                band.axis = self.view.axis;
                band.tracker = tracker;
                self.clicks.reset();
            }
            DragStep::Dragging => {}
        }
        let area = geometry.content()?;
        let end = Point::new(
            at.x().clamp(area.x(), area.x() + area.width()),
            at.y().clamp(0., area.height()),
        )?;
        let r = Rect::from_corners(band.from, end)?;
        // A straight horizontal or vertical sweep still has a hit area.
        let rect = Rect::new(
            r.x().min(area.x() + area.width() - 1.),
            r.y().min(area.height() - 1.),
            r.width().max(1.),
            r.height().max(1.),
        )?
        .intersection(area);
        if band.rect != Some(rect) {
            band.rect = Some(rect);
            cx.invalidate(Invalidation::Paint);
        }
        Ok(())
    }

    fn finish_band(&mut self, cx: &EventContext) -> Result<(), RuntimeError> {
        let Some(band) = self.band.take() else {
            return Ok(());
        };
        cx.release_pointer();
        self.keep_hold();
        cx.invalidate(Invalidation::Paint);
        let source = self.source.get()?;
        if source.target != self.shown.target
            || source.revision != self.shown.revision
            || self.selection.get()? != band.before
        {
            return Ok(());
        }
        let mut selected = if band.add {
            band.before
        } else {
            Selection::new()
        };
        if let Some(rect) = band.rect {
            let geometry = self.geometry()?;
            for interval in &self.sheet().intervals {
                if let Some(row) = self.sheet().row_index(interval.row)
                    && let Some(bounds) =
                        geometry.interval_rect(row, interval.start, interval.end)?
                    && rect.intersects(bounds)
                {
                    selected.insert(interval.id);
                }
            }
        }
        self.selection.set(selected)?;
        Ok(())
    }

    /// Says whether something is being dragged here.
    fn keep_hold(&mut self) {
        if !self.busy() {
            self.hold = None;
        } else if self.hold.is_none() {
            self.hold = Some(self.timeline.held.hold());
        }
    }

    /// The interval under a point, unless a bar is.
    fn helped_at(&self, at: Option<Point>) -> Result<Option<IntervalId>, RuntimeError> {
        let Some(at) = at else {
            return Ok(None);
        };
        if self.bar_at(at)?.is_some() {
            return Ok(None);
        }
        Ok(match self.geometry()?.hit(self.sheet(), at)? {
            Hit::Interval { id, .. } => Some(id),
            _ => None,
        })
    }
    /// The part of an interval that help must not cover.
    fn help_anchor(&self, id: IntervalId) -> Result<Option<Rect>, RuntimeError> {
        let geometry = self.geometry()?;
        let sheet = self.sheet();
        let Some(of) = sheet.interval(id) else {
            return Ok(None);
        };
        let Some(row) = sheet.row_index(of.row) else {
            return Ok(None);
        };
        let rect = geometry.interval_rect(row, of.start, of.end)?;
        let content = geometry.content()?;
        Ok(rect.map(|rect| rect.intersection(content)))
    }
    /// Shows or hides help for what is under the pointer now.
    fn update_help(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let part = match self.helped_at(self.pointer_at)? {
            Some(id) => self.help_anchor(id)?.map(|rect| (id, rect)),
            None => None,
        };
        let busy = self.busy();
        if self.help.update(cx, part, busy, |id| {
            self.shown
                .sheet
                .interval(*id)
                .map(|of| (self.host.help)(&self.shown, of))
                .unwrap_or_default()
        })? {
            cx.request_children(self.help.panel().into_iter().collect());
        }
        Ok(())
    }
    /// The offset that puts the middle of all intervals in the middle.
    fn revealed(&self, height: f32) -> Option<f64> {
        let sheet = self.sheet();
        let rows = || {
            let intervals = sheet.intervals.iter();
            intervals.filter_map(|interval| sheet.row_index(interval.row))
        };
        let middle = (rows().min()? + rows().max()? + 1) as f64 / 2.0;
        Some(middle * f64::from(self.row_height) - f64::from(height) / 2.0)
    }

    fn sheet(&self) -> &Sheet {
        &self.shown.sheet
    }
    fn geometry(&self) -> Result<Geometry, GeometryError> {
        self.geometry_at(self.offset.get())
    }
    fn geometry_at(&self, offset: f64) -> Result<Geometry, GeometryError> {
        Geometry::new(
            self.size.get(),
            self.view.axis,
            self.timeline.end,
            (self.sheet().rows.len(), self.row_height),
            offset,
        )
    }

    /// The bar for the rows and the one for time, where there is more to see.
    fn bars(&self) -> Result<[(Orientation, Option<ScrollbarGeometry>); 2], RuntimeError> {
        let (geometry, extents) = (self.geometry()?, self.extents.get());
        let rows = self.sheet().rows.len() as f64 * f64::from(self.row_height);
        let area = Rect::from_size(self.size.get());
        let vertical = ScrollbarGeometry::new(
            extents,
            area,
            Orientation::Vertical,
            rows,
            geometry.offset(),
            extents.lane(),
        )?;
        let content = geometry.content()?;
        let time = Timeline::scrollbar(self.view, extents, content)?;
        Ok([
            (Orientation::Vertical, vertical),
            (Orientation::Horizontal, time),
        ])
    }
    fn bar_at(&self, at: Point) -> Result<Option<(Orientation, ScrollbarGeometry)>, RuntimeError> {
        Ok(self
            .bars()?
            .into_iter()
            .find_map(|(along, bar)| Some((along, bar.filter(|bar| bar.track().contains(at))?))))
    }
    fn scroll_rows(&self, cx: &EventContext, offset: f64) -> Result<bool, RuntimeError> {
        let next = self.geometry_at(offset)?.offset();
        if self.geometry()?.offset() == next {
            return Ok(false);
        }
        if let Some(position) = &self.shared_rows {
            position.set(Length::new(next as f32)?)?;
        }
        self.offset.set(next);
        cx.invalidate(Invalidation::Paint);
        Ok(true)
    }
    /// Whether the held bar went away because everything came into view.
    fn lost_bar(&self) -> Result<bool, RuntimeError> {
        Ok(match self.scroll {
            Some(Scroll::Bar { along, .. }) => self.bar(along)?.is_none(),
            _ => false,
        })
    }
    fn bar(&self, along: Orientation) -> Result<Option<ScrollbarGeometry>, RuntimeError> {
        let mut bars = self.bars()?.into_iter();
        Ok(bars.find_map(|(of, bar)| bar.filter(|_| of == along)))
    }
    /// Follows the pointer with the bar or the content it holds.
    fn scroll(&mut self, cx: &mut EventContext, at: Point) -> Result<(), RuntimeError> {
        match self.scroll {
            Some(Scroll::Bar { along, grab }) => {
                let Some(bar) = self.bar(along)? else {
                    return Ok(());
                };
                let Some(offset) = bar.offset_for_pointer(at, grab) else {
                    return Ok(());
                };
                match along {
                    Orientation::Vertical => {
                        self.scroll_rows(cx, offset)?;
                    }
                    Orientation::Horizontal => {
                        let start = offset / self.view.axis.pixels_per_unit();
                        self.timeline.scroll_to(cx.now(), start)?;
                    }
                }
            }
            Some(Scroll::Pan { last }) if last != at => {
                self.scroll = Some(Scroll::Pan { last: at });
                let rows = self.geometry()?.offset() + f64::from(last.y() - at.y());
                self.scroll_rows(cx, rows)?;
                if last.x() != at.x() {
                    self.timeline.pan(cx.now(), f64::from(last.x() - at.x()))?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn set_hovered(&mut self, cx: &EventContext, hovered: Option<Orientation>) {
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.invalidate(Invalidation::Paint);
        }
    }

    fn press(
        &mut self,
        cx: &mut EventContext,
        window: Point,
        at: Point,
    ) -> Result<(), RuntimeError> {
        cx.request_focus();
        if let Some((along, bar)) = self.bar_at(at)? {
            cx.capture_pointer()?;
            let grab = bar.grab(at);
            self.scroll = Some(Scroll::Bar { along, grab });
            return self.scroll(cx, at);
        }
        let geometry = self.geometry()?;
        let hit = geometry.hit(self.sheet(), at)?;
        let on = match hit {
            Hit::Interval { id, .. } => Some(id),
            _ => None,
        };
        // Shift toggles with every press, so those never add up.
        if std::mem::replace(&mut self.clicked, on) != on || cx.modifiers().shift {
            self.clicks.reset();
        }
        let locked = if !cx.modifiers().shift
            && self.clicks.press(cx.now(), at, PointerButton::Primary) == 2
            && let (Hit::Interval { id, .. }, Some(open)) = (hit, &self.host.open)
        {
            // The press goes on as any other: it may begin a drag.
            open(id)?;
            // This callback ran inside the press, after input settlement.
            !self.permission.get()?
        } else {
            !self.editable
        };
        // Opening a pattern above may have changed the selection.
        let mut selection = self.selection.get()?;
        if matches!(hit, Hit::Cell { .. }) {
            (self.host.pressed)(hit)?;
            cx.capture_pointer()?;
            self.band = Some(Band {
                size: self.size.get(),
                offset: self.offset.get(),
                axis: self.view.axis,
                tracker: DragTracker::new(window),
                from: at,
                rect: None,
                add: cx.modifiers().shift,
                before: selection,
            });
            return Ok(());
        }
        if let Hit::Interval { id, zone } = hit {
            let additive = cx.modifiers().shift;
            let was_selected = selection.contains(&id);
            let mut collapse = false;
            if additive {
                if !selection.remove(&id) {
                    selection.insert(id);
                }
            } else if !was_selected {
                selection = Selection::from([id]);
            } else {
                // The press may start a group drag; decided at the release.
                collapse = true;
            }
            if selection.contains(&id)
                && let Some(pressed) = self.sheet().interval(id)
            {
                let group = zone == Zone::Body;
                let others = self
                    .sheet()
                    .intervals
                    .iter()
                    .filter(|other| group && other.id != id && selection.contains(&other.id));
                let gesture = Gesture {
                    revision: self.shown.revision,
                    zone,
                    from: at,
                    tick: geometry.tick(at.x()),
                    row: geometry.row_at(at.y()),
                    members: [pressed].into_iter().chain(others).cloned().collect(),
                    locked,
                    tracker: DragTracker::new(window),
                    collapse,
                    changes: Vec::new(),
                };
                cx.capture_pointer()?;
                self.gesture = Some(gesture);
            }
        } else {
            selection.clear();
        }
        self.selection.set(selection)?;
        (self.host.pressed)(hit)
    }

    /// Follows a move. The runtime repeats the last one after a layout
    /// (`PointerEvent::is_refresh`), so this invalidates only when the
    /// proposal changed; otherwise the flush would never settle.
    fn drag(
        &mut self,
        cx: &mut EventContext,
        window: Point,
        at: Point,
    ) -> Result<(), RuntimeError> {
        let geometry = self.geometry()?;
        let Some(gesture) = &mut self.gesture else {
            return Ok(());
        };
        // A failed hold must leave the click armed. Advance a copy until it succeeds.
        let mut tracker = gesture.tracker;
        match tracker.advance(window) {
            DragStep::Pending => return Ok(()),
            DragStep::Started => {
                self.timeline.hold(cx.now(), self.view.axis)?;
                gesture.tracker = tracker;
                gesture.tick = geometry.tick(gesture.from.x());
                self.clicks.reset();
            }
            DragStep::Dragging => {}
        }
        let Some(gesture) = &self.gesture else {
            return Ok(());
        };
        // A drag across the rows leaves the time alone, even of an interval
        // that is not on a snapping position.
        let ticks = if (window.x() - gesture.tracker.origin().x()).abs() < DRAG_THRESHOLD {
            None
        } else {
            Some(geometry.tick(at.x()) - gesture.tick)
        };
        let changes = match gesture.zone {
            _ if gesture.locked => Vec::new(),
            Zone::Body => self.moved(
                gesture,
                ticks,
                geometry.row_at(at.y()).saturating_sub(gesture.row),
            )?,
            zone => self.resized(gesture, zone, ticks)?,
        };
        if let Some(gesture) = &mut self.gesture
            && gesture.changes != changes
        {
            gesture.changes = changes;
            cx.invalidate(Invalidation::Paint);
        }
        Ok(())
    }

    /// Where a position dragged by `ticks` snaps to.
    fn snapped(&self, from: i64, ticks: f64) -> Result<i64, RuntimeError> {
        let end = self.timeline.end;
        let to = (from as f64 + ticks).round().clamp(0.0, end as f64);
        Ok((self.host.snap)(to as i64)?.clamp(0, end))
    }

    /// Every member moved by the distance the pressed one snaps to, held
    /// where the first of them reaches an edge.
    fn moved(
        &self,
        gesture: &Gesture,
        ticks: Option<f64>,
        rows: i64,
    ) -> Result<Vec<Change>, RuntimeError> {
        let members = &gesture.members;
        let sheet = self.sheet();
        let places: Option<Vec<i64>> = members
            .iter()
            .map(|member| i64::try_from(sheet.row_index(member.row)?).ok())
            .collect();
        let (Some(pressed), Some(places)) = (members.first(), places) else {
            return Ok(Vec::new());
        };
        let bounds = |values: &mut dyn Iterator<Item = i64>| {
            values.fold((i64::MAX, i64::MIN), |(low, high), value| {
                (low.min(value), high.max(value))
            })
        };
        let (first, _) = bounds(&mut members.iter().map(|member| member.start));
        let (_, last) = bounds(&mut members.iter().map(|member| member.end));
        let (top, bottom) = bounds(&mut places.iter().copied());
        let distance = match ticks {
            Some(ticks) => self.snapped(pressed.start, ticks)? - pressed.start,
            None => 0,
        }
        .clamp(-first, self.timeline.end - last);
        let rows = rows.clamp(-top, sheet.rows.len() as i64 - 1 - bottom);
        if distance == 0 && rows == 0 {
            return Ok(Vec::new());
        }
        Ok(members
            .iter()
            .zip(places)
            .filter_map(|(member, place)| {
                let row = sheet.rows.get(usize::try_from(place + rows).ok()?)?;
                Some(Change {
                    id: member.id,
                    row: row.id,
                    start: member.start + distance,
                    end: member.end + distance,
                })
            })
            .collect())
    }

    fn resized(
        &self,
        gesture: &Gesture,
        zone: Zone,
        ticks: Option<f64>,
    ) -> Result<Vec<Change>, RuntimeError> {
        let (Some(pressed), Some(ticks)) = (gesture.members.first(), ticks) else {
            return Ok(Vec::new());
        };
        let minimum = self.minimum.min(pressed.end - pressed.start);
        let (mut start, mut end) = (pressed.start, pressed.end);
        if zone == Zone::Start {
            start = self.snapped(start, ticks)?.min(end - minimum);
        } else {
            end = self.snapped(end, ticks)?.max(start + minimum);
        }
        if (start, end) == (pressed.start, pressed.end) {
            return Ok(Vec::new());
        }
        Ok(vec![Change {
            id: pressed.id,
            row: pressed.row,
            start,
            end,
        }])
    }

    /// Ends the gesture with what it shows now.
    fn finish(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let Some(gesture) = self.gesture.take() else {
            return Ok(());
        };
        cx.release_pointer();
        cx.invalidate(Invalidation::Paint);
        if !gesture.changes.is_empty() {
            return (self.host.edit)(Edit {
                target: self.shown.target,
                revision: gesture.revision,
                changes: gesture.changes,
            });
        }
        if gesture.collapse
            && !gesture.tracker.is_dragging()
            && let Some(pressed) = gesture.members.first()
        {
            self.selection.set(Selection::from([pressed.id]))?;
        }
        Ok(())
    }

    /// The row and range as presented, with a drag in progress.
    fn presented(&self, interval: &Interval) -> (RowId, i64, i64) {
        let change = self
            .gesture
            .iter()
            .flat_map(|gesture| &gesture.changes)
            .find(|change| change.id == interval.id);
        match change {
            Some(change) => (change.row, change.start, change.end),
            None => (interval.row, interval.start, interval.end),
        }
    }

    /// An interval to draw at a place, or `None` when it is out of view.
    fn content<'a>(
        &self,
        geometry: &Geometry,
        interval: &'a Interval,
        (row, start, end): (RowId, i64, i64),
    ) -> Result<Option<Content<'a>>, DrawError> {
        let Some(index) = self.sheet().row_index(row) else {
            return Ok(None);
        };
        let Some(rect) = geometry.interval_rect(index, start, end)? else {
            return Ok(None);
        };
        let dragged = self
            .gesture
            .iter()
            .filter(|gesture| gesture.tracker.is_dragging());
        Ok(Some(Content {
            interval,
            row,
            start,
            end,
            rect,
            visible: rect.intersection(geometry.content()?),
            origin: geometry.x(start),
            scale: self.view.axis.pixels_per_unit(),
            selected: match &self.band {
                Some(Band {
                    rect: Some(band),
                    add,
                    ..
                }) => band.intersects(rect) || (*add && self.selected.contains(&interval.id)),
                _ => self.selected.contains(&interval.id),
            },
            lifted: dragged
                .filter(|gesture| !gesture.locked)
                .flat_map(|gesture| &gesture.members)
                .any(|member| member.id == interval.id),
            lit: self.view.lit(start, end),
            struck: self.view.struck(start),
            marked: self
                .marked
                .as_ref()
                .is_some_and(|(_, id)| *id == interval.id),
            lane: self.shown.lane,
            silent: self.view.length.is_some_and(|length| start >= length),
            away: self.view.away,
        }))
    }

    fn paint_intervals(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let (mut resting, mut lifted) = (Vec::new(), Vec::new());
        for interval in &self.sheet().intervals {
            let place = self.presented(interval);
            let origin = (interval.row, interval.start, interval.end);
            if place != origin
                && let Some(content) = self.content(geometry, interval, origin)?
            {
                (self.host.paint)(painter, Stage::Origin, &content)?;
            }
            if let Some(content) = self.content(geometry, interval, place)? {
                if content.lifted {
                    lifted.push(content);
                } else {
                    resting.push(content);
                }
            }
        }
        let layers = [
            (&resting, Stage::Below),
            (&resting, Stage::Body),
            (&lifted, Stage::Below),
            (&lifted, Stage::Body),
            (&resting, Stage::Above),
        ];
        for (contents, stage) in layers {
            for content in contents {
                (self.host.paint)(painter, stage, content)?;
            }
        }
        Ok(())
    }

    /// What other intervals play meanwhile, behind this one's own.
    fn paint_ghosts(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        for ghost in self.shown.ghosts.iter() {
            let Some(row) = self.sheet().row_index(ghost.row) else {
                continue;
            };
            if let Some(rect) = geometry.interval_rect(row, ghost.start, ghost.end)? {
                (self.host.ghost)(painter, ghost, rect)?;
            }
        }
        Ok(())
    }

    /// The time after the end of a linked stretch, which is not played.
    fn paint_rest(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let Some(length) = self.view.length else {
            return Ok(());
        };
        let area = geometry.content()?;
        let right = f64::from(area.x() + area.width());
        let x = geometry.x(length).clamp(f64::from(area.x()), right) as f32;
        let rest = Rect::new(x, 0.0, area.x() + area.width() - x, area.height())?;
        let shade = painter
            .color(ColorRole::SurfaceContainer)
            .scale_alpha(0.75)?;
        painter.fill_rect(rest, shade);
        if rest.width() > 0.0 {
            let line = Rect::new(x, 0.0, 1.0, area.height())?;
            painter.fill_rect(line, painter.color(ColorRole::Outline));
        }
        Ok(())
    }

    /// Every other group of time a little lighter, as far out as groups are
    /// wide enough to be told apart.
    fn paint_groups(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let area = geometry.content()?;
        let group = self.timeline.group;
        let wide = group as f64 * self.view.axis.pixels_per_unit();
        let strength = ((wide - 12.0) / 36.0).clamp(0.0, 1.0) as f32;
        if strength == 0.0 {
            return Ok(());
        }
        let tone = if is_dark(painter) { 0.009 } else { 0.035 };
        let tone = painter
            .color(ColorRole::OnSurface)
            .with_alpha(tone * strength)?;
        let (left, right) = (f64::from(area.x()), f64::from(area.x() + area.width()));
        let last = geometry.tick(right as f32).min(self.timeline.end as f64) as i64 / group;
        for index in geometry.tick(area.x()).max(0.0) as i64 / group..=last {
            if index % 2 == 0 {
                continue;
            }
            let from = geometry.x(index * group).clamp(left, right) as f32;
            let to = geometry.x((index + 1) * group).clamp(left, right) as f32;
            painter.fill_rect(Rect::new(from, 0.0, to - from, area.height())?, tone);
        }
        Ok(())
    }

    /// Fades the content into the sides and shades it above and below where
    /// there is more to scroll to. It grows with the first pixels scrolled.
    fn paint_edges(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let area = geometry.content()?;
        let [x, y, width, height] = area.values();
        if width < 4.0 * EDGE || height < 4.0 * EDGE {
            return Ok(());
        }
        let base = painter.color(ColorRole::Background);
        let shadow = painter.color(ColorRole::Shadow);
        let axis = self.view.axis;
        let scale = axis.pixels_per_unit();
        let rows = self.sheet().rows.len() as f64 * f64::from(self.row_height);
        let offset = geometry.offset();
        let right = x + width;
        // The time edges fade into the background. Below the ruler and
        // above the time bar, shade only an edge hiding additional rows.
        for (hidden, below) in [(offset, false), (rows - offset - f64::from(height), true)] {
            if hidden <= 0. {
                continue;
            }
            let strength = (hidden / f64::from(EDGE)).min(1.) as f32;
            let top = if below { y - EDGE } else { y };
            let receiver = Rect::new(x - EDGE, top, width + 2. * EDGE, height + EDGE)?;
            let strip = Rect::new(x, if below { y + height - EDGE } else { y }, width, EDGE)?;
            let rim = Shadow::new(Length::from(7))
                .with_offset(Point::new(0., if below { -2. } else { 2. })?);
            painter.with_clip(strip, |painter| {
                painter.inner_shadow_shape(
                    receiver,
                    Shape::RECTANGLE,
                    rim,
                    shadow.scale_alpha(strength)?,
                );
                Ok::<(), DrawError>(())
            })?;
        }
        // The strip, the point where it is strongest and where it has gone.
        let edges = [
            (
                base,
                axis.start() * scale,
                (x, y, EDGE, height),
                (x, y),
                (x + EDGE, y),
            ),
            (
                base,
                (self.view.extent - axis.start()) * scale - f64::from(width),
                (right - EDGE, y, EDGE, height),
                (right, y),
                (right - EDGE, y),
            ),
        ];
        for (color, hidden, (x, y, width, height), from, to) in edges {
            let strength = (hidden / f64::from(EDGE)).clamp(0.0, 1.0) as f32;
            if strength == 0.0 {
                continue;
            }
            let fade = Gradient::linear(
                Point::new(from.0, from.1)?,
                Point::new(to.0, to.1)?,
                [
                    (0.0, color.scale_alpha(0.8 * strength)?),
                    (1.0, color.with_alpha(0.0)?),
                ],
            )?;
            painter.fill_rect(Rect::new(x, y, width, height)?, fade);
        }
        Ok(())
    }

    /// The light of playback behind the playhead.
    fn paint_trail(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let area = geometry.content()?;
        let color = painter.color(ColorRole::Error);
        let x = self.view.axis.pixel(self.view.position);
        let width = f64::from(area.width());
        if self.view.light > 0.0 && self.view.within() && (0.0..width + TRAIL).contains(&x) {
            let right = GUTTER + x as f32;
            let left = right - TRAIL as f32;
            let most = if is_dark(painter) { 0.1 } else { 0.22 };
            let most = most * self.view.light;
            let trail = Gradient::linear(
                Point::new(left, 0.0)?,
                Point::new(right, 0.0)?,
                [
                    (0.0, color.with_alpha(0.0)?),
                    (0.6, color.with_alpha(0.25 * most)?),
                    (1.0, color.with_alpha(most)?),
                ],
            )?;
            painter.fill_rect(Rect::new(left, 0.0, TRAIL as f32, area.height())?, trail);
        }
        Ok(())
    }

    /// The exact position, over everything but the names of the rows.
    fn paint_playhead(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let area = geometry.content()?;
        let color = painter.color(ColorRole::Error);
        let x = self.view.axis.pixel(self.view.position);
        let width = f64::from(area.width());
        if self.view.within() && (0.0..=width).contains(&x) {
            let line = Rect::new(GUTTER + x as f32 - 1.0, 0.0, 2.0, area.height())?;
            painter.fill_rect(line, color);
        }
        Ok(())
    }

    fn paint_rows(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let size = painter.size();
        let shade = painter.color(ColorRole::SurfaceContainer);
        let line = painter.color(ColorRole::Divider).scale_alpha(FAINT)?;
        for index in geometry.visible_rows() {
            let rect = geometry.row_rect(index)?;
            if self.sheet().rows.get(index).is_some_and(|row| row.shaded) {
                painter.fill_rect(rect, shade);
            }
            let bottom = rect.y() + rect.height() - 1.0;
            painter.fill_rect(Rect::new(0.0, bottom, size.width(), 1.0)?, line);
        }
        Ok(())
    }

    fn paint_marks(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let height = painter.size().height();
        let width = f64::from(geometry.content()?.width());
        let strong = painter.color(ColorRole::Outline).scale_alpha(0.7)?;
        let weak = painter.color(ColorRole::Divider).scale_alpha(FAINT)?;
        for mark in (self.timeline.marks)(self.view.axis, width) {
            let x = geometry.x(mark.tick) as f32;
            let color = if mark.strong { strong } else { weak };
            painter.fill_rect(Rect::new(x, 0.0, 1.0, height)?, color);
        }
        Ok(())
    }

    fn paint_headers(&self, painter: &mut Painter, geometry: &Geometry) -> Result<(), DrawError> {
        let height = painter.size().height();
        let rows = geometry.visible_rows();
        let mut lit = vec![0.0_f32; rows.len()];
        if self.view.light > 0.0 {
            for interval in &self.sheet().intervals {
                let light = self.view.lit(interval.start, interval.end);
                if light > 0.0
                    && let Some(index) = self.sheet().row_index(interval.row)
                    && let Some(lit) = index.checked_sub(rows.start).and_then(|i| lit.get_mut(i))
                {
                    *lit = lit.max(light);
                }
            }
        }
        for (index, lit) in rows.zip(lit) {
            let Some(row) = self.sheet().rows.get(index) else {
                continue;
            };
            let rect = geometry.row_rect(index)?;
            let header = Header {
                row,
                lane: self.shown.lane,
                rect: Rect::new(0.0, rect.y(), GUTTER - 1.0, rect.height())?,
                lit,
                away: self.view.away,
            };
            (self.host.header)(painter, &header)?;
        }
        painter.fill_rect(
            Rect::new(GUTTER - 1.0, 0.0, 1.0, height)?,
            painter.color(ColorRole::Outline),
        );
        Ok(())
    }
}

impl Component for IntervalGrid {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let shown = cx.read_paint(&self.source)?;
        if let Some(position) = &self.shared_rows {
            self.offset.set(f64::from(cx.read_paint(position)?.get()));
        }
        let editable = self.permission.read_paint(cx)?;
        self.selected = cx.read_paint(&self.selection.read_only())?;
        self.view = self.timeline.read(cx, Shows::Light)?;
        if let Some((signal, id)) = &mut self.marked {
            *id = cx.read_paint(signal)?;
        }
        let other = shown.target != self.shown.target;
        let revised = other || shown.revision != self.shown.revision;
        if other {
            self.reveal.set(true);
            cx.request_layout();
        }
        if shown.sheet.rows.len() != self.sheet().rows.len() {
            // Arrangement limits the offset to the rows there are.
            cx.request_layout();
        }
        self.shown = shown;
        self.editable = editable;
        if self.band.as_ref().is_some_and(|b| {
            revised
                || self.selected != b.before
                || self.size.get() != b.size
                || self.offset.get() != b.offset
                || self.view.axis.pixels_per_unit() != b.axis.pixels_per_unit()
                || (b.tracker.is_dragging() && b.axis != self.view.axis)
        }) {
            self.band = None;
            cx.cancel_input();
        }
        let ends = |gesture: &Gesture| revised || (!editable && !gesture.locked);
        if self.gesture.take_if(|gesture| ends(gesture)).is_some() {
            // The gesture's rows and intervals may be gone, so it ends here.
            // This releases the pointer, which the reset above does not.
            cx.cancel_input();
        }
        if self.lost_bar()? {
            cx.cancel_input();
        }
        self.keep_hold();
        self.update_help(cx)
    }

    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.help.dismiss(cx);
        Ok(())
    }

    fn focusable(&self) -> bool {
        true
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(600.0),
            space.height().unwrap_or(200.0),
        )?)
    }

    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let before = (self.extents.get(), self.size.get(), self.offset.get());
        self.extents.set(ScrollbarMetrics::read(cx.measurement()));
        self.size.set(size);
        if self.shared_rows.is_none()
            && size.height() > 0.0
            && self.reveal.take()
            && let Some(offset) = self.revealed(size.height())
        {
            self.offset.set(offset);
        }
        if self.shared_rows.is_none() {
            self.offset.set(self.geometry()?.offset());
        }
        if (self.pointer_at.is_some() || self.band.is_some())
            && before != (self.extents.get(), size, self.offset.get())
        {
            // The final allocation may change both the hit and its clipped rectangle.
            cx.request_update();
        }
        self.help.arrange(cx, 0)
    }

    fn cursor(&self, at: Point) -> Option<CursorIcon> {
        if self.band.is_some() {
            return Some(CursorIcon::Default);
        }
        match self.scroll {
            Some(Scroll::Pan { .. }) => return Some(CursorIcon::Grabbing),
            Some(Scroll::Bar { .. }) => return None,
            None if self.gesture.is_none() && self.bar_at(at).ok()?.is_some() => return None,
            None => {}
        }
        let zone = match &self.gesture {
            _ if !self.editable => return None,
            Some(gesture) if gesture.tracker.is_dragging() => gesture.zone,
            _ => match self.geometry().ok()?.hit(self.sheet(), at).ok()? {
                Hit::Interval { zone, .. } => zone,
                _ => return None,
            },
        };
        Some(match zone {
            Zone::Start | Zone::End => CursorIcon::ResizeHorizontal,
            Zone::Body => CursorIcon::Move,
        })
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(at) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        if self.lost_bar()? {
            cx.release_pointer();
            self.scroll = None;
        }
        let outcome = self.pointer(cx, event, at)?;
        self.keep_hold();
        Ok(outcome)
    }

    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.timeline.finish(cx)
    }

    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.set_hovered(cx, None);
            self.pointer_at = None;
            self.help.point(cx, None);
        }
    }

    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.code == KeyCode::Enter
            && event.transition == KeyTransition::Pressed
            && !self.busy()
            && let (Some(open), Some(id)) = (&self.host.open, self.selected.first())
        {
            open(*id)?;
            return Ok(InputOutcome::Handled);
        }
        if event.code != KeyCode::Escape || event.transition != KeyTransition::Pressed {
            return Ok(InputOutcome::Ignored);
        }
        // Escape arrives as an ordinary key: the runtime has released the
        // pointer, but does not call `cancel_input`.
        if self.busy() {
            self.cancel_input(cx);
        } else if self.selection.get()?.is_empty() {
            return Ok(InputOutcome::Ignored);
        } else {
            self.selection.set(Selection::new())?;
        }
        Ok(InputOutcome::Handled)
    }

    /// Drops the gesture without a proposal, and leaves scrolling where it
    /// is. The defaults of `cancel_input` and `focus_lost` come here, which
    /// covers losing focus or the pointer, hiding and removal.
    fn input_reset(&mut self) {
        self.band = None;
        (self.gesture, self.scroll) = (None, None);
        self.keep_hold();
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let geometry = self.geometry()?;
        let bounds = Rect::from_size(painter.size());
        painter.fill_rect(bounds, painter.color(ColorRole::Background));
        painter.with_clip(bounds, |painter| {
            self.paint_rows(painter, &geometry)?;
            let area = geometry.content()?;
            painter.with_clip(area, |painter| {
                self.paint_groups(painter, &geometry)?;
                self.paint_marks(painter, &geometry)?;
                self.paint_rest(painter, &geometry)?;
                self.paint_ghosts(painter, &geometry)?;
                // Below the intervals, whose names stay clear. They have
                // light of their own.
                self.paint_trail(painter, &geometry)?;
                self.paint_intervals(painter, &geometry)?;
                if let Some(rect) = self.band.as_ref().and_then(|b| b.rect) {
                    let color = painter.color(ColorRole::Primary);
                    painter.draw_shape(
                        rect,
                        Shape::RECTANGLE,
                        ShapeStyle::fill(color.scale_alpha(0.13)?)
                            .with_border(Length::from(1), color),
                    )?;
                }
                self.paint_edges(painter, &geometry)?;
                self.paint_playhead(painter, &geometry)
            })?;
            self.paint_headers(painter, &geometry)
        })?;
        if painter.focus_within() {
            painter.focus_ring(bounds, Shape::RECTANGLE)?;
        }
        // Over the focus ring, which would hide half of a bar.
        for (along, bar) in self.bars()? {
            let Some(bar) = bar else { continue };
            let active = match self.scroll {
                Some(Scroll::Bar { along: held, .. }) => held == along,
                _ => self.hovered == Some(along),
            };
            bar.paint(painter, active);
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        let sheet = self.sheet();
        let selected = sheet
            .intervals
            .iter()
            .filter(|interval| self.selected.contains(&interval.id))
            .count();
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Group)
                    .name(self.name)
                    .description(format!(
                        "{} rows, {} intervals, {selected} selected",
                        sheet.rows.len(),
                        sheet.intervals.len(),
                    )),
            ),
            ..ComponentDetails::default()
        }
    }
}
