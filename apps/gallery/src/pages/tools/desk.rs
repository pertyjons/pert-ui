//! The theme editor's shared handle: every page edits through it, so one undo
//! history covers presets, colors, surfaces and measurements.
use crate::GalleryError;
use pert_ui::{
    Density, PaintGroup, PaintRole, Palette, Theme, ThemeManager, ThemeMetrics, ThemeMode,
    ThemePaint, component::*, prelude::*,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

const MODES: [ThemeMode; 2] = [ThemeMode::Dark, ThemeMode::Light];
const DENSITIES: [Density; 3] = [Density::Compact, Density::Standard, Density::Comfortable];

pub(super) fn built_in(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Dark => Palette::dark(),
        ThemeMode::Light => Palette::light(),
    }
}

/// The groups a ready-made theme's finish covers.
const FINISHED: [PaintGroup; 2] = [PaintGroup::ControlSurface, PaintGroup::HeaderSurface];

/// `theme` with one mode's look replaced: its colors, and a finish on buttons
/// and titles or flat surfaces.
pub(super) fn with_mode(
    theme: Theme,
    mode: ThemeMode,
    palette: Palette,
    finish: Option<&ThemePaint>,
) -> Theme {
    let flat = theme.with_palette(mode, palette).with_default_paints(mode);
    finish.into_iter().fold(flat, |theme, paint| {
        FINISHED.into_iter().fold(theme, |theme, group| {
            theme.with_group_paint(mode, group, paint.clone())
        })
    })
}

/// The families that have members, in the order their first member appears.
pub(super) fn groups() -> Vec<PaintGroup> {
    let mut groups = Vec::new();
    for group in PaintRole::ALL.iter().filter_map(|role| role.group()) {
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    groups
}

/// How consecutive edits share an undo step.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Edit {
    /// Always its own step.
    Once,
    /// Repeated steps on one control merge while they follow closely.
    Step(String),
    /// What a control reports only when it is done, such as a color picker's
    /// drag: merges only what a held key repeats.
    Commit(String),
    /// Everything between a press and its release.
    Gesture(u64),
}

/// The seeds the one-color themes were made from.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Seeds {
    pub(super) primary: Color,
    pub(super) secondary: Color,
    pub(super) use_secondary: bool,
}
impl Seeds {
    pub(super) fn built_in() -> Self {
        Self {
            primary: Palette::dark().color(ColorRole::Primary),
            secondary: Palette::dark().color(ColorRole::Secondary),
            use_secondary: false,
        }
    }
}

/// The color a palette has of its own for a role, whatever it resolves to.
pub(super) fn own_color(palette: Palette, role: ColorRole) -> Option<Color> {
    (palette.with_default_color(role) != palette).then(|| palette.color(role))
}

/// `now` with what differs between `from` and `to` as `to` has it.
fn moved<T: Clone + PartialEq>(now: &T, from: &T, to: &T) -> T {
    if from == to { now } else { to }.clone()
}
/// The same for a palette, role by role, so that a change of one color keeps
/// the others.
fn moved_palette(now: Palette, from: Palette, to: Palette) -> Palette {
    if from == to || now == from {
        return moved(&now, &from, &to);
    }
    let bare = |palette: Palette| {
        ColorRole::ALL
            .iter()
            .fold(palette, |palette, &role| palette.with_default_color(role))
    };
    let base = moved(&bare(now), &bare(from), &bare(to));
    ColorRole::ALL.iter().fold(base, |palette, &role| {
        let own = |of| own_color(of, role);
        match moved(&own(now), &own(from), &own(to)) {
            Some(color) => palette.with_color(role, color),
            None => palette,
        }
    })
}
fn moved_metrics(
    now: ThemeMetrics,
    from: ThemeMetrics,
    to: ThemeMetrics,
) -> Result<ThemeMetrics, RuntimeError> {
    MetricRole::ALL.iter().try_fold(now, |metrics, &role| {
        if from.metric(role) == to.metric(role) {
            return Ok(metrics);
        }
        Ok(metrics.with_metric(role, Length::new(to.metric(role))?)?)
    })
}

