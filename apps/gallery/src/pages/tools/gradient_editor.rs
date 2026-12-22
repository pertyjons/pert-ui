//! The surface editor: choose a surface, shape its fill on the canvas, and see
//! every edit in the gallery at once.
use super::desk::{Edit, Follow, ThemeDesk, cell, groups};
use super::paint_model::{
    FAMILIES, Place, Recipe, STATES, Shape, Target, color_of, quick_starts, solid_color,
};
use super::paint_widgets::{ColorBar, Face, PaintCanvas, Tile, ToneSlider};
use crate::GalleryError;
use crate::card::Beside;
use crate::gallery::{label, panel};
use pert_ui::windowing::{FloatingWindow, WindowLayer};
use pert_ui::{
    Gradient, GradientExtend, GradientSpace, OpaqueColor, PaintGroup, PaintRole, Palette,
    ThemePaint, ThemeSource, ThemeSourceKind, component::*, prelude::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Automatic,
    Solid,
    Linear,
    Radial,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColorFrom {
    Surface,
    Palette,
    Custom,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Across,
    Down,
    Diagonal,
    Angle,
    Free,
}
impl Direction {
    fn of(shape: Shape) -> Self {
        if shape == Shape::across(1., 0.) {
            Self::Across
        } else if shape == Shape::across(0., 1.) {
            Self::Down
        } else if shape == Shape::across(1., 1.) {
            Self::Diagonal
        } else if shape.fixed().is_some() {
            Self::Angle
        } else {
            Self::Free
        }
    }
}

/// The numbers of the fine-tuning section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Number {
    StartX,
    StartY,
    EndX,
    EndY,
    CenterX,
    CenterY,
    RadiusX,
    RadiusY,
    Inner,
    Angle,
    Length,
}
impl Number {
    const ALL: [Self; 11] = [
        Self::StartX,
        Self::StartY,
        Self::EndX,
        Self::EndY,
        Self::CenterX,
        Self::CenterY,
        Self::RadiusX,
        Self::RadiusY,
        Self::Inner,
        Self::Angle,
        Self::Length,
    ];
    /// Key, label, unit and range.
    fn field(self) -> (&'static str, &'static str, &'static str, i64, i64) {
        match self {
            Self::StartX => ("start-x", "Start X", "%", -100, 200),
            Self::StartY => ("start-y", "Start Y", "%", -100, 200),
            Self::EndX => ("end-x", "End X", "%", -100, 200),
            Self::EndY => ("end-y", "End Y", "%", -100, 200),
            Self::CenterX => ("center-x", "Center X", "%", -100, 200),
            Self::CenterY => ("center-y", "Center Y", "%", -100, 200),
            Self::RadiusX => ("radius-x", "Width", "%", 1, 300),
            Self::RadiusY => ("radius-y", "Height", "%", 1, 300),
            Self::Inner => ("inner", "Hold center", "%", 0, 99),
            Self::Angle => ("angle", "Angle", "°", 0, 359),
            Self::Length => ("length", "Length", "px", 1, Shape::LONGEST as i64),
        }
    }
    fn applies(self, shape: Shape) -> bool {
        let fixed = shape.fixed().is_some();
        match self {
            Self::StartX | Self::StartY | Self::EndX | Self::EndY => {
                matches!(shape, Shape::Linear { .. }) && !fixed
            }
            Self::CenterX | Self::CenterY => fixed || matches!(shape, Shape::Radial { .. }),
            Self::RadiusX | Self::RadiusY | Self::Inner => matches!(shape, Shape::Radial { .. }),
            Self::Angle | Self::Length => fixed,
        }
    }
    fn read(self, shape: Shape) -> Option<i64> {
        let percent = |v: f32| (v * 100.).round() as i64;
        let value = match (shape, shape.fixed(), self) {
            (_, Some((center, _)), Self::CenterX) => percent(center.fraction[0]),
            (_, Some((center, _)), Self::CenterY) => percent(center.fraction[1]),
            (_, Some((_, [x, y])), Self::Angle) => {
                (y.atan2(x).to_degrees().round() as i64).rem_euclid(360)
            }
            (_, Some((_, [x, y])), Self::Length) => (2. * x.hypot(y)).round() as i64,
            (Shape::Linear { from, .. }, None, Self::StartX) => percent(from.fraction[0]),
            (Shape::Linear { from, .. }, None, Self::StartY) => percent(from.fraction[1]),
            (Shape::Linear { to, .. }, None, Self::EndX) => percent(to.fraction[0]),
            (Shape::Linear { to, .. }, None, Self::EndY) => percent(to.fraction[1]),
            (Shape::Radial { center, .. }, _, Self::CenterX) => percent(center.fraction[0]),
            (Shape::Radial { center, .. }, _, Self::CenterY) => percent(center.fraction[1]),
            (Shape::Radial { radii, .. }, _, Self::RadiusX) => percent(radii.fraction[0]),
            (Shape::Radial { radii, .. }, _, Self::RadiusY) => percent(radii.fraction[1]),
            (Shape::Radial { inner, .. }, _, Self::Inner) => percent(inner),
            _ => return None,
        };
        Some(value)
    }
    fn write(self, shape: Shape, value: i64) -> Shape {
        let fraction = value as f32 / 100.;
        let moved = |place: Place, axis: usize| {
            let mut place = place;
            place.fraction[axis] = fraction;
            place
        };
        if let Some((center, half)) = shape.fixed() {
            let [x, y] = half;
            let polar = |angle: f32, radius: f32| [radius * angle.cos(), radius * angle.sin()];
            return match self {
                Self::CenterX => Shape::from_fixed(moved(center, 0), half),
                Self::CenterY => Shape::from_fixed(moved(center, 1), half),
                Self::Angle => {
                    Shape::from_fixed(center, polar((value as f32).to_radians(), x.hypot(y)))
                }
                Self::Length => Shape::from_fixed(center, polar(y.atan2(x), value as f32 / 2.)),
                _ => shape,
            };
        }
        match (shape, self) {
            (Shape::Linear { from, to }, Self::StartX) => Shape::Linear {
                from: moved(from, 0),
                to,
            },
            (Shape::Linear { from, to }, Self::StartY) => Shape::Linear {
                from: moved(from, 1),
                to,
            },
            (Shape::Linear { from, to }, Self::EndX) => Shape::Linear {
                from,
                to: moved(to, 0),
            },
            (Shape::Linear { from, to }, Self::EndY) => Shape::Linear {
                from,
                to: moved(to, 1),
            },
            (
                Shape::Radial {
                    center,
                    radii,
                    inner,
                },
                _,
            ) => {
                let (mut center, mut radii, mut inner) = (center, radii, inner);
                match self {
                    Self::CenterX => center = moved(center, 0),
                    Self::CenterY => center = moved(center, 1),
                    Self::RadiusX => radii = moved(radii, 0),
                    Self::RadiusY => radii = moved(radii, 1),
                    Self::Inner => inner = fraction,
                    _ => {}
                }
                Shape::Radial {
                    center,
                    radii,
                    inner,
                }
            }
            _ => shape,
        }
    }
}

