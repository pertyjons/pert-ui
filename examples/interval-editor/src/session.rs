//! Drives the real application without a window, through pointer and key
//! input. Expected positions are worked out here from the layout constants
//! below, not by asking `Geometry`, so a mistake there cannot hide itself.
use super::{Editor, application, look};
use crate::{
    LENGTH,
    model::{Change, Edit, Interval, IntervalId, RowId, Target, View},
    timebase::{BAR, BEAT, SIXTEENTH, Snap},
    timeline::State,
};
use pert_ui::{DrawCommand, KeyChord, ShapeGeometry, host::HostIntegration, testing::*, *};
use std::{collections::BTreeSet, rc::Rc, time::Duration};

type Outcome<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const GUTTER: f32 = 72.0;
const PRESS: PointerKind = PointerKind::Press(PointerButton::Primary);
const RELEASE: PointerKind = PointerKind::Release(PointerButton::Primary);

struct Session<'a> {
    ui: &'a mut Runtime,
    app: Rc<Editor>,
}

impl Session<'_> {
    fn axis(&self) -> Outcome<AxisMapping> {
        Ok(self.app.timeline.view(self.ui.now())?.axis)
    }
    fn axis_of(&self, view: View) -> Outcome<AxisMapping> {
        Ok(match view {
            View::Lanes => self.axis()?,
            View::Pitches => self.app.pattern.view(self.ui.now())?.axis,
        })
    }
    fn show_in(&self, view: View, axis: AxisMapping) -> Outcome {
        match view {
            View::Lanes => self.show(axis),
            View::Pitches => Ok(self.app.pattern.state.set(State::new(axis)?)?),
        }
    }
    fn show(&self, axis: AxisMapping) -> Outcome {
        Ok(self.app.timeline.state.update(|state| state.axis = axis)?)
    }
    fn driver(&mut self) -> Driver<'_> {
        Driver::new(self.ui)
    }
    fn find(&self, key: &str) -> Outcome<WidgetId> {
        let root = self.app.root.get().ok_or("no root")?;
        Ok(self
            .ui
            .find_descendant(root, key)?
            .ok_or_else(|| format!("no {key}"))?)
    }
    fn grid(&self, view: View) -> Outcome<WidgetId> {
        self.find(match view {
            View::Lanes => "lanes",
            View::Pitches => "pitches",
        })
    }
    /// The window point of a tick, `down` pixels below the top of a view.
    fn at(&self, view: View, tick: i64, down: f32) -> Outcome<Point> {
        let [x, y, ..] = self
            .ui
            .bounds(&self.grid(view)?)?
            .ok_or("not laid out")?
            .values();
        let axis = self.axis_of(view)?;
        let along = (tick as f64 - axis.start()) * axis.pixels_per_unit();
        Ok(Point::new(x + GUTTER + along as f32, y + down)?)
    }
    /// The middle of a lane, counted from the top, at a tick.
    fn lane(&self, lane: u8, tick: i64) -> Outcome<Point> {
        self.at(View::Lanes, tick, 44.0 * f32::from(lane) + 22.0)
    }
    fn pointer(&mut self, at: Point, kind: PointerKind) -> Outcome {
        self.driver().pointer(at, kind)?;
        Ok(())
    }
    /// Presses and moves in steps, without releasing.
    fn pull(&mut self, from: Point, to: Point) -> Outcome {
        self.pointer(from, PRESS)?;
        for step in 1..=4 {
            let t = step as f32 / 4.0;
            let x = from.x() + (to.x() - from.x()) * t;
            let y = from.y() + (to.y() - from.y()) * t;
            self.pointer(Point::new(x, y)?, PointerKind::Move)?;
        }
        Ok(())
    }
    fn drag(&mut self, from: Point, to: Point) -> Outcome {
        Ok(self.driver().drag(from, to)?)
    }
    fn click(&mut self, at: Point) -> Outcome {
        Ok(self.driver().click_at(at)?)
    }
    fn shortcut(&mut self, chord: KeyChord, code: KeyCode) -> Outcome {
        Ok(self.driver().chord(chord, code)?)
    }
    fn undo(&mut self) -> Outcome {
        self.shortcut(KeyChord::primary('z'), KeyCode::KeyZ)
    }
    fn interval(&self, id: u32) -> Outcome<Interval> {
        let sheet = self.app.lanes.get()?.sheet;
        Ok(sheet.interval(IntervalId(id)).ok_or("interval")?.clone())
    }
    /// Row, start and end of an interval in a lane.
    fn place(&self, id: u32) -> Outcome<(u32, i64, i64)> {
        let interval = self.interval(id)?;
        Ok((interval.row.0, interval.start, interval.end))
    }
    /// Whether a box is painted at these window edges and this height.
    fn painted(&mut self, left: Point, right: Point) -> Outcome<bool> {
        self.driver().settle()?;
        Ok(self.ui.paint()?.commands().iter().any(|command| {
            matches!(command, DrawCommand::DrawShape {
                geometry: ShapeGeometry::Rect { rect, .. }, ..
            } if (rect.x() - left.x()).abs() < 0.6
                && (rect.x() + rect.width() - right.x()).abs() < 0.6
                && rect.y() < left.y()
                && left.y() < rect.y() + rect.height())
        }))
    }
    /// Whether the ruler has a labelled mark at this window position.
    fn ruled(&mut self, x: f32) -> Outcome<bool> {
        self.driver().settle()?;
        let [_, top, _, height] = self
            .ui
            .bounds(&self.find("ruler")?)?
            .ok_or("ruler")?
            .values();
        Ok(self.ui.paint()?.commands().iter().any(|command| {
            matches!(command, DrawCommand::FillRect { rect, .. }
                if rect.y() == top + height - 8.0
                    && (rect.width(), rect.height()) == (1.0, 8.0)
                    && (rect.x() - x).abs() < 0.6)
        }))
    }
    /// Where a view draws the playhead, in pixels right of the gutter.
    fn playhead(&mut self, view: View) -> Outcome<Option<f32>> {
        let [x, y, ..] = self.ui.bounds(&self.grid(view)?)?.ok_or("bounds")?.values();
        Ok(self
            .ui
            .paint()?
            .commands()
            .iter()
            .find_map(|command| match command {
                // At the very start its left half is cut by the gutter.
                DrawCommand::FillRect { rect, .. }
                    if (1.01..=2.01).contains(&rect.width()) && (rect.y() - y).abs() < 0.01 =>
                {
                    Some(rect.x() + rect.width() - 1.0 - x - GUTTER)
                }
                _ => None,
            }))
    }
    /// The colored light a view casts: the box and strength of each glow.
    fn lights(&mut self, height: f32) -> Outcome<Vec<(Rect, f32)>> {
        let theme = self.ui.theme();
        let shadow = theme.palette(theme.mode()?)?.color(ColorRole::Shadow);
        let scene = self.ui.paint()?;
        let commands = scene.commands().iter();
        Ok(commands
            .filter_map(|command| match command {
                DrawCommand::DrawShadow {
                    caster: ShadowCaster::Shape { rect, .. },
                    color,
                    ..
                } if rect.height() == height && *color != shadow => Some((*rect, color.alpha())),
                _ => None,
            })
            .collect())
    }
    /// One displayed frame, 20 milliseconds after the last.
    fn frame(&mut self) -> Outcome {
        let next = self.ui.now() + Duration::from_millis(20);
        self.ui.flush(next)?;
        Ok(())
    }
    fn position(&self) -> Outcome<f64> {
        Ok(self.app.timeline.view(self.ui.now())?.position)
    }
    fn press_button(&mut self, key: &str) -> Outcome {
        let button = self.find(key)?;
        Ok(self.driver().click(&button)?)
    }
    /// Whether the pitch view takes the wheel, which it does not while the
    /// lanes hold the pointer.
    fn pitches_scroll(&mut self) -> Outcome<bool> {
        let at = self.at(View::Pitches, 0, 40.0)?;
        let before = self.pitch_boxes()?;
        self.pointer(at, PointerKind::Scroll(Point::new(0.0, 16.0)?))?;
        let moved = self.pitch_boxes()? != before;
        self.pointer(at, PointerKind::Scroll(Point::new(0.0, -16.0)?))?;
        assert_eq!(self.pitch_boxes()?, before);
        Ok(moved)
    }
    /// The painted boxes in the pitch view.
    fn pitch_boxes(&mut self) -> Outcome<Vec<Rect>> {
        let scene = self.ui.paint()?;
        let commands = scene.commands().iter();
        let boxes = commands.filter_map(|command| match command {
            DrawCommand::DrawShape {
                geometry: ShapeGeometry::Rect { rect, .. },
                ..
            } if rect.height() == 14.0 => Some(*rect),
            _ => None,
        });
        Ok(boxes.collect())
    }
    /// Where a note of the open pattern is painted.
    #[track_caller]
    fn note_box(&mut self, note: &Interval) -> Outcome<Rect> {
        let left = self.at(View::Pitches, note.start, 0.0)?.x();
        let right = self.at(View::Pitches, note.end, 0.0)?.x();
        let [_, top, _, height] = self
            .ui
            .bounds(&self.grid(View::Pitches)?)?
            .ok_or("bounds")?
            .values();
        let scene = self.ui.paint()?;
        let mut boxes = scene.commands().iter().filter_map(|command| match command {
            DrawCommand::DrawShape {
                geometry: ShapeGeometry::Rect { rect, .. },
                ..
            } if rect.height() == 14.0 && rect.y() >= top && rect.y() < top + height => Some(*rect),
            _ => None,
        });
        let found = boxes.rfind(|rect| {
            (rect.x() - left).abs() < 0.6 && (rect.x() + rect.width() - right).abs() < 0.6
        });
        Ok(found.unwrap_or_else(|| panic!("{note:?} is not painted")))
    }
    fn resize(&mut self, width: f32, height: f32) -> Outcome {
        self.ui.set_viewport(Viewport::new(width, height, 1.0)?)?;
        self.driver().settle()?;
        Ok(())
    }
    fn check_valid(&self, when: &str) -> Outcome {
        let issues = self.ui.validation_report().issues;
        assert!(issues.is_empty(), "{when}: {issues:?}");
        Ok(())
    }
}

pub(super) fn run() -> Outcome {
    let mut host = application()?
        .fonts(
            pert_ui::FontSource::fixed(
                pert_ui::FontData::from_static(pert_ui_noto::SANS),
                pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
            )
            .expect("bundled Noto fonts are valid"),
        )
        .headless()?;
    let app = host.state().clone();
    let mut session = Session {
        ui: host.runtime_mut(),
        app,
    };
    session.driver().settle()?;
    assert!(
        session
            .driver()
            .quiet_for(Duration::from_secs(1))?
            .is_idle(),
        "nothing happens while nothing changes"
    );
    lane_headers(&mut session)?;
    sixteen_columns(&mut session)?;
    two_tracks_and_pages(&mut session)?;
    groups(&mut session)?;
    cancellation(&mut session)?;
    two_axes(&mut session)?;
    scrolling(&mut session)?;
    playback(&mut session)?;
    light_and_depth(&mut session)?;
    patterns(&mut session)?;
    notes_at_hand(&mut session)?;
    following(&mut session)?;
    readable_names(&session)?;
    session.check_valid("at the end")?;
    host.shutdown()?;
    println!("Interval editor session passed");
    Ok(())
}

