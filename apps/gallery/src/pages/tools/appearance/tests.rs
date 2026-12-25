use super::*;

#[test]
fn each_measurement_repaints_its_own_diagram() {
    for &(_, diagram, roles) in METRIC_SECTIONS {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(pert_ui::Viewport::new(360., 120., 1.).unwrap())
            .unwrap();
        ui.mount_tree(diagram.key("diagram")).unwrap();
        let theme = ui.theme();
        let density = theme.density().unwrap();
        let defaults = theme.metrics(density).unwrap();
        let render = |ui: &mut Runtime| {
            ui.flush(ui.now()).unwrap();
            pert_ui::cpu::CpuRenderer::new()
                .render(&ui.paint().unwrap())
                .unwrap()
        };
        let baseline = render(&mut ui);
        for &role in roles {
            let changed = defaults
                .with_metric(role, Length::new(defaults.metric(role) + 3.).unwrap())
                .unwrap();
            theme.set_metrics(density, changed).unwrap();
            assert!(render(&mut ui).pixels() != baseline.pixels(), "{role:?}");
            theme.set_metrics(density, defaults).unwrap();
            assert!(render(&mut ui).pixels() == baseline.pixels(), "{role:?}");
        }
        assert!(ui.next_deadline().is_none());
    }
}

#[test]
fn metric_diagrams_paint_at_the_editor_limits() {
    for &(_, diagram, roles) in METRIC_SECTIONS {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(pert_ui::Viewport::new(204., 120., 1.25).unwrap())
            .unwrap();
        ui.mount_tree(diagram.key("diagram")).unwrap();
        let theme = ui.theme();
        for density in [Density::Compact, Density::Standard, Density::Comfortable] {
            theme.set_density(density).unwrap();
            ui.flush(ui.now()).unwrap();
            ui.paint().unwrap();
        }
        let density = theme.density().unwrap();
        let defaults = theme.metrics(density).unwrap();
        for &role in roles {
            for px in [0., 1., 512.] {
                if let Ok(changed) = defaults.with_metric(role, Length::new(px).unwrap()) {
                    theme.set_metrics(density, changed).unwrap();
                    ui.flush(ui.now()).unwrap();
                    ui.paint().unwrap();
                }
            }
        }
    }
}

#[test]
fn glyph_samples_are_unique_and_resolve_in_noto_mono() {
    let ui = crate::noto_runtime();
    let font = ui
        .fonts()
        .register(pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))
        .unwrap();
    let mut keys = std::collections::BTreeSet::new();
    for &(key, _, ch) in GLYPH_SAMPLES {
        assert!(keys.insert(key), "{key}");
        assert!(ui.fonts().icon_glyph(font.clone(), ch).is_ok(), "{key}");
    }
    assert!(keys.contains("diamond"));
}

#[test]
fn every_role_is_listed_once() {
    for &role in ColorRole::ALL {
        let count = COLOR_SECTIONS
            .iter()
            .flat_map(|(_, roles)| *roles)
            .filter(|listed| **listed == role)
            .count();
        assert_eq!(count, 1, "{role:?}");
    }
    for &role in MetricRole::ALL {
        let count = METRIC_SECTIONS
            .iter()
            .flat_map(|(_, _, roles)| *roles)
            .filter(|listed| **listed == role)
            .count();
        assert_eq!(count, 1, "{role:?}");
    }
}
#[test]
fn roles_read_as_words_and_pair_text_with_its_fill() {
    assert_eq!(
        role_title(ColorRole::OnButtonPressed),
        "Text on button pressed"
    );
    assert_eq!(read_on(ColorRole::OnPrimary), Some(ColorRole::Primary));
    assert_eq!(text_on(ColorRole::Button), Some(ColorRole::OnButton));
    assert_eq!(contrast(ColorRole::Divider, &Palette::dark()), "");
    assert!(contrast(ColorRole::OnSurface, &Palette::dark()).contains("easy to read"));
}