/// The controls' own signals, which [`Editor::sync`] keeps equal to the recipe.
struct Fields {
    kind: Signal<Kind>,
    direction: Signal<Direction>,
    color_from: Signal<ColorFrom>,
    tone: Signal<f32>,
    tone_percent: Signal<i64>,
    role: Signal<ColorRole>,
    color: Signal<Color>,
    position: Signal<i64>,
    space: Signal<GradientSpace>,
    extend: Signal<GradientExtend>,
    numbers: Vec<(Number, Signal<i64>)>,
}

struct Inner {
    desk: ThemeDesk,
    palette: ReadSignal<Palette>,
    target: Signal<Target>,
    recipe: Signal<Recipe>,
    stop: Signal<usize>,
    /// Which mode's target and which of its colors the fields edit. A field is
    /// made anew for another one, so that what was typed and refused for one
    /// does not stay for the next, even where their values are equal. A color
    /// that moves stays the same one.
    place: Signal<(ThemeMode, Target)>,
    chosen: Signal<u64>,
    /// Counts the ramps, for the fields of a whole one.
    ramp: Signal<u64>,
    /// The desk's chapter that the ramp belongs to.
    chapter: Cell<u64>,
    editable: Signal<bool>,
    /// Surfaces with a fill of their own in the active mode.
    marks: Signal<Vec<PaintRole>>,
    /// Families with a fill in the active mode.
    families: Signal<Vec<PaintGroup>>,
    fields: Fields,
    /// The ramp a switch to Solid or Automatic left, while nothing else has
    /// happened, so that a detour loses nothing.
    left: RefCell<Option<Left>>,
}

struct Left {
    mode: ThemeMode,
    target: Target,
    recipe: Recipe,
    /// The fill that replaced it. Another one is an edit to keep.
    by: Option<ThemePaint>,
    chapter: u64,
}

/// The editor's state: the theme holds the fills, and this follows it.
#[derive(Clone)]
pub(super) struct Editor(Rc<Inner>);

