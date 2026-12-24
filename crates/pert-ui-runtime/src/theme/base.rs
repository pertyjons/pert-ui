//! Palettes from an author's own background, text and accent.
//!
//! Every step works on WCAG luminance plus 0.05, called a level here, so a
//! contrast is a quotient of two levels. `Surface` is placed next to the
//! background and every other fill keeps its built-in contrast against
//! `Surface`. Only the framed button fills, the furthest from it, and the hover
//! under selected text move closer when the text needs the room. Each ink then moves as little as it must to
//! read on every fill it is drawn on. The smallest accepted contrast between
//! text and background leaves room for all of it, so nothing else can fail.

use super::seed::{Class, Lch, Transform, built_in, class, luminance, solve};
use crate::{
    Color, OpaqueColor,
    theme::{
        metrics::ThemeMode,
        palette::{COLOR_ROLE_COUNT, COLOR_ROLES, COLOR_SOURCES, ColorRole, Source},
    },
};

/// The least contrast of text against background that the steps fit in. The focus
/// ring needs the most: [`BANDS`] times 1.5 on each side of the accent.
pub(crate) const MINIMUM_CONTRAST: f32 = 10.2;
/// Minima with room for the rounding of a color to `f32` channels.
const TEXT: f64 = 4.55;
const SELECTED_TEXT: f64 = 6.1;
const SUPPORT: f64 = 3.05;
/// The ring against the band beside it.
const BANDS: f64 = 4.51;
/// A ring on the accent, and a link beside ordinary text.
const APART: f64 = 1.55;
/// Selected text in a field under the pointer.
const MARKED: f64 = 1.22;
/// The contrast `Surface` keeps to text where the background allows it, a
/// little under the built-in dark palette's.
const SURFACE_TEXT: f64 = 8.4;
/// The levels of black and white.
const BLACK: f64 = 0.05;
const WHITE: f64 = 1.05;

fn level(color: Color) -> f64 {
    let [red, green, blue, _] = color.channels().map(f64::from);
    luminance([red, green, blue]) + BLACK
}
fn contrast(a: f64, b: f64) -> f64 {
    a.max(b) / a.min(b)
}

