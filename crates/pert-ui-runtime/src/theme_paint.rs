//! Relative theme fills and their state-dependent palette sources.
use crate::{
    Color, ColorRole, Gradient, GradientError, GradientExtend, GradientSpace, Paint, Palette, Rect,
};
use pert_ui_scene::{GradientStops as Stops, validate_gradient_stops as validate_stops};
use std::sync::Arc;

pub(crate) fn oklab_from_linear([r, g, b]: [f64; 3]) -> [f64; 3] {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757662 * s,
    ]
}

fn linear_from_oklab([light, a, b]: [f32; 3]) -> [f32; 3] {
    let l = (light + 0.39633778 * a + 0.21580376 * b).powi(3);
    let m = (light - 0.105561346 * a - 0.06385417 * b).powi(3);
    let s = (light - 0.08948418 * a - 1.2914855 * b).powi(3);
    [
        4.0767417 * l - 3.3077116 * m + 0.23096994 * s,
        -1.268438 * l + 2.6097574 * m - 0.3413194 * s,
        -0.0041960864 * l - 0.7034186 * m + 1.7076147 * s,
    ]
    .map(|v| v.clamp(0., 1.))
}

/// Family of surfaces sharing one optional recipe in each theme mode.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaintGroup {
    /// Enabled framed buttons and focusable framed choice anchors.
    ControlSurface,
    /// Decorated floating titles and their hover overlays.
    HeaderSurface,
    /// Group panels, opted-in containers and shared transient panel frames.
    PanelSurface,
}

macro_rules! roles {
    ($( $(#[$doc:meta])* $role:ident => ($base:ident,$group:expr)),+ $(,)?) => {
        /// Independently themeable component surface and interaction state.
        #[non_exhaustive]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum PaintRole { $( $(#[$doc])* $role ),+ }
        impl PaintRole {
            /// All independently themeable surfaces in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$role),+];
            /// Palette source for the default solid and state-relative recipe stops.
            #[must_use]
            pub const fn base(self) -> ColorRole {
                match self { $(Self::$role => ColorRole::$base),+ }
            }
            /// Shared treatment inherited in the absence of a role override.
            #[must_use]
            pub const fn group(self) -> Option<PaintGroup> {
                match self { $(Self::$role => $group),+ }
            }
            pub(crate) const fn mask(self) -> u64 { 1 << (self as usize) }
        }
    }
}
use PaintGroup::{ControlSurface, HeaderSurface, PanelSurface};
roles! {
    /// Resting framed button.
    ButtonFrame => (Button, Some(ControlSurface)),
    /// Hovered framed button.
    ButtonFrameHover => (ButtonHover, Some(ControlSurface)),
    /// Pressed button frame, including keyboard presses.
    ButtonFramePressed => (ButtonPressed, Some(ControlSurface)),
    /// Inactive button frame.
    ButtonFrameDisabled => (Surface, None),
    /// Resting framed single-choice anchor.
    SelectFrame => (Button, Some(ControlSurface)),
    /// Hovered framed single-choice anchor.
    SelectFrameHover => (ButtonHover, Some(ControlSurface)),
    /// Inactive framed single-choice anchor.
    SelectFrameDisabled => (Surface, None),
    /// Resting multiple-choice anchor.
    MultiSelectFrame => (Button, Some(ControlSurface)),
    /// Hovered multiple-choice anchor.
    MultiSelectFrameHover => (ButtonHover, Some(ControlSurface)),
    /// Inactive multiple-choice anchor.
    MultiSelectFrameDisabled => (Surface, None),
    /// Group background and the default opt-in role for application panels.
    PanelBackground => (Surface, Some(PanelSurface)),
    /// Shared frame behind transient panel content.
    PopupBackground => (Surface, Some(PanelSurface)),
    /// Fill behind tooltip help, from `ColorRole::Tooltip`.
    TooltipBackground => (Tooltip, Some(PanelSurface)),
    /// Entire decorated floating header.
    FloatingTitle => (SurfaceContainer, Some(HeaderSurface)),
    /// Hovered drag area, using the whole header for gradient placement.
    FloatingTitleHover => (SurfaceHover, Some(HeaderSurface)),
}
const _: () = assert!(PaintRole::ALL.len() <= 64);

/// Invalid relative paint description.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ThemePaintError {
    /// A tone adjustment must be finite and within -1 through 1.
    #[error("tone adjustment outside -1..=1")]
    Tone,
}
/// Where a [`ThemeSource`] takes its color from, as an editor reads it back.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThemeSourceKind {
    /// The surface state's palette color with this signed Oklab lightness
    /// delta. [`ThemeSource::BASE`] has a delta of zero.
    Base(f32),
    /// A named palette color.
    Role(ColorRole),
    /// A literal color.
    Literal(Color),
}
/// A palette-dependent or literal solid or gradient stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeSource(Source);
#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Base(f32),
    Role(ColorRole),
    Literal(Color),
}
impl ThemeSource {
    /// The current surface state's resolved palette color.
    pub const BASE: Self = Self(Source::Base(0.));
    /// Applies a signed Oklab lightness delta to the base. Clips lightness and
    /// converted RGB to their unit ranges and preserves straight alpha.
    ///
    /// # Errors
    /// Returns [`ThemePaintError::Tone`] for nonfinite or out-of-range deltas.
    pub fn base_tone(amount: f32) -> Result<Self, ThemePaintError> {
        if !(-1. ..=1.).contains(&amount) {
            return Err(ThemePaintError::Tone);
        }
        Ok(Self(Source::Base(amount)))
    }
    /// Reads back what the source was created from.
    #[must_use]
    pub const fn kind(self) -> ThemeSourceKind {
        match self.0 {
            Source::Base(amount) => ThemeSourceKind::Base(amount),
            Source::Role(role) => ThemeSourceKind::Role(role),
            Source::Literal(color) => ThemeSourceKind::Literal(color),
        }
    }
    fn resolve(self, base: ColorRole, palette: &Palette) -> Color {
        match self.0 {
            Source::Literal(c) => c,
            Source::Role(role) => palette.color(role),
            Source::Base(amount) => {
                let c = palette.color(base);
                if amount == 0. {
                    return c;
                }
                let [r, g, b, a] = c.channels();
                let mut lab = oklab_from_linear([r, g, b].map(f64::from)).map(|v| v as f32);
                lab[0] = (lab[0] + amount).clamp(0., 1.);
                let [r, g, b] = linear_from_oklab(lab);
                crate::drawing::const_linear_rgba(r, g, b, a)
            }
        }
    }
}
impl From<Color> for ThemeSource {
    fn from(c: Color) -> Self {
        Self(Source::Literal(c))
    }
}
impl From<ColorRole> for ThemeSource {
    fn from(role: ColorRole) -> Self {
        Self(Source::Role(role))
    }
}