/// Exercise the shared offset through controls and through the painted grid.
/// Compare a painted pattern with the actual bounds of its lane button.
fn lane_headers(s: &mut Session<'_>) -> Outcome {
    let grid = s.grid(View::Lanes)?;
    let first = s.find("lane-0")?;
    let button = s.ui.children(&first)?[0].clone();
    let top = s.ui.bounds(&grid)?.ok_or("grid")?.y();
    let at = Point::new(68., top + 20.)?;
    s.click(at)?;
    let drums: BTreeSet<_> = s
        .app
        .lanes
        .get()?
        .sheet
        .intervals
        .iter()
        .filter(|item| item.row == RowId(0))
        .map(|item| item.id)
        .collect();
    assert_eq!(s.app.selected_lanes.get()?, drums);
    assert_eq!(s.ui.focused(), Some(button));
    s.app.move_lane_down()?;
    s.driver().settle()?;
    assert_eq!(s.find("lane-0")?, first);
    assert_eq!(s.ui.bounds(&first)?.ok_or("moved")?.y(), top + 44.);
    s.app.selected_lanes.set(BTreeSet::new())?;
    s.driver().key(KeyCode::Enter)?;
    assert_eq!(s.app.selected_lanes.get()?, drums);
    s.undo()?;
    s.app.selected_lanes.set(BTreeSet::new())?;
    s.driver().settle()?;
    let scroll = |dy| Ok::<_, GeometryError>(PointerKind::Scroll(Point::new(0., dy)?));
    for (x, delta, expected) in [(20., 44., 44.), (180., -22., 22.)] {
        s.pointer(Point::new(x, at.y())?, scroll(delta)?)?;
        let row = s.ui.bounds(&s.find("lane-1")?)?.ok_or("bass")?;
        assert_eq!(row.y(), top + 44. - expected);
        let left = Point::new(s.lane(1, 2 * BAR)?.x(), row.y() + 22.)?;
        assert!(s.painted(left, s.lane(1, 6 * BAR)?)?);
        assert!(s.ui.paint()?.commands().iter().any(|cmd| matches!(cmd,
            DrawCommand::DrawShadow {caster: ShadowCaster::InnerShape {rect, ..}, ..}
            if rect.height() == 42. && rect.y() == row.y() + 1.)));
    }
    s.resize(1000., 1200.)?;
    assert_eq!(
        s.ui.bounds(&first)?.ok_or("expanded")?.y(),
        s.ui.bounds(&grid)?.ok_or("expanded grid")?.y()
    );
    s.resize(1000., 720.)?;
    assert_eq!(s.ui.bounds(&first)?.ok_or("restored")?.y(), top - 22.);
    s.pointer(at, scroll(-1000.)?)?;
    s.ui.focus(&grid)?;
    s.driver().settle()?;
    s.check_valid("after scrolling lane headers")
}

/// Moves and resizes on one bar of 16 columns, also after a resize.
fn sixteen_columns(s: &mut Session<'_>) -> Outcome {
    // 40 pixels per column.
    let scale = 40.0 / SIXTEENTH as f64;
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.driver().settle()?;
    // "Intro" starts as bars 1 and 2 of the third lane: shorten it to 8
    // columns from its end, which is out of view until the axis pans.
    let columns = |from: i64, to: i64| (2, from * SIXTEENTH, to * SIXTEENTH);
    s.show(AxisMapping::new(BAR as f64, scale)?)?;
    s.driver().settle()?;
    let edge = s.lane(2, 2 * BAR)?;
    let grab = edge.offset(-2.0, 0.0)?;
    s.drag(grab, Point::new(s.lane(2, BAR)?.x() - 2.0, edge.y())?)?;
    assert_eq!(s.place(6)?, columns(0, 16));
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.driver().settle()?;

    for (width, height) in [(1000.0, 720.0), (760.0, 720.0), (1180.0, 840.0)] {
        s.resize(width, height)?;
        // The right edge to column 8, grabbed off its exact position.
        let y = s.lane(2, 0)?.y();
        let x = |s: &Session<'_>, column: i64| {
            Ok::<_, Box<dyn std::error::Error>>(s.lane(2, column * SIXTEENTH)?.x())
        };
        let end = s.place(6)?.2 / SIXTEENTH;
        let (from, to) = (x(s, end)? - 2.0, x(s, 8)? + 5.0);
        if end != 8 {
            s.drag(Point::new(from, y)?, Point::new(to, y)?)?;
        }
        assert_eq!(s.place(6)?, columns(0, 8), "{width}");
        // Move by three columns, then the left edge by one.
        let (from, to) = (x(s, 5)?, x(s, 8)? - 9.0);
        s.drag(Point::new(from, y)?, Point::new(to, y)?)?;
        assert_eq!(s.place(6)?, columns(3, 11), "{width}");
        let (from, to) = (x(s, 3)? + 2.0, x(s, 4)?);
        s.drag(Point::new(from, y)?, Point::new(to, y)?)?;
        assert_eq!(s.place(6)?, columns(4, 11), "{width}");
        let (left, right) = (s.lane(2, BEAT)?, s.lane(2, 11 * SIXTEENTH)?);
        assert!(s.painted(left, right)?, "painted where it is hit");
        // Each gesture was one step.
        s.undo()?;
        s.undo()?;
        assert_eq!(s.place(6)?, columns(0, 8), "{width}");
    }

    // An edge cannot pass the other one.
    let (from, to) = (s.lane(2, 0)?, s.lane(2, 15 * SIXTEENTH)?);
    s.drag(from.offset(2.0, 0.0)?, to)?;
    assert_eq!(s.place(6)?, (2, 2 * BEAT - SIXTEENTH / 2, 2 * BEAT));
    s.undo()?;
    // Without snapping a position is the pointer's; a vertical drag then
    // keeps it.
    s.app.snap.set(Snap::Off)?;
    let from = s.lane(2, BEAT)?;
    s.drag(from, from.offset(10.0, 0.0)?)?;
    assert_eq!(s.place(6)?, (2, 60, 2 * BEAT + 60));
    s.app.snap.set(Snap::Sixteenth)?;
    let from = s.lane(2, BEAT)?;
    s.drag(from, from.offset(2.0, 44.0)?)?;
    assert_eq!(s.place(6)?, (3, 60, 2 * BEAT + 60));
    s.undo()?;
    s.undo()?;
    s.undo()?;
    s.undo()?;
    assert_eq!(s.place(6)?, (2, 0, 2 * BAR));
    assert!(!s.app.can_undo.get()?, "every gesture was one step");
    // Redo through its shortcut, then back.
    s.shortcut(KeyChord::primary('z').shifted(), KeyCode::KeyZ)?;
    assert_eq!(s.place(6)?, columns(0, 16));
    s.undo()?;
    s.resize(1000.0, 720.0)?;
    s.check_valid("after editing")
}

/// Four bars in view on the lanes, another page of them and a moved divider:
/// a click still returns what is painted there.
fn two_tracks_and_pages(s: &mut Session<'_>) -> Outcome {
    let scale = 200.0 / BAR as f64;
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.driver().settle()?;
    s.shortcut(KeyChord::primary('.'), KeyCode::Period)?;
    assert_eq!(s.axis()?.start(), (4 * BAR) as f64);
    // "Beat B" fills bars 5 to 8 of the first lane, "Bass line" ends at
    // bar 7 in the second, and bar 9 of the first is empty.
    for _ in 0..2 {
        for (id, lane, bar) in [(2, 0, 5), (4, 1, 5), (5, 1, 7)] {
            s.click(s.lane(lane, bar * BAR)?)?;
            let selected = s.app.selected_lanes.get()?;
            assert_eq!(selected, BTreeSet::from([IntervalId(id)]));
        }
        let (left, right) = (s.lane(0, 4 * BAR)?, s.lane(0, 8 * BAR)?);
        assert!(s.painted(left, right)?);
        s.click(s.lane(0, 8 * BAR + BEAT)?)?;
        assert!(s.app.selected_lanes.get()?.is_empty());
        assert_eq!(s.app.message.get()?, "Drums  9.2.1");
        // What the application draws is clipped to the area right of the
        // names, but not to the interval, which casts a shadow.
        let gutter = s.at(View::Lanes, 4 * BAR, 0.0)?.x();
        let area = s.ui.bounds(&s.grid(View::Lanes)?)?.ok_or("bounds")?;
        let content = Rect::new(
            gutter,
            area.y(),
            area.x() + area.width() - gutter,
            area.height(),
        )?;
        let mut boxes = 0;
        for command in s.ui.paint()?.commands() {
            if let DrawCommand::DrawShape {
                geometry: ShapeGeometry::Rect { rect, .. },
                clip,
                ..
            } = command
                && rect.height() == 42.0
            {
                boxes += 1;
                assert_eq!(*clip, Some(content), "{rect:?}");
            }
        }
        assert!(boxes > 0);
        // Move the divider down and look again.
        let before = area.height();
        let [x, y, w, _] = area.values();
        let divider = Point::new(x + w / 2.0, y + before + 4.0)?;
        s.drag(divider, Point::new(divider.x(), divider.y() + 10.0)?)?;
        let after = s.ui.bounds(&s.grid(View::Lanes)?)?.ok_or("bounds")?;
        assert_ne!(after.height(), before, "the divider moved");
    }
    // The open notes have an axis of their own. The third of "Arpeggio" is
    // C4 on its second beat, pressed where it is painted.
    let note = s.app.pitches.get()?.sheet.intervals[2].clone();
    let press = |boxed: Rect| Point::new(boxed.x() + 6.0, boxed.y() + 7.0);
    let wheel = PointerKind::Scroll(Point::new(0.0, 32.0)?);
    s.pointer(s.at(View::Pitches, 0, 20.0)?, wheel)?;
    let boxed = s.note_box(&note)?;
    s.click(press(boxed)?)?;
    assert_eq!(s.app.message.get()?, "C4  1.2.1 to 1.2.3");
    s.pointer(s.at(View::Pitches, 0, 20.0)?, wheel)?;
    let scrolled = s.note_box(&note)?;
    assert_eq!(scrolled.y(), boxed.y() - 32.0);
    s.click(press(scrolled)?)?;
    assert_eq!(s.app.message.get()?, "C4  1.2.1 to 1.2.3");
    s.driver().key(KeyCode::Escape)?;
    assert!(s.app.selected_pitches.get()?.is_empty());
    s.check_valid("after paging")
}