/// `now` with every single value that differs between `from` and `to` as `to`
/// has it, so that what else changed stays.
fn moved_theme(now: &Theme, from: &Theme, to: &Theme) -> Result<Theme, RuntimeError> {
    let mut next = now.clone();
    for mode in MODES {
        let [now, from_colors, to_colors] = [&next, from, to].map(|theme| theme.palette(mode));
        next = next.with_palette(mode, moved_palette(now, from_colors, to_colors));
        for group in groups() {
            let [from, to] = [from, to].map(|theme| theme.group_paint_override(mode, group));
            next = match to {
                _ if from == to => next,
                Some(paint) => next.with_group_paint(mode, group, paint.clone()),
                None => next.with_default_group_paint(mode, group),
            };
        }
        for &role in PaintRole::ALL {
            let [from, to] = [from, to].map(|theme| theme.paint_override(mode, role));
            next = match to {
                _ if from == to => next,
                Some(paint) => next.with_paint(mode, role, paint.clone()),
                None => next.with_default_paint(mode, role),
            };
        }
    }
    for density in DENSITIES {
        let metrics = moved_metrics(
            next.metrics(density),
            from.metrics(density),
            to.metrics(density),
        )?;
        next = next.with_metrics(density, metrics);
    }
    Ok(next)
}

/// Everything an edit can change, and where the person was looking.
#[derive(Clone, PartialEq)]
struct State {
    theme: Theme,
    seeds: Seeds,
    mode: ThemeMode,
    density: Density,
}

impl State {
    /// This state with what differs between `from` and `to` as `to` has it.
    fn moved(&self, from: &Self, to: &Self) -> Result<Self, RuntimeError> {
        let mut next = self.clone();
        next.theme = moved_theme(&self.theme, &from.theme, &to.theme)?;
        next.seeds = moved(&self.seeds, &from.seeds, &to.seeds);
        next.mode = moved(&self.mode, &from.mode, &to.mode);
        next.density = moved(&self.density, &from.density, &to.density);
        Ok(next)
    }
}

/// One undo step. Only the single values that differ between its two states are
/// restored, so an unrelated change made in between stays.
#[derive(Clone)]
struct Entry {
    before: State,
    after: State,
}
impl Entry {
    /// Continues the step from `before` to `after`. What changed past the desk
    /// since the step's last part is in both of its states, so that it is no
    /// part of the step.
    fn extend(&mut self, before: &State, after: State) -> Result<(), RuntimeError> {
        self.before = before.moved(&self.after, &self.before)?;
        self.after = after;
        Ok(())
    }
}

#[derive(Default)]
struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    /// The step a closely following one may join.
    last: Option<(String, Duration)>,
    /// A gesture under way, which is no step until it ends.
    pending: Option<(u64, Entry)>,
    gestures: u64,
    /// Counts what replaces the fills as a whole, see [`ThemeDesk::chapter`].
    chapter: u64,
}
impl History {
    const STEPS: usize = 100;

    fn push(&mut self, entry: Entry) {
        // A gesture that returned to its start changed nothing.
        if entry.before == entry.after {
            return;
        }
        self.redo.clear();
        self.last = None;
        self.undo.push(entry);
        if self.undo.len() > Self::STEPS {
            self.undo.remove(0);
        }
    }
    fn settle(&mut self) {
        if let Some((_, entry)) = self.pending.take() {
            self.push(entry);
        }
    }
}

struct Inner {
    theme: ThemeManager,
    status: Signal<String>,
    revision: Signal<u64>,
    seeds: Signal<Seeds>,
    available: Signal<(bool, bool)>,
    history: RefCell<History>,
}

#[derive(Clone)]
pub(crate) struct ThemeDesk(Rc<Inner>);

impl ThemeDesk {
    const MERGE: Duration = Duration::from_secs(1);
    /// Longer than between two repeats of a held key, and shorter than a press,
    /// a move and a release take.
    const REPEAT: Duration = Duration::from_millis(60);