impl Editor {
    fn new(ui: &Runtime, desk: &ThemeDesk) -> Result<Self, RuntimeError> {
        let start = Recipe::new(Shape::Solid, [(0., ThemeSource::BASE)]);
        let editor = Self(Rc::new(Inner {
            palette: desk.theme().palette_binding()?,
            target: ui.signal(Target::Family(PaintGroup::ControlSurface)),
            recipe: ui.signal(start),
            stop: ui.signal(0),
            place: ui.signal((
                desk.theme().mode()?,
                Target::Family(PaintGroup::ControlSurface),
            )),
            chosen: ui.signal(0),
            ramp: ui.signal(0),
            chapter: Cell::new(desk.chapter()),
            editable: ui.signal(false),
            marks: ui.signal(Vec::new()),
            families: ui.signal(Vec::new()),
            fields: Fields {
                kind: ui.signal(Kind::Automatic),
                direction: ui.signal(Direction::Down),
                color_from: ui.signal(ColorFrom::Surface),
                tone: ui.signal(0.),
                tone_percent: ui.signal(0),
                role: ui.signal(ColorRole::Primary),
                color: ui.signal(Color::WHITE),
                position: ui.signal(0),
                space: ui.signal(GradientSpace::default()),
                extend: ui.signal(GradientExtend::default()),
                numbers: Number::ALL
                    .into_iter()
                    .map(|number| (number, ui.signal(number.field().3.max(0))))
                    .collect(),
            },
            left: RefCell::default(),
            desk: desk.clone(),
        }));
        editor.reload()?;
        Ok(editor)
    }
    pub(super) fn desk(&self) -> &ThemeDesk {
        &self.0.desk
    }
    pub(super) fn recipe(&self) -> ReadSignal<Recipe> {
        self.0.recipe.read_only()
    }
    pub(super) fn target(&self) -> ReadSignal<Target> {
        self.0.target.read_only()
    }
    pub(super) fn stop(&self) -> ReadSignal<usize> {
        self.0.stop.read_only()
    }
    pub(super) fn editable(&self) -> ReadSignal<bool> {
        self.0.editable.read_only()
    }
    pub(super) fn palette(&self) -> ReadSignal<Palette> {
        self.0.palette.clone()
    }
    pub(super) fn tone(&self) -> ReadSignal<f32> {
        self.0.fields.tone.read_only()
    }
    /// The undo step of one control on the current target.
    pub(super) fn step(&self, control: &str) -> Edit {
        let place = (
            self.mode().ok(),
            self.0.target.get().ok(),
            self.0.stop.get().ok(),
        );
        Edit::Step(format!("{place:?} {control}"))
    }
    /// The step of a control that reports only what it is done with.
    fn commit(&self, control: &str) -> Edit {
        match self.step(control) {
            Edit::Step(step) => Edit::Commit(step),
            edit => edit,
        }
    }
    /// Chooses a color, which the fields then edit.
    fn set_stop(&self, index: usize) -> Result<(), RuntimeError> {
        if self.0.stop.set_changed(index)? {
            self.another_color()?;
        }
        Ok(())
    }
    /// The ramp was replaced, and every field begins anew.
    fn another_ramp(&self) -> Result<(), RuntimeError> {
        self.0.ramp.update(|ramp| *ramp += 1)?;
        self.another_color()
    }
    fn another_color(&self) -> Result<(), RuntimeError> {
        self.0.chosen.update(|chosen| *chosen += 1)
    }
    fn mode(&self) -> Result<ThemeMode, RuntimeError> {
        self.0.desk.theme().mode()
    }
    /// Reads the target's fill from the theme.
    fn reload(&self) -> Result<(), RuntimeError> {
        let theme = self.0.desk.theme();
        let (mode, target) = (self.mode()?, self.0.target.get()?);
        let recipe = Recipe::read(&target.effective(theme, mode)?);
        let own = target.own(theme, mode)?.is_some();
        let mut marks = Vec::new();
        for &role in PaintRole::ALL {
            if theme.paint_override(mode, role)?.is_some() {
                marks.push(role);
            }
        }
        let mut families = Vec::new();
        for group in groups() {
            if theme.group_paint_override(mode, group)?.is_some() {
                families.push(group);
            }
        }
        self.0.marks.set_changed(marks)?;
        self.0.families.set_changed(families)?;
        self.0.editable.set_changed(own && recipe.is_ramp())?;
        let last = recipe.stops.len().saturating_sub(1);
        self.set_stop(self.0.stop.get()?.min(last))?;
        // Undo, a preset and another page replace the ramp as well.
        let chapter = self.0.desk.chapter();
        let replaced = self.0.chapter.replace(chapter) != chapter;
        if self.0.place.set_changed((mode, target))? || replaced {
            self.another_ramp()?;
        }
        self.0.fields.kind.set_changed(match (own, recipe.shape) {
            (false, _) => Kind::Automatic,
            (true, Shape::Solid) => Kind::Solid,
            (true, Shape::Linear { .. }) => Kind::Linear,
            (true, Shape::Radial { .. }) => Kind::Radial,
        })?;
        self.0.recipe.set_changed(recipe)?;
        self.sync()
    }
    /// Shows the recipe in the controls.
    fn sync(&self) -> Result<(), RuntimeError> {
        let fields = &self.0.fields;
        let recipe = self.0.recipe.get()?;
        fields.direction.set_changed(Direction::of(recipe.shape))?;
        fields.space.set_changed(recipe.space)?;
        fields.extend.set_changed(recipe.extend)?;
        for (number, signal) in &fields.numbers {
            if let Some(value) = number.read(recipe.shape) {
                let (_, _, _, low, high) = number.field();
                signal.set_changed(value.clamp(low, high))?;
            }
        }
        if let Some(&(at, source)) = recipe.stops.get(self.0.stop.get()?) {
            let role = self.0.target.get()?.sample();
            let color = color_of(source, role, self.0.desk.theme());
            fields.position.set_changed((at * 100.).round() as i64)?;
            fields.color.set_changed(color)?;
            fields.color_from.set_changed(match source.kind() {
                ThemeSourceKind::Base(_) => ColorFrom::Surface,
                ThemeSourceKind::Role(_) => ColorFrom::Palette,
                _ => ColorFrom::Custom,
            })?;
            let tone = match source.kind() {
                ThemeSourceKind::Base(tone) => tone,
                _ => 0.,
            };
            fields.tone.set_changed(tone)?;
            fields
                .tone_percent
                .set_changed((tone * 100.).round() as i64)?;
            if let ThemeSourceKind::Role(role) = source.kind() {
                fields.role.set_changed(role)?;
            }
        }
        Ok(())
    }
    fn choose(&self, target: Target) -> Result<(), RuntimeError> {
        self.0.target.set_changed(target)?;
        self.set_stop(0)?;
        self.reload()
    }
    fn install(&self, cx: &EventContext, step: Edit, recipe: &Recipe) -> Result<(), RuntimeError> {
        match recipe.paint() {
            Ok(paint) => {
                let (mode, target) = (self.mode()?, self.0.target.get()?);
                self.0.desk.edit(cx.now(), step, |theme| {
                    target.install(theme, mode, Some(paint))
                })?;
                self.reload()
            }
            Err(error) => {
                self.0
                    .desk
                    .say(format!("Kept the previous fill: {error}."))?;
                self.reload()
            }
        }
    }
    /// Edits the target's fill, which becomes its own.
    pub(super) fn change(
        &self,
        cx: &EventContext,
        step: Edit,
        change: impl FnOnce(&mut Recipe),
    ) -> Result<(), RuntimeError> {
        self.reload()?;
        let mut recipe = self.0.recipe.get()?;
        change(&mut recipe);
        self.install(cx, step, &recipe)
    }
    /// Takes a drag back, with the color that was chosen when it began.
    pub(super) fn abandon(&self, gesture: &Edit, stop: usize) -> Result<(), RuntimeError> {
        self.0.desk.abandon(gesture)?;
        self.set_stop(stop)?;
        self.reload()
    }
    fn set_kind(&self, cx: &EventContext, kind: Kind) -> Result<(), RuntimeError> {
        self.reload()?;
        self.another_ramp()?;
        let (mode, target) = (self.mode()?, self.0.target.get()?);
        let current = self.0.recipe.get()?;
        let own_ramp = self.0.editable.get()?;
        let own = target.own(self.0.desk.theme(), mode)?;
        let chapter = self.0.desk.chapter();
        // The target's own ramp, or the one it had before a detour.
        let left = if own_ramp {
            Some(current.clone())
        } else {
            let left = self.0.left.borrow();
            let left = left.as_ref().filter(|left| {
                (left.mode, left.target, left.chapter) == (mode, target, chapter) && left.by == own
            });
            left.map(|left| left.recipe.clone())
        };
        let ramp = |shape: Shape| -> Result<Recipe, RuntimeError> {
            // Without one, start from the ramp that is followed, if any.
            let base = left
                .clone()
                .or_else(|| current.is_ramp().then(|| current.clone()));
            match base {
                Some(recipe)
                    if matches!(recipe.shape, Shape::Linear { .. })
                        == matches!(shape, Shape::Linear { .. }) =>
                {
                    Ok(recipe)
                }
                Some(recipe) => Ok(Recipe { shape, ..recipe }),
                None => current
                    .ramp_from_solid(shape)
                    .map_err(|error| ApplicationError::new(error).into()),
            }
        };
        let recipe = match kind {
            Kind::Automatic => {
                self.0.desk.edit(cx.now(), Edit::Once, |theme| {
                    target.install(theme, mode, None)
                })?;
                self.leave(mode, target, left)?;
                return self.reload();
            }
            Kind::Solid => {
                let at = self
                    .0
                    .stop
                    .get()?
                    .min(current.stops.len().saturating_sub(1));
                let source = current
                    .stops
                    .get(at)
                    .map_or(ThemeSource::BASE, |stop| stop.1);
                let solid = Recipe::new(Shape::Solid, [(0., source)]);
                self.install(cx, Edit::Once, &solid)?;
                return self.leave(mode, target, left);
            }
            Kind::Linear => ramp(Shape::across(0., 1.))?,
            Kind::Radial => ramp(Shape::CENTERED)?,
        };
        self.install(cx, Edit::Once, &recipe)
    }
    /// Remembers the target's own ramp, which a switch of kind just replaced.
    fn leave(
        &self,
        mode: ThemeMode,
        target: Target,
        ramp: Option<Recipe>,
    ) -> Result<(), RuntimeError> {
        let by = target.own(self.0.desk.theme(), mode)?;
        self.0.left.replace(ramp.map(|recipe| Left {
            mode,
            target,
            recipe,
            by,
            chapter: self.0.desk.chapter(),
        }));
        Ok(())
    }
    fn set_direction(&self, cx: &EventContext, direction: Direction) -> Result<(), RuntimeError> {
        self.change(cx, Edit::Once, |recipe| {
            recipe.shape = match direction {
                Direction::Across => Shape::across(1., 0.),
                Direction::Down => Shape::across(0., 1.),
                Direction::Diagonal => Shape::across(1., 1.),
                Direction::Angle => match recipe.shape.fixed() {
                    Some((center, half)) => Shape::from_fixed(center, half),
                    None => {
                        let reach = 40. * std::f32::consts::FRAC_1_SQRT_2;
                        Shape::from_fixed(Place::at(0.5, 0.5), [reach, reach])
                    }
                },
                // Free is the result of moving a handle. From another direction
                // it only frees the endpoints.
                Direction::Free => match recipe.shape {
                    Shape::Linear { .. } if recipe.shape.fixed().is_some() => Shape::Linear {
                        from: Place::at(0.25, 0.25),
                        to: Place::at(0.75, 0.75),
                    },
                    shape => shape,
                },
            };
        })
    }
    pub(super) fn choose_stop(&self, index: usize) -> Result<(), RuntimeError> {
        self.set_stop(index)?;
        self.sync()
    }
    pub(super) fn move_stop(
        &self,
        cx: &EventContext,
        step: Edit,
        at: f32,
    ) -> Result<(), RuntimeError> {
        self.reload()?;
        let mut recipe = self.0.recipe.get()?;
        let index = self.0.stop.get()?;
        if index >= recipe.stops.len() {
            return Ok(());
        }
        let moved = recipe.move_stop(index, at);
        self.0.stop.set_changed(moved)?;
        self.install(cx, step, &recipe)
    }
    pub(super) fn add_stop(
        &self,
        cx: &EventContext,
        step: Edit,
        at: f32,
    ) -> Result<bool, RuntimeError> {
        self.reload()?;
        let mut recipe = self.0.recipe.get()?;
        if recipe.stops.len() >= Gradient::MAX_STOPS {
            self.0.desk.say(format!(
                "A gradient holds at most {} colors.",
                Gradient::MAX_STOPS
            ))?;
            return Ok(false);
        }
        let index = recipe.add_stop(at.clamp(0., 1.));
        self.0.stop.set_changed(index)?;
        self.another_color()?;
        self.install(cx, step, &recipe)?;
        Ok(true)
    }
    /// Adds a color halfway to the next one, or to the previous for the last.
    pub(super) fn add_after(&self, cx: &EventContext) -> Result<bool, RuntimeError> {
        let stops = self.0.recipe.get()?.stops;
        let index = self.0.stop.get()?.min(stops.len().saturating_sub(1));
        let Some(&(at, _)) = stops.get(index) else {
            return Ok(false);
        };
        let other = stops
            .get(index + 1)
            .or_else(|| index.checked_sub(1).and_then(|before| stops.get(before)));
        let middle = other.map_or(0.5, |&(other, _)| (at + other) / 2.);
        self.add_stop(cx, Edit::Once, middle)
    }
    pub(super) fn remove_stop(&self, cx: &EventContext) -> Result<(), RuntimeError> {
        self.reload()?;
        let mut recipe = self.0.recipe.get()?;
        let index = self.0.stop.get()?;
        if recipe.stops.len() <= 2 || index >= recipe.stops.len() {
            return self.0.desk.say("A gradient needs at least two colors.");
        }
        recipe.stops.remove(index);
        self.0.stop.set_changed(index.min(recipe.stops.len() - 1))?;
        self.another_color()?;
        self.install(cx, Edit::Once, &recipe)
    }
    fn set_source(
        &self,
        cx: &EventContext,
        step: Edit,
        source: ThemeSource,
    ) -> Result<(), RuntimeError> {
        let index = self.0.stop.get()?;
        self.change(cx, step, |recipe| {
            if let Some(stop) = recipe.stops.get_mut(index) {
                stop.1 = source;
            }
        })
    }
    pub(super) fn set_tone(
        &self,
        cx: &EventContext,
        step: Edit,
        tone: f32,
    ) -> Result<(), RuntimeError> {
        let tone = (tone.clamp(-1., 1.) * 100.).round() / 100.;
        let source = ThemeSource::base_tone(tone).map_err(ApplicationError::new)?;
        self.set_source(cx, step, source)
    }
    /// Changes where the color comes from while it keeps looking the same,
    /// as far as the new origin allows.
    fn set_color_from(&self, cx: &EventContext, from: ColorFrom) -> Result<(), RuntimeError> {
        let source = match from {
            ColorFrom::Surface => ThemeSource::BASE,
            ColorFrom::Palette => self.0.fields.role.get()?.into(),
            ColorFrom::Custom => self.0.fields.color.get()?.into(),
        };
        self.set_source(cx, Edit::Once, source)
    }
    /// Copies the shown fill to a family, or to every surface.
    fn copy_to(&self, cx: &EventContext, group: Option<PaintGroup>) -> Result<(), RuntimeError> {
        self.reload()?;
        self.0.desk.turn_page();
        let mode = self.mode()?;
        let paint = self
            .0
            .recipe
            .get()?
            .paint()
            .map_err(ApplicationError::new)?;
        self.0.desk.edit(cx.now(), Edit::Once, |theme| {
            if let Some(group) = group {
                return Target::Family(group).install(theme, mode, Some(paint));
            }
            for group in groups() {
                theme.set_group_paint(mode, group, paint.clone())?;
            }
            for &role in PaintRole::ALL {
                match role.group() {
                    Some(_) => theme.reset_paint(mode, role)?,
                    None => theme.set_paint(mode, role, paint.clone())?,
                };
            }
            Ok(())
        })?;
        self.0.desk.say(match group {
            Some(group) => format!(
                "Used this fill on {} in {mode:?} mode.",
                Target::Family(group).title()
            ),
            None => format!("Used this fill on every surface in {mode:?} mode."),
        })?;
        self.reload()
    }
    /// Removes the fills that keep members from following their family.
    fn rejoin(&self, cx: &EventContext) -> Result<(), RuntimeError> {
        let Target::Family(group) = self.0.target.get()? else {
            return Ok(());
        };
        self.0.desk.turn_page();
        let mode = self.mode()?;
        self.0.desk.edit(cx.now(), Edit::Once, |theme| {
            for &role in PaintRole::ALL {
                if role.group() == Some(group) {
                    theme.reset_paint(mode, role)?;
                }
            }
            Ok(())
        })?;
        self.reload()
    }
}

