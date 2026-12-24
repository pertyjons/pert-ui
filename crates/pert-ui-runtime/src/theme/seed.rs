//! Seed palettes: a built-in palette recolored from seed colors.
//!
//! Generation works in Oklch, the polar form of Björn Ottosson's Oklab, on
//! linear sRGB. Each generated role takes the hue rotation and chroma factor
//! that map a built-in reference role onto its seed, and is then solved back to
//! its built-in color's WCAG relative luminance, so every luminance contrast of
//! the built-in palette holds for any seed.

use crate::{
    Color, OpaqueColor,
    theme::{
        metrics::ThemeMode,
        palette::{COLOR_ROLE_COUNT, COLOR_ROLES, COLOR_SOURCES, ColorRole, Source},
    },
};

/// How a role is generated from the seeds.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Class {
    /// Takes the primary seed's hue rotation and full chroma factor.
    Accent,
    /// Takes the secondary seed's transform, or the primary one without it.
    Secondary,
    /// Takes the primary hue rotation with the chroma factor capped at one.
    Neutral,
    /// Keeps its built-in value: status colors and foregrounds.
    Fixed,
    /// Has no value of its own; it follows another role.
    Follower,
}

pub(super) const fn class(role: ColorRole) -> Class {
    use ColorRole::*;
    match role {
        Primary | FocusRing | PrimaryContainer | TextSelection | Link | TabSelected | Selection
        | SelectionFocused => Class::Accent,
        Secondary | SecondaryContainer => Class::Secondary,
        Background | Surface | SurfaceHover | Muted | Outline | OnSurface | Button
        | ButtonHover | Tab | Divider | ResizeHandle | ResizeHandleHover | SurfaceContainer
        | ScrollbarThumb | ScrollbarThumbHover => Class::Neutral,
        OnPrimary | OnSecondary | Error | OnError | Warning | OnWarning | Info | OnInfo
        | Success | OnSuccess | FocusRingContrast | ErrorContainer | WarningContainer
        | InfoContainer | SuccessContainer | Highlight | Scrim | Shadow => Class::Fixed,
        OnButton | ButtonPressed | OnButtonPressed | OnTab | PanelBorder | Tooltip | OnTooltip
        | TooltipBorder | OnSurfaceContainer | OnPrimaryContainer | OnSecondaryContainer
        | OnErrorContainer | OnWarningContainer | OnInfoContainer | OnSuccessContainer
        | OnTextSelection | OnSelection => Class::Follower,
    }
}

// Exactly the roles that follow another are classed as followers, so a role
// moved between its own value and following cannot be generated wrongly.
const _: () = {
    let mut index = 0;
    while index < COLOR_ROLE_COUNT {
        let follower = matches!(class(COLOR_ROLES[index]), Class::Follower);
        assert!(
            follower == matches!(COLOR_SOURCES[index], Source::Follows(_)),
            "a seed class disagrees with the role's default source"
        );
        index += 1;
    }
};

/// Bisection steps for lightness and for chroma; each halves an interval no
/// wider than one, well past `f64` resolution of the result.
const STEPS: usize = 60;
/// Largest accepted difference between a result's luminance and its target.
const LUMINANCE_TOLERANCE: f64 = 1e-6;
/// How far a channel may fall outside `0..=1` before clamping and still count
/// as in gamut.
const GAMUT_TOLERANCE: f64 = 1e-9;

/// The colors of every role with its own value for `mode`, recolored from the
/// seeds. A follower's entry holds its source's generated color and is never
/// read, since a palette resolves followers through their source. A role the
/// solve could not place keeps its built-in value; the solve accepts gray at
/// any luminance, so this fallback is not expected to occur.
pub(crate) fn generate(
    mode: ThemeMode,
    primary: OpaqueColor,
    secondary: Option<OpaqueColor>,
) -> [Color; COLOR_ROLE_COUNT] {
    let generated = try_generate(mode, primary, secondary);
    std::array::from_fn(|index| {
        generated[index].unwrap_or_else(|| built_in(COLOR_ROLES[index], mode))
    })
}

/// [`generate`] with `None` for a role the solve could not place.
fn try_generate(
    mode: ThemeMode,
    primary: OpaqueColor,
    secondary: Option<OpaqueColor>,
) -> [Option<Color>; COLOR_ROLE_COUNT] {
    let primary = Transform::mapping(built_in(ColorRole::Primary, mode), primary.into());
    let secondary = secondary.map_or(primary, |seed| {
        Transform::mapping(built_in(ColorRole::Secondary, mode), seed.into())
    });
    let own = |role: ColorRole| {
        let color = built_in(role, mode);
        match class(role) {
            Class::Accent => recolor(color, primary, f64::INFINITY),
            Class::Secondary => recolor(color, secondary, f64::INFINITY),
            Class::Neutral => recolor(color, primary, 1.0),
            Class::Fixed | Class::Follower => Some(color),
        }
    };
    std::array::from_fn(|index| match COLOR_SOURCES[index] {
        Source::Own { .. } => own(COLOR_ROLES[index]),
        Source::Follows(source) => own(source),
    })
}

