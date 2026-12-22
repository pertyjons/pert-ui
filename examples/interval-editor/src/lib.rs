//! Intervals on rows: patterns on lanes, and the notes inside one of them,
//! edited by the same custom component.
mod demo;
mod geometry;
mod grid;
mod lanes;
mod levels;
mod look;
mod model;
#[cfg(feature = "native")]
mod session;
mod timebase;
mod timeline;
mod title;

use demo::note_name;
use geometry::Hit;
use grid::{Host, IntervalGrid};
use levels::Levels;
use model::{History, Interval, IntervalId, RowId, Sheet, Snapshot, Target, View};
use pert_ui::{windowing::*, *};
use pert_ui_material_icons::MaterialIcons;
use std::{
    cell::{OnceCell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    time::Duration,
};
use timebase::{BAR, BEAT, LENGTH, SIXTEENTH, Snap};
use timeline::{Held, Link, PositionReadout, Ruler, State, Timeline};
use title::{Opened, Title};

type Result<T = ()> = std::result::Result<T, RuntimeError>;

/// How many bars a page command moves.
const PAGE: i64 = 4;
const LANE_HEIGHT: f32 = 44.0;
const PITCH_HEIGHT: f32 = 16.0;

struct Editor {
    history: RefCell<History>,
    lanes: Signal<Snapshot>,
    pitches: Signal<Snapshot>,
    selected_lanes: Signal<BTreeSet<IntervalId>>,
    selected_pitches: Signal<BTreeSet<IntervalId>>,
    timeline: Rc<Timeline>,
    /// The interval whose notes the lower view shows, and where it is.
    open: Signal<IntervalId>,
    opened: Signal<Opened>,
    range: Signal<(i64, i64)>,
    /// The lower view's own axis, linked to the playhead of `timeline`.
    pattern: Timeline,
    ghosts: Signal<bool>,
    velocity: Signal<bool>,
    follow: Signal<bool>,
    snap: Signal<Snap>,
    locked: Signal<bool>,
    /// Beats per minute.
    tempo: Signal<i64>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    message: Signal<String>,
    material_icons: MaterialIcons,
    root: OnceCell<WidgetId>,
}

impl Editor {
    /// The document, the selection and the name of a view.
    fn view(
        &self,
        view: View,
    ) -> (
        &Signal<Snapshot>,
        &Signal<BTreeSet<IntervalId>>,
        &'static str,
    ) {
        match view {
            View::Lanes => (&self.lanes, &self.selected_lanes, "Lanes"),
            View::Pitches => (&self.pitches, &self.selected_pitches, "Pitches"),
        }
    }

    /// Changes the document and shows the result. Both views get the new
    /// revision, which ends a gesture begun on the previous document.
    fn change<T>(&self, change: impl FnOnce(&mut History) -> T) -> Result<T> {
        let mut history = self.history.borrow_mut();
        let result = change(&mut history);
        let (undo, redo) = (history.can_undo(), history.can_redo());
        drop(history);
        self.refresh()?;
        self.can_undo.set(undo)?;
        self.can_redo.set(redo)?;
        Ok(result)
    }

    /// Shows the document as it is, and the open interval's part of it.
    fn refresh(&self) -> Result {
        let history = self.history.borrow();
        let id = self.open.get()?;
        let lanes = history.snapshot(Target::Lanes);
        let mut pitches = history.snapshot(Target::Notes(id));
        if self.ghosts.get()? {
            pitches.ghosts = Rc::new(history.ghosts(id, demo::DRUMS));
        }
        drop(history);
        if let Some(interval) = lanes.sheet.interval(id) {
            let opened = describe_opened(&lanes, interval);
            self.range.set((interval.start, interval.end))?;
            self.pattern.content.set(notes_end(interval, &pitches))?;
            self.opened.set(opened)?;
        }
        self.timeline.content.set(content_end(&lanes))?;
        self.lanes.set(lanes)?;
        self.pitches.set(pitches)
    }

    /// Opens the notes of an interval in the lower view.
    fn open(&self, id: IntervalId) -> Result {
        if self.open.get()? == id {
            return Ok(());
        }
        self.open.set(id)?;
        self.selected_pitches.set(BTreeSet::new())?;
        self.pattern.state.update(State::restart)?;
        self.refresh()
    }
    /// Opens the first selected interval of the lanes.
    fn open_selected(&self) -> Result {
        match self.selected_lanes.get()?.first() {
            Some(id) => self.open(*id),
            None => self.message.set("Select an interval in a lane".into()),
        }
    }

    /// A step back or on. One among notes shows the notes it changed.
    fn travel(&self, step: fn(&mut History) -> Option<Target>, done: &str) -> Result {
        let Some(target) = self.change(step)? else {
            return Ok(());
        };
        if let Target::Notes(id) = target {
            self.open(id)?;
        }
        self.message.set(done.into())
    }
    fn undo(&self) -> Result {
        self.travel(History::undo, "Undone")
    }
    fn redo(&self) -> Result {
        self.travel(History::redo, "Redone")
    }

    /// Moves the lane of the first selected interval one step down.
    fn move_lane_down(&self) -> Result {
        let sheet = self.lanes.get()?.sheet;
        let selected = self.selected_lanes.get()?;
        let Some(interval) = sheet.intervals.iter().find(|i| selected.contains(&i.id)) else {
            return self.message.set("Select an interval in a lane".into());
        };
        let moved = self.change(|history| history.move_lane_down(interval.row))?;
        self.message.set(
            if moved {
                "Moved the lane down"
            } else {
                "The lane is already last"
            }
            .into(),
        )
    }

    fn page(&self, now: Duration, pages: i64) -> Result {
        let start = self.timeline.view(now)?.axis.start();
        let start = start + (pages * PAGE * BAR) as f64;
        self.timeline.scroll_to(now, start)
    }

    fn play(&self, now: Duration) -> Result {
        self.timeline.play(now, timebase::rate(self.tempo.get()?))
    }
    fn toggle_playback(&self, now: Duration) -> Result {
        if self.timeline.view(now)?.playing {
            self.timeline.pause(now)
        } else {
            self.play(now)
        }
    }
    /// Moves the playhead one snapping step.
    fn step(&self, now: Duration, forward: bool) -> Result {
        let position = self.timeline.view(now)?.position;
        let next = self.snap.get()?.beside(position, forward);
        self.timeline.locate(now, next as f64)
    }
    fn first(&self, now: Duration) -> Result {
        self.timeline.locate(now, 0.0)
    }
    /// To the end of the last interval.
    fn last(&self, now: Duration) -> Result {
        self.timeline
            .locate(now, self.timeline.content.get()? as f64)
    }

    /// The playback controls on the menu bar.
    fn transport(self: &Rc<Self>) -> Result<Row> {
        let button = |key: &str, icon: Icon, name, run: fn(&Self, Duration) -> Result| {
            let app = self.clone();
            let button = Button::icon(icon, name, move |cx| run(&app, cx.now()));
            Element::new(key, button.frameless())
        };
        let app = self.clone();
        // Lit while playing, and pressing it again pauses.
        let play = InlineToggle::new(self.timeline.playing.clone(), "Play")
            .icon(Icon::PlayArrow)
            .on_change(move |cx, playing| {
                if playing {
                    app.play(cx.now())
                } else {
                    app.timeline.pause(cx.now())
                }
            });
        let timeline = self.timeline.clone();
        let tempo = InlineInteger::new(self.tempo.clone())
            .range(20, 300)
            .map_err(ApplicationError::new)?
            .label("Tempo")
            .unit("BPM")
            .on_save(move |cx, tempo| timeline.set_rate(cx.now(), timebase::rate(tempo)));
        Ok(Row::new([
            button("first", Icon::First, "First step", Self::first),
            button("step-back", Icon::Previous, "Previous step", |app, now| {
                app.step(now, false)
            }),
            Element::new("play", play),
            button("pause", Icon::Pause, "Pause", |app, now| {
                app.timeline.pause(now)
            }),
            button("step-forward", Icon::Next, "Next step", |app, now| {
                app.step(now, true)
            }),
            button("last", Icon::Last, "Last step", Self::last),
            Element::new("tempo", tempo),
            Element::new(
                "position",
                PositionReadout::new((*self.timeline).clone(), timebase::clock),
            ),
        ])
        .align(Align::Center)
        .gap(Length::from(4)))
    }

    /// Says in the status line what was pressed.
    fn describe(&self, view: View, hit: Hit) -> Result {
        let Snapshot { sheet, lane, .. } = self.view(view).0.get()?;
        let row = |id| match view {
            View::Lanes => row_name(&sheet, id).to_owned(),
            View::Pitches => note_name(lane, id),
        };
        self.message.set(match hit {
            Hit::Interval { id, .. } => match sheet.interval(id) {
                Some(interval) => format!(
                    "{}  {} to {}",
                    match view {
                        View::Lanes => interval.label.clone(),
                        View::Pitches => row(interval.row),
                    },
                    timebase::position(interval.start),
                    timebase::position(interval.end)
                ),
                None => String::new(),
            },
            Hit::Cell { row: id, tick } => format!("{}  {}", row(id), timebase::position(tick)),
            Hit::Gutter(id) => row(id),
            Hit::Outside => String::new(),
        })
    }

    fn grid(self: &Rc<Self>, view: View) -> Result<IntervalGrid> {
        let (source, selection, name) = self.view(view);
        let (snap, pressed, edit, open) =
            (self.snap.clone(), self.clone(), self.clone(), self.clone());
        let host = Host {
            snap: Box::new(move |tick| Ok(snap.get()?.apply(tick))),
            paint: Box::new(move |painter, stage, content| {
                look::interval(painter, view, stage, content)
            }),
            header: match view {
                View::Lanes => |painter, header| look::lane(painter, header.row, header.rect),
                View::Pitches => |painter, header| {
                    let accent = look::accent(painter, header.lane, header.away)?;
                    let name = note_name(header.lane, header.row.id);
                    look::key(painter, header, accent, &name)
                },
            },
            ghost: look::ghost,
            help: match view {
                View::Lanes => |shown, of| help(View::Lanes, shown, of),
                View::Pitches => |shown, of| help(View::Pitches, shown, of),
            },
            open: (view == View::Lanes)
                .then(|| Box::new(move |id| open.open(id)) as Box<dyn Fn(IntervalId) -> Result>),
            pressed: Box::new(move |hit| pressed.describe(view, hit)),
            edit: Box::new(move |proposal| {
                let count = proposal.changes.len();
                let outcome = edit.change(|history| history.apply(&proposal))?;
                edit.message.set(match outcome {
                    Ok(_) if count == 1 => "Changed 1 interval".into(),
                    Ok(_) => format!("Changed {count} intervals"),
                    Err(error) => format!("Not changed: {error}"),
                })
            }),
        };
        let (height, timeline) = match view {
            View::Lanes => (LANE_HEIGHT, (*self.timeline).clone()),
            View::Pitches => (PITCH_HEIGHT, self.pattern.clone()),
        };
        let grid = IntervalGrid::new(
            name,
            source.read_only(),
            selection.clone(),
            timeline,
            (height, SIXTEENTH / 2),
            host,
        )?;
        let grid = match view {
            View::Lanes => grid.marked(self.open.read_only())?,
            View::Pitches => grid,
        };
        Ok(grid.editable(self.locked.map(|locked| !locked)?))
    }

    /// How strongly the open notes are played.
    fn levels(self: &Rc<Self>) -> Result<Levels> {
        let app = self.clone();
        Levels::new(
            self.pitches.read_only(),
            self.selected_pitches.clone(),
            self.pattern.clone(),
            self.locked.map(|locked| !locked)?,
            move |shown, levels| {
                let edit = |history: &mut History| {
                    history.set_levels(shown.target, shown.revision, &levels)
                };
                let outcome = app.change(edit)?;
                app.message.set(match (outcome, &levels[..]) {
                    (Ok(_), [(_, level)]) => format!("Velocity {level}"),
                    (Ok(_), _) => format!("Changed the velocity of {} notes", levels.len()),
                    (Err(error), _) => format!("Not changed: {error}"),
                })
            },
        )
    }

    /// What is open, and the settings of the view below.
    fn pattern_bar(self: &Rc<Self>) -> Result<Container> {
        let material =
            |name| Ok::<IconSource, RuntimeError>(self.material_icons.icon(name)?.into());
        let timeline = &self.pattern;
        let button = |key: &str, icon, name, run: fn(&Timeline, Duration) -> Result| {
            let timeline = timeline.clone();
            let button = Button::icon(icon, name, move |cx| run(&timeline, cx.now()));
            Element::new(key, button.frameless())
        };
        let toggle = |key: &str, signal: &Signal<bool>, icon, name| {
            Element::new(key, InlineToggle::new(signal.clone(), name).icon(icon))
        };
        let (open, ghosts) = (self.clone(), self.clone());
        let title = Title::new(
            self.opened.read_only(),
            timeline.clone(),
            self.follow.read_only(),
            move |id| open.open(id),
        );
        let ghosts = InlineToggle::new(self.ghosts.clone(), "Notes of other patterns")
            .icon(material("layers")?)
            .on_change(move |_, _| ghosts.refresh());
        let row = Row::new([
            Element::new("title", title).with_grow(1),
            toggle(
                "follow",
                &self.follow,
                material("my_location")?,
                "Follow playback",
            ),
            Element::new("ghosts", ghosts),
            toggle(
                "velocity",
                &self.velocity,
                material("equalizer")?,
                "Velocity",
            ),
            button("zoom-out", material("zoom_out")?, "Zoom out", |of, now| {
                of.zoom(now, 1.0 / 1.5, 0.0)
            }),
            button("zoom-in", material("zoom_in")?, "Zoom in", |of, now| {
                of.zoom(now, 1.5, 0.0)
            }),
            button(
                "fit",
                material("fit_screen")?,
                "Show the whole pattern",
                Timeline::fit,
            ),
        ])
        .align(Align::Center)
        .gap(Length::from(4));
        Ok(Container::new(Element::new("row", row)).background_role(ColorRole::Surface))
    }

    fn pattern_view(self: &Rc<Self>, _ui: &Runtime) -> Result<Column> {
        Ok(Column::new([
            Element::new("pattern-bar", self.pattern_bar()?),
            Element::new(
                "pattern-ruler",
                Ruler::new(self.pattern.clone(), &self.pitches, &self.selected_pitches)?,
            ),
            Element::new("pitches", self.grid(View::Pitches)?).with_grow(1),
            Element::new(
                "levels-view",
                // The document's `View` is another one.
                pert_ui::View::new(Element::new("levels", self.levels()?))
                    .visible_signal(&self.velocity),
            ),
        ])
        .align(Align::Stretch)
        .gap(0))
    }

    fn menu_bar(self: &Rc<Self>, ui: &mut Runtime, content: Element) -> Result<MenuBar> {
        // A failed command also reaches the status line, whether a shortcut
        // or a menu started it, so the menu items need no receipts.
        let command = |ui: &mut Runtime, name, chords, run: fn(&Self, Duration) -> Result| {
            let app = self.clone();
            ui.register_command(name, CommandScope::Application, chords, move |ui, _| {
                run(&app, ui.now())
                    .or_else(|error| app.message.set(format!("{name} failed: {error}")))
            })
        };
        let primary = KeyChord::primary;
        let undo = command(ui, "Undo", vec![primary('z')], |app, _| app.undo())?;
        let redo_chords = vec![primary('z').shifted(), primary('y')];
        let redo = command(ui, "Redo", redo_chords, |app, _| app.redo())?;
        ui.command_enabled_signal(&undo, self.can_undo.read_only())?;
        ui.command_enabled_signal(&redo, self.can_redo.read_only())?;
        let lane = command(ui, "Move lane down", vec![], |app, _| app.move_lane_down())?;
        ui.command_enabled_signal(&lane, self.locked.map(|locked| !locked)?)?;
        let open = command(ui, "Open pattern", vec![], |app, _| app.open_selected())?;
        let zoom_in = command(ui, "Zoom in", vec![primary('=')], |app, now| {
            app.timeline.zoom(now, 1.5, 0.0)
        })?;
        let zoom_out = command(ui, "Zoom out", vec![primary('-')], |app, now| {
            app.timeline.zoom(now, 1.0 / 1.5, 0.0)
        })?;
        let next = command(ui, "Next bars", vec![primary('.')], |app, now| {
            app.page(now, 1)
        })?;
        let previous = command(ui, "Previous bars", vec![primary(',')], |app, now| {
            app.page(now, -1)
        })?;
        let named = |key| KeyChord::new(CommandKey::Named(key), Modifiers::default());
        let stepping = |key| KeyChord::new(CommandKey::Named(key), primary('z').modifiers());
        let space = vec![named(KeyCode::Space)];
        let play = command(ui, "Play or pause", space, Self::toggle_playback)?;
        let left = vec![stepping(KeyCode::ArrowLeft)];
        let back = command(ui, "Previous step", left, |app, now| app.step(now, false))?;
        let right = vec![stepping(KeyCode::ArrowRight)];
        let forward = command(ui, "Next step", right, |app, now| app.step(now, true))?;
        let first = command(ui, "First step", vec![named(KeyCode::Home)], Self::first)?;
        let last = command(ui, "Last step", vec![named(KeyCode::End)], Self::last)?;
        let item = |ui: &Runtime, key: &str, id| MenuItem::command(ui, key, id, |_, _| Ok(()));

        let snaps = Snap::ALL
            .into_iter()
            .map(|(snap, key, label)| MenuItem::radio(key, &self.snap, snap, label))
            .collect();
        let theme = ui.theme();
        let mode = theme.mode_binding()?;
        let mut themes = Vec::new();
        for (key, label, choice) in [
            ("dark", "Dark", ThemeMode::Dark),
            ("light", "Light", ThemeMode::Light),
        ] {
            let theme = theme.clone();
            themes.push(
                MenuItem::new(key, label, move |_| theme.set_mode(choice).map(|_| ()))
                    .selected_signal(mode.map(move |current| *current == choice)?),
            );
        }
        let edit = vec![
            item(ui, "undo", &undo)?,
            item(ui, "redo", &redo)?,
            MenuItem::separator(),
            item(ui, "open", &open)?,
            item(ui, "lane-down", &lane)?,
            MenuItem::submenu("snap", "Snap", snaps),
            MenuItem::toggle("lock", &self.locked, "Lock editing"),
        ];
        let view = vec![
            item(ui, "zoom-in", &zoom_in)?,
            item(ui, "zoom-out", &zoom_out)?,
            MenuItem::separator(),
            item(ui, "next", &next)?,
            item(ui, "previous", &previous)?,
            MenuItem::separator(),
            MenuItem::submenu("theme", "Theme", themes),
        ];
        let playback = vec![
            item(ui, "play", &play)?,
            MenuItem::separator(),
            item(ui, "step-back", &back)?,
            item(ui, "step-forward", &forward)?,
            MenuItem::separator(),
            item(ui, "first", &first)?,
            item(ui, "last", &last)?,
        ];
        Ok(MenuBar::new(
            ui,
            vec![
                MenuItem::submenu("edit", "Edit", edit),
                MenuItem::submenu("view", "View", view),
                MenuItem::submenu("playback", "Playback", playback),
            ],
        )?
        .trailing(Element::new("transport", self.transport()?))
        .content(content))
    }

    fn status_line(&self) -> Result<Container> {
        let selected = ReadSignal::combine(
            (&self.selected_lanes, &self.selected_pitches),
            |(lanes, pitches)| format!("{} selected", lanes.len() + pitches.len()),
        )?;
        let snap = self.snap.map(|snap| {
            let label = Snap::ALL
                .into_iter()
                .find_map(|(value, _, label)| (value == *snap).then_some(label));
            format!("Snap: {}", label.unwrap_or_default())
        })?;
        let caption = |text: ReadSignal<String>| {
            Label::new(text)
                .style(TextStyle::Caption)
                .color_role(ColorRole::Muted)
                .overflow(TextOverflow::Ellipsis)
        };
        let row = Row::new([
            Element::new("message", caption(self.message.read_only())).with_grow(1),
            Element::new("selected", caption(selected)),
            Element::new("snap", caption(snap)),
        ])
        .align(Align::Center)
        .gap(MetricRole::SectionGap);
        Ok(Container::new(Element::new("row", row))
            .background_role(ColorRole::Surface)
            .padding(MetricRole::ControlPaddingY))
    }

    fn mount(self: &Rc<Self>, ui: &mut Runtime) -> Result {
        let views = SplitPane::new(
            SplitAxis::TopBottom,
            self.lane_panel(ui)?,
            Element::new("pattern", self.pattern_view(ui)?),
        )
        .sizing(SplitSizing::ratio(0.4)?);
        let workspace = Column::new([
            Element::new(
                "ruler",
                Ruler::new((*self.timeline).clone(), &self.lanes, &self.selected_lanes)?,
            ),
            Element::new("views", views).with_grow(1),
            Element::new("divider", Divider::new().spacing(0)),
            Element::new("status", self.status_line()?),
        ])
        .align(Align::Stretch)
        .gap(0);
        let chrome = self.menu_bar(ui, Element::new("workspace", workspace))?;
        let root = ui.mount_tree(Element::new("app", chrome))?;
        ui.flush(ui.now())?;
        if let Some(lanes) = ui.find_descendant(&root, "lanes")? {
            ui.focus(&lanes)?;
        }
        // `mount` runs once, so the cell is empty.
        let _ = self.root.set(root);
        Ok(())
    }
}

fn content_end(lanes: &Snapshot) -> i64 {
    let intervals = lanes.sheet.intervals.iter();
    intervals.map(|interval| interval.end).max().unwrap_or(0)
}

/// How far the notes of the open interval reach, or the interval itself.
fn notes_end(opened: &Interval, notes: &Snapshot) -> i64 {
    let ends = notes.sheet.intervals.iter().map(|note| note.end);
    ends.max().unwrap_or(0).max(opened.end - opened.start)
}

/// The bars an interval touches, counted from one.
fn bars(interval: &Interval) -> String {
    let (first, last) = (interval.start / BAR + 1, (interval.end - 1) / BAR + 1);
    if first == last {
        format!("bar {first}")
    } else {
        format!("bars {first}–{last}")
    }
}

/// How many notes of an interval are played.
fn notes(interval: &Interval) -> String {
    let notes = interval.inner.iter().flat_map(|sheet| &sheet.intervals);
    match notes
        .filter(|note| note.start < interval.end - interval.start)
        .count()
    {
        1 => "1 note".into(),
        count => format!("{count} notes"),
    }
}

fn row_name(sheet: &Sheet, row: RowId) -> &str {
    let row = sheet.row_index(row).and_then(|index| sheet.rows.get(index));
    row.map_or("", |row| &row.name)
}

/// What an interval is, for its help.
fn help(view: View, shown: &Snapshot, of: &Interval) -> String {
    match view {
        View::Lanes => format!(
            "{} · {}\n{} · {}\nDouble-click to open",
            of.label,
            row_name(&shown.sheet, of.row),
            bars(of),
            notes(of)
        ),
        View::Pitches => format!(
            "{} · {} · {}\nVelocity {}",
            note_name(shown.lane, of.row),
            timebase::position(of.start),
            timebase::length(of.end - of.start),
            of.level
        ),
    }
}

fn describe_opened(lanes: &Snapshot, interval: &Interval) -> Opened {
    let siblings = lanes.sheet.intervals.iter();
    Opened {
        id: interval.id,
        lane: interval.row,
        label: interval.label.clone(),
        detail: format!(
            "{} · {} · {}",
            row_name(&lanes.sheet, interval.row),
            bars(interval),
            notes(interval)
        ),
        start: interval.start,
        siblings: siblings
            .filter(|of| of.row == interval.row)
            .map(|of| (of.id, of.start, of.end))
            .collect::<Vec<_>>()
            .into(),
    }
}

fn build(ui: &mut Runtime) -> Result<Rc<Editor>> {
    let history = History::new(demo::document(), LENGTH);
    // A beat is 24 pixels wide at first, and 1 to 480 in all.
    let scale = |pixels: f64| pixels / BEAT as f64;
    let timeline = Rc::new(Timeline {
        state: ui.signal(State::new(AxisMapping::new(0.0, scale(24.0))?)?),
        playing: ui.signal(false),
        content: ui.signal(0),
        margin: 8 * BAR,
        group: 4 * BAR,
        afterglow: BEAT as f64 / 2.0,
        end: LENGTH,
        width: ui.signal(0.0),
        scale: (scale(1.0), scale(480.0)),
        marks: timebase::marks,
        link: None,
        held: Held::default(),
    });
    let range = ui.signal((0, BAR));
    let pattern = Timeline {
        state: ui.signal(State::fitted(AxisMapping::new(0.0, scale(60.0))?)?),
        content: ui.signal(BAR),
        margin: BAR,
        width: ui.signal(0.0),
        link: Some(Link {
            clock: timeline.clone(),
            range: range.clone(),
        }),
        held: Held::default(),
        ..(*timeline).clone()
    };
    let lanes = history.snapshot(Target::Lanes);
    let opened = lanes.sheet.interval(demo::OPENED);
    let opened = opened.map(|interval| describe_opened(&lanes, interval));
    let opened = opened.ok_or_else(|| {
        RuntimeError::from(ApplicationError::new(model::EditError::UnknownInterval))
    })?;
    let app = Rc::new(Editor {
        lanes: ui.signal(lanes),
        pitches: ui.signal(history.snapshot(Target::Notes(opened.id))),
        open: ui.signal(opened.id),
        opened: ui.signal(opened),
        range,
        pattern,
        ghosts: ui.signal(true),
        velocity: ui.signal(true),
        follow: ui.signal(false),
        history: RefCell::new(history),
        selected_lanes: ui.signal(BTreeSet::new()),
        selected_pitches: ui.signal(BTreeSet::new()),
        timeline,
        snap: ui.signal(Snap::Sixteenth),
        locked: ui.signal(false),
        tempo: ui.signal(120),
        can_undo: ui.signal(false),
        can_redo: ui.signal(false),
        message: ui.signal(
            "Double-click a pattern to open it. Drag an interval, or an edge of it.".to_owned(),
        ),
        material_icons: MaterialIcons::register(&ui.fonts())?,
        root: OnceCell::new(),
    });
    app.refresh()?;
    app.mount(ui)?;
    Ok(app)
}

/// Mounted interval editor state kept alive for the lifetime of a host runtime.
pub struct MountedIntervalEditor {
    _editor: Rc<Editor>,
}

impl std::fmt::Debug for MountedIntervalEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountedIntervalEditor")
            .finish_non_exhaustive()
    }
}

