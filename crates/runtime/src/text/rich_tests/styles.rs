//! Font weights and styles.

use super::*;

#[test]
fn font_weight_validation_ordering_and_text_format() {
    assert_eq!(FontWeight::default(), FontWeight::NORMAL);
    assert_eq!(FontWeight::MIN.get(), 1.0);
    assert_eq!(FontWeight::MAX.get(), 1000.0);
    assert_eq!(FontWeight::THIN.get(), 100.0);
    assert_eq!(FontWeight::EXTRA_LIGHT.get(), 200.0);
    assert_eq!(FontWeight::LIGHT.get(), 300.0);
    assert_eq!(FontWeight::NORMAL.get(), 400.0);
    assert_eq!(FontWeight::MEDIUM.get(), 500.0);
    assert_eq!(FontWeight::SEMIBOLD.get(), 600.0);
    assert_eq!(FontWeight::BOLD.get(), 700.0);
    assert_eq!(FontWeight::EXTRA_BOLD.get(), 800.0);
    assert_eq!(FontWeight::BLACK.get(), 900.0);

    let custom = FontWeight::try_from(550.0).unwrap();
    assert_eq!(f32::from(custom), 550.0);
    assert!(FontWeight::MEDIUM < custom && custom < FontWeight::SEMIBOLD);

    for invalid in [
        0.0,
        -400.0,
        0.999,
        1000.001,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        assert_eq!(FontWeight::new(invalid), Err(TextError::InvalidWeight));
        assert_eq!(FontWeight::try_from(invalid), Err(TextError::InvalidWeight));
    }

    let format = TextFormat::from(TextStyle::Body).with_weight(FontWeight::BOLD);
    let heading = format.with_style(TextStyle::Heading);
    assert_eq!(heading.style(), TextStyle::Heading);
    assert_eq!(heading.weight(), FontWeight::BOLD);
    assert_eq!(heading.metric(), crate::MetricRole::HeadingSize);
    assert_eq!(TextFormat::default(), TextFormat::new(TextStyle::Body));
}