/// Coordinate measured as a fraction of the reference extent plus a logical pixel offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeCoord {
    fraction: f32,
    offset: f32,
}
impl ThemeCoord {
    /// Creates a coordinate. Fractions may extend beyond either edge.
    ///
    /// # Errors
    /// Returns [`GradientError::Geometry`] for nonfinite inputs.
    pub fn new(fraction: f32, offset: f32) -> Result<Self, GradientError> {
        if !fraction.is_finite() || !offset.is_finite() {
            return Err(GradientError::Geometry);
        }
        Ok(Self { fraction, offset })
    }
    /// Fraction of the reference extent.
    #[must_use]
    pub const fn fraction(self) -> f32 {
        self.fraction
    }
    /// Offset in logical pixels.
    #[must_use]
    pub const fn offset(self) -> f32 {
        self.offset
    }
    fn length(self, extent: f32) -> f64 {
        f64::from(self.fraction) * f64::from(extent) + f64::from(self.offset)
    }
    fn valid_radius(self) -> bool {
        self.fraction >= 0. && self.offset >= 0. && (self.offset > 0. || self.fraction > 0.)
    }
}
/// Two independent relative coordinates, measured right and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePoint {
    x: ThemeCoord,
    y: ThemeCoord,
}
impl ThemePoint {
    /// Combines two validated axes.
    #[must_use]
    pub const fn new(x: ThemeCoord, y: ThemeCoord) -> Self {
        Self { x, y }
    }
    /// Horizontal coordinate, measured right.
    #[must_use]
    pub const fn x(self) -> ThemeCoord {
        self.x
    }
    /// Vertical coordinate, measured down.
    #[must_use]
    pub const fn y(self) -> ThemeCoord {
        self.y
    }
    /// Uses fractions of the reference width and height with no pixel offsets.
    ///
    /// # Errors
    /// Returns [`GradientError::Geometry`] for a nonfinite fraction.
    pub fn fraction(x: f32, y: f32) -> Result<Self, GradientError> {
        Ok(Self::new(ThemeCoord::new(x, 0.)?, ThemeCoord::new(y, 0.)?))
    }
    fn position(self, r: Rect) -> [f64; 2] {
        [
            f64::from(r.x()) + self.x.length(r.width()),
            f64::from(r.y()) + self.y.length(r.height()),
        ]
    }
}