/// Mounts the interval editor into `ui`.
///
/// # Errors
/// Returns a [`RuntimeError`] if registering icons, constructing signals or
/// mounting the widget tree fails.
pub fn mount(ui: &mut Runtime) -> Result<MountedIntervalEditor> {
    Ok(MountedIntervalEditor {
        _editor: build(ui)?,
    })
}

#[cfg(feature = "native")]
fn application() -> Result<App<Rc<Editor>>> {
    Ok(App::new("Interval editor", |ui| Ok(build(ui)?))
        .size(Size::from([1080, 780]))?
        .min_size(Size::from([720, 560]))?
        .on_error(
            |_, app, error| match app.message.set(format!("Error: {error}")) {
                Ok(()) => ErrorAction::Retry,
                Err(_) => ErrorAction::Exit,
            },
        ))
}

/// Runs the native CLI entry point (`--headless` or desktop window).
///
/// # Errors
/// Returns an error if arguments are invalid or running the application fails.
#[cfg(feature = "native")]
pub fn run_cli() -> std::result::Result<(), Box<dyn std::error::Error>> {
    match std::env::args_os().nth(1) {
        Some(flag) if flag == "--headless" => session::run(),
        None => Ok(application()?.run()?),
        _ => Err("Usage: pert-ui-example-interval-editor [--headless]".into()),
    }
}