fn button(
    title: impl Into<pert_ui::TextSource>,
    editor: &Editor,
    action: impl Fn(&Editor, &EventContext) -> Result<(), RuntimeError> + 'static,
) -> Button {
    let editor = editor.clone();
    Button::new(title, move |cx| action(&editor, cx))
}

/// Content that takes no space while `shown` is false.
fn when(key: &str, shown: ReadSignal<bool>, content: Element) -> Element {
    View::new(content)
        .visible_signal(shown)
        .key(key)
        .structural()
}
fn caption(key: &str, text: impl Into<pert_ui::TextSource>) -> Element {
    Label::new(text).style(TextStyle::Caption).key(key)
}

const LIST_WIDTH: f32 = 476.;
const NAME_WIDTH: u16 = 84;
const TILE_WIDTH: u16 = 80;

/// Step one: the families and the surfaces they hold.
fn surfaces(editor: &Editor) -> Result<Element, GalleryError> {
    let target = editor.target();
    let mut blocks = Vec::new();
    for (group, rows) in FAMILIES {
        let family = Target::Family(*group);
        let (chooser, group) = (editor.clone(), *group);
        let head = Button::new(
            target.map(move |current| {
                if *current == family {
                    RichText::new().icon(Icon::Check).gap().text(family.title())
                } else {
                    RichText::from(family.title())
                }
            })?,
            move |_| chooser.choose(family),
        )
        .key("choose-family");
        let state = editor.0.families.map(move |families| {
            if families.contains(&group) {
                "Custom fill".to_owned()
            } else {
                "Theme color".to_owned()
            }
        })?;
        let mut lines = vec![Wrap::new([head, caption("family-state", state)]).key("family")];
        for (name, states) in *rows {
            let mut cells = vec![cell("name", NAME_WIDTH, caption("text", *name))];
            for (column, role) in states.iter().enumerate() {
                let Some(role) = *role else {
                    cells.push(cell(
                        &format!("none-{column}"),
                        TILE_WIDTH,
                        caption("none", ""),
                    ));
                    continue;
                };
                let surface = Target::Surface(role);
                let chooser = editor.clone();
                let under =
                    (role == PaintRole::FloatingTitleHover).then_some(PaintRole::FloatingTitle);
                cells.push(
                    Tile::new(
                        Face::Surface(role, under),
                        surface.title(),
                        Size::from([TILE_WIDTH, 30]),
                        editor.palette(),
                        move |_| chooser.choose(surface),
                    )
                    .chosen(target.map(move |current| *current == surface)?)
                    .marked(editor.0.marks.map(move |marks| marks.contains(&role))?)
                    .key(format!("surface-{role:?}")),
                );
            }
            lines.push(Row::new(cells).align(Align::Center).key(*name));
        }
        blocks.push(
            Column::new(lines)
                .gap(Length::from(2))
                .key(format!("family-{group:?}")),
        );
    }
    let heads = std::iter::once(cell("none", NAME_WIDTH, caption("text", ""))).chain(
        STATES
            .iter()
            .map(|state| cell(state, TILE_WIDTH, caption("text", *state))),
    );
    Ok(panel(
        "surface-overview",
        "1. Choose what to style",
        std::iter::once(caption(
            "surface-help",
            "A family button styles its states together, except disabled ones. A swatch styles that state alone; a dot marks a fill of its own.",
        ))
        .chain([Row::new(heads).key("state-heads")])
        .chain(blocks),
    ))
}