/// Shape of a [`ThemePaint`] relative to the surface it fills.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThemePaintGeometry {
    /// One source over the whole surface.
    Solid,
    /// A ramp along a segment.
    Linear {
        /// Where the ramp starts.
        start: ThemePoint,
        /// Where the ramp ends.
        end: ThemePoint,
    },
    /// A concentric elliptical ramp.
    Radial {
        /// Center of the ellipse.
        center: ThemePoint,
        /// Horizontal and vertical radius.
        radii: ThemePoint,
        /// Fraction of the radii where the ramp starts.
        inner: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Geometry {
    Linear(ThemePoint, ThemePoint),
    Radial {
        center: ThemePoint,
        radii: ThemePoint,
        inner: f32,
    },
}
#[derive(Clone, Debug, PartialEq)]
struct Ramp {
    geometry: Geometry,
    stops: Arc<[(f32, ThemeSource)]>,
    space: GradientSpace,
    extend: GradientExtend,
}
#[derive(Clone, Debug, PartialEq)]
enum Recipe {
    // A single stop, so that a solid reads back through the same slice.
    Solid([(f32, ThemeSource); 1]),
    Ramp(Ramp),
}
/// Immutable per-mode recipe. The default gradient uses Oklab interpolation
/// and holds its first and last colors outside the stop interval.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemePaint(Recipe);
impl ThemePaint {
    /// Fills with one source. Use [`ThemeSource::BASE`] for a flat role exception.
    #[must_use]
    pub fn solid(source: impl Into<ThemeSource>) -> Self {
        Self(Recipe::Solid([(0., source.into())]))
    }
    /// Gradient along a relative segment in each component's local rectangle.
    ///
    /// # Errors
    /// Rejects identical endpoints and invalid stop counts, offsets or ordering.
    pub fn linear(
        start: ThemePoint,
        end: ThemePoint,
        stops: impl AsRef<[(f32, ThemeSource)]>,
    ) -> Result<Self, GradientError> {
        if start == end {
            return Err(GradientError::Geometry);
        }
        Self::ramp(Geometry::Linear(start, end), stops.as_ref())
    }
    /// Concentric elliptical gradient. Each radius uses a nonnegative fraction
    /// and pixel offset, at least one positive. The inner fraction is in 0..1.
    ///
    /// # Errors
    /// Rejects invalid radii, inner fraction or stops.
    pub fn radial(
        center: ThemePoint,
        radii: ThemePoint,
        inner: f32,
        stops: impl AsRef<[(f32, ThemeSource)]>,
    ) -> Result<Self, GradientError> {
        if !radii.x.valid_radius() || !radii.y.valid_radius() || !(0. ..1.).contains(&inner) {
            return Err(GradientError::Geometry);
        }
        Self::ramp(
            Geometry::Radial {
                center,
                radii,
                inner,
            },
            stops.as_ref(),
        )
    }
    fn ramp(geometry: Geometry, stops: &[(f32, ThemeSource)]) -> Result<Self, GradientError> {
        validate_stops(stops)?;
        Ok(Self(Recipe::Ramp(Ramp {
            geometry,
            stops: stops.into(),
            space: GradientSpace::default(),
            extend: GradientExtend::default(),
        })))
    }
    /// Sets gradient interpolation. A solid has no interpolation space.
    #[must_use]
    pub fn with_space(mut self, space: GradientSpace) -> Self {
        if let Recipe::Ramp(r) = &mut self.0 {
            r.space = space
        }
        self
    }
    /// Sets gradient extension. A solid covers the whole destination.
    #[must_use]
    pub fn with_extend(mut self, extend: GradientExtend) -> Self {
        if let Recipe::Ramp(r) = &mut self.0 {
            r.extend = extend
        }
        self
    }
    /// Shape of the recipe, with the coordinates it was created from.
    #[must_use]
    pub const fn geometry(&self) -> ThemePaintGeometry {
        match &self.0 {
            Recipe::Solid(_) => ThemePaintGeometry::Solid,
            Recipe::Ramp(r) => match r.geometry {
                Geometry::Linear(start, end) => ThemePaintGeometry::Linear { start, end },
                Geometry::Radial {
                    center,
                    radii,
                    inner,
                } => ThemePaintGeometry::Radial {
                    center,
                    radii,
                    inner,
                },
            },
        }
    }
    /// Ordered stops with offsets from 0 through 1. A solid has one stop at 0.
    #[must_use]
    pub fn stops(&self) -> &[(f32, ThemeSource)] {
        match &self.0 {
            Recipe::Solid(stop) => stop,
            Recipe::Ramp(r) => &r.stops,
        }
    }
    /// Interpolation space. A solid reports the default, which it does not use.
    #[must_use]
    pub fn space(&self) -> GradientSpace {
        match &self.0 {
            Recipe::Solid(_) => GradientSpace::default(),
            Recipe::Ramp(r) => r.space,
        }
    }
    /// Behavior beyond the stops. A solid reports the default, which it does not use.
    #[must_use]
    pub fn extend(&self) -> GradientExtend {
        match &self.0 {
            Recipe::Solid(_) => GradientExtend::default(),
            Recipe::Ramp(r) => r.extend,
        }
    }
    /// Resolves the recipe for a role and palette without installing it, such
    /// as for a preview. The paint is positioned in local logical pixels.
    /// Returns `None` for an empty rectangle.
    ///
    /// [`Painter::resolve_paint`](crate::Painter::resolve_paint) instead reads
    /// the installed theme and repaints its reader when the theme changes.
    /// Each call prepares the stops again and subscribes to nothing.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{ColorRole, Paint, PaintRole, Palette, Rect, Size, ThemePaint, ThemeSource};
    /// let palette = Palette::dark();
    /// let bounds = Rect::from_size(Size::from([80, 24]));
    /// let flat = ThemePaint::solid(ThemeSource::BASE);
    /// assert_eq!(
    ///     flat.resolve(PaintRole::ButtonFramePressed, &palette, bounds),
    ///     Some(Paint::Solid(palette.color(ColorRole::ButtonPressed))),
    /// );
    /// ```
    #[must_use]
    pub fn resolve(&self, role: PaintRole, palette: &Palette, rect: Rect) -> Option<Paint> {
        self.resolve_with(role, palette, None).place(rect)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Resolved {
    Solid(Color),
    Ramp {
        geometry: Geometry,
        stops: Arc<Stops>,
        extend: GradientExtend,
        last: Color,
    },
}
impl ThemePaint {
    pub(crate) fn colors_changed(
        &self,
        role: PaintRole,
        before: &Palette,
        after: &Palette,
    ) -> bool {
        let changed = |source: ThemeSource| {
            let color = match source.0 {
                Source::Literal(_) => return false,
                Source::Role(r) => r,
                Source::Base(_) => role.base(),
            };
            before.color(color) != after.color(color)
        };
        match &self.0 {
            Recipe::Solid([(_, s)]) => changed(*s),
            Recipe::Ramp(r) => r.stops.iter().any(|(_, s)| changed(*s)),
        }
    }
    pub(crate) fn resolve_with(
        &self,
        role: PaintRole,
        palette: &Palette,
        previous: Option<&Resolved>,
    ) -> Resolved {
        match &self.0 {
            Recipe::Solid([(_, s)]) => Resolved::Solid(s.resolve(role.base(), palette)),
            Recipe::Ramp(r) => {
                let stops: Vec<_> = r
                    .stops
                    .iter()
                    .map(|(t, s)| (*t, s.resolve(role.base(), palette)))
                    .collect();
                let last = stops[stops.len() - 1].1;
                let prepared = match previous {
                    Some(Resolved::Ramp { stops: old, .. }) if old.matches(&stops, r.space) => {
                        old.clone()
                    }
                    _ => Stops::new(&stops, r.space).expect("validated theme stops"),
                };
                Resolved::Ramp {
                    geometry: r.geometry,
                    stops: prepared,
                    extend: r.extend,
                    last,
                }
            }
        }
    }
}
impl Resolved {
    pub(crate) fn place(&self, r: Rect) -> Option<Paint> {
        if r.width() == 0. || r.height() == 0. {
            return None;
        }
        Some(match self {
            Self::Solid(c) => Paint::Solid(*c),
            Self::Ramp {
                geometry,
                stops,
                extend,
                last,
            } => {
                let geometry = match geometry {
                    Geometry::Linear(start, end) => {
                        let [x, y] = start.position(r);
                        let [ex, ey] = end.position(r);
                        if ex == x && ey == y {
                            return Some(Paint::Solid(*last));
                        }
                        crate::GradientGeometry::Linear {
                            start: [x, y],
                            axis: [ex - x, ey - y],
                        }
                    }
                    Geometry::Radial {
                        center,
                        radii,
                        inner,
                    } => {
                        let [x, y] = center.position(r);
                        crate::GradientGeometry::Radial {
                            center: [x, y],
                            radii: [radii.x.length(r.width()), radii.y.length(r.height())],
                            inner: *inner,
                        }
                    }
                };
                Paint::Gradient(Gradient::from_stops(geometry, *extend, stops.clone()))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tone_is_signed_perceptual_lightness_with_unchanged_alpha() {
        let base = Color::from_linear(0.25, 0.25, 0.25, 0.375).unwrap();
        let palette = Palette::dark().with_color(ColorRole::Button, base);
        for amount in [-1., -0.1, 0., 0.1, 1.] {
            let toned = ThemeSource::base_tone(amount)
                .unwrap()
                .resolve(ColorRole::Button, &palette);
            assert_eq!(toned.alpha(), base.alpha());
            let light = |color: Color| {
                oklab_from_linear([color.red(), color.green(), color.blue()].map(f64::from))[0]
            };
            assert!((light(toned) - (light(base) + f64::from(amount)).clamp(0., 1.)).abs() < 1e-5);
        }
        for amount in [f32::NAN, f32::INFINITY, -1.01, 1.01] {
            assert_eq!(ThemeSource::base_tone(amount), Err(ThemePaintError::Tone));
        }
    }
    #[test]
    fn only_stop_or_space_changes_replace_the_prepared_ramp() {
        let role = PaintRole::ButtonFrame;
        let palette = Palette::dark();
        let origin = ThemePoint::fraction(0., 0.).unwrap();
        let ramp = |x, y| {
            ThemePaint::linear(
                origin,
                ThemePoint::fraction(x, y).unwrap(),
                [(0., ThemeSource::BASE), (1., Color::WHITE.into())],
            )
            .unwrap()
        };
        let first = ramp(0., 1.).resolve_with(role, &palette, None);
        let changed = ramp(1., 0.).with_extend(GradientExtend::Reflect);
        let next = changed.resolve_with(role, &palette, Some(&first));
        let changed_base = changed.resolve_with(
            role,
            &palette.with_color(role.base(), Color::MUTED),
            Some(&next),
        );
        let changed_space =
            changed
                .with_space(GradientSpace::Linear)
                .resolve_with(role, &palette, Some(&next));
        fn prepared(resolved: &Resolved) -> &Arc<Stops> {
            let Resolved::Ramp { stops, .. } = resolved else {
                panic!("expected ramp")
            };
            stops
        }
        assert!(Arc::ptr_eq(prepared(&first), prepared(&next)));
        assert!(!Arc::ptr_eq(prepared(&next), prepared(&changed_base)));
        assert!(!Arc::ptr_eq(prepared(&next), prepared(&changed_space)));
    }
    #[test]
    fn a_recipe_rebuilt_from_its_parts_is_the_same_recipe() {
        let rebuilt = |paint: &ThemePaint| {
            let stops: Vec<_> = paint
                .stops()
                .iter()
                .map(|&(at, source)| {
                    let source = match source.kind() {
                        ThemeSourceKind::Base(tone) => ThemeSource::base_tone(tone).unwrap(),
                        ThemeSourceKind::Role(role) => role.into(),
                        ThemeSourceKind::Literal(color) => color.into(),
                    };
                    (at, source)
                })
                .collect();
            let coord = |c: ThemeCoord| ThemeCoord::new(c.fraction(), c.offset()).unwrap();
            let point = |p: ThemePoint| ThemePoint::new(coord(p.x()), coord(p.y()));
            match paint.geometry() {
                ThemePaintGeometry::Solid => return ThemePaint::solid(stops[0].1),
                ThemePaintGeometry::Linear { start, end } => {
                    ThemePaint::linear(point(start), point(end), stops)
                }
                ThemePaintGeometry::Radial {
                    center,
                    radii,
                    inner,
                } => ThemePaint::radial(point(center), point(radii), inner, stops),
            }
            .unwrap()
            .with_space(paint.space())
            .with_extend(paint.extend())
        };
        let mixed = ThemePoint::new(
            ThemeCoord::new(0.25, -8.).unwrap(),
            ThemeCoord::new(1., 4.).unwrap(),
        );
        let stops = [
            (0., ThemeSource::base_tone(-0.25).unwrap()),
            (0.5, ColorRole::Primary.into()),
            (1., Color::from_srgb8(10, 20, 30, 64).into()),
        ];
        let radii = ThemePoint::fraction(0.5, 0.75).unwrap();
        let origin = ThemePoint::fraction(0., 0.).unwrap();
        for paint in [
            ThemePaint::solid(ColorRole::Primary),
            ThemePaint::linear(origin, mixed, stops)
                .unwrap()
                .with_space(GradientSpace::Srgb),
            ThemePaint::radial(mixed, radii, 0.2, stops)
                .unwrap()
                .with_extend(GradientExtend::Reflect),
        ] {
            assert_eq!(rebuilt(&paint), paint);
        }
    }
    #[test]
    fn a_preview_resolves_like_the_installed_recipe_and_skips_empty_bounds() {
        let role = PaintRole::ButtonFrame;
        let palette = Palette::dark();
        let paint = ThemePaint::linear(
            ThemePoint::fraction(0., 0.).unwrap(),
            ThemePoint::fraction(0., 1.).unwrap(),
            [
                (0., ThemeSource::base_tone(0.1).unwrap()),
                (1., ThemeSource::BASE),
            ],
        )
        .unwrap();
        let bounds = Rect::new(4., 6., 80., 24.).unwrap();
        assert_eq!(
            paint.resolve(role, &palette, bounds),
            paint.resolve_with(role, &palette, None).place(bounds)
        );
        let Some(Paint::Gradient(gradient)) = paint.resolve(role, &palette, bounds) else {
            panic!("expected a positioned ramp")
        };
        assert_eq!(gradient.stops()[1].1, palette.color(ColorRole::Button));
        let empty = Rect::new(4., 6., 0., 24.).unwrap();
        assert_eq!(paint.resolve(role, &palette, empty), None);
    }
    #[test]
    fn relative_geometry_collapse_and_range_policy() {
        let point = |fraction, offset| {
            ThemePoint::new(
                ThemeCoord::new(fraction, offset).unwrap(),
                ThemeCoord::new(0., 0.).unwrap(),
            )
        };
        let last = Color::from_srgb8(10, 20, 30, 64);
        let stops = [(0., ThemeSource::BASE), (1., last.into())];
        let resolved = ThemePaint::linear(point(0., 0.), point(1., -40.), stops)
            .unwrap()
            .resolve_with(PaintRole::ButtonFrame, &Palette::dark(), None);
        assert_eq!(resolved.place(Rect::new(5., 8., 0., 9.).unwrap()), None);
        assert_eq!(
            resolved.place(Rect::new(5., 8., 40., 9.).unwrap()),
            Some(Paint::Solid(last))
        );
        for width in [20., 80.] {
            let Some(Paint::Gradient(g)) = resolved.place(Rect::new(5., 8., width, 9.).unwrap())
            else {
                panic!("expected a positioned ramp")
            };
            assert_eq!(
                g.geometry(),
                crate::GradientGeometry::Linear {
                    start: [5., 8.],
                    axis: [f64::from(width) - 40., 0.],
                }
            );
            assert_eq!(g.range_policy(), crate::GradientRangePolicy::LastStop);
        }
        assert!(ThemePaint::radial(point(0., 0.), point(-1., 0.), 0., stops).is_err());
        assert!(ThemePaint::linear(point(0., 0.), point(0., 0.), stops).is_err());
        assert!(
            ThemePaint::linear(
                point(0., 0.),
                point(1., 0.),
                [(0.8, last.into()), (0.1, last.into())]
            )
            .is_err()
        );
    }
}