    pub(crate) fn new(ui: &Runtime, status: &Signal<String>) -> Result<Self, RuntimeError> {
        let theme = ui.theme();
        Ok(Self(Rc::new(Inner {
            seeds: ui.signal(Seeds::built_in()),
            theme,
            status: status.clone(),
            revision: ui.signal(0),
            available: ui.signal((false, false)),
            history: RefCell::default(),
        })))
    }
    pub(super) fn theme(&self) -> &ThemeManager {
        &self.0.theme
    }
    /// Changes after every edit, undo and redo.
    pub(super) fn revision(&self) -> ReadSignal<u64> {
        self.0.revision.read_only()
    }
    /// The seeds that undo restores. Set them inside an edit.
    pub(super) fn seeds(&self) -> &Signal<Seeds> {
        &self.0.seeds
    }
    pub(super) fn say(&self, text: impl Into<String>) -> Result<(), RuntimeError> {
        self.0.status.set(text.into())
    }
    fn capture(&self) -> Result<State, RuntimeError> {
        let theme = &self.0.theme;
        Ok(State {
            theme: theme.theme()?,
            seeds: self.0.seeds.get()?,
            mode: theme.mode()?,
            density: theme.density()?,
        })
    }
    /// Brings what differs between the two states to `to`, and shows the mode
    /// or density where that is seen.
    fn restore(&self, from: &State, to: &State) -> Result<(), RuntimeError> {
        let theme = &self.0.theme;
        theme.update_theme(|now| moved_theme(&now, &from.theme, &to.theme))?;
        if from.seeds != to.seeds {
            self.0.seeds.set_changed(to.seeds)?;
        }
        // The first theme with the measurements of the other: what still differs
        // is seen in a mode, and the rest in a density.
        let sized = DENSITIES
            .into_iter()
            .fold(from.theme.clone(), |theme, density| {
                theme.with_metrics(density, to.theme.metrics(density))
            });
        if from.mode != to.mode || sized != to.theme {
            theme.set_mode(to.mode)?;
        }
        if sized != from.theme {
            theme.set_density(to.density)?;
        }
        Ok(())
    }
    /// Runs an edit from outside the surface editor, which makes what the
    /// editor remembers of a target obsolete.
    pub(crate) fn replace(
        &self,
        now: Duration,
        change: impl FnOnce(&ThemeManager) -> Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        self.turn_page();
        self.edit(now, Edit::Once, change)
    }
    pub(super) fn turn_page(&self) {
        self.0.history.borrow_mut().chapter += 1;
    }
    /// Changes when undo, redo, a reset, a preset or another page may have
    /// replaced a target's fill.
    pub(super) fn chapter(&self) -> u64 {
        self.0.history.borrow().chapter
    }
    /// Keeps the next step apart from the last one.
    pub(super) fn end_merge(&self) {
        self.0.history.borrow_mut().last = None;
    }
    /// A step identity for a new pointer gesture.
    pub(super) fn gesture(&self) -> Edit {
        let mut history = self.0.history.borrow_mut();
        history.gestures += 1;
        Edit::Gesture(history.gestures)
    }
    /// Runs `change` as one undo step, or as part of one. A failing change
    /// leaves the theme as it was.
    pub(super) fn edit(
        &self,
        now: Duration,
        edit: Edit,
        change: impl FnOnce(&ThemeManager) -> Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        let before = self.capture()?;
        if let Err(error) = change(&self.0.theme) {
            let partial = self.capture()?;
            self.restore(&partial, &before)?;
            return Err(error);
        }
        let after = self.capture()?;
        if after == before {
            return Ok(());
        }
        {
            let mut history = self.0.history.borrow_mut();
            if let Edit::Gesture(id) = edit {
                match &mut history.pending {
                    Some((pending, entry)) if *pending == id => entry.extend(&before, after)?,
                    _ => {
                        history.settle();
                        history.pending = Some((id, Entry { before, after }));
                    }
                }
            } else {
                history.settle();
                let (step, within) = match edit {
                    Edit::Step(step) => (Some(step), Self::MERGE),
                    Edit::Commit(step) => (Some(step), Self::REPEAT),
                    Edit::Once | Edit::Gesture(_) => (None, Duration::ZERO),
                };
                let joins = history.last.as_ref().is_some_and(|(last, at)| {
                    step.as_ref() == Some(last) && now.saturating_sub(*at) < within
                });
                let returned = match history.undo.last_mut() {
                    Some(entry) if joins => {
                        entry.extend(&before, after)?;
                        entry.before == entry.after
                    }
                    _ => {
                        history.push(Entry { before, after });
                        false
                    }
                };
                // A step that returned to its start is gone, and the next edit
                // must not join the one before it.
                if returned {
                    history.undo.pop();
                    history.last = None;
                } else {
                    history.last = step.map(|step| (step, now));
                }
            }
        }
        self.publish()
    }
    /// Ends a gesture, which becomes one step if it changed anything.
    pub(super) fn finish(&self, gesture: &Edit) -> Result<(), RuntimeError> {
        {
            let mut history = self.0.history.borrow_mut();
            match (&history.pending, gesture) {
                (Some((pending, _)), Edit::Gesture(id)) if pending == id => history.settle(),
                _ => return Ok(()),
            }
        }
        self.publish()
    }
    /// Takes an unfinished gesture back. Undo and redo stay as they were.
    pub(super) fn abandon(&self, gesture: &Edit) -> Result<(), RuntimeError> {
        let entry = {
            let mut history = self.0.history.borrow_mut();
            match (history.pending.take(), gesture) {
                (Some((pending, entry)), Edit::Gesture(id)) if pending == *id => entry,
                (other, _) => {
                    history.pending = other;
                    return Ok(());
                }
            }
        };
        self.restore(&entry.after, &entry.before)?;
        self.publish()
    }
    fn travel(&self, back: bool) -> Result<(), RuntimeError> {
        let entry = {
            let mut history = self.0.history.borrow_mut();
            history.settle();
            history.last = None;
            history.chapter += 1;
            let entry = if back {
                history.undo.pop()
            } else {
                history.redo.pop()
            };
            let Some(entry) = entry else {
                return Ok(());
            };
            if back {
                history.redo.push(entry.clone());
            } else {
                history.undo.push(entry.clone());
            }
            entry
        };
        if back {
            self.restore(&entry.after, &entry.before)?;
        } else {
            self.restore(&entry.before, &entry.after)?;
        }
        self.publish()
    }
    fn publish(&self) -> Result<(), RuntimeError> {
        let available = {
            let history = self.0.history.borrow();
            (!history.undo.is_empty(), !history.redo.is_empty())
        };
        self.0.available.set_changed(available)?;
        self.0.revision.update(|revision| *revision += 1)
    }
    /// What the pages share: which mode is edited, undo, redo and a fresh start.
    pub(crate) fn toolbar(&self, ui: &Runtime) -> Result<Element, GalleryError> {
        let mode = ui.signal(self.0.theme.mode()?);
        let (chosen, shown, desk) = (self.clone(), mode.clone(), self.clone());
        let switch = SegmentedControl::new(
            &mode,
            [
                Choice::new(ThemeMode::Dark, "Dark"),
                Choice::new(ThemeMode::Light, "Light"),
            ],
        )?
        .on_change(move |_, mode| chosen.0.theme.set_mode(*mode).map(|_| ()));
        let switch = Follow::new(
            self.0.theme.mode_binding()?,
            switch.key("mode").with_label("Color mode"),
            move |_, mode| {
                desk.end_merge();
                shown.set_changed(*mode).map(|_| ())
            },
        );
        let step = |key: &str, icon, title: &str, back: bool| -> Result<Element, RuntimeError> {
            let desk = self.clone();
            let can = self
                .0
                .available
                .map(move |&(undo, redo)| if back { undo } else { redo })?;
            let button = Button::new(title, move |_| desk.travel(back))
                .leading_icon(icon)
                .enabled(can);
            Ok(button.key(key))
        };
        let reset = {
            let desk = self.clone();
            Button::new("Reset this mode", move |cx| {
                let mode = desk.0.theme.mode()?;
                desk.replace(cx.now(), |theme| {
                    theme.update_theme(|theme| Ok(with_mode(theme, mode, built_in(mode), None)))?;
                    Ok(())
                })?;
                desk.say(format!("Restored the built-in {mode:?} theme."))
            })
            .leading_icon(Icon::Refresh)
            .key("reset-mode")
        };
        Ok(Wrap::new([
            switch.key("mode-switch"),
            step("undo", Icon::Undo, "Undo", true)?,
            step("redo", Icon::Redo, "Redo", false)?,
            reset,
        ])
        .key("theme-toolbar"))
    }
}

