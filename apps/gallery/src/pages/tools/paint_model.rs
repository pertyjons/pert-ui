//! What the surface editor edits: a target, and a recipe read from the theme.
use super::desk::built_in;
use pert_ui::{
    Color, GradientError, GradientExtend, GradientSpace, PaintGroup, PaintRole, Rect, RuntimeError,
    ThemeCoord, ThemeManager, ThemeMode, ThemePaint, ThemePaintError, ThemePaintGeometry,
    ThemePoint, ThemeSource, ThemeSourceKind,
};

/// What an edit applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Target {
    /// Every state of a family that has no fill of its own.
    Family(PaintGroup),
    /// One state of one component.
    Surface(PaintRole),
}
impl Target {
    pub(super) fn title(self) -> String {
        match self {
            Self::Family(PaintGroup::ControlSurface) => "Buttons & choices".into(),
            Self::Family(PaintGroup::PanelSurface) => "Panels & popups".into(),
            Self::Family(PaintGroup::HeaderSurface) => "Window titles".into(),
            Self::Family(other) => format!("{other:?}"),
            Self::Surface(role) => surface_title(role),
        }
    }
    /// The surface that stands for the target in previews.
    pub(super) fn sample(self) -> PaintRole {
        match self {
            Self::Surface(role) => role,
            Self::Family(group) => PaintRole::ALL
                .iter()
                .copied()
                .find(|role| role.group() == Some(group))
                .unwrap_or(PaintRole::ButtonFrame),
        }
    }
    pub(super) fn own(
        self,
        theme: &ThemeManager,
        mode: ThemeMode,
    ) -> Result<Option<ThemePaint>, RuntimeError> {
        match self {
            Self::Family(group) => theme.group_paint_override(mode, group),
            Self::Surface(role) => theme.paint_override(mode, role),
        }
    }
    /// The fill in effect: its own, its family's, or the palette color.
    pub(super) fn effective(
        self,
        theme: &ThemeManager,
        mode: ThemeMode,
    ) -> Result<ThemePaint, RuntimeError> {
        if let Some(paint) = self.own(theme, mode)? {
            return Ok(paint);
        }
        if let Self::Surface(role) = self
            && let Some(group) = role.group()
            && let Some(paint) = theme.group_paint_override(mode, group)?
        {
            return Ok(paint);
        }
        Ok(ThemePaint::solid(ThemeSource::BASE))
    }
    pub(super) fn install(
        self,
        theme: &ThemeManager,
        mode: ThemeMode,
        paint: Option<ThemePaint>,
    ) -> Result<(), RuntimeError> {
        match (self, paint) {
            (Self::Family(group), Some(paint)) => theme.set_group_paint(mode, group, paint),
            (Self::Family(group), None) => theme.reset_group_paint(mode, group),
            (Self::Surface(role), Some(paint)) => theme.set_paint(mode, role, paint),
            (Self::Surface(role), None) => theme.reset_paint(mode, role),
        }
        .map(|_| ())
    }
}

/// The state columns of the surface table.
pub(super) const STATES: [&str; 4] = ["Resting", "Hovered", "Pressed", "Disabled"];