/// Working controls, so hover and press can be tried while editing.
fn samples(ui: &Runtime) -> Result<Element, GalleryError> {
    let choice = ui.signal(1_u8);
    let controls = Wrap::new([
        Button::new("Try me", |_| Ok(())).key("sample-button"),
        Button::new("Disabled", |_| Ok(()))
            .disabled()
            .key("sample-disabled"),
        Select::new(
            ui,
            choice,
            [
                Choice::new(1, "First choice"),
                Choice::new(2, "Second choice"),
            ],
        )?
        .key("sample-select")
        .with_label("Sample choice"),
    ]);
    let window = FloatingWindow::new(
        ui,
        "sample-window",
        "Window title",
        Container::new(controls.key("sample-controls"))
            .padding(MetricRole::GroupPadding)
            .key("sample-body"),
    )
    .fixed_size(Size::from([420, 96]))?
    .closable(false)
    .movable(false);
    Ok(panel(
        "live-sample",
        "Live sample",
        [
            Container::new(WindowLayer::new([window]).key("sample-layer"))
                .preferred_size(Size::from([430, 104]))
                .key("sample-stage"),
        ],
    ))
}

/// A number field of its own for each identity, or why there is none.
fn made(
    field: Result<InlineInteger, impl std::fmt::Display>,
    identity: impl std::fmt::Debug,
) -> Element {
    let key = format!("field-{identity:?}");
    match field {
        Ok(field) => field.key(key),
        Err(error) => label(&key, error.to_string()),
    }
}