/// A selection moves as one, by the point it was grabbed at, and stops
/// together at the edges.
fn groups(s: &mut Session<'_>) -> Outcome {
    // Seven bars in view.
    let scale = 120.0 / BAR as f64;
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.driver().settle()?;
    s.app.open(IntervalId(10))?;
    s.app.snap.set(Snap::Beat)?;
    s.click(s.lane(1, 3 * BAR)?)?;
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let shift_click = |s: &mut Session<'_>, at| {
        s.ui.native_modifiers(shift)?;
        s.click(at)?;
        s.ui.native_modifiers(Modifiers::default())?;
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    // A band starting between intervals selects across rows without editing.
    let from = s.lane(1, BAR)?;
    let to = s.lane(0, 3 * BAR)?;
    let previous = s.app.selected_lanes.get()?;
    let revision = s.app.lanes.get()?.revision;
    s.pull(from, to)?;
    assert_eq!(s.app.selected_lanes.get()?, previous);
    s.driver().key(KeyCode::Escape)?;
    s.pointer(to, RELEASE)?;
    assert_eq!(s.app.selected_lanes.get()?, previous);
    s.drag(from, to)?;
    assert_eq!(
        s.app.selected_lanes.get()?,
        BTreeSet::from([IntervalId(1), IntervalId(4)])
    );
    s.ui.native_modifiers(shift)?;
    s.drag(s.lane(2, 3 * BAR)?, s.lane(2, BAR)?)?;
    s.ui.native_modifiers(Modifiers::default())?;
    assert_eq!(
        s.app.selected_lanes.get()?,
        BTreeSet::from([IntervalId(1), IntervalId(4), IntervalId(6)])
    );
    let extended = s.app.selected_lanes.get()?;
    shift_click(s, from)?;
    assert_eq!(s.app.selected_lanes.get()?, extended);
    s.pointer(from, PRESS)?;
    assert_eq!(s.app.selected_lanes.get()?, extended);
    s.pointer(from, RELEASE)?;
    assert!(s.app.selected_lanes.get()?.is_empty());
    s.app.locked.set(true)?;
    s.driver().settle()?;
    s.drag(from, to)?;
    assert_eq!(
        s.app.selected_lanes.get()?,
        BTreeSet::from([IntervalId(1), IntervalId(4)])
    );
    s.app.locked.set(false)?;
    s.pull(from, to)?;
    s.app.selected_lanes.set(previous.clone())?;
    s.driver().settle()?;
    s.pointer(to, RELEASE)?;
    assert_eq!(s.app.selected_lanes.get()?, previous);
    assert_eq!(s.app.lanes.get()?.revision, revision);
    s.click(s.lane(1, 3 * BAR)?)?;
    let hook = s.lane(3, 2 * BAR)?;
    shift_click(s, hook)?;
    let both = BTreeSet::from([IntervalId(4), IntervalId(8)]);
    assert_eq!(s.app.selected_lanes.get()?, both);
    shift_click(s, hook)?;
    assert_eq!(s.app.selected_lanes.get()?.len(), 1, "Shift toggles");
    assert_eq!(s.app.open.get()?, IntervalId(10), "and opens nothing");
    shift_click(s, hook)?;

    // "Bass line" is bars 3 to 6 and "Hook" bars 2 and 3. Grabbed off
    // center and moved a beat and a bit, with another button midway.
    let from = s.lane(1, 5 * BAR + 100)?;
    let to = s.lane(1, 5 * BAR + BEAT + 200)?;
    s.pull(from, to)?;
    s.pointer(to, PointerKind::Press(PointerButton::Secondary))?;
    s.pointer(to, PointerKind::Release(PointerButton::Secondary))?;
    assert_eq!(s.place(4)?, (1, 2 * BAR, 6 * BAR), "nothing is decided yet");
    let moved = (s.lane(1, 2 * BAR + BEAT)?, s.lane(1, 6 * BAR + BEAT)?);
    assert!(s.painted(moved.0, moved.1)?, "the preview");
    s.pointer(to, RELEASE)?;
    assert_eq!(s.place(4)?, (1, 2 * BAR + BEAT, 6 * BAR + BEAT));
    assert_eq!(s.place(8)?, (3, BAR + BEAT, 3 * BAR + BEAT));
    assert_eq!(
        s.app.selected_lanes.get()?,
        both,
        "the group stays selected"
    );
    s.undo()?;
    assert_eq!(s.place(4)?, (1, 2 * BAR, 6 * BAR));
    assert_eq!(s.place(8)?, (3, BAR, 3 * BAR), "one step for both");
    assert!(!s.app.can_undo.get()?);

    // Up and left as far as it goes: one lane, and one bar.
    let from = s.lane(1, 3 * BAR)?;
    let to = from.offset(-400.0, -200.0)?;
    s.pull(from, to)?;
    s.pointer(Point::new(to.x(), -f32::MAX)?, PointerKind::Move)?;
    s.pointer(to, RELEASE)?;
    assert_eq!(s.place(4)?, (0, BAR, 5 * BAR));
    assert_eq!(s.place(8)?, (2, 0, 2 * BAR));
    s.undo()?;
    // Releasing without a drag selects the pressed one alone.
    s.click(s.lane(1, 3 * BAR)?)?;
    assert_eq!(s.app.selected_lanes.get()?, BTreeSet::from([IntervalId(4)]));
    s.check_valid("after groups")
}

