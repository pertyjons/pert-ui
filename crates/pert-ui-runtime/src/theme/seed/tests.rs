use super::*;

fn opaque(red: f32, green: f32, blue: f32) -> OpaqueColor {
    OpaqueColor::try_from(crate::painting::painter::const_linear_rgb(red, green, blue))
        .expect("opaque")
}

/// Oklab's published reference for sRGB red, and white and black at the
/// ends of the lightness axis.
#[test]
fn oklch_matches_reference_values_and_round_trips() {
    let red = Lch::of(crate::painting::painter::const_linear_rgb(1.0, 0.0, 0.0));
    let (a, b) = (red.chroma * red.hue.cos(), red.chroma * red.hue.sin());
    assert!((red.lightness - 0.627_955).abs() < 1e-5, "{red:?}");
    assert!((a - 0.224_863).abs() < 1e-5 && (b - 0.125_846).abs() < 1e-5);
    let white = Lch::of(crate::painting::painter::const_linear_rgb(1.0, 1.0, 1.0));
    assert!((white.lightness - 1.0).abs() < 1e-6 && white.chroma < 1e-6);
    assert_eq!(
        Lch::of(crate::painting::painter::const_linear_rgb(0.0, 0.0, 0.0)).lightness,
        0.0
    );
    for color in [
        [0.08, 0.32, 0.85],
        [0.95, 0.48, 0.06],
        [0.018, 0.022, 0.032],
    ] {
        let back = Lch::of(crate::painting::painter::const_linear_rgb(
            color[0], color[1], color[2],
        ))
        .to_linear();
        for (channel, expected) in back.iter().zip(color) {
            assert!((channel - f64::from(expected)).abs() < 1e-6, "{back:?}");
        }
    }
}

/// Seeding a mode with its own built-in `Primary`, and `Secondary`,
/// reproduces that mode's built-in colors.
#[test]
fn seeding_a_mode_with_its_own_accents_reproduces_it() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let seed = |role| OpaqueColor::try_from(built_in(role, mode)).expect("opaque");
        let primary = seed(ColorRole::Primary);
        for secondary in [None, Some(seed(ColorRole::Secondary))] {
            let colors = generate(mode, primary, secondary);
            for role in COLOR_ROLES {
                let (got, want) = (colors[role as usize], built_in(role, mode));
                let close = got
                    .channels()
                    .iter()
                    .zip(want.channels())
                    .all(|(a, b)| (a - b).abs() <= 1e-5);
                assert!(close, "{mode:?} {role:?}: {got:?} vs {want:?}");
            }
        }
    }
}

#[test]
fn every_seed_class_matches_its_default_source() {
    for role in COLOR_ROLES {
        assert_eq!(
            class(role) == Class::Follower,
            role.follows().is_some(),
            "{role:?}"
        );
    }
}

/// The solve lands on its luminance in gamut for targets from black to
/// white and chromas from gray to beyond any sRGB color, and falls back to
/// less chroma rather than another hue or luminance.
#[test]
fn the_solve_meets_its_luminance_in_gamut_at_the_edges() {
    for target in [0.0, 1e-4, 0.01, 0.18, 0.5, 0.9, 1.0] {
        for chroma in [0.0, 0.05, 0.2, 0.4, 1.0] {
            for degrees in (0..360).step_by(15) {
                let hue = f64::from(degrees).to_radians();
                let rgb = solve(target, chroma, hue)
                    .unwrap_or_else(|| panic!("{target} {chroma} {degrees}"));
                assert!(rgb.iter().all(|c| c.is_finite() && (0.0..=1.0).contains(c)));
                assert!((luminance(rgb) - target).abs() <= LUMINANCE_TOLERANCE);
                let result = Lch::from_linear(rgb);
                assert!(result.chroma <= chroma + 1e-4, "{result:?}");
                if result.chroma > 0.02 {
                    let turn = (result.hue - hue).rem_euclid(std::f64::consts::TAU);
                    let off = turn.min(std::f64::consts::TAU - turn);
                    assert!(off < 1e-3, "hue moved by {off} at {target} {chroma}");
                }
            }
        }
    }
}

/// Every generated role is placed by the solve, in gamut and at its
/// built-in luminance and alpha, for seeds across the linear RGB cube and
/// for directed edge families: very dark saturated colors and grays with
/// a trace of chroma, whose hue is unstable.
#[test]
fn every_generated_role_keeps_its_luminance_for_every_seed_family() {
    const LEVELS: [f32; 7] = [0.0, 0.001, 0.02, 0.1, 0.3, 0.6, 1.0];
    let mut seeds = Vec::new();
    for red in LEVELS {
        for green in LEVELS {
            for blue in LEVELS {
                seeds.push([red, green, blue]);
            }
        }
    }
    for dark in [1e-4, 1e-3, 5e-3] {
        seeds.extend([
            [dark, 0.0, 0.0],
            [0.0, dark, 0.0],
            [0.0, 0.0, dark],
            [dark, 0.0, dark],
        ]);
    }
    for gray in [0.0_f32, 0.01, 0.2, 0.5, 1.0] {
        for trace in [1e-6, 1e-4] {
            seeds.extend([
                [(gray + trace).min(1.0), gray, gray],
                [gray, gray, (gray + trace).min(1.0)],
            ]);
        }
    }
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for [red, green, blue] in &seeds {
            let primary = opaque(*red, *green, *blue);
            for secondary in [None, Some(opaque(*blue, *red, *green))] {
                let colors = try_generate(mode, primary, secondary);
                for role in COLOR_ROLES {
                    let want = built_in(role, mode);
                    let got = colors[role as usize].unwrap_or_else(|| {
                        panic!("{mode:?} {role:?} unplaced for {red} {green} {blue}")
                    });
                    let [r, g, b, a] = got.channels();
                    assert!([r, g, b].iter().all(|c| (0.0..=1.0).contains(c)));
                    assert_eq!(a, want.alpha(), "{role:?} keeps its alpha");
                    let [wr, wg, wb, _] = want.channels();
                    let (got, want) = (
                        luminance([r, g, b].map(f64::from)),
                        luminance([wr, wg, wb].map(f64::from)),
                    );
                    assert!(
                        (got - want).abs() <= 1e-5,
                        "{mode:?} {role:?} luminance {got} vs {want} for {red} {green} {blue}"
                    );
                }
            }
        }
    }
}

/// Black, white and gray seeds have no hue; each gives gray accents and
/// the same palette, at the built-in luminances.
#[test]
fn achromatic_seeds_give_one_gray_palette() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let black = generate(mode, opaque(0.0, 0.0, 0.0), None);
        for seed in [opaque(1.0, 1.0, 1.0), opaque(0.2, 0.2, 0.2)] {
            let other = generate(mode, seed, None);
            for (index, (a, b)) in black.iter().zip(&other).enumerate() {
                let close = a
                    .channels()
                    .iter()
                    .zip(b.channels())
                    .all(|(x, y)| (x - y).abs() < 1e-5);
                assert!(close, "{:?}: {a:?} {b:?}", COLOR_ROLES[index]);
            }
        }
        let primary = Lch::of(black[ColorRole::Primary as usize]);
        assert!(primary.chroma < 1e-3, "{primary:?}");
    }
}