/// The color of the chosen stop.
fn stop_editor(ui: &Runtime, editor: &Editor) -> Result<Element, GalleryError> {
    let fields = &editor.0.fields;
    let from = |kind| fields.color_from.map(move |from| *from == kind);
    let title = ReadSignal::combine((&editor.0.recipe, &editor.0.stop), |(recipe, stop)| {
        if recipe.is_ramp() {
            format!("Color {} of {}", stop + 1, recipe.stops.len())
        } else {
            "Color".to_owned()
        }
    })?;
    let origin = {
        let editor = editor.clone();
        SegmentedControl::new(
            &fields.color_from,
            [
                Choice::new(ColorFrom::Surface, "Surface color"),
                Choice::new(ColorFrom::Palette, "Palette color"),
                Choice::new(ColorFrom::Custom, "Custom color"),
            ],
        )?
        .on_change(move |cx, from| editor.set_color_from(cx, *from))
    };
    let tone = {
        let (editor, value) = (editor.clone(), fields.tone_percent.clone());
        Dynamic::new(editor.0.chosen.clone(), move |_, chosen| {
            let editor = editor.clone();
            let field = InlineInteger::new(&value).range(-100, 100);
            let field = field.map(|field| {
                field
                    .label("Lightness")
                    .unit("%")
                    .stepper(true)
                    .on_save(move |cx, value| {
                        let step = editor.step("tone-number");
                        editor.set_tone(cx, step, value as f32 / 100.)
                    })
            });
            made(field, *chosen)
        })
    };
    let role = {
        let editor = editor.clone();
        Select::new(
            ui,
            &fields.role,
            ColorRole::ALL
                .iter()
                .map(|&role| Choice::new(role, super::appearance::role_title(role))),
        )?
        .on_change(move |cx, role| {
            let step = editor.step("role");
            editor.set_source(cx, step, (*role).into())
        })
    };
    let color = {
        let editor = editor.clone();
        ColorPicker::new(&fields.color)
            .alpha(true)
            .name("Custom color")
            .on_change(move |cx, color| {
                let step = editor.commit("color");
                editor.set_source(cx, step, color.into())
            })
            .into_popover()
    };
    let hex = fields.color.map(|color| color.to_hex())?;
    let position = {
        let (editor, value) = (editor.clone(), fields.position.clone());
        Dynamic::new(editor.0.chosen.clone(), move |_, chosen| {
            let editor = editor.clone();
            let field = InlineInteger::new(&value).range(0, 100);
            let field = field.map(|field| {
                field
                    .label("Position")
                    .unit("%")
                    .stepper(true)
                    .on_save(move |cx, value| {
                        let step = editor.step("position");
                        editor.move_stop(cx, step, value as f32 / 100.)
                    })
            });
            made(field, *chosen)
        })
    };
    let removable = editor.0.recipe.map(|recipe| recipe.stops.len() > 2)?;
    let room = editor
        .0
        .recipe
        .map(|recipe| recipe.stops.len() < Gradient::MAX_STOPS)?;
    let actions = Wrap::new([
        position.key("stop-position"),
        button("Add color", editor, |editor, cx| {
            editor.add_after(cx).map(|_| ())
        })
        .leading_icon(Icon::Add)
        .enabled(room)
        .key("add-stop"),
        button("Remove", editor, Editor::remove_stop)
            .leading_icon(Icon::Delete)
            .enabled(removable)
            .key("remove-stop"),
        button("Reverse", editor, |editor, cx| {
            let last = editor.0.recipe.get()?.stops.len().saturating_sub(1);
            let stop = editor.0.stop.get()?;
            // The same color, which is now as far from the other end.
            editor.0.stop.set_changed(last.saturating_sub(stop))?;
            editor.change(cx, Edit::Once, Recipe::reverse)
        })
        .leading_icon(Icon::Repeat)
        .key("reverse-stops"),
    ]);
    Ok(Column::new([
        // Outside a Wrap, which would let the segments leave a narrow page.
        Label::new(title).key("stop-title"),
        origin.key("color-from").with_label("Color source"),
        when(
            "surface-color",
            from(ColorFrom::Surface)?,
            Wrap::new([
                caption("darker", "Darker"),
                ToneSlider::new(editor).key("tone"),
                caption("lighter", "Lighter"),
                tone.key("tone-number"),
            ])
            .key("tone-row"),
        ),
        when(
            "palette-color",
            from(ColorFrom::Palette)?,
            Wrap::new([role.key("stop-role").with_label("Palette color")]).key("role-row"),
        ),
        when(
            "custom-color",
            from(ColorFrom::Custom)?,
            Wrap::new([color.key("stop-color"), label("stop-hex", hex)]).key("color-row"),
        ),
        when(
            "stop-actions",
            editor.editable(),
            actions.key("stop-action-row"),
        ),
    ])
    .key("stop-editor"))
}

/// Exact numbers and sampling, out of the way until wanted.
fn fine_tuning(ui: &Runtime, editor: &Editor) -> Result<Element, GalleryError> {
    let fields = &editor.0.fields;
    let mut numbers = Vec::new();
    for (number, signal) in &fields.numbers {
        let number = *number;
        let (key, title, unit, low, high) = number.field();
        let (edited, signal) = (editor.clone(), signal.clone());
        let field = Dynamic::new(&editor.0.ramp, move |_, ramp| {
            let edited = edited.clone();
            let field = InlineInteger::new(&signal).range(low, high);
            let field = field.map(|field| {
                field
                    .label(title)
                    .unit(unit)
                    .stepper(true)
                    .on_save(move |cx, value| {
                        let step = edited.step(key);
                        edited.change(cx, step, |recipe| {
                            recipe.shape = number.write(recipe.shape, value);
                        })
                    })
            });
            made(field, ramp)
        });
        numbers.push(when(
            &format!("{key}-field"),
            editor
                .0
                .recipe
                .map(move |recipe| number.applies(recipe.shape))?,
            field.key(format!("number-{key}")),
        ));
    }
    let space = {
        let editor = editor.clone();
        InlineSelect::new(
            ui,
            &fields.space,
            [
                Choice::new(GradientSpace::Oklab, "Even (Oklab)"),
                Choice::new(GradientSpace::Linear, "Light (linear RGB)"),
                Choice::new(GradientSpace::Srgb, "Classic (sRGB)"),
            ],
        )?
        .label("Blend colors")
        .on_change(move |cx, space| editor.change(cx, Edit::Once, |recipe| recipe.space = *space))
    };
    let extend = {
        let editor = editor.clone();
        InlineSelect::new(
            ui,
            &fields.extend,
            [
                Choice::new(GradientExtend::Pad, "Hold the end colors"),
                Choice::new(GradientExtend::Repeat, "Repeat"),
                Choice::new(GradientExtend::Reflect, "Mirror"),
            ],
        )?
        .label("Beyond the ends")
        .on_change(move |cx, extend| {
            editor.change(cx, Edit::Once, |recipe| recipe.extend = *extend)
        })
    };
    Ok(Collapsible::new(
        "Exact values and blending",
        Column::new([
            Wrap::new(numbers).key("numbers"),
            Wrap::new([space.key("gradient-space"), extend.key("gradient-extend")]).key("sampling"),
        ])
        .key("exact-values"),
    )
    .expanded(false)
    .persist(false)
    .key("fine-tuning"))
}