/// Everything that ends a drag without a proposal, one at a time. The
/// pointer is released only after each has settled.
fn cancellation(s: &mut Session<'_>) -> Outcome {
    type Interrupt = fn(&mut Session<'_>) -> Outcome;
    let interrupts: [(&str, Interrupt); 7] = [
        ("Escape", |s| Ok(s.driver().key(KeyCode::Escape)?)),
        ("focus elsewhere", |s| {
            let other = s.grid(View::Pitches)?;
            Ok(s.ui.focus(&other)?)
        }),
        ("the host", |s| Ok(HostIntegration::cancel_input(s.ui)?)),
        ("hiding", |s| {
            let grid = s.grid(View::Lanes)?;
            s.ui.set_visible(&grid, false)?;
            s.driver().settle()?;
            Ok(s.ui.set_visible(&grid, true)?)
        }),
        // Focus stays in the grid for the rest, so nothing else can be what
        // ended the gesture.
        ("undo and redo", |s| {
            s.app.undo()?;
            s.driver().settle()?;
            Ok(s.app.redo()?)
        }),
        ("a reordered row", |s| Ok(s.app.move_lane_down()?)),
        ("a lock", |s| Ok(s.app.locked.set(true)?)),
    ];
    // A step for undo to take back and return.
    s.app.snap.set(Snap::Bar)?;
    let (from, to) = (s.lane(0, BAR)?, s.lane(0, 2 * BAR)?);
    s.drag(from, to)?;
    assert_eq!(s.place(1)?, (0, BAR, 5 * BAR));
    for (name, interrupt) in interrupts {
        let (from, to) = (s.lane(0, 3 * BAR)?, s.lane(1, 5 * BAR)?);
        let preview = (s.lane(1, 3 * BAR)?, s.lane(1, 7 * BAR)?);
        let sheet = s.app.lanes.get()?.sheet;
        s.pull(from, to)?;
        assert!(s.painted(preview.0, preview.1)?, "{name}: a preview");
        assert!(!s.pitches_scroll()?, "{name}: the pointer is held");
        interrupt(s)?;
        s.driver().settle()?;
        assert!(!s.painted(preview.0, preview.1)?, "{name}: it is gone");
        assert!(s.pitches_scroll()?, "{name}: the pointer is free");
        // Every proposal, also a refused one, replaces the message.
        s.app.message.set("untouched".into())?;
        // The pointer goes on and is released, as it would be by hand.
        s.pointer(s.lane(2, 7 * BAR)?, PointerKind::Move)?;
        s.pointer(s.lane(2, 7 * BAR)?, RELEASE)?;
        assert_eq!(s.app.message.get()?, "untouched", "{name}: no proposal");
        let now = s.app.lanes.get()?.sheet;
        assert_eq!(now.intervals, sheet.intervals, "{name}");
        if name == "a reordered row" {
            assert_eq!(now.row_index(RowId(0)), Some(1), "{name}");
            s.undo()?;
        }
        s.check_valid(name)?;
    }
    // Locked: selecting works as ever, also keeping a group until the
    // release, but nothing moves. Undo is the application's own decision and
    // stays available.
    let both = BTreeSet::from([IntervalId(1), IntervalId(4)]);
    s.app.selected_lanes.set(both.clone())?;
    s.driver().settle()?;
    let (from, to) = (s.lane(0, 3 * BAR)?, s.lane(0, 5 * BAR)?);
    s.drag(from, to)?;
    assert_eq!(s.place(1)?, (0, BAR, 5 * BAR));
    assert_eq!(s.app.selected_lanes.get()?, both);
    s.pointer(from, PRESS)?;
    assert_eq!(s.app.selected_lanes.get()?, both);
    s.pointer(from, RELEASE)?;
    assert_eq!(s.app.selected_lanes.get()?, BTreeSet::from([IntervalId(1)]));
    s.app.locked.set(false)?;
    s.driver().settle()?;
    s.drag(from, to)?;
    assert_eq!(s.place(1)?, (0, 3 * BAR, 7 * BAR), "and unlocked again");
    s.undo()?;
    s.undo()?;

    // The same when the release follows with no flush between. Redo moves the
    // interval by one bar and the drag would by two.
    type Between = fn(&Editor) -> Result<(), RuntimeError>;
    let changes: [(Between, i64); 2] = [(|app| app.locked.set(true), 0), (Editor::redo, 1)];
    for (change, bars) in changes {
        let (from, to) = (s.lane(0, BAR)?, s.lane(0, 3 * BAR)?);
        s.pull(from, to)?;
        // Nothing else is written from here to the release: pending updates
        // are flushed before input, which would end the gesture first.
        s.app.message.set("untouched".into())?;
        s.driver().settle()?;
        change(&s.app)?;
        s.ui.pointer_input(PointerEvent::new(to, RELEASE))?;
        s.driver().settle()?;
        let message = s.app.message.get()?;
        // Neither accepted nor refused by the document: nothing was proposed.
        let expected = if bars == 0 { "untouched" } else { "Redone" };
        assert_eq!(message, expected);
        assert_eq!(s.place(1)?, (0, bars * BAR, (bars + 4) * BAR));
        s.app.locked.set(false)?;
        s.driver().settle()?;
    }
    s.undo()?;
    assert_eq!(s.place(1)?, (0, 0, 4 * BAR));
    Ok(())
}

/// Zooming keeps the tick under the pointer, and each view has its own axis.
fn two_axes(s: &mut Session<'_>) -> Outcome {
    let primary = KeyChord::primary('z').modifiers();
    let zoom = |s: &mut Session<'_>, at: Point, by: f32| {
        s.ui.native_modifiers(primary)?;
        s.pointer(at, PointerKind::Scroll(Point::new(0.0, by)?))?;
        s.ui.native_modifiers(Modifiers::default())?;
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let scale = 200.0 / BAR as f64;
    s.app.open(IntervalId(10))?;
    s.show(AxisMapping::new((2 * BAR) as f64, scale)?)?;
    s.driver().settle()?;
    let at = s.lane(0, 3 * BAR)?;
    assert!(s.ruled(at.x() + 200.0)? && !s.ruled(at.x() + 250.0)?);
    // A slightly slanted vertical wheel scrolls the rows, not the time.
    let axis = s.axis()?;
    let wheel = PointerKind::Scroll(Point::new(0.1, 16.0)?);
    let before = s.pitch_boxes()?;
    s.pointer(s.at(View::Pitches, 3 * BAR, 40.0)?, wheel)?;
    assert_eq!(s.axis()?, axis);
    assert_ne!(s.pitch_boxes()?, before);
    zoom(s, at, -200.0)?;
    let axis = s.axis()?;
    assert!((axis.pixels_per_unit() / scale - 2.0).abs() < 1e-9);
    assert!((s.lane(0, 3 * BAR)?.x() - at.x()).abs() < 0.01);
    // Bar 4 is now 400 pixels on, and its first beat has a mark too.
    assert!(s.ruled(at.x())? && s.ruled(at.x() + 400.0)? && s.ruled(at.x() + 100.0)?);
    // The notes below keep their own axis, and zoom by themselves.
    let own = s.axis_of(View::Pitches)?;
    let at_note = s.at(View::Pitches, BAR, 40.0)?;
    zoom(s, at_note, -200.0)?;
    let zoomed = s.axis_of(View::Pitches)?;
    assert!((zoomed.pixels_per_unit() / own.pixels_per_unit() - 2.0).abs() < 1e-9);
    assert!((s.at(View::Pitches, BAR, 40.0)?.x() - at_note.x()).abs() < 0.01);
    assert_eq!(s.axis()?, axis);
    // The second eighth of the second bar is painted at that scale.
    let (from, to) = (BAR + BEAT / 2, BAR + BEAT);
    let (left, right) = (
        s.at(View::Pitches, from, 0.0)?,
        s.at(View::Pitches, to, 0.0)?,
    );
    let found = s.ui.paint()?.commands().iter().any(|command| {
        matches!(command, DrawCommand::DrawShape {
            geometry: ShapeGeometry::Rect { rect, .. }, ..
        } if rect.height() == 14.0
            && (rect.x() - left.x()).abs() < 0.6
            && (rect.x() + rect.width() - right.x()).abs() < 0.6)
    });
    assert!(found, "the notes follow their axis");
    s.press_button("fit")?;
    assert_eq!(s.axis_of(View::Pitches)?, own);
    // Zooming out near the start: time begins at zero, and the anchor gives.
    s.show(AxisMapping::new(BEAT as f64, scale)?)?;
    s.driver().settle()?;
    zoom(s, at, 400.0)?;
    assert_eq!(s.axis()?.start(), 0.0);
    Ok(())
}

/// Both bars and the middle button, in both views.
fn scrolling(s: &mut Session<'_>) -> Outcome {
    let scale = 100.0 / BAR as f64;
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.driver().settle()?;
    let width = 1000.0 - f64::from(GUTTER);
    // The content is 24 bars and scrolls 8 bars further; the notes are 8
    // bars, and scroll one further.
    let last = (32 * BAR) as f64 - width / scale;
    let views = [
        (View::Lanes, scale, last),
        (
            View::Pitches,
            2.0 * scale,
            (9 * BAR) as f64 - width / (2.0 * scale),
        ),
    ];
    for (view, scale, last) in views {
        s.show_in(view, AxisMapping::new(0.0, scale)?)?;
        s.driver().settle()?;
        let [x, y, w, h] = s.ui.bounds(&s.grid(view)?)?.ok_or("bounds")?.values();
        let (left, right) = (x + GUTTER, x + w);
        // Both overview strips pan without seeking, and preserve the grab
        // offset inside the viewport. The time scale below still seeks.
        let key = if view == View::Lanes {
            "ruler"
        } else {
            "pattern-ruler"
        };
        let ruler = s.ui.bounds(&s.find(key)?)?.ok_or("ruler")?;
        let map = |x| Point::new(x, ruler.y() + 10.);
        let position = s.position()?;
        s.pointer(map(left + 15.)?, PRESS)?;
        assert_eq!(s.axis_of(view)?.start(), 0.);
        s.pointer(map(right)?, PointerKind::Move)?;
        assert!((s.axis_of(view)?.start() - last).abs() < 1.);
        s.ui.key_input(KeyCode::Escape, KeyAction::Press)?;
        s.ui.key_input(KeyCode::Escape, KeyAction::Release)?;
        s.pointer(map(right)?, RELEASE)?;
        assert_eq!(s.axis_of(view)?.start(), 0.);
        s.pull(map(left + 15.)?, map(right)?)?;
        assert!((s.axis_of(view)?.start() - last).abs() < 1.);
        s.ui.focus(&s.grid(view)?)?;
        s.pointer(map(right)?, RELEASE)?;
        assert_eq!(s.axis_of(view)?.start(), 0.);
        s.click(map(right - 1.)?)?;
        assert!((s.axis_of(view)?.start() - last).abs() < 1.);
        s.drag(map(right - 15.)?, map(left)?)?;
        assert_eq!(s.axis_of(view)?.start(), 0.);
        assert_eq!(position, s.position()?);
        assert!(!s.app.timeline.held.any() && !s.app.pattern.held.any());
        let bar = y + h - 3.0;
        s.drag(Point::new(left + 20.0, bar)?, Point::new(right, bar)?)?;
        assert!(
            (s.axis_of(view)?.start() - last).abs() < 1.0,
            "{view:?}: to the end"
        );
        s.drag(Point::new(right - 40.0, bar)?, Point::new(left, bar)?)?;
        assert_eq!(s.axis_of(view)?.start(), 0.0, "{view:?}: and back");
        // Beside the thumb it goes there at once.
        s.click(Point::new(left + 600.0, bar)?)?;
        assert!(s.axis_of(view)?.start() > 0.0, "{view:?}: on the track");
        s.show_in(view, AxisMapping::new(0.0, scale)?)?;

        // The rows, seen in what a press finds at the same place.
        let edge = x + w - 3.0;
        let bottom = |s: &mut Session<'_>| {
            s.click(Point::new(x + 10.0, y + h - 14.0)?)?;
            Ok::<_, Box<dyn std::error::Error>>(s.app.message.get()?)
        };
        s.drag(Point::new(edge, y + 4.0)?, Point::new(edge, y + h)?)?;
        let end = match view {
            View::Lanes => "Effects",
            View::Pitches => "C2",
        };
        assert_eq!(bottom(s)?, end, "{view:?}");
        s.drag(Point::new(edge, y + h - 12.0)?, Point::new(edge, y)?)?;
        assert_ne!(bottom(s)?, end, "{view:?}");

        // The middle button moves the content with the pointer, both ways,
        // and another button does not end it.
        let axis = s.axis_of(view)?;
        let from = Point::new(x + 500.0, y + 120.0)?;
        let to = Point::new(x + 300.0, y + 80.0)?;
        let middle = PointerButton::Middle;
        s.pointer(from, PointerKind::Press(middle))?;
        s.pointer(from, PRESS)?;
        s.pointer(from, RELEASE)?;
        s.pointer(to, PointerKind::Move)?;
        assert!((s.axis_of(view)?.start() - axis.start() - 200.0 / scale).abs() < 0.01);
        let height = if view == View::Lanes { 44.0 } else { 16.0 };
        let row = ((20.0 + 40.0) / height) as usize;
        let name = s.app.view(view).0.get()?.sheet.rows[row].name.clone();
        s.pointer(to, PointerKind::Release(middle))?;
        // Released: moving on does nothing.
        s.pointer(from, PointerKind::Move)?;
        assert!((s.axis_of(view)?.start() - axis.start() - 200.0 / scale).abs() < 0.01);
        s.click(Point::new(x + 10.0, y + 20.0)?)?;
        assert_eq!(s.app.message.get()?, name, "{view:?}: the rows followed");
        s.show_in(view, AxisMapping::new(0.0, scale)?)?;
        s.driver().settle()?;
    }
    // A bar that goes away under the pointer lets go of it at once.
    let [x, y, w, h] =
        s.ui.bounds(&s.grid(View::Lanes)?)?
            .ok_or("bounds")?
            .values();
    let thumb = Point::new(x + GUTTER + 20.0, y + h - 3.0)?;
    s.pointer(thumb, PRESS)?;
    assert!(!s.pitches_scroll()?, "held");
    s.show(AxisMapping::new(0.0, 1.0 / BEAT as f64)?)?;
    s.driver().settle()?;
    assert!(s.pitches_scroll()?, "let go");
    s.pointer(Point::new(x + w / 2.0, y + 20.0)?, RELEASE)?;
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.driver().settle()?;

    // The end is the content's, so it follows an edit.
    assert_eq!(s.app.timeline.content.get()?, 24 * BAR);
    let sheet = s.app.lanes.get()?.sheet;
    let outro = sheet.intervals.iter().find(|of| of.end == 24 * BAR);
    let outro = outro.ok_or("the last interval")?;
    let edit = Edit {
        target: Target::Lanes,
        revision: s.app.lanes.get()?.revision,
        changes: vec![Change {
            id: outro.id,
            row: outro.row,
            start: outro.start,
            end: 30 * BAR,
        }],
    };
    s.app.change(|history| history.apply(&edit))??;
    s.app.timeline.scroll_to(s.ui.now(), (LENGTH - 1) as f64)?;
    assert!((s.axis()?.start() - last - (6 * BAR) as f64).abs() < 0.01);
    s.undo()?;
    assert!((s.axis()?.start() - last).abs() < 0.01, "and an undo");

    // Widening at the end: what is shown and what input uses stay one.
    s.press_button("last")?;
    s.app.timeline.scroll_to(s.ui.now(), (LENGTH - 1) as f64)?;
    s.driver().settle()?;
    s.ui.set_viewport(Viewport::new(1400.0, 720.0, 1.0)?)?;
    s.driver().settle()?;
    assert!((s.axis()?.start() - last + 400.0 / scale).abs() < 0.01);
    let head = s.playhead(View::Lanes)?.ok_or("no playhead")?;
    let at = s.axis()?.pixel(s.position()?);
    assert!((f64::from(head) - at).abs() < 0.01);
    s.press_button("fit")?;
    s.ui.set_viewport(Viewport::new(1000.0, 720.0, 1.0)?)?;
    s.press_button("first")?;

    // A cancelled overview pan preserves automatic fitting.
    let pattern =
        s.ui.bounds(&s.find("pattern-ruler")?)?
            .ok_or("pattern ruler")?;
    let map = Point::new(pattern.x() + GUTTER + 12., pattern.y() + 10.)?;
    assert!(s.app.pattern.state.get()?.fitted);
    s.pull(map, map.offset(100., 0.)?)?;
    assert!(!s.app.pattern.state.get()?.fitted);
    s.driver().key(KeyCode::Escape)?;
    s.pointer(map, RELEASE)?;
    assert!(s.app.pattern.state.get()?.fitted);

    // Escape ends a drag on the ruler, and only that.
    let [x, y, _, h] = s.ui.bounds(&s.find("ruler")?)?.ok_or("ruler")?.values();
    let at = |pixels: f32| Point::new(x + GUTTER + pixels, y + h - 16.0);
    s.app.selected_lanes.set(BTreeSet::from([IntervalId(1)]))?;
    s.pointer(at(300.0)?, PRESS)?;
    s.pointer(at(200.0)?, PointerKind::Move)?;
    assert_eq!(s.position()?, (2 * BAR) as f64);
    s.ui.key_input(KeyCode::Escape, KeyAction::Press)?;
    s.ui.key_input(KeyCode::Escape, KeyAction::Release)?;
    s.pointer(at(400.0)?, PointerKind::Move)?;
    assert_eq!(s.position()?, (2 * BAR) as f64);
    s.pointer(at(400.0)?, RELEASE)?;
    assert_eq!(s.app.selected_lanes.get()?, BTreeSet::from([IntervalId(1)]));
    s.press_button("first")?;
    // Grabbing the viewport stops following, but playback advances.
    s.app.timeline.play(s.ui.now(), (4 * BAR) as f64)?;
    s.driver().settle()?;
    let map = Point::new(x + GUTTER + 12., y + 10.)?;
    s.pointer(map, PRESS)?;
    let frozen = s.axis()?;
    let position = s.position()?;
    s.driver().advance(Duration::from_secs(2))?;
    assert!(s.position()? > position);
    assert_eq!(s.axis()?, frozen);
    s.driver().key(KeyCode::Escape)?;
    s.pointer(map, RELEASE)?;
    s.driver().advance(Duration::from_millis(300))?;
    assert!(s.axis()?.start() > frozen.start());
    s.app.timeline.pause(s.ui.now())?;
    s.press_button("first")?;
    s.driver().advance(Duration::from_secs(1))?;
    s.check_valid("after scrolling")
}