/// The built-in value of a role with its own value, or of the role it follows.
pub(super) fn built_in(role: ColorRole, mode: ThemeMode) -> Color {
    match COLOR_SOURCES[role as usize] {
        Source::Own { dark, light } => match mode {
            ThemeMode::Dark => dark,
            ThemeMode::Light => light,
        },
        Source::Follows(source) => built_in(source, mode),
    }
}

/// The hue rotation and chroma factor that map a reference color onto a seed.
#[derive(Clone, Copy)]
pub(super) struct Transform {
    rotation: f64,
    chroma: f64,
}
impl Transform {
    pub(super) fn mapping(reference: Color, seed: Color) -> Self {
        let reference = Lch::of(reference);
        let seed = Lch::of(seed);
        Self {
            rotation: seed.hue - reference.hue,
            // A built-in reference is saturated; an achromatic one would
            // leave nothing to scale, so it maps to gray.
            chroma: if reference.chroma > 0.0 {
                seed.chroma / reference.chroma
            } else {
                0.0
            },
        }
    }
    /// The hue and chroma this gives a color; its lightness is kept.
    pub(super) fn apply(self, color: Lch) -> Lch {
        Lch {
            chroma: color.chroma * self.chroma,
            hue: color.hue + self.rotation,
            ..color
        }
    }
}

/// Applies `transform` to `color`, with its chroma factor capped at
/// `max_factor`, at `color`'s luminance and alpha, or `None` when the solve
/// cannot place it.
fn recolor(color: Color, transform: Transform, max_factor: f64) -> Option<Color> {
    let [red, green, blue, alpha] = color.channels();
    let rgb = [red, green, blue].map(f64::from);
    let lch = Lch::from_linear(rgb);
    let chroma = lch.chroma * transform.chroma.min(max_factor);
    let [red, green, blue] = solve(luminance(rgb), chroma, lch.hue + transform.rotation)?;
    Color::from_linear(red as f32, green as f32, blue as f32, alpha).ok()
}

/// The most saturated color, up to `chroma`, of hue `hue` and luminance
/// `target` that lies in the sRGB gamut. Luminance is not monotonic in
/// lightness at every chroma outside the gamut, so each candidate is accepted
/// only on its own result; chroma zero, a gray, is accepted for any target.
pub(super) fn solve(target: f64, chroma: f64, hue: f64) -> Option<[f64; 3]> {
    if let Some(rgb) = accept(target, chroma, hue) {
        return Some(rgb);
    }
    let (mut low, mut high) = (0.0, chroma);
    for _ in 0..STEPS {
        let middle = (low + high) / 2.0;
        if accept(target, middle, hue).is_some() {
            low = middle;
        } else {
            high = middle;
        }
    }
    accept(target, low, hue)
}

/// The color of chroma `chroma` and hue `hue` whose lightness bisection meets
/// `target`, if it is finite, in gamut and within the luminance tolerance.
fn accept(target: f64, chroma: f64, hue: f64) -> Option<[f64; 3]> {
    let at = |lightness| {
        Lch {
            lightness,
            chroma,
            hue,
        }
        .to_linear()
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..STEPS {
        let middle = (low + high) / 2.0;
        if luminance(at(middle)) < target {
            low = middle;
        } else {
            high = middle;
        }
    }
    let rgb = at((low + high) / 2.0);
    if !rgb
        .iter()
        .all(|channel| (-GAMUT_TOLERANCE..=1.0 + GAMUT_TOLERANCE).contains(channel))
    {
        return None;
    }
    let rgb = rgb.map(|channel| channel.clamp(0.0, 1.0));
    ((luminance(rgb) - target).abs() <= LUMINANCE_TOLERANCE).then_some(rgb)
}

/// WCAG 2.x relative luminance of linear sRGB channels, as
/// [`OpaqueColor::relative_luminance`] measures it.
pub(super) fn luminance([red, green, blue]: [f64; 3]) -> f64 {
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

/// An Oklch color: Oklab lightness, chroma and hue in radians.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lch {
    lightness: f64,
    pub(super) chroma: f64,
    pub(super) hue: f64,
}
impl Lch {
    pub(super) fn of(color: Color) -> Self {
        let [red, green, blue, _] = color.channels().map(f64::from);
        Self::from_linear([red, green, blue])
    }
    fn from_linear([red, green, blue]: [f64; 3]) -> Self {
        let [lightness, a, b] = crate::theme::paint::oklab_from_linear([red, green, blue]);
        Self {
            lightness,
            chroma: a.hypot(b),
            hue: b.atan2(a),
        }
    }
    fn to_linear(self) -> [f64; 3] {
        let (a, b) = (self.chroma * self.hue.cos(), self.chroma * self.hue.sin());
        let l = (self.lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
        let m = (self.lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
        let s = (self.lightness - 0.089_484_177_5 * a - 1.291_485_548_0 * b).powi(3);
        [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
        ]
    }
}

#[cfg(test)]
mod tests;