type Report<T> = Box<dyn FnMut(&mut EventContext, &T) -> Result<(), RuntimeError>>;

/// Wraps content and reports each new value of a signal in an event phase,
/// where writing other signals is allowed.
pub(super) struct Follow<T> {
    source: ReadSignal<T>,
    seen: Option<T>,
    notifier: Option<Notifier>,
    content: Option<Element>,
    report: Report<T>,
}
impl<T: Clone + PartialEq + 'static> Follow<T> {
    pub(super) fn new(
        source: ReadSignal<T>,
        content: Element,
        report: impl FnMut(&mut EventContext, &T) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            source,
            seen: None,
            notifier: None,
            content: Some(content),
            report: Box::new(report),
        }
    }
}
impl<T: Clone + PartialEq + 'static> Component for Follow<T> {
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        cx.limits(0)
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.content.take().into_iter().collect()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let notifier = self.notifier.get_or_insert_with(|| cx.notifier());
        let value = cx.read_paint(&self.source)?;
        if self.seen.as_ref() != Some(&value) {
            self.seen = Some(value);
            notifier.request();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        match &self.seen {
            Some(value) => (self.report)(cx, value),
            None => Ok(()),
        }
    }
}

/// Content in a cell of fixed width, so that rows line up.
pub(super) fn cell(key: &str, width: u16, content: Element) -> Element {
    let width = Length::from(width).get();
    let limits = Size::new(width, 0.)
        .and_then(|least| SizeLimits::new(least, Constraints::new(Some(width), None)?));
    Container::new(content)
        .size_limits(limits.unwrap_or_default())
        .key(key)
}