/// Step two: the fill of the chosen surface.
fn fill_editor(ui: &Runtime, editor: &Editor) -> Result<Element, GalleryError> {
    let fields = &editor.0.fields;
    let heading = editor.0.target.map(|target| target.title())?;
    let explanation = ReadSignal::combine((&editor.0.target, &fields.kind), |(target, kind)| {
        let automatic = *kind == Kind::Automatic;
        match target {
            Target::Family(_) if automatic => {
                "Each state shows its palette color. Pick a look or a fill to style the family."
                    .to_owned()
            }
            Target::Family(_) => "Shared by every state without a fill of its own.".to_owned(),
            Target::Surface(role) => match (role.group(), automatic) {
                (Some(group), true) => format!(
                    "Follows {}. An edit here gives it a fill of its own.",
                    Target::Family(group).title()
                ),
                (None, true) => {
                    "Shows its palette color. An edit here gives it a fill of its own.".to_owned()
                }
                (Some(group), false) => format!(
                    "Has its own fill. Choose Automatic to follow {} again.",
                    Target::Family(group).title()
                ),
                (None, false) => {
                    "Has its own fill. Choose Automatic to show its palette color again.".to_owned()
                }
            },
        }
    })?;
    let separate =
        ReadSignal::combine(
            (&editor.0.target, &editor.0.marks),
            |(target, marks)| match target {
                Target::Family(group) => marks
                    .iter()
                    .filter(|role| role.group() == Some(*group))
                    .count(),
                Target::Surface(_) => 0,
            },
        )?;
    let kind = {
        let editor = editor.clone();
        SegmentedControl::new(
            &fields.kind,
            [
                Choice::new(Kind::Automatic, "Automatic"),
                Choice::new(Kind::Solid, "Solid"),
                Choice::new(Kind::Linear, "Linear gradient"),
                Choice::new(Kind::Radial, "Radial gradient"),
            ],
        )?
        .on_change(move |cx, kind| editor.set_kind(cx, *kind))
    };
    let direction = {
        let editor = editor.clone();
        SegmentedControl::new(
            &fields.direction,
            [
                Choice::new(Direction::Across, "Across"),
                Choice::new(Direction::Down, "Down"),
                Choice::new(Direction::Diagonal, "Diagonal"),
                Choice::new(Direction::Angle, "Fixed angle"),
                Choice::new(Direction::Free, "Free"),
            ],
        )?
        .on_change(move |cx, direction| editor.set_direction(cx, *direction))
    };
    let mut looks = Vec::new();
    for (key, name, recipe) in quick_starts()? {
        let paint = recipe.paint()?;
        let same = recipe.clone();
        let chosen =
            ReadSignal::combine((&editor.0.recipe, &fields.kind), move |(current, kind)| {
                *kind != Kind::Automatic && *current == same
            })?;
        let editor = editor.clone();
        let (palette, target) = (editor.palette(), editor.target());
        looks.push(
            Tile::new(
                Face::Recipe(paint, target),
                name,
                Size::from([66, 38]),
                palette,
                move |cx| {
                    editor.set_stop(0)?;
                    editor.another_ramp()?;
                    editor.install(cx, Edit::Once, &recipe)
                },
            )
            .captioned()
            .chosen(chosen)
            .key(key),
        );
    }
    let copies = [
        ("assign-controls", Some(PaintGroup::ControlSurface)),
        ("assign-panels", Some(PaintGroup::PanelSurface)),
        ("assign-titles", Some(PaintGroup::HeaderSurface)),
        ("assign-every-surface", None),
    ]
    .map(|(key, group)| {
        let title = group.map_or("Everything".to_owned(), |group| {
            Target::Family(group).title()
        });
        button(title, editor, move |editor, cx| editor.copy_to(cx, group)).key(key)
    });
    let linear = fields.kind.map(|kind| *kind == Kind::Linear)?;
    let own = fields.kind.map(|kind| *kind != Kind::Automatic)?;
    let readable = ReadSignal::combine(
        (&editor.0.recipe, &editor.0.target, editor.palette()),
        |(recipe, target, palette)| readability(recipe, *target, palette),
    )?;
    let hard_to_read = readable.map(|warning| !warning.is_empty())?;
    Ok(panel(
        "gradient-editor",
        "2. Shape the fill",
        [
            Wrap::new([
                Label::new(heading)
                    .style(TextStyle::Heading)
                    .key("editing-target"),
                caption("editing-state", explanation),
            ])
            .key("editing"),
            when(
                "separate-states",
                separate.map(|count| *count > 0)?,
                Wrap::new([
                    caption(
                        "separate-count",
                        separate.map(|count| match count {
                            1 => "1 state keeps its own fill.".to_owned(),
                            count => format!("{count} states keep their own fill."),
                        })?,
                    ),
                    button("Let them follow", editor, Editor::rejoin).key("rejoin"),
                ])
                .key("separate-row"),
            ),
            kind.key("fill-kind").with_label("Fill"),
            Wrap::new(looks).key("looks"),
            PaintCanvas::new(editor).key("paint-canvas"),
            when("direction-row", linear, direction.key("gradient-direction").with_label("Direction")),
            when(
                "stops-row",
                editor.editable(),
                Column::new([
                    ColorBar::new(editor).key("color-bar"),
                    caption(
                        "bar-help",
                        "Click the bar to add a color, drag a handle to move it, press Delete to remove it.",
                    ),
                ])
                .key("color-stops"),
            ),
            when("color-section", own, stop_editor(ui, editor)?),
            when(
                "readability",
                hard_to_read,
                Label::new(readable)
                    .leading_icon(Icon::Warning)
                    .key("readability-warning"),
            ),
            when(
                "tuning-section",
                editor.editable(),
                fine_tuning(ui, editor)?,
            ),
            Wrap::new(
                std::iter::once(caption("copy-title", "Use this fill on")).chain(copies),
            )
            .key("copy-row"),
        ],
    ))
}

