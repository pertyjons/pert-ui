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
        let Some(Paint::Gradient(g)) = resolved.place(Rect::new(5., 8., width, 9.).unwrap()) else {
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