/// A component and its surface in each state, `None` where it has none.
pub(super) type SurfaceRow = (&'static str, [Option<PaintRole>; 4]);

/// The surface table, by family.
pub(super) const FAMILIES: &[(PaintGroup, &[SurfaceRow])] = {
    use PaintRole::*;
    &[
        (
            PaintGroup::ControlSurface,
            &[
                (
                    "Button",
                    [
                        Some(ButtonFrame),
                        Some(ButtonFrameHover),
                        Some(ButtonFramePressed),
                        Some(ButtonFrameDisabled),
                    ],
                ),
                (
                    "Select",
                    [
                        Some(SelectFrame),
                        Some(SelectFrameHover),
                        None,
                        Some(SelectFrameDisabled),
                    ],
                ),
                (
                    "Multi-select",
                    [
                        Some(MultiSelectFrame),
                        Some(MultiSelectFrameHover),
                        None,
                        Some(MultiSelectFrameDisabled),
                    ],
                ),
            ],
        ),
        (
            PaintGroup::PanelSurface,
            &[
                ("Panel", [Some(PanelBackground), None, None, None]),
                ("Popup", [Some(PopupBackground), None, None, None]),
                ("Tooltip", [Some(TooltipBackground), None, None, None]),
            ],
        ),
        (
            PaintGroup::HeaderSurface,
            &[(
                "Title bar",
                [Some(FloatingTitle), Some(FloatingTitleHover), None, None],
            )],
        ),
    ]
};

fn surface_title(role: PaintRole) -> String {
    for (name, states) in FAMILIES.iter().flat_map(|(_, rows)| rows.iter()) {
        if let Some(column) = states.iter().position(|state| *state == Some(role)) {
            return format!("{name} · {}", STATES[column].to_lowercase());
        }
    }
    // The public list may grow before this table does.
    format!("{role:?}")
}

/// A point relative to the surface, with optional offsets in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) fraction: [f32; 2],
    pub(super) offset: [f32; 2],
}
impl Place {
    pub(super) const fn at(x: f32, y: f32) -> Self {
        Self {
            fraction: [x, y],
            offset: [0.; 2],
        }
    }
    fn read(point: ThemePoint) -> Self {
        Self {
            fraction: [point.x().fraction(), point.y().fraction()],
            offset: [point.x().offset(), point.y().offset()],
        }
    }
    fn point(self) -> Result<ThemePoint, GradientError> {
        Ok(ThemePoint::new(
            ThemeCoord::new(self.fraction[0], self.offset[0])?,
            ThemeCoord::new(self.fraction[1], self.offset[1])?,
        ))
    }
    pub(super) fn within(self, size: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|axis| self.fraction[axis] * size[axis] + self.offset[axis])
    }
    /// The place that lands on `position` while keeping its pixel offsets.
    pub(super) fn moved_to(self, position: [f32; 2], size: [f32; 2]) -> Self {
        Self {
            fraction: [0, 1].map(|axis| (position[axis] - self.offset[axis]) / size[axis].max(1.)),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    Solid,
    Linear {
        from: Place,
        to: Place,
    },
    Radial {
        center: Place,
        radii: Place,
        inner: f32,
    },
}
impl Shape {
    /// The longest ramp of a fixed length, in logical pixels.
    pub(super) const LONGEST: f32 = 4096.;
    /// The center and half-length vector of a ramp with a fixed pixel length,
    /// which keeps its angle on every surface.
    pub(super) fn fixed(self) -> Option<(Place, [f32; 2])> {
        match self {
            Self::Linear { from, to }
                if from.fraction == to.fraction
                    && from.offset[0] == -to.offset[0]
                    && from.offset[1] == -to.offset[1] =>
            {
                Some((Place::at(to.fraction[0], to.fraction[1]), to.offset))
            }
            _ => None,
        }
    }
    pub(super) fn from_fixed(center: Place, half: [f32; 2]) -> Self {
        Self::Linear {
            from: Place {
                offset: half.map(|v| -v),
                ..center
            },
            to: Place {
                offset: half,
                ..center
            },
        }
    }
    pub(super) const fn across(x: f32, y: f32) -> Self {
        Self::Linear {
            from: Place::at(0., 0.),
            to: Place::at(x, y),
        }
    }
    pub(super) const CENTERED: Self = Self::Radial {
        center: Place::at(0.5, 0.5),
        radii: Place::at(0.5, 0.5),
        inner: 0.,
    };
}

/// An editable copy of a [`ThemePaint`].
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Recipe {
    pub(super) shape: Shape,
    pub(super) stops: Vec<(f32, ThemeSource)>,
    pub(super) space: GradientSpace,
    pub(super) extend: GradientExtend,
}
impl Recipe {
    pub(super) fn new(shape: Shape, stops: impl Into<Vec<(f32, ThemeSource)>>) -> Self {
        Self {
            shape,
            stops: stops.into(),
            space: GradientSpace::default(),
            extend: GradientExtend::default(),
        }
    }
    pub(super) fn read(paint: &ThemePaint) -> Self {
        Self {
            shape: match paint.geometry() {
                ThemePaintGeometry::Linear { start, end } => Shape::Linear {
                    from: Place::read(start),
                    to: Place::read(end),
                },
                ThemePaintGeometry::Radial {
                    center,
                    radii,
                    inner,
                } => Shape::Radial {
                    center: Place::read(center),
                    radii: Place::read(radii),
                    inner,
                },
                // A shape this editor does not know is shown by its first color.
                _ => Shape::Solid,
            },
            stops: paint.stops().to_vec(),
            space: paint.space(),
            extend: paint.extend(),
        }
    }
    pub(super) fn paint(&self) -> Result<ThemePaint, GradientError> {
        let paint = match self.shape {
            Shape::Solid => return Ok(ThemePaint::solid(self.first())),
            Shape::Linear { from, to } => {
                ThemePaint::linear(from.point()?, to.point()?, &self.stops)
            }
            Shape::Radial {
                center,
                radii,
                inner,
            } => ThemePaint::radial(center.point()?, radii.point()?, inner, &self.stops),
        }?;
        Ok(paint.with_space(self.space).with_extend(self.extend))
    }
    /// The colors alone, left to right, as the color bar shows them.
    pub(super) fn bar(&self) -> Result<ThemePaint, GradientError> {
        Self {
            shape: if self.is_ramp() {
                Shape::across(1., 0.)
            } else {
                Shape::Solid
            },
            extend: GradientExtend::Pad,
            ..self.clone()
        }
        .paint()
    }
    pub(super) fn is_ramp(&self) -> bool {
        self.shape != Shape::Solid
    }
    pub(super) fn first(&self) -> ThemeSource {
        self.stops.first().map_or(ThemeSource::BASE, |stop| stop.1)
    }
    /// Places a stop and keeps the offsets ordered, returning its new index.
    pub(super) fn move_stop(&mut self, index: usize, at: f32) -> usize {
        let at = (at.clamp(0., 1.) * 1000.).round() / 1000.;
        let mut index = index;
        self.stops[index].0 = at;
        while index + 1 < self.stops.len() && self.stops[index + 1].0 < at {
            self.stops.swap(index, index + 1);
            index += 1;
        }
        while index > 0 && self.stops[index - 1].0 > at {
            self.stops.swap(index, index - 1);
            index -= 1;
        }
        index
    }
    /// Adds a stop that repeats the nearest one's source, so that a fill which
    /// follows the theme keeps following it.
    pub(super) fn add_stop(&mut self, at: f32) -> usize {
        let near = self
            .stops
            .iter()
            .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))
            .map_or(ThemeSource::BASE, |stop| stop.1);
        self.stops.push((1., near));
        self.move_stop(self.stops.len() - 1, at)
    }
    pub(super) fn reverse(&mut self) {
        self.stops.reverse();
        for stop in &mut self.stops {
            stop.0 = 1. - stop.0;
        }
    }
    /// Turns a flat fill into a ramp around its color.
    pub(super) fn ramp_from_solid(&self, shape: Shape) -> Result<Self, ThemePaintError> {
        let tone = |amount: f32| ThemeSource::base_tone(amount.clamp(-1., 1.));
        let stops = match self.first().kind() {
            ThemeSourceKind::Base(amount) => [tone(amount + 0.1)?, tone(amount - 0.08)?],
            _ => [self.first(), ThemeSource::BASE],
        };
        Ok(Self::new(shape, [(0., stops[0]), (1., stops[1])]))
    }
}