/// 120 beats per minute are 1920 ticks per second.
fn playback(s: &mut Session<'_>) -> Outcome {
    let scale = 100.0 / BAR as f64;
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.app.open(IntervalId(10))?;
    s.app.snap.set(Snap::Beat)?;
    let up = PointerKind::Scroll(Point::new(0.0, -1000.0)?);
    let lanes = s.ui.bounds(&s.grid(View::Lanes)?)?.ok_or("lanes")?;
    s.pointer(Point::new(lanes.x() + GUTTER * 0.5, lanes.y() + 12.)?, up)?;
    s.driver().settle()?;
    assert!(s.driver().quiet_for(Duration::from_secs(1))?.is_idle());

    // Steps, by the buttons and by the keys.
    s.press_button("step-forward")?;
    s.press_button("step-forward")?;
    assert_eq!(s.position()?, (2 * BEAT) as f64);
    s.press_button("step-back")?;
    assert_eq!(s.position()?, BEAT as f64);
    s.press_button("last")?;
    assert_eq!(s.position()?, (24 * BAR) as f64);
    s.driver().settle()?;
    assert!(s.playhead(View::Lanes)?.is_some(), "brought into view");
    s.press_button("first")?;
    assert_eq!((s.position()?, s.axis()?.start()), (0.0, 0.0));
    let grid = s.grid(View::Lanes)?;
    s.ui.focus(&grid)?;
    let right = KeyChord::new(
        CommandKey::Named(KeyCode::ArrowRight),
        KeyChord::primary('z').modifiers(),
    );
    s.shortcut(right, KeyCode::ArrowRight)?;
    assert_eq!(s.position()?, BEAT as f64);
    s.driver().key(KeyCode::Home)?;
    assert_eq!(s.position()?, 0.0);

    // The keys belong to a focused button, a draft and an open menu first.
    let forward = s.find("step-forward")?;
    s.ui.focus(&forward)?;
    s.driver().key(KeyCode::Space)?;
    assert_eq!(s.position()?, BEAT as f64);
    let tempo = s.find("tempo")?;
    s.ui.focus(&tempo)?;
    s.driver().key(KeyCode::F2)?;
    s.driver().key(KeyCode::Home)?;
    // A keyboard's Space carries text, which a driver's does not.
    for action in [KeyAction::Press, KeyAction::Release] {
        let mut space =
            CommandKeyInput::new(KeyCode::Space, action, CommandKey::Named(KeyCode::Space));
        space.has_text = true;
        s.ui.command_key_input(space)?;
    }
    s.driver().key(KeyCode::End)?;
    s.driver().key(KeyCode::Escape)?;
    assert_eq!(s.app.tempo.get()?, 120);
    assert_eq!(s.position()?, BEAT as f64, "after the draft");
    s.ui.focus(&grid)?;
    s.driver().key(KeyCode::F10)?;
    s.driver().key(KeyCode::Space)?;
    s.driver().key(KeyCode::End)?;
    s.driver().key(KeyCode::Escape)?;
    s.driver().key(KeyCode::Escape)?;
    assert_eq!(s.position()?, BEAT as f64);
    assert!(!s.app.timeline.playing.get()?);
    s.press_button("first")?;

    s.press_button("play")?;
    assert!(s.app.timeline.playing.get()?);
    let start = s.position()?;
    assert!(start < 100.0, "{start}");
    // The head moves first, by the same distance in every frame. The notes
    // show it at the same time of theirs, and only while they are played.
    let mut shown = Vec::new();
    for _ in 0..500 {
        s.frame()?;
        let head = s.playhead(View::Lanes)?.ok_or("no playhead")?;
        let own = s.position()? - (2 * BAR) as f64;
        let below = s.playhead(View::Pitches)?;
        assert_eq!(below.is_some(), (0.0..(8 * BAR) as f64).contains(&own));
        if let Some(below) = below {
            let expected = s.axis_of(View::Pitches)?.pixel(own);
            assert!((f64::from(below) - expected).abs() < 0.01);
        }
        let axis = s.axis()?;
        assert!((f64::from(head) - axis.pixel(s.position()?)).abs() < 0.01);
        shown.push((axis.pixel(0.0), f64::from(head)));
    }
    assert!((s.position()? - start - 10.0 * 1920.0).abs() < 0.01);
    // A frame is 38.4 ticks, which is one pixel here: first of the head over
    // the content, then of the content under the head.
    let lead = 928.0 * 0.35;
    for pair in shown.windows(2) {
        let (content, head) = (pair[0].0 - pair[1].0, pair[1].1 - pair[0].1);
        assert!((content + head - 1.0).abs() < 0.01, "{pair:?}");
        assert!(content > -1e-6 && head > -0.01, "never backwards: {pair:?}");
    }
    let (content, head) = shown.last().ok_or("frames")?;
    assert!(
        (head - lead).abs() < 0.01 && *content < -100.0,
        "it scrolled"
    );

    // A new tempo goes on from here at the new rate.
    let before = s.position()?;
    s.ui.focus(&tempo)?;
    s.driver().key(KeyCode::ArrowUp)?;
    assert_eq!(s.app.tempo.get()?, 121);
    let changed = s.position()?;
    assert!(changed >= before && changed - before < 400.0);
    for _ in 0..50 {
        s.frame()?;
    }
    assert!((s.position()? - changed - 1936.0).abs() < 0.01);

    // Scrolling by hand lets go of the head, which plays on.
    let at = s.lane(1, 0)?.y();
    let at = Point::new(600.0, at)?;
    s.pointer(at, PointerKind::Scroll(Point::new(-300.0, 0.0)?))?;
    let (axis, position) = (s.axis()?, s.position()?);
    s.frame()?;
    assert_eq!(s.axis()?, axis);
    assert!(s.position()? > position);
    // A step follows it again.
    s.press_button("step-back")?;
    for _ in 0..100 {
        s.frame()?;
    }
    let head = s.playhead(View::Lanes)?.ok_or("no playhead")?;
    assert!((f64::from(head) - lead).abs() < 0.1, "{head}");

    // Scrolled to where the head is nearer the end: it goes on, and takes the
    // view along when it gets there. A click on an interval changes nothing.
    s.app.timeline.locate(s.ui.now(), (9 * BAR) as f64)?;
    let at_end = s.position()? - 800.0 / scale;
    s.app.timeline.scroll_to(s.ui.now(), at_end)?;
    let axis = s.axis()?;
    s.frame()?;
    assert_eq!(s.axis()?, axis);
    for _ in 0..100 {
        s.frame()?;
    }
    let head = s.playhead(View::Lanes)?.ok_or("no playhead")?;
    assert!((f64::from(head) - lead).abs() < 0.1, "{head}");
    let (before, position) = (s.axis()?.start(), s.position()?);
    let passing = (before / BAR as f64).ceil() as i64 + 2;
    for lane in 0..4 {
        s.click(s.lane(lane, passing * BAR)?)?;
        s.frame()?;
    }
    let moved = (s.axis()?.start() - before, s.position()? - position);
    assert!(
        moved.0 > 100.0 && (moved.0 - moved.1).abs() < 1.0,
        "{moved:?}"
    );
    // Beyond the view it was left behind on purpose.
    s.app
        .timeline
        .scroll_to(s.ui.now(), s.position()? - 1500.0 / scale)?;
    let axis = s.axis()?;
    for _ in 0..50 {
        s.frame()?;
    }
    assert_eq!(s.axis()?, axis);
    s.press_button("step-back")?;
    for _ in 0..100 {
        s.frame()?;
    }

    // An interval is dragged over content that rests.
    let sheet = s.app.lanes.get()?.sheet;
    let axis = s.axis()?;
    let bar = (axis.start() / BAR as f64).ceil() as i64 + 1;
    let pressed = sheet.intervals.iter().find(|interval| {
        sheet.row_index(interval.row) < Some(4)
            && (interval.start..interval.end).contains(&(bar * BAR))
    });
    let pressed = pressed.ok_or("an interval in view")?;
    let lane = sheet.row_index(pressed.row).ok_or("row")? as u8;
    let from = s.lane(lane, bar * BAR + BEAT)?;
    // Until it moves, the press lets the content go on below it.
    s.app.snap.set(Snap::Off)?;
    s.pointer(from, PRESS)?;
    for _ in 0..10 {
        s.frame()?;
    }
    s.pointer(from.offset(5.0, 0.0)?, PointerKind::Move)?;
    let axis = s.axis()?;
    let position = s.position()?;
    for _ in 0..10 {
        s.frame()?;
    }
    assert_eq!(s.axis()?, axis);
    assert!(s.position()? > position);
    // Moved on while the playhead passes, by two bars exactly.
    let id = pressed.id.0;
    let (row, start, end) = s.place(id)?;
    let to = from.offset(200.0, 0.0)?;
    for x in [0.5, 1.0] {
        let x = from.x() + (to.x() - from.x()) * x;
        s.pointer(Point::new(x, from.y())?, PointerKind::Move)?;
        s.frame()?;
    }
    s.pointer(to, RELEASE)?;
    assert_eq!(s.place(id)?, (row, start + 2 * BAR, end + 2 * BAR));
    assert!(s.app.timeline.playing.get()?);
    s.undo()?;
    s.app.snap.set(Snap::Beat)?;

    // A wider window while following: the head glides on from where it is.
    s.press_button("step-back")?;
    for _ in 0..100 {
        s.frame()?;
    }
    let before = s.playhead(View::Lanes)?.ok_or("no playhead")?;
    s.ui.set_viewport(Viewport::new(1400.0, 720.0, 1.0)?)?;
    s.frame()?;
    let after = s.playhead(View::Lanes)?.ok_or("no playhead")?;
    assert!((after - before).abs() < 3.0, "{before} to {after}");
    s.ui.set_viewport(Viewport::new(1000.0, 720.0, 1.0)?)?;

    // To the end from far away: it stops there, with the head in view.
    s.press_button("first")?;
    s.frame()?;
    s.press_button("last")?;
    for _ in 0..100 {
        s.frame()?;
    }
    assert!(!s.app.timeline.playing.get()?);
    assert_eq!(s.position()?, (24 * BAR) as f64);
    assert!(s.playhead(View::Lanes)?.is_some());
    s.press_button("first")?;
    s.press_button("play")?;
    s.frame()?;

    // Pausing keeps the place and, once the light is out, stops all work.
    s.press_button("pause")?;
    assert!(!s.app.timeline.playing.get()?);
    let position = s.position()?;
    s.driver().advance(Duration::from_millis(500))?;
    assert!(s.driver().quiet_for(Duration::from_secs(1))?.is_idle());
    assert_eq!(s.position()?, position);

    // Space plays and pauses; playback ends with the content.
    s.ui.focus(&grid)?;
    s.driver().key(KeyCode::Space)?;
    assert!(s.app.timeline.playing.get()?);
    s.driver().key(KeyCode::Space)?;
    assert!(!s.app.timeline.playing.get()?);
    s.app
        .timeline
        .locate(s.ui.now(), (24 * BAR - BEAT) as f64)?;
    s.driver().key(KeyCode::Space)?;
    for _ in 0..40 {
        s.frame()?;
    }
    assert_eq!(s.position()?, (24 * BAR) as f64);
    assert!(!s.app.timeline.playing.get()?, "stopped at the end");
    s.driver().advance(Duration::from_millis(500))?;
    assert!(s.driver().quiet_for(Duration::from_secs(1))?.is_idle());
    // And play starts over.
    s.press_button("play")?;
    s.frame()?;
    assert!(s.position()? < BEAT as f64);
    s.press_button("play")?;
    assert!(!s.app.timeline.playing.get()?, "the lit button pauses");

    // The ruler moves the head to the pointer.
    s.press_button("first")?;
    let [x, y, _, h] = s.ui.bounds(&s.find("ruler")?)?.ok_or("ruler")?.values();
    s.click(Point::new(x + GUTTER + 250.0, y + h - 16.0)?)?;
    assert_eq!(s.position()?, 2.5 * BAR as f64);
    s.check_valid("after playback")
}