/// Warns when the text of a surface is hard to read on one of its colors. A
/// family is judged in every state it has.
fn readability(recipe: &Recipe, target: Target, palette: &Palette) -> String {
    const MINIMUM: f32 = 3.;
    let roles: Vec<_> = match target {
        Target::Surface(role) => vec![role],
        Target::Family(group) => PaintRole::ALL
            .iter()
            .copied()
            .filter(|role| role.group() == Some(group))
            .collect(),
    };
    let worst = roles
        .into_iter()
        .filter_map(|role| {
            let ink = match role {
                PaintRole::ButtonFrame
                | PaintRole::ButtonFrameHover
                | PaintRole::SelectFrame
                | PaintRole::SelectFrameHover
                | PaintRole::MultiSelectFrame
                | PaintRole::MultiSelectFrameHover
                // A window's title is drawn in the same color.
                | PaintRole::FloatingTitle
                | PaintRole::FloatingTitleHover => ColorRole::OnButton,
                PaintRole::ButtonFramePressed => ColorRole::OnButtonPressed,
                PaintRole::PanelBackground | PaintRole::PopupBackground => ColorRole::OnSurface,
                PaintRole::TooltipBackground => ColorRole::OnTooltip,
                _ => return None,
            };
            let ink = OpaqueColor::try_from(palette.color(ink)).ok()?;
            recipe
                .stops
                .iter()
                .map(|&(_, source)| solid_color(source, role, palette))
                .filter_map(|color| OpaqueColor::try_from(color).ok())
                .map(|color| (ink.contrast_ratio(color), role))
                .min_by(|a, b| a.0.total_cmp(&b.0))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match worst {
        Some((ratio, role)) if ratio < MINIMUM => format!(
            "Text on {} may be hard to read: its weakest color gives {ratio:.1}:1, and 4.5:1 reads well.",
            Target::Surface(role).title()
        ),
        _ => String::new(),
    }
}

pub(crate) fn editor(ui: &Runtime, desk: &ThemeDesk) -> Result<Element, GalleryError> {
    let editor = Editor::new(ui, desk)?;
    // The live sample sits above the fill, so an edit shows where it is made.
    let columns = Beside::new(
        Column::new([surfaces(&editor)?])
            .gap(MetricRole::SectionGap)
            .align(Align::Stretch)
            .key("surface-column")
            .structural(),
        LIST_WIDTH,
        Column::new([samples(ui)?, fill_editor(ui, &editor)?])
            .gap(MetricRole::SectionGap)
            .align(Align::Stretch)
            .key("fill-column")
            .structural(),
        480.,
    );
    let external = ReadSignal::combine(
        (
            desk.revision(),
            desk.theme().mode_binding()?,
            editor.palette(),
        ),
        |values| *values,
    )?;
    Ok(Follow::new(
        external,
        Column::new([
            desk.toolbar(ui)?,
            columns.key("paint-workspace").structural(),
        ])
        .gap(MetricRole::SectionGap)
        .align(Align::Stretch)
        .key("surface-editor")
        .structural(),
        move |_, _| editor.reload(),
    )
    .key("surface-editor-page")
    .structural())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pert_ui::Paint;

    #[test]
    fn every_exact_value_reads_back_what_it_wrote() {
        for shape in [
            Shape::across(1., 0.),
            Shape::CENTERED,
            Shape::from_fixed(Place::at(0.5, 0.5), [30., 40.]),
        ] {
            for number in Number::ALL {
                assert_eq!(number.applies(shape), number.read(shape).is_some());
                if number.applies(shape) {
                    let written = number.write(shape, 37);
                    assert_eq!(number.read(written), Some(37), "{number:?} of {shape:?}");
                } else {
                    assert_eq!(number.write(shape, 37), shape, "{number:?} of {shape:?}");
                }
            }
        }
    }
    #[test]
    fn built_in_fills_are_readable_and_a_clashing_one_is_reported() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let palette = super::super::desk::built_in(mode);
            let flat = Recipe::new(Shape::Solid, [(0., ThemeSource::BASE)]);
            for group in groups() {
                assert_eq!(readability(&flat, Target::Family(group), &palette), "");
            }
            for (key, _, recipe) in quick_starts().unwrap() {
                for group in groups() {
                    let warning = readability(&recipe, Target::Family(group), &palette);
                    assert_eq!(warning, "", "{key} on {group:?} in {mode:?} mode");
                }
            }
            let ink: ThemeSource = ColorRole::OnButton.into();
            let clash = Recipe::new(Shape::Solid, [(0., ink)]);
            let target = Target::Surface(PaintRole::ButtonFrame);
            assert!(readability(&clash, target, &palette).contains("Button · resting"));
            // A title is drawn as a button's text is, whatever other text has.
            let dark = Color::from_srgb8(10, 10, 10, 255);
            let light = Color::from_srgb8(245, 245, 245, 255);
            let own = palette
                .with_color(ColorRole::OnButton, dark)
                .with_color(ColorRole::OnSurfaceContainer, light);
            for role in [PaintRole::FloatingTitle, PaintRole::FloatingTitleHover] {
                let target = Target::Surface(role);
                assert_ne!(readability(&clash, target, &own), "", "{role:?}");
                let light = Recipe::new(Shape::Solid, [(0., light.into())]);
                assert_eq!(readability(&light, target, &own), "", "{role:?}");
            }
        }
    }
    #[test]
    fn a_resolved_preview_color_is_the_paint_the_theme_would_draw() {
        let palette = Palette::dark();
        let role = PaintRole::ButtonFrameHover;
        let source = ThemeSource::base_tone(0.1).unwrap();
        let bounds = Rect::from_size(Size::from([4, 4]));
        assert_eq!(
            ThemePaint::solid(source).resolve(role, &palette, bounds),
            Some(Paint::Solid(solid_color(source, role, &palette)))
        );
    }
}
