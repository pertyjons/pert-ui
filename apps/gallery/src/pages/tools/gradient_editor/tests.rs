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