/// Playback lights what it passes and fades out, and a drag lifts.
fn light_and_depth(s: &mut Session<'_>) -> Outcome {
    let scale = 100.0 / BAR as f64;
    s.app.open(IntervalId(10))?;
    s.press_button("first")?;
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.app.selected_lanes.set(BTreeSet::new())?;
    s.app.selected_pitches.set(BTreeSet::new())?;
    s.driver().advance(Duration::from_secs(1))?;
    // From the top to the octaves around C4.
    let at = s.at(View::Pitches, 0, 40.0)?;
    for rows in [-100.0, 20.0] {
        s.pointer(at, PointerKind::Scroll(Point::new(0.0, rows * 16.0)?))?;
    }
    let (lanes, pitches) = (42.0, 14.0);
    assert!(s.lights(lanes)?.is_empty() && s.lights(pitches)?.is_empty());

    // Half a beat into bar 3: "Bass line" is under the head, "Intro" has
    // just been left and dims, and "Beat B" is still to come.
    s.app
        .timeline
        .locate(s.ui.now(), (2 * BAR - BEAT / 2) as f64)?;
    s.press_button("play")?;
    while s.position()? < (2 * BAR + BEAT / 2) as f64 {
        s.frame()?;
    }
    let lit = |s: &mut Session<'_>, lane: u8, bar: i64| -> Outcome<Option<f32>> {
        let at = s.lane(lane, bar * BAR)?;
        let lights = s.lights(42.0)?;
        Ok(lights
            .iter()
            .find(|(rect, _)| {
                (rect.x() - at.x()).abs() < 0.6 && rect.y() < at.y() && at.y() < rect.y() + 42.0
            })
            .map(|(_, strength)| *strength))
    };
    let (now, past) = (lit(s, 1, 2)?, lit(s, 2, 0)?);
    let (now, past) = (now.ok_or("under the head")?, past.ok_or("just left")?);
    assert!(past < now, "{past} {now}");
    assert_eq!(lit(s, 0, 4)?, None);
    assert!(!s.lights(pitches)?.is_empty());

    // The trail is below every interval, so that names stay readable.
    let scene = s.ui.paint()?;
    let place = |of: &dyn Fn(&DrawCommand) -> bool| scene.commands().iter().position(of);
    // A gradient in a rectangle is recorded as a shape.
    let trail = place(&|command| {
        matches!(command, DrawCommand::DrawShape {
            geometry: ShapeGeometry::Rect { rect, .. }, ..
        } if rect.width() == 96.0)
    });
    let body = place(&|command| {
        matches!(command, DrawCommand::DrawShape {
        geometry: ShapeGeometry::Rect { rect, .. }, ..
    } if rect.height() == 42.0)
    });
    assert!(trail.ok_or("trail")? < body.ok_or("boxes")?);
    // A new tempo does not light again what was left.
    let before = lit(s, 2, 0)?;
    let rate = crate::timebase::rate;
    s.app.timeline.set_rate(s.ui.now(), rate(240))?;
    s.ui.flush(s.ui.now())?;
    assert_eq!(lit(s, 2, 0)?, before);
    s.app.timeline.set_rate(s.ui.now(), rate(120))?;

    // Paused and resumed half way: the light turns without a jump.
    s.app.timeline.pause(s.ui.now())?;
    for _ in 0..8 {
        s.frame()?;
    }
    let half = lit(s, 1, 2)?.ok_or("still lit")?;
    assert!(half < 0.75 * now, "{half}");
    s.app.timeline.play(s.ui.now(), rate(120))?;
    s.ui.flush(s.ui.now())?;
    assert_eq!(lit(s, 1, 2)?, Some(half));
    s.frame()?;
    assert!(lit(s, 1, 2)?.ok_or("still lit")? > half);

    // Paused: it fades over a few frames, and then nothing moves.
    s.press_button("pause")?;
    s.frame()?;
    let first = lit(s, 1, 2)?.ok_or("still lit")?;
    s.frame()?;
    s.frame()?;
    let then = lit(s, 1, 2)?.ok_or("still lit")?;
    assert!(then < first, "{first} {then}");
    s.driver().advance(Duration::from_millis(500))?;
    assert!(s.lights(lanes)?.is_empty() && s.lights(pitches)?.is_empty());
    assert!(s.driver().quiet_for(Duration::from_secs(1))?.is_idle());

    // With reduced motion playback advances, but pausing leaves no fade.
    s.ui.ui_settings().set_motion(MotionPreference::Reduced)?;
    s.press_button("play")?;
    s.frame()?;
    assert!(!s.lights(lanes)?.is_empty());
    s.ui.ui_settings().set_motion(MotionPreference::Full)?;
    s.driver().settle()?;
    assert_eq!(s.app.timeline.view(s.ui.now())?.light, 1.);
    s.press_button("pause")?;
    s.frame()?;
    s.ui.ui_settings().set_motion(MotionPreference::Reduced)?;
    s.driver().settle()?;
    assert!(s.lights(lanes)?.is_empty() && s.lights(pitches)?.is_empty());
    s.ui.ui_settings().set_motion(MotionPreference::Full)?;
    s.driver().settle()?;
    assert!(
        s.lights(lanes)?.is_empty(),
        "a finished fade must not resume"
    );
    assert!(s.driver().quiet_for(Duration::from_secs(1))?.is_idle());

    // A dragged interval leaves its outline, and is drawn after the others.
    let last = |s: &mut Session<'_>| -> Outcome<Option<Rect>> {
        Ok(s.ui
            .paint()?
            .commands()
            .iter()
            .rev()
            .find_map(|command| match command {
                DrawCommand::DrawShape {
                    geometry: ShapeGeometry::Rect { rect, .. },
                    ..
                } if rect.height() == 42.0 => Some(*rect),
                _ => None,
            }))
    };
    let (from, to) = (s.lane(0, BAR)?, s.lane(0, 2 * BAR)?);
    s.pull(from, to)?;
    let (left, right) = (s.lane(0, 0)?, s.lane(0, 4 * BAR)?);
    assert!(s.painted(left, right)?, "where it came from");
    let top = last(s)?.ok_or("boxes")?;
    assert!((top.x() - s.lane(0, BAR)?.x()).abs() < 0.6, "{top:?}");
    s.driver().key(KeyCode::Escape)?;
    s.pointer(to, RELEASE)?;
    let top = last(s)?.ok_or("boxes")?;
    assert!((top.x() - s.lane(0, BAR)?.x()).abs() > 1.0, "put back");
    s.check_valid("after the light")
}

/// A double click opens the notes of an interval, with edits and undo.
fn patterns(s: &mut Session<'_>) -> Outcome {
    let scale = 60.0 / BAR as f64;
    s.app.open(IntervalId(10))?;
    s.press_button("first")?;
    s.show(AxisMapping::new(0.0, scale)?)?;
    s.app.snap.set(Snap::Sixteenth)?;
    s.driver().advance(Duration::from_secs(1))?;
    assert_eq!(s.app.opened.get()?.label, "Arpeggio");
    // Two clicks apart only select; two in a row open.
    let solo = s.lane(3, 10 * BAR)?;
    s.click(solo)?;
    s.driver().advance(Duration::from_secs(2))?;
    s.click(solo)?;
    assert_eq!(s.app.opened.get()?.label, "Arpeggio");
    s.driver().advance(Duration::from_secs(2))?;
    s.click(solo)?;
    s.click(solo)?;
    let opened = s.app.opened.get()?;
    assert_eq!(
        (opened.label.as_str(), opened.detail.as_str()),
        ("Solo", "Lead · bars 9–12 · 20 notes")
    );
    // Two beside each other are on two intervals: "Beat" and "Beat B".
    s.driver().advance(Duration::from_secs(2))?;
    let edge = s.lane(0, 4 * BAR)?;
    s.click(edge.offset(-1.0, 0.0)?)?;
    s.click(edge.offset(1.0, 0.0)?)?;
    assert_eq!(s.app.open.get()?, IntervalId(9));
    // Enter does too.
    s.click(s.lane(1, 7 * BAR)?)?;
    s.driver().key(KeyCode::Enter)?;
    assert_eq!(s.app.open.get()?, IntervalId(5));

    // "Fill" opens as a whole: two bars over the width, less a margin. Its
    // first note is G2, the root of the seventh bar, at the start.
    let axis = s.axis_of(View::Pitches)?;
    assert!((axis.pixel((2 * BAR) as f64) - (928.0 - 8.0)).abs() < 0.01);
    let note = s.app.pitches.get()?.sheet.intervals[0].clone();
    let boxed = s.note_box(&note)?;
    let grab = Point::new(boxed.x() + 30.0, boxed.y() + 7.0)?;
    let step = (axis.pixels_per_unit() * SIXTEENTH as f64) as f32;
    s.drag(grab, grab.offset(2.0 * step, -16.0)?)?;
    let fill = s.interval(5)?;
    let inner = fill.inner.ok_or("notes")?;
    let moved = inner.interval(note.id).ok_or("the note")?;
    assert_eq!(moved.start, 2 * SIXTEENTH);
    assert_eq!(moved.row, RowId(note.row.0 + 1));
    // Taking it back shows the notes it belongs to.
    s.app.open(IntervalId(9))?;
    s.driver().settle()?;
    s.undo()?;
    assert_eq!(s.app.open.get()?, IntervalId(5));
    assert_eq!(s.app.pitches.get()?.sheet.interval(note.id), Some(&note));

    // Moving the interval takes the notes along, and the title follows.
    let (from, to) = (s.lane(1, 7 * BAR)?, s.lane(1, 9 * BAR)?);
    s.drag(from, to)?;
    assert_eq!(s.app.range.get()?, (8 * BAR, 10 * BAR));
    assert_eq!(s.app.opened.get()?.detail, "Bass · bars 9–10 · 10 notes");
    s.undo()?;
    // Made shorter, it keeps the notes that are not played any more.
    let end = s.lane(1, 8 * BAR)?;
    let edge = end.offset(-2.0, 0.0)?;
    s.drag(edge, edge.offset(-60.0, 0.0)?)?;
    assert_eq!(s.app.opened.get()?.detail, "Bass · bar 7 · 5 notes");
    assert_eq!(s.app.pitches.get()?.sheet.intervals.len(), 10);
    s.undo()?;
    s.check_valid("after opening patterns")
}