#[test]
fn variable_font_weights_clamping_and_cache_isolation() {
    let mut service = TextService::new().unwrap();
    let ink_sum = |service: &mut TextService, layout: &TextLayout| -> u64 {
        service
            .coverage(layout)
            .unwrap()
            .iter()
            .flat_map(|part| part.image.pixels().iter().map(|&p| u64::from(p)))
            .sum()
    };

    // Variable weights across Noto Sans's 100..=900 wght axis and clamping at 1000.
    let mut layouts = Vec::new();
    let mut sums = Vec::new();
    for weight in [
        FontWeight::THIN,
        FontWeight::NORMAL,
        FontWeight::BOLD,
        FontWeight::BLACK,
        FontWeight::MAX,
    ] {
        let format = TextFormat::new(TextStyle::Body).with_weight(weight);
        let layout = service
            .prepare_plain(
                "Hello World",
                TextRequest::new(format, 14.0, &crate::runtime::Roles::default()),
            )
            .unwrap();
        sums.push(ink_sum(&mut service, &layout));
        layouts.push(layout);
    }
    assert!(
        sums[0] < sums[1] && sums[1] < sums[2] && sums[2] < sums[3],
        "variable weights should increase ink density: {sums:?}"
    );
    // 1000 clamps to Noto Sans's 900 wght extent.
    assert_eq!(
        layouts[3].signature.runs[0].font.coordinates,
        layouts[4].signature.runs[0].font.coordinates
    );
    assert_eq!(sums[3], sums[4]);
    // Distinct keys for 400 vs 700 hit find_plain independently without aliasing.
    let shapings_before = service.probe.shapings.get();
    let normal_again = service
        .prepare_plain(
            "Hello World",
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    let bold_again = service
        .prepare_plain(
            "Hello World",
            TextRequest::new(
                TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD),
                14.0,
                &crate::runtime::Roles::default(),
            ),
        )
        .unwrap();
    assert_eq!(service.probe.shapings.get(), shapings_before);
    assert_ne!(
        normal_again.signature.runs[0].font.coordinates,
        bold_again.signature.runs[0].font.coordinates
    );

    // RichText::as_plain returns None whenever a span overrides weight (even NORMAL).
    assert_eq!(RichText::from("plain").as_plain(), Some("plain"));
    assert_eq!(
        RichText::new()
            .span(TextSpan::new("plain").weight(FontWeight::BOLD))
            .as_plain(),
        None
    );
    assert_eq!(
        RichText::new()
            .span(TextSpan::new("plain").weight(FontWeight::NORMAL))
            .as_plain(),
        None
    );

    // FitKey isolates NORMAL and BOLD truncations at the same width.
    // Fit BOLD first so `self.fits` holds a cached cut before testing NORMAL.
    let sample = "MMMM MMMM MMMM";
    let bold_format = TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD);
    let normal_full = service
        .prepare_plain(
            sample,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    let bold_full = service
        .prepare_plain(
            sample,
            TextRequest::new(bold_format, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert!(
        bold_full.size().width() > normal_full.size().width(),
        "bold should be wider than normal for {sample:?}"
    );
    let tight = normal_full.size().width();
    let searches_before = service.probe.fit_searches.get();
    let fit_bold = service
        .fit_plain(
            sample,
            TextRequest::new(bold_format, 14.0, &crate::runtime::Roles::default()),
            tight,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert!(fit_bold.is_truncated());
    assert!(fit_bold.layout().size().width() <= tight);
    assert_eq!(service.probe.fit_searches.get(), searches_before + 1);
    // Normal must NOT reuse the cached bold cut at `tight`.
    let fit_normal = service
        .fit_plain(
            sample,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            tight,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert!(!fit_normal.is_truncated());
    assert_eq!(service.probe.fit_searches.get(), searches_before + 1);

    // At a narrower width where both weights truncate differently, each
    // weight searches independently and reuses its own warm cache entry.
    let narrow = normal_full.size().width() * 0.65;
    let s0 = service.probe.fit_searches.get();
    let narrow_bold_1 = service
        .fit_plain(
            sample,
            TextRequest::new(bold_format, 14.0, &crate::runtime::Roles::default()),
            narrow,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert_eq!(service.probe.fit_searches.get(), s0 + 1);
    let narrow_bold_2 = service
        .fit_plain(
            sample,
            TextRequest::new(bold_format, 14.0, &crate::runtime::Roles::default()),
            narrow,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert_eq!(service.probe.fit_searches.get(), s0 + 1);
    assert_eq!(narrow_bold_1.shown(), narrow_bold_2.shown());

    let narrow_normal_1 = service
        .fit_plain(
            sample,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            narrow,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert_eq!(service.probe.fit_searches.get(), s0 + 2);
    let narrow_normal_2 = service
        .fit_plain(
            sample,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            narrow,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert_eq!(service.probe.fit_searches.get(), s0 + 2);
    assert_eq!(narrow_normal_1.shown(), narrow_normal_2.shown());
    assert!(narrow_normal_1.is_truncated() && narrow_bold_1.is_truncated());
    assert_ne!(narrow_normal_1.shown(), narrow_bold_1.shown());

    // ParagraphLayout ShapeKey isolates weights.
    let para_normal = service
        .paragraph(
            sample,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            ParagraphDirection::Auto,
        )
        .unwrap();
    let para_bold = service
        .paragraph(
            sample,
            TextRequest::new(bold_format, 14.0, &crate::runtime::Roles::default()),
            ParagraphDirection::Auto,
        )
        .unwrap();
    assert!(para_bold.size().width() > para_normal.size().width());

    // Inline icons inside a bold TextFormat resolve to NORMAL weight — even
    // when the icon comes from a variable font with a `wght` axis.
    let noto_face = service
        .registry
        .register(
            &mut service.fonts,
            FontData::from_static(pert_ui_noto::SANS),
        )
        .unwrap();
    let var_icon = service.registry.glyph(&noto_face, 'M').unwrap();
    let icon_only = RichText::new().icon(var_icon);
    let resolved_icon = service
        .resolve(
            &icon_only,
            TextRequest::new(bold_format, 14.0, &crate::runtime::Roles::default())
                .inline(16.0, 4.0),
        )
        .unwrap();
    assert_eq!(resolved_icon.default.weight, FontWeight::NORMAL);
    assert_eq!(resolved_icon.spans[0].face.weight, FontWeight::NORMAL);
    let icon_normal = service
        .prepare_rich(
            &icon_only,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default())
                .inline(16.0, 4.0),
        )
        .unwrap();
    let icon_bold = service
        .prepare_rich(
            &icon_only,
            TextRequest::new(bold_format, 14.0, &crate::runtime::Roles::default())
                .inline(16.0, 4.0),
        )
        .unwrap();
    assert_eq!(icon_normal.size(), icon_bold.size());
    assert_eq!(
        icon_normal.signature.runs[0].font.coordinates,
        icon_bold.signature.runs[0].font.coordinates
    );
    assert_eq!(
        ink_sum(&mut service, &icon_normal),
        ink_sum(&mut service, &icon_bold)
    );
}

#[test]
fn static_multi_face_bold_and_single_face_no_faux_bold() {
    let mut service = TextService::with_test_source(&FontSource::none()).unwrap();
    let regular = synthetic_face(400, 5, false, 500, None);
    let bold = synthetic_face(700, 5, false, 650, None);

    // Multi-face family selects the 700 face for FontWeight::BOLD.
    let family = service
        .registry
        .register_family(&mut service.fonts, vec![regular.clone(), bold])
        .unwrap();
    let span_normal = RichText::new().span(
        TextSpan::new("aaaa")
            .font_family(family.clone())
            .weight(FontWeight::NORMAL),
    );
    let span_bold = RichText::new().span(
        TextSpan::new("aaaa")
            .font_family(family)
            .weight(FontWeight::BOLD),
    );
    let normal_layout = service
        .prepare_rich(
            &span_normal,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    let bold_layout = service
        .prepare_rich(
            &span_bold,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert!(
        bold_layout.advance_width() > normal_layout.advance_width() * 1.2,
        "multi-face bold should select the wider 700 face: normal={}, bold={}",
        normal_layout.advance_width(),
        bold_layout.advance_width()
    );
    assert_ne!(
        normal_layout.signature.runs[0].font.font,
        bold_layout.signature.runs[0].font.font
    );

    // Single-face static font renders at its native weight (no faux bold).
    let single = service
        .registry
        .register(&mut service.fonts, regular)
        .unwrap();
    let single_normal = service
        .prepare_rich(
            &RichText::new().span(
                TextSpan::new("aaaa")
                    .font(single.clone())
                    .weight(FontWeight::NORMAL),
            ),
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    let single_bold = service
        .prepare_rich(
            &RichText::new().span(TextSpan::new("aaaa").font(single).weight(FontWeight::BOLD)),
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert_eq!(single_normal.advance_width(), single_bold.advance_width());
    assert_eq!(
        single_normal.signature.runs[0].font.font,
        single_bold.signature.runs[0].font.font
    );
    assert_eq!(
        service.coverage(&single_normal).unwrap()[0].image.pixels(),
        service.coverage(&single_bold).unwrap()[0].image.pixels()
    );
}

#[test]
fn font_style_true_italic_synthetic_oblique_and_cache_isolation() {
    // 1. Multi-face static family with true Italic and Bold Italic faces:
    // selects the actual italic face without applying synthetic skew.
    let mut static_service = TextService::with_test_source(&FontSource::none()).unwrap();
    let regular = synthetic_face(400, 5, false, 500, None);
    let italic = synthetic_face(400, 5, true, 580, None);
    let bold_italic = synthetic_face(700, 5, true, 660, None);
    let family = static_service
        .registry
        .register_family(
            &mut static_service.fonts,
            vec![regular, italic, bold_italic],
        )
        .unwrap();

    let make = |service: &mut TextService, weight: FontWeight, style: FontStyle| {
        service
            .prepare_rich(
                &RichText::new().span(
                    TextSpan::new("aaaa")
                        .font_family(family.clone())
                        .weight(weight)
                        .font_style(style),
                ),
                TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            )
            .unwrap()
    };
    let l_reg = make(&mut static_service, FontWeight::NORMAL, FontStyle::Normal);
    let l_ital = make(&mut static_service, FontWeight::NORMAL, FontStyle::Italic);
    let l_bi = make(&mut static_service, FontWeight::BOLD, FontStyle::Italic);
    assert!(l_ital.advance_width() > l_reg.advance_width());
    assert!(l_bi.advance_width() > l_ital.advance_width());
    assert_eq!(l_reg.signature.runs[0].font.skew, 0);
    assert_eq!(
        l_ital.signature.runs[0].font.skew, 0,
        "true italic face must not receive synthetic skew"
    );
    assert_eq!(
        l_bi.signature.runs[0].font.skew, 0,
        "true bold-italic face must not receive synthetic skew"
    );

    // 2. Upright Noto Sans (no ital/slnt axis) applies 14° synthetic skew
    // for both Italic and Oblique, and isolates all caches cleanly.
    let mut service = TextService::new().unwrap();
    let upright_fmt = TextFormat::new(TextStyle::Body);
    let italic_fmt = upright_fmt.with_font_style(FontStyle::Italic);
    let oblique_fmt = upright_fmt.with_font_style(FontStyle::Oblique);
    let bold_italic_fmt = italic_fmt.with_weight(FontWeight::BOLD);

    let upright = service
        .prepare_plain(
            "Hello",
            TextRequest::new(upright_fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    let italic = service
        .prepare_plain(
            "Hello",
            TextRequest::new(italic_fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    let oblique = service
        .prepare_plain(
            "Hello",
            TextRequest::new(oblique_fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    let bold_italic = service
        .prepare_plain(
            "Hello",
            TextRequest::new(bold_italic_fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert_eq!(upright.signature.runs[0].font.skew, 0);
    assert_eq!(italic.signature.runs[0].font.skew, 14.0_f32.to_bits());
    assert_eq!(oblique.signature.runs[0].font.skew, 14.0_f32.to_bits());
    assert_eq!(bold_italic.signature.runs[0].font.skew, 14.0_f32.to_bits());
    assert!(
        italic.size().width() > upright.size().width(),
        "synthetic italic overhang should widen layout bounds"
    );
    assert_ne!(
        service.coverage(&upright).unwrap()[0].image.pixels(),
        service.coverage(&italic).unwrap()[0].image.pixels()
    );
    assert_ne!(
        service.coverage(&italic).unwrap()[0].image.pixels(),
        service.coverage(&bold_italic).unwrap()[0].image.pixels()
    );

    // Warm plain cache distinguishes Normal vs Italic without reshaping.
    let shapings = service.probe.shapings.get();
    let u2 = service
        .prepare_plain(
            "Hello",
            TextRequest::new(upright_fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    let i2 = service
        .prepare_plain(
            "Hello",
            TextRequest::new(italic_fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert_eq!(service.probe.shapings.get(), shapings);
    assert_eq!(u2.signature.runs[0].font.skew, 0);
    assert_eq!(i2.signature.runs[0].font.skew, 14.0_f32.to_bits());

    // FitKey isolates Italic vs Normal (fit Italic first so `self.fits` is populated).
    let sample = "HHHHHHHHHH";
    let normal_w = service
        .prepare_plain(
            sample,
            TextRequest::new(upright_fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap()
        .size()
        .width();
    let italic_w = service
        .prepare_plain(
            sample,
            TextRequest::new(italic_fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap()
        .size()
        .width();
    assert!(italic_w > normal_w);
    let fit_i = service
        .fit_plain(
            sample,
            TextRequest::new(italic_fmt, 14.0, &crate::runtime::Roles::default()),
            normal_w,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert!(fit_i.is_truncated());
    let fit_u = service
        .fit_plain(
            sample,
            TextRequest::new(upright_fmt, 14.0, &crate::runtime::Roles::default()),
            normal_w,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert!(!fit_u.is_truncated());

    // Inline icons inside an italic TextFormat stay upright (skew == 0).
    let noto_face = service
        .registry
        .register(
            &mut service.fonts,
            FontData::from_static(pert_ui_noto::SANS),
        )
        .unwrap();
    let icon = service.registry.glyph(&noto_face, 'H').unwrap();
    let icon_only = RichText::new().icon(icon);
    let icon_italic = service
        .prepare_rich(
            &icon_only,
            TextRequest::new(italic_fmt, 14.0, &crate::runtime::Roles::default()).inline(16.0, 4.0),
        )
        .unwrap();
    assert_eq!(icon_italic.signature.runs[0].font.skew, 0);

    // RichText::as_plain returns None for font_style, underline, or strikethrough overrides.
    assert_eq!(
        RichText::new()
            .span(TextSpan::new("x").font_style(FontStyle::Italic))
            .as_plain(),
        None
    );
    assert_eq!(
        RichText::new()
            .span(TextSpan::new("x").underline(true))
            .as_plain(),
        None
    );
    assert_eq!(
        RichText::new()
            .span(TextSpan::new("x").underline(false))
            .as_plain(),
        None
    );
    assert_eq!(
        RichText::new()
            .span(TextSpan::new("x").strikethrough(true))
            .as_plain(),
        None
    );
    assert_eq!(
        RichText::new()
            .span(TextSpan::new("x").strikethrough(false))
            .as_plain(),
        None
    );
}
