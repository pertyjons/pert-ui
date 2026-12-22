use super::*;

fn settings(caster: &'static str, color: &'static str) -> ShadowSettings {
    ShadowSettings {
        caster,
        blur: 6.0,
        x: 3.0,
        y: -4.5,
        spread: 2.0,
        color,
        opacity: 0.5,
        text: String::from("Shadow"),
    }
}

#[test]
fn the_code_names_every_parameter_and_the_color() {
    for (caster, _) in CASTERS {
        for (color, _) in COLORS {
            let code = settings(caster, color).code();
            assert!(code.contains("Shadow::new(Length::new(6.0)?)"), "{code}");
            assert!(code.contains("Point::new(3.0, -4.5)"), "{code}");
            assert!(code.contains(".with_spread(2.0)?"), "{code}");
            match *color {
                "black" | "white" => assert!(code.contains(", 0.5)?"), "{code}"),
                _ => assert!(code.contains("ColorRole::"), "{code}"),
            }
        }
    }
}

#[test]
fn a_plain_shadow_leaves_out_what_it_does_not_change() {
    let mut plain = settings("text", "shadow");
    (plain.x, plain.y, plain.spread) = (0.0, 0.0, 0.0);
    let code = plain.code();
    assert!(
        !code.contains("with_offset") && !code.contains("with_spread"),
        "{code}"
    );
}

#[test]
fn presets_leave_a_visible_shadow_on_every_caster() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui::{ThemeMode, Viewport, cpu::CpuRenderer};

    let render = |mode, settings: &ShadowSettings| -> Result<_, Box<dyn std::error::Error>> {
        let mut ui = crate::noto_runtime();
        ui.theme().set_mode(mode)?;
        ui.set_viewport(Viewport::new(320., Stage::HEIGHT, 1.)?)?;
        let sample = Column::new([settings.show()?]).key("caster");
        ui.mount_tree(Stage(vec![sample]).key("stage"))?;
        ui.flush(ui.now())?;
        Ok(CpuRenderer::new().render(&ui.paint()?)?)
    };
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for (caster, _) in CASTERS {
            let mut sample = settings(caster, "black");
            sample.opacity = 0.;
            let plain = render(mode, &sample)?;
            for effect in &EFFECTS {
                let shaded = render(
                    mode,
                    &ShadowSettings {
                        blur: effect.blur,
                        x: effect.x,
                        y: effect.y,
                        spread: effect.spread,
                        color: effect.color,
                        opacity: effect.opacity,
                        ..sample.clone()
                    },
                )?;
                // Require a patch of changed pixels, not just faint blur
                // tails or a few antialiased edges.
                let changed = shaded
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(plain.pixels().as_chunks::<4>().0)
                    .filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) >= 24))
                    .count();
                assert!(
                    changed >= 80,
                    "{mode:?} {caster} {}: {changed}",
                    effect.name
                );
            }
        }
    }
    Ok(())
}

#[test]
fn every_effect_is_within_the_slider_ranges() {
    for effect in &EFFECTS {
        let values = effect.values();
        for ((name, low, high, precision), value) in RANGES.into_iter().zip(values) {
            assert_eq!(precision.round(value), value);
            assert!((low..=high).contains(&value), "{} {name}", effect.name);
        }
        assert!(COLORS.iter().any(|(key, _)| *key == effect.color));
    }
}