/// Help, velocity and the notes of other lanes.
fn notes_at_hand(s: &mut Session<'_>) -> Outcome {
    let help = |s: &Session<'_>| -> Option<String> {
        let found = s.ui.inspect();
        let panel = found
            .components
            .iter()
            .find(|of| of.key == "help" && of.visible)?;
        let text = found
            .components
            .iter()
            .find(|of| of.parent == Some(panel.id))?;
        match text.details.properties.get("text")? {
            InspectValue::Text(text) => Some(text.clone()),
            _ => None,
        }
    };
    let note = s.app.pitches.get()?.sheet.intervals[0].clone();
    s.app.selected_pitches.set(BTreeSet::new())?;
    s.driver().settle()?;
    let boxed = s.note_box(&note)?;
    let rim = |s: &mut Session<'_>| -> Outcome<bool> {
        Ok(s.ui.paint()?.commands().iter().any(|cmd| {
            matches!(cmd,
            DrawCommand::DrawShadow {caster: ShadowCaster::InnerShape {rect, ..}, ..}
            if *rect == boxed)
        }))
    };
    assert!(!rim(s)?);
    let on = Point::new(boxed.x() + 20.0, boxed.y() + 7.0)?;
    s.pointer(on, PointerKind::Move)?;
    s.driver().advance(Duration::from_millis(400))?;
    assert_eq!(help(s), None, "not yet");
    s.driver().advance(Duration::from_millis(200))?;
    let text = "F2 · 1.1.1 · 3/16\nVelocity 112";
    assert_eq!(help(s).as_deref(), Some(text));
    assert!(s.driver().quiet_for(Duration::from_secs(1))?.is_idle());
    // It stands beside the note, not beside the whole view.
    let grid = s.grid(View::Pitches)?;
    let panel = s.ui.find_descendant(&grid, "help")?.ok_or("help")?;
    let [px, py, pw, ph] = s.ui.bounds(&panel)?.ok_or("help")?.values();
    let apart = |from: f32, long: f32, of: f32, tall: f32| (of - from - long).max(from - of - tall);
    let gap = apart(px, pw, boxed.x(), boxed.width()).max(apart(py, ph, boxed.y(), 14.0));
    assert!((0.0..20.0).contains(&gap), "{gap}");
    // Sliding straight to another note reuses the visible panel.
    let second = s.app.pitches.get()?.sheet.intervals[1].clone();
    let next = s.note_box(&second)?;
    s.pointer(
        Point::new(next.x() + next.width() / 2.0, next.y() + 7.0)?,
        PointerKind::Move,
    )?;
    let other = help(s).ok_or("second note help")?;
    assert_ne!(other, text);
    s.pointer(on, PointerKind::Move)?;
    assert_eq!(help(s).as_deref(), Some(text));
    // A press takes it away, until the pointer comes back.
    s.click(on)?;
    assert!(rim(s)?, "selection emphasizes the note");
    s.driver().advance(Duration::from_secs(1))?;
    assert_eq!(help(s), None);
    s.pointer(on.offset(0.0, 30.0)?, PointerKind::Move)?;
    s.pointer(on, PointerKind::Move)?;
    s.driver().advance(Duration::from_secs(1))?;
    assert_eq!(help(s).as_deref(), Some(text));
    // A press before it shows keeps it away as well.
    s.pointer(on.offset(0.0, 30.0)?, PointerKind::Move)?;
    s.pointer(on, PointerKind::Move)?;
    s.driver().advance(Duration::from_millis(400))?;
    s.click(on)?;
    s.driver().advance(Duration::from_secs(1))?;
    assert_eq!(help(s), None);
    // On to an interval of the lanes; help there waits anew.
    s.pointer(s.lane(3, 10 * BAR)?, PointerKind::Move)?;
    assert_eq!(help(s), None);
    s.driver().advance(Duration::from_secs(1))?;
    let text = "Solo · Lead\nbars 9–12 · 20 notes\nDouble-click to open";
    assert_eq!(help(s).as_deref(), Some(text));
    // A resize clips the interval at the right edge. Without a pointer
    // move the panel must already be centered on the remaining portion.
    let lanes = s.grid(View::Lanes)?;
    let tip = s.ui.find_descendant(&lanes, "help")?.ok_or("lane help")?;
    let width = s.ui.bounds(&lanes)?.ok_or("lane grid")?.width();
    let right = s.lane(3, 10 * BAR)?.x() + 70.0;
    s.resize(right, 720.0)?;
    let panel = s.ui.bounds(&tip)?.ok_or("resized help")?;
    let center = (s.lane(3, 8 * BAR)?.x() + right) / 2.0;
    assert!((panel.x() + panel.width() / 2.0 - center).abs() < 0.5);
    s.resize(width, 720.0)?;
    s.pointer(Point::new(400.0, 8.0)?, PointerKind::Move)?;
    assert_eq!(help(s), None, "gone with the pointer");

    // The stem of the first note, dragged up by a tenth of the range.
    let level = |s: &Session<'_>, index: usize| -> Outcome<u8> {
        Ok(s.app.pitches.get()?.sheet.intervals[index].level)
    };
    let [x, y, _, h] = s.ui.bounds(&s.find("levels")?)?.ok_or("levels")?.values();
    let tall = h - 14.0;
    let head = Point::new(x + GUTTER + 2.0, y + 7.0 + tall * (1.0 - 112.0 / 127.0))?;
    let up = |by: f32| head.offset(0.0, -tall * by);
    s.app.selected_pitches.set(BTreeSet::new())?;
    s.pull(head, up(-0.5)?)?;
    assert_eq!(level(s, 0)?, 112, "nothing is decided yet");
    s.driver().key(KeyCode::Escape)?;
    s.pointer(up(-0.5)?, RELEASE)?;
    assert_eq!(level(s, 0)?, 112);
    s.drag(head, up(-0.5)?)?;
    assert_eq!((level(s, 0)?, level(s, 1)?), (48, 72));
    assert_eq!(s.app.message.get()?, "Velocity 48");
    s.undo()?;
    // A selection changes by the same amount, as one step, to its limits.
    let notes = s.app.pitches.get()?.sheet;
    let both = BTreeSet::from([notes.intervals[0].id, notes.intervals[1].id]);
    s.app.selected_pitches.set(both)?;
    s.drag(head, up(0.2)?)?;
    assert_eq!((level(s, 0)?, level(s, 1)?), (127, 72 + 25));
    s.undo()?;
    assert_eq!((level(s, 0)?, level(s, 1)?), (112, 72));
    s.app.locked.set(true)?;
    s.drag(head, up(0.2)?)?;
    assert_eq!(level(s, 0)?, 112, "locked");
    s.app.locked.set(false)?;
    s.driver().settle()?;
    // Also when the lock comes just before the release.
    s.pull(head, up(0.1)?)?;
    s.app.locked.set(true)?;
    s.ui.pointer_input(PointerEvent::new(up(0.1)?, RELEASE))?;
    s.driver().settle()?;
    assert_eq!(level(s, 0)?, 112, "locked during the drag");
    s.app.locked.set(false)?;

    // Undone during another drag: wherever that is released, it is over.
    s.driver().settle()?;
    s.drag(head, up(-0.5)?)?;
    let low = up(-0.5)?;
    for outside in [false, true] {
        s.pull(low, up(0.0)?)?;
        assert!(s.app.pattern.held.any());
        s.undo()?;
        assert!(!s.app.pattern.held.any());
        let end = if outside { s.lane(0, 0)? } else { up(-0.2)? };
        s.pointer(end, PointerKind::Move)?;
        s.pointer(end, RELEASE)?;
        assert_eq!(level(s, 0)?, 112);
        assert!(s.app.can_redo.get()?, "nothing new was done");
        s.app.redo()?;
        s.driver().settle()?;
        assert_eq!(level(s, 0)?, 48);
    }
    s.undo()?;

    // Switches: the notes of other patterns, and the velocity.
    assert!(!s.app.pitches.get()?.ghosts.is_empty());
    s.press_button("ghosts")?;
    assert!(s.app.pitches.get()?.ghosts.is_empty());
    s.press_button("ghosts")?;
    assert!(!s.app.pitches.get()?.ghosts.is_empty());
    let tall = |s: &Session<'_>| -> Outcome<f32> {
        let bounds = s.ui.bounds(&s.grid(View::Pitches)?)?;
        Ok(bounds.ok_or("bounds")?.height())
    };
    let before = tall(s)?;
    s.press_button("velocity")?;
    assert_eq!(tall(s)?, before + 56.0);
    s.press_button("velocity")?;
    assert_eq!(tall(s)?, before);
    s.check_valid("after the notes")
}