/// The color a source gives a surface.
pub(super) fn color_of(source: ThemeSource, role: PaintRole, theme: &ThemeManager) -> Color {
    let mode = theme.mode().unwrap_or(ThemeMode::Dark);
    let palette = theme.palette(mode).unwrap_or_else(|_| built_in(mode));
    solid_color(source, role, &palette)
}
pub(super) fn solid_color(
    source: ThemeSource,
    role: PaintRole,
    palette: &pert_ui::Palette,
) -> Color {
    let any = Rect::from_size(pert_ui::Size::from([1, 1]));
    match ThemePaint::solid(source).resolve(role, palette, any) {
        Some(pert_ui::Paint::Solid(color)) => color,
        _ => palette.color(role.base()),
    }
}

/// Ready-made fills that follow each state's own color.
pub(super) fn quick_starts() -> Result<Vec<(&'static str, &'static str, Recipe)>, ThemePaintError> {
    let tone = ThemeSource::base_tone;
    let base = ThemeSource::BASE;
    let down = Shape::across(0., 1.);
    Ok(vec![
        (
            "quick-flat",
            "Flat",
            Recipe::new(Shape::Solid, [(0., base)]),
        ),
        (
            "quick-soft",
            "Soft",
            Recipe::new(down, [(0., tone(0.04)?), (1., tone(-0.03)?)]),
        ),
        (
            "quick-raised",
            "Raised",
            Recipe::new(down, [(0., tone(0.08)?), (1., tone(-0.08)?)]),
        ),
        (
            "quick-sunken",
            "Sunken",
            Recipe::new(down, [(0., tone(-0.1)?), (1., tone(0.05)?)]),
        ),
        (
            "quick-gloss",
            "Glossy",
            Recipe::new(
                down,
                [
                    (0., tone(0.09)?),
                    (0.48, tone(0.02)?),
                    (0.5, tone(-0.07)?),
                    (1., base),
                ],
            ),
        ),
        (
            "quick-sheen",
            "Sheen",
            Recipe::new(
                Shape::across(1., 1.),
                [
                    (0., base),
                    (0.35, base),
                    (0.5, tone(0.09)?),
                    (0.65, base),
                    (1., base),
                ],
            ),
        ),
        (
            "quick-spot",
            "Spotlight",
            Recipe::new(
                Shape::Radial {
                    center: Place::at(0.5, 0.),
                    radii: Place::at(0.7, 1.3),
                    inner: 0.,
                },
                [(0., tone(0.09)?), (1., base)],
            ),
        ),
        (
            "quick-fade",
            "Fade",
            Recipe::new(
                Shape::across(1., 0.),
                [(0., tone(0.06)?), (1., tone(-0.1)?)],
            ),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_surface_has_one_place_in_the_table() {
        for &role in PaintRole::ALL {
            let places: Vec<_> = FAMILIES
                .iter()
                .flat_map(|(group, rows)| rows.iter().map(move |row| (*group, row)))
                .filter(|(_, (_, states))| states.contains(&Some(role)))
                .collect();
            assert_eq!(places.len(), 1, "{role:?}");
            if let Some(group) = role.group() {
                assert_eq!(places[0].0, group, "{role:?}");
            }
        }
    }
    #[test]
    fn quick_starts_survive_the_theme_and_keep_state_feedback() {
        for (key, _, recipe) in quick_starts().unwrap() {
            assert_eq!(Recipe::read(&recipe.paint().unwrap()), recipe, "{key}");
            assert!(
                recipe
                    .stops
                    .iter()
                    .any(|(_, source)| matches!(source.kind(), ThemeSourceKind::Base(_))),
                "{key} follows the state's color somewhere"
            );
        }
    }
    #[test]
    fn stops_stay_ordered_when_dragged_past_each_other() {
        let tone = |v| ThemeSource::base_tone(v).unwrap();
        let mut recipe = Recipe::new(
            Shape::across(1., 0.),
            [(0., tone(0.1)), (0.5, tone(0.2)), (1., tone(0.3))],
        );
        assert_eq!(recipe.move_stop(0, 0.7), 1);
        assert_eq!(
            recipe.stops,
            [(0.5, tone(0.2)), (0.7, tone(0.1)), (1., tone(0.3))]
        );
        assert_eq!(recipe.move_stop(1, -4.), 0);
        assert_eq!(recipe.add_stop(0.9), 2);
        assert_eq!(recipe.stops[2], (0.9, tone(0.3)));
        recipe.reverse();
        assert!(recipe.stops.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        assert!(recipe.paint().is_ok());
    }
    #[test]
    fn a_fixed_angle_is_recognized_and_rebuilt() {
        let center = Place::at(0.5, 0.25);
        let shape = Shape::from_fixed(center, [30., -12.]);
        assert_eq!(shape.fixed(), Some((center, [30., -12.])));
        assert_eq!(Shape::across(1., 1.).fixed(), None);
    }
}