/// Dark when the text is the lighter of the two.
pub(crate) fn mode(background: OpaqueColor, text: OpaqueColor) -> ThemeMode {
    if text.relative_luminance() > background.relative_luminance() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

struct Solver {
    mode: ThemeMode,
    background: Color,
    text: Color,
    accent: Color,
    /// Whether the accent already stands out from `Surface`.
    keep_accent: bool,
    /// Maps built-in accent roles onto the accent's hue and chroma.
    transform: Transform,
    /// Background's hue and chroma, which the neutral roles take.
    neutral: Lch,
    surface: f64,
}
impl Solver {
    /// `level` moved away from the background by a factor.
    fn away(&self, level: f64, factor: f64) -> f64 {
        match self.mode {
            ThemeMode::Dark => level * factor,
            ThemeMode::Light => level / factor,
        }
    }
    /// How far `level` lies from `from`, away from the background.
    fn distance(&self, level: f64, from: f64) -> f64 {
        match self.mode {
            ThemeMode::Dark => level / from,
            ThemeMode::Light => from / level,
        }
    }
    fn further(&self, a: f64, b: f64) -> f64 {
        if self.distance(a, b) >= 1.0 { a } else { b }
    }
    fn nearer(&self, a: f64, b: f64) -> f64 {
        if self.distance(a, b) >= 1.0 { b } else { a }
    }
    /// A built-in role's distance from the built-in `Surface`.
    fn step(&self, role: ColorRole) -> f64 {
        self.distance(
            level(built_in(role, self.mode)),
            level(built_in(ColorRole::Surface, self.mode)),
        )
    }
    fn fill(&self, role: ColorRole) -> f64 {
        let text = level(self.text);
        let step = self.step(role);
        let level = match role {
            ColorRole::Background => return level(self.background),
            ColorRole::Surface => return self.surface,
            ColorRole::Button | ColorRole::ButtonHover | ColorRole::TabSelected => {
                // The strongest fills share what is left between a hovered item
                // and the text, in their built-in proportions.
                let hover = self.step(ColorRole::SurfaceHover);
                let strongest = self.step(ColorRole::ButtonHover) / hover;
                let room = contrast(text, self.surface) / TEXT / hover;
                let share = (room.ln() / strongest.ln()).min(1.0);
                self.away(self.surface, hover * (step / hover).powf(share))
            }
            // Selected text stands out from the hovered field around it. Where the
            // text leaves no room further out, the hover moves in instead.
            ColorRole::TextSelection => {
                let hover = self.step(ColorRole::SurfaceHover);
                self.away(self.surface, step.max(hover * MARKED))
            }
            ColorRole::SurfaceHover => self.nearer(
                self.away(self.surface, step),
                self.away(self.fill(ColorRole::TextSelection), 1.0 / MARKED),
            ),
            _ => self.away(self.surface, step),
        };
        let least = if role == ColorRole::TextSelection {
            SELECTED_TEXT
        } else {
            TEXT
        };
        self.nearer(level, self.away(text, 1.0 / least))
    }
    /// The built-in distance from `Surface`, moved out to `least` against the
    /// furthest of `fills`.
    fn ink(&self, role: ColorRole, least: f64, fills: &[ColorRole]) -> f64 {
        let own = self.away(self.surface, self.step(role));
        fills.iter().fold(own, |ink, fill| {
            self.further(ink, self.away(self.fill(*fill), least))
        })
    }
    /// The accent's level, or the nearest one that stands out on `Surface`.
    fn primary(&self) -> f64 {
        if self.keep_accent {
            return level(self.accent);
        }
        self.further(level(self.accent), self.away(self.surface, SUPPORT))
    }
    fn focus_ring(&self) -> f64 {
        use ColorRole::*;
        let ring = self.ink(FocusRing, SUPPORT, &[Background, Surface, SurfaceContainer]);
        // `FocusRingContrast` lies beside the ring.
        let ring = self.further(ring, self.away(self.ring_contrast(), BANDS));
        let primary = self.primary();
        if contrast(ring, primary) >= APART {
            return ring;
        }
        // Past the accent, or between it and the least a ring needs, whichever
        // sets the two further apart: at least 1.5 for any accepted base.
        let least = [Background, Surface, SurfaceContainer]
            .into_iter()
            .map(|fill| self.away(self.fill(fill), SUPPORT))
            .fold(self.away(self.ring_contrast(), BANDS), |a, b| {
                self.further(a, b)
            });
        let past = self.away(primary, APART).clamp(BLACK, WHITE);
        let before = self.further(self.away(primary, 1.0 / APART), least);
        if contrast(past, primary) >= contrast(before, primary) {
            past
        } else {
            before
        }
    }
    fn ring_contrast(&self) -> f64 {
        self.nearer(level(self.background), self.surface)
    }
    fn target(&self, role: ColorRole) -> f64 {
        use ColorRole::*;
        const ROWS: [ColorRole; 7] = [
            Background,
            Surface,
            SurfaceHover,
            SurfaceContainer,
            Tab,
            Selection,
            SelectionFocused,
        ];
        match role {
            Primary => self.primary(),
            FocusRing => self.focus_ring(),
            FocusRingContrast => self.ring_contrast(),
            Muted => self.further(
                self.ink(role, TEXT, &ROWS),
                self.away(self.fill(SecondaryContainer), TEXT),
            ),
            Highlight | Error | Warning | Info | Success => self.ink(role, TEXT, &ROWS),
            // Between the surfaces it must read on and the text it stands in.
            Link => {
                let own = self.ink(role, TEXT, &[Background, Surface]);
                self.nearer(own, self.away(level(self.text), 1.0 / APART))
            }
            Outline => self.ink(role, SUPPORT, &[Surface]),
            Secondary | Divider | ResizeHandle | ResizeHandleHover => {
                // Decoration keeps its place between the surface and the text.
                let text = self.step(OnSurface);
                let share = self.step(role).ln() / text.ln();
                let room = contrast(level(self.text), self.surface);
                self.away(self.surface, room.powf(share))
            }
            _ => self.fill(role),
        }
    }
    fn color(&self, role: ColorRole) -> Option<Color> {
        use ColorRole::*;
        let at = |source: Lch, most: f64| {
            let target = (self.target(role) - BLACK).clamp(0.0, 1.0);
            let [red, green, blue] = solve(target, source.chroma.min(most), source.hue)?;
            Color::from_linear(red as f32, green as f32, blue as f32, 1.0).ok()
        };
        let own = built_in(role, self.mode);
        match role {
            Background => Some(self.background),
            OnSurface => Some(self.text),
            Primary if self.keep_accent => Some(self.accent),
            Primary => at(Lch::of(self.accent), f64::INFINITY),
            // The bar lies over any content, so it takes the text's color.
            ScrollbarThumb | ScrollbarThumbHover => self.text.with_alpha(own.alpha()).ok(),
            Scrim | Shadow => Some(own),
            OnPrimary => self.on(Primary),
            OnSecondary => self.on(Secondary),
            OnError => self.on(Error),
            OnWarning => self.on(Warning),
            OnInfo => self.on(Info),
            OnSuccess => self.on(Success),
            _ => match class(role) {
                Class::Accent | Class::Secondary => {
                    at(self.transform.apply(Lch::of(own)), f64::INFINITY)
                }
                // Inks and lines are only slightly tinted.
                Class::Neutral if matches!(role, Muted | Outline | Divider) => {
                    at(self.neutral, 0.03)
                }
                Class::Neutral => at(self.neutral, f64::INFINITY),
                Class::Fixed if role == FocusRingContrast => at(self.neutral, f64::INFINITY),
                Class::Fixed | Class::Follower => at(Lch::of(own), f64::INFINITY),
            },
        }
    }
    /// The palette's own background or text where it reads on `fill`, otherwise
    /// black or white, one of which always does.
    fn on(&self, fill: ColorRole) -> Option<Color> {
        let fill = level(self.color(fill)?);
        let better = |a: Color, b: Color| {
            if contrast(level(a), fill) >= contrast(level(b), fill) {
                a
            } else {
                b
            }
        };
        let own = better(self.background, self.text);
        if contrast(level(own), fill) >= TEXT {
            return Some(own);
        }
        let gray = |value| Color::from_linear(value, value, value, 1.0).ok();
        Some(better(gray(0.0)?, gray(1.0)?))
    }
}

/// The colors of every role, or `None` when text and background are closer than
/// [`MINIMUM_CONTRAST`]. A follower's entry holds its source's color, as in
/// `seed::generate`.
pub(crate) fn generate(
    background: OpaqueColor,
    text: OpaqueColor,
    accent: OpaqueColor,
) -> Option<[Color; COLOR_ROLE_COUNT]> {
    if background.contrast_ratio(text) < MINIMUM_CONTRAST {
        return None;
    }
    let mode = mode(background, text);
    let colors = try_generate(mode, background, text, accent);
    // A gray is accepted at any luminance, so no role lacks a color; the tests
    // hold this for bases down to the limit.
    Some(std::array::from_fn(|index| {
        colors[index].unwrap_or_else(|| built_in(COLOR_ROLES[index], mode))
    }))
}

fn try_generate(
    mode: ThemeMode,
    background: OpaqueColor,
    text: OpaqueColor,
    accent: OpaqueColor,
) -> [Option<Color>; COLOR_ROLE_COUNT] {
    let [background, text, accent] = [background, text, accent].map(Color::from);
    let (ground, ink) = (level(background), level(text));
    let room = contrast(ground, ink);
    let mut solver = Solver {
        mode,
        background,
        text,
        accent,
        keep_accent: false,
        transform: Transform::mapping(built_in(ColorRole::Primary, mode), accent),
        neutral: Lch::of(background),
        surface: 0.0,
    };
    let built_in_step = contrast(
        level(built_in(ColorRole::Surface, mode)),
        level(built_in(ColorRole::Background, mode)),
    );
    solver.surface = match mode {
        // Room for the text above it and for `SurfaceContainer` below.
        ThemeMode::Dark => {
            let least = BLACK / solver.step(ColorRole::SurfaceContainer);
            (ground * (room / SURFACE_TEXT).clamp(1.0, built_in_step)).max(least)
        }
        ThemeMode::Light => (ground * built_in_step).min(WHITE),
    };
    // Measured as an application would, on the resulting colors.
    solver.keep_accent = solver.distance(level(accent), solver.surface) > 1.0
        && solver
            .color(ColorRole::Surface)
            .and_then(|surface| OpaqueColor::try_from(surface).ok())
            .zip(OpaqueColor::try_from(accent).ok())
            .is_some_and(|(surface, accent)| accent.contrast_ratio(surface) >= 3.0);
    std::array::from_fn(|index| {
        solver.color(match COLOR_SOURCES[index] {
            Source::Own { .. } => COLOR_ROLES[index],
            Source::Follows(source) => source,
        })
    })
}

#[cfg(test)]
mod tests;