/// What the lower view does while its notes are played, and while not.
fn following(s: &mut Session<'_>) -> Outcome {
    let run_to = |s: &mut Session<'_>, position: i64| -> Outcome {
        // Far longer than any of the runs here.
        for _ in 0..2000 {
            if s.position()? >= position as f64 {
                return Ok(());
            }
            s.frame()?;
        }
        let playing = s.app.timeline.playing.get()?;
        panic!("{} of {position}, playing: {playing}", s.position()?);
    };
    let locate = |s: &mut Session<'_>, position: i64| -> Outcome {
        s.app.timeline.locate(s.ui.now(), position as f64)?;
        s.driver().settle()?;
        Ok(())
    };
    // "Fill" is bars 7 and 8, and playback starts half a bar before them.
    assert_eq!(s.app.open.get()?, IntervalId(5));
    s.app.selected_pitches.set(BTreeSet::new())?;
    locate(s, 6 * BAR - BAR / 2)?;
    let away = |s: &Session<'_>| -> Outcome<f32> { Ok(s.app.pattern.view(s.ui.now())?.away) };
    assert_eq!(away(s)?, 0.0, "at rest it has its color");
    assert_eq!(s.playhead(View::Pitches)?, None);
    s.press_button("play")?;
    run_to(s, 6 * BAR - BEAT)?;
    assert_eq!(away(s)?, 1.0);
    assert_eq!(s.playhead(View::Pitches)?, None);
    assert!(s.lights(14.0)?.is_empty());
    // The color comes back ahead of the head, and is there when it arrives.
    run_to(s, 6 * BAR - BEAT / 4)?;
    assert!((0.1..0.9).contains(&away(s)?));
    run_to(s, 6 * BAR + 20)?;
    assert_eq!(away(s)?, 0.0);
    let head = s.playhead(View::Pitches)?.ok_or("the head")?;
    assert!(head < 20.0, "{head}");
    // A ring leaves the struck note: a border that is wider than the note.
    let note = s.app.pitches.get()?.sheet.intervals[0].clone();
    let ring = |s: &mut Session<'_>| -> Outcome<Option<f32>> {
        let boxed = s.note_box(&note)?;
        let scene = s.ui.paint()?;
        Ok(scene.commands().iter().find_map(|command| match command {
            DrawCommand::DrawShape {
                geometry: ShapeGeometry::Rect { rect, .. },
                ..
            } if rect.x() < boxed.x()
                && rect.y() < boxed.y()
                && (rect.y() + rect.height() / 2.0 - boxed.y() - 7.0).abs() < 0.1
                && rect.height() < 40.0 =>
            {
                Some(rect.height())
            }
            _ => None,
        }))
    };
    let first = ring(s)?.ok_or("a ring")?;
    s.frame()?;
    s.frame()?;
    assert!(ring(s)?.ok_or("still a ring")? > first);
    run_to(s, 6 * BAR + BEAT)?;
    assert_eq!(ring(s)?, None);
    // Paused in the middle of it, the ring goes out with the light.
    locate(s, 6 * BAR + 100)?;
    assert!(ring(s)?.is_some());
    s.press_button("pause")?;
    let faded = |s: &Session<'_>| -> Outcome<f32> {
        let view = s.app.pattern.view(s.ui.now())?;
        Ok(view.struck(0).map_or(0.0, |(_, shown)| shown))
    };
    let whole = faded(s)?;
    for _ in 0..8 {
        s.frame()?;
    }
    assert!((0.1..0.7).contains(&(faded(s)? / whole)));
    s.press_button("play")?;

    // A manual pan directly from Fit takes precedence over following.
    s.press_button("fit")?;
    s.app.pattern.scroll_to(s.ui.now(), 300.0)?;
    s.frame()?;
    assert_eq!(s.axis_of(View::Pitches)?.start(), 300.0);
    // A zoomed pattern starts scrolling before the first bar leaves the
    // viewport. The painted head stays at the same lead as on the lanes.
    let scale = 928.0 / BAR as f64;
    s.show_in(View::Pitches, AxisMapping::new(0.0, scale)?)?;
    run_to(s, 6 * BAR + 2 * BEAT)?;
    let start = s.axis_of(View::Pitches)?.start();
    assert!(start > 0.0);
    let anchor = s.app.pattern.state.get()?;
    for _ in 0..5 {
        let before = s.axis_of(View::Pitches)?.start();
        let tick = s.position()?;
        s.frame()?;
        let after = s.axis_of(View::Pitches)?.start();
        assert!(after > before && (after - before - (s.position()? - tick)).abs() < 0.01);
        let head = s.playhead(View::Pitches)?.ok_or("pattern head")?;
        assert!((head - 928.0 * 0.35).abs() < 1.0, "{head}");
    }
    assert_eq!(s.app.pattern.state.get()?, anchor);
    let before = s.axis_of(View::Pitches)?;
    s.press_button("pause")?;
    s.frame()?;
    assert_eq!(s.axis_of(View::Pitches)?, before);
    s.press_button("play")?;
    // Scrolled ahead by hand, it waits there.
    locate(s, 6 * BAR + 3 * BEAT)?;
    s.show_in(View::Pitches, AxisMapping::new(0.0, scale)?)?;
    s.app.pattern.scroll_to(s.ui.now(), BAR as f64)?;
    run_to(s, 7 * BAR - BEAT / 4)?;
    assert_eq!(s.axis_of(View::Pitches)?.start(), BAR as f64);
    // Following resumes near the right edge after a manual scroll.
    locate(s, 6 * BAR + 3 * BEAT)?;
    s.show_in(View::Pitches, AxisMapping::new(0.0, scale)?)?;
    s.app.pattern.scroll_to(s.ui.now(), 400.0)?;
    let first = s.at(View::Pitches, BAR, 40.0)?;
    s.click(first)?;
    run_to(s, 7 * BAR + BEAT)?;
    let start = s.axis_of(View::Pitches)?.start();
    let view = s.app.pattern.view(s.ui.now())?;
    let lead = s.app.pattern.width.get()? * 0.35;
    assert!(
        (view.axis.pixel(view.position) - lead).abs() < 12.0,
        "{start}"
    );
    // A held edit stops the notes even as playback crosses the right edge.
    let hold = s.app.pattern.held.hold();
    s.app.pattern.hold(s.ui.now(), view.axis)?;
    run_to(s, 8 * BAR - BEAT / 4)?;
    assert_eq!(s.axis_of(View::Pitches)?, view.axis);
    drop(hold);
    run_to(s, 8 * BAR + BEAT / 4)?;
    let end = s.axis_of(View::Pitches)?;
    assert!(end.start() > start);
    s.frame()?;
    assert_eq!(s.axis_of(View::Pitches)?, end, "the pattern has ended");
    s.press_button("fit")?;

    // Its ruler moves the playhead of both.
    s.press_button("pause")?;
    let ruler = s.find("pattern-ruler")?;
    let [_, y, _, h] = s.ui.bounds(&ruler)?.ok_or("ruler")?.values();
    let at = s.at(View::Pitches, BAR, 0.0)?;
    s.click(Point::new(at.x(), y + h - 16.0)?)?;
    assert!((s.position()? - (7 * BAR) as f64).abs() < 1.0);
    s.drag(
        Point::new(at.x(), y + h - 16.0)?,
        Point::new(2000.0, y + h - 16.0)?,
    )?;
    assert_eq!(s.position()?, (8 * BAR - 1) as f64, "held inside it");

    // Following opens what the lane plays next, and not before.
    let bass_line = IntervalId(4);
    s.app.open(bass_line)?;
    locate(s, 5 * BAR)?;
    s.press_button("play")?;
    run_to(s, 6 * BAR + 100)?;
    assert_eq!(s.app.open.get()?, bass_line, "it does not follow");
    s.press_button("pause")?;
    s.press_button("follow")?;
    locate(s, 5 * BAR)?;
    s.press_button("play")?;
    run_to(s, 6 * BAR - 100)?;
    assert_eq!(s.app.open.get()?, bass_line);
    run_to(s, 6 * BAR + 100)?;
    assert_eq!(s.app.open.get()?, IntervalId(5));
    // Opened by hand, another one stays until the next is reached.
    s.app.open(bass_line)?;
    run_to(s, 7 * BAR)?;
    assert_eq!(s.app.open.get()?, bass_line);
    // A drag among the notes is not taken away.
    locate(s, 5 * BAR)?;
    s.frame()?;
    let note = s.app.pitches.get()?.sheet.intervals[0].clone();
    let boxed = s.note_box(&note)?;
    let on = Point::new(boxed.x() + 10.0, boxed.y() + 7.0)?;
    s.pull(on, on.offset(40.0, 0.0)?)?;
    run_to(s, 6 * BAR + 100)?;
    assert_eq!(s.app.open.get()?, bass_line, "held");
    s.driver().key(KeyCode::Escape)?;
    s.pointer(on, RELEASE)?;
    s.frame()?;
    assert_eq!(s.app.open.get()?, IntervalId(5), "and then it goes on");
    // Nor is one on its ruler, or dragging the view or a bar of it.
    let [x, y, w, h] =
        s.ui.bounds(&s.grid(View::Pitches)?)?
            .ok_or("bounds")?
            .values();
    let middle = PointerButton::Middle;
    let drags = [
        (Point::new(x + 400.0, y + 40.0)?, middle),
        (
            Point::new(x + w - 3.0, y + h / 2.0)?,
            PointerButton::Primary,
        ),
        (Point::new(x + 400.0, y - 12.0)?, middle),
    ];
    for (at, button) in drags {
        s.app.open(bass_line)?;
        locate(s, 5 * BAR + 3 * BEAT)?;
        s.pointer(at, PointerKind::Press(button))?;
        run_to(s, 6 * BAR + 100)?;
        assert_eq!(s.app.open.get()?, bass_line, "{at:?}");
        s.pointer(at, PointerKind::Release(button))?;
        s.frame()?;
        assert_eq!(s.app.open.get()?, IntervalId(5), "{at:?}");
    }
    s.press_button("follow")?;
    s.press_button("pause")?;

    // A fitted pattern is all in view, however long it is.
    let outro = s.interval(16)?;
    let edit = Edit {
        target: Target::Lanes,
        revision: s.app.lanes.get()?.revision,
        changes: vec![Change {
            id: outro.id,
            row: outro.row,
            start: 0,
            end: LENGTH,
        }],
    };
    s.app.change(|history| history.apply(&edit))??;
    s.app.open(outro.id)?;
    s.press_button("fit")?;
    let end = s.axis_of(View::Pitches)?.pixel(LENGTH as f64);
    assert!((end - 920.0).abs() < 0.01, "{end}");
    s.undo()?;
    s.driver().advance(Duration::from_secs(1))?;
    assert!(s.driver().quiet_for(Duration::from_secs(1))?.is_idle());
    s.check_valid("after following")
}

/// Names stay readable on every color, however lit or selected.
fn readable_names(s: &Session<'_>) -> Outcome {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let theme = s.ui.theme().palette(mode)?;
        let (base, ink) = (
            theme.color(ColorRole::Background),
            theme.color(ColorRole::OnSurface),
        );
        let dark = mode == ThemeMode::Dark;
        let (white, _) = look::keys(dark, base, ink)?;
        let name = OpaqueColor::try_from(if dark { base } else { ink })?;
        let accents = (0..8).map(|lane| look::lane_accent(RowId(lane)));
        for accent in accents.chain([Some(theme.color(ColorRole::Primary))]) {
            let accent = accent.ok_or("a lane without a color")?;
            for lit in [0.0, look::KEY_GLOW] {
                let key = OpaqueColor::try_from(white.mix(accent, lit)?)?;
                let ratio = key.contrast_ratio(name);
                assert!(ratio >= 4.5, "{mode:?} {accent} on a key: {ratio}");
            }
            for (selected, lit) in [(false, 0.0), (true, 0.0), (false, 1.0), (true, 1.0)] {
                let (upper, lower) = look::strength(mode == ThemeMode::Dark, selected, lit);
                for part in [upper, lower] {
                    let fill = OpaqueColor::try_from(base.mix(accent, part)?)?;
                    let ratio = fill.contrast_ratio(OpaqueColor::try_from(ink)?);
                    assert!(ratio >= 4.5, "{mode:?} {accent} {part}: {ratio}");
                }
            }
        }
    }
    Ok(())
}
