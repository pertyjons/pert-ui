//! Underlines and strikeouts.

use super::*;

#[test]
fn text_decorations_metrics_inheritance_merging_tabs_icons_and_hanging_whitespace() {
    let mut service = TextService::new().unwrap();
    let both = TextFormat::new(TextStyle::Body)
        .with_underline(true)
        .with_strikethrough(true);
    let layout = service
        .prepare_plain(
            "Hello",
            TextRequest::new(both, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert_eq!(layout.decorations.len(), 2);
    let baseline = layout.first_baseline().unwrap() - layout.origin[1];
    let (strike, under) = if layout.decorations[0].y < layout.decorations[1].y {
        (&layout.decorations[0], &layout.decorations[1])
    } else {
        (&layout.decorations[1], &layout.decorations[0])
    };
    assert!(
        strike.y < baseline,
        "strikethrough y={} must sit above baseline={}",
        strike.y,
        baseline
    );
    assert!(
        under.y > baseline,
        "underline y={} must sit below baseline={}",
        under.y,
        baseline
    );
    assert!(strike.width > 0.0 && strike.thickness > 0.0);
    assert!(under.width > 0.0 && under.thickness > 0.0);

    // Three-state TextSpan inheritance: inherit foreground color, turn off
    // on middle span, override role color on third span.
    let inherited_u = TextFormat::new(TextStyle::Body).with_underline(true);
    let rich = RichText::new()
        .span(TextSpan::new("one ").color_role(crate::ColorRole::Primary))
        .span(TextSpan::new("two ").underline(false))
        .span(TextSpan::new("three").underline_color_role(crate::ColorRole::Error));
    let rich_layout = service
        .prepare_rich(
            &rich,
            TextRequest::new(inherited_u, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert_eq!(rich_layout.decorations.len(), 2);
    assert_eq!(
        rich_layout.decorations[0].color,
        TextColor::Role(crate::ColorRole::Primary)
    );
    assert_eq!(
        rich_layout.decorations[1].color,
        TextColor::Role(crate::ColorRole::Error)
    );
    assert!(
        rich_layout.decorations[1].x
            > rich_layout.decorations[0].x + rich_layout.decorations[0].width + 5.0,
        "middle span with underline(false) must leave an undecorated gap"
    );

    // Inline icons and gaps produce no decorations; literal tabs inside an
    // underlined span keep a single merged underline across the tab advance.
    let with_icon = RichText::new().icon(Icon::Info).gap().text("a\tb");
    let icon_layout = service
        .prepare_rich(
            &with_icon,
            TextRequest::new(inherited_u, 14.0, &crate::runtime::Roles::default())
                .inline(16.0, 6.0),
        )
        .unwrap();
    assert_eq!(
        icon_layout.decorations.len(),
        1,
        "icon and gap are undecorated while `a\\tb` merges into one underline"
    );
    assert!(
        icon_layout.decorations[0].x >= 20.0,
        "underline must start after the 16px icon + 6px gap: x={}",
        icon_layout.decorations[0].x
    );

    // Hanging trailing spaces at a wrapped line break do not extend the underline.
    let wrapped = service
        .prepare_plain(
            "hello        world",
            TextRequest::new(inherited_u, 14.0, &crate::runtime::Roles::default())
                .width(Some(50.0)),
        )
        .unwrap();
    assert_eq!(wrapped.decorations.len(), 2);
    assert!(
        wrapped.decorations[0].x + wrapped.decorations[0].width <= 50.5,
        "hanging trailing spaces must not extend underline past wrap width: {:?}",
        wrapped.decorations[0]
    );

    // PreparedCache isolates decoration color changes (literal-to-literal & role-to-role).
    let red = Color::from_srgb8(255, 0, 0, 255);
    let blue = Color::from_srgb8(0, 0, 255, 255);
    let l_red = service
        .prepare_plain(
            "Color",
            TextRequest::new(
                TextFormat::new(TextStyle::Body).with_underline_color(TextColor::Literal(red)),
                14.0,
                &crate::runtime::Roles::default(),
            ),
        )
        .unwrap();
    let l_blue = service
        .prepare_plain(
            "Color",
            TextRequest::new(
                TextFormat::new(TextStyle::Body).with_underline_color(TextColor::Literal(blue)),
                14.0,
                &crate::runtime::Roles::default(),
            ),
        )
        .unwrap();
    assert_eq!(l_red.decorations[0].color, TextColor::Literal(red));
    assert_eq!(l_blue.decorations[0].color, TextColor::Literal(blue));

    // ParagraphLayout extracts decorations and ShapeKey isolates them.
    let para_plain = service
        .paragraph(
            "Paragraph",
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            ParagraphDirection::Auto,
        )
        .unwrap();
    let para_dec = service
        .paragraph(
            "Paragraph",
            TextRequest::new(both, 14.0, &crate::runtime::Roles::default()),
            ParagraphDirection::Auto,
        )
        .unwrap();
    assert!(para_plain.geometry.decorations.is_empty());
    assert_eq!(para_dec.geometry.decorations.len(), 2);

    // RTL hanging trailing whitespace at a wrapped line break does not
    // extend the underline past the visible line content.
    let rtl_wrapped = service
        .prepare_plain(
            "אבגדה        וזחטי",
            TextRequest::new(inherited_u, 14.0, &crate::runtime::Roles::default())
                .width(Some(50.0)),
        )
        .unwrap();
    assert_eq!(rtl_wrapped.decorations.len(), 2);
    assert!(
        rtl_wrapped.decorations[0].x >= -0.01 && rtl_wrapped.decorations[0].width <= 50.5,
        "RTL hanging trailing spaces must not extend underline: {:?}",
        rtl_wrapped.decorations[0]
    );
}

#[test]
fn phase_line_cache_isolates_decoration_extended_canvas_origin() {
    // Strikeout position 1600 sits well above the line's baseline, extending
    // the decorated layout's canvas top into negative physical pixels while
    // keeping the glyph raster signature identical to the undecorated layout.
    let face = synthetic_face_with_strikeout(400, 5, false, 500, None, Some((80, 1600)));
    let source = FontSource::fixed(face.clone(), face).unwrap();
    let run_order = |decorated_first: bool| {
        let mut service = TextService::with_test_source(&source).unwrap();
        let plain_fmt = TextFormat::new(TextStyle::Body);
        let dec_fmt = plain_fmt.with_strikethrough(true);
        let plain = service
            .prepare_plain(
                "aa",
                TextRequest::new(plain_fmt, 14.0, &crate::runtime::Roles::default()),
            )
            .unwrap();
        let dec = service
            .prepare_plain(
                "aa",
                TextRequest::new(dec_fmt, 14.0, &crate::runtime::Roles::default()),
            )
            .unwrap();
        assert_eq!(plain.signature, dec.signature);
        assert!(
            dec.canvas[1] < plain.canvas[1],
            "strikethrough above ascent must extend canvas top: plain={:?} dec={:?}",
            plain.canvas,
            dec.canvas
        );
        let (plain_parts, dec_parts) = if decorated_first {
            let d = service.phase_parts(&dec, [1, 0]).unwrap();
            let p = service.phase_parts(&plain, [1, 0]).unwrap();
            (p, d)
        } else {
            let p = service.phase_parts(&plain, [1, 0]).unwrap();
            let d = service.phase_parts(&dec, [1, 0]).unwrap();
            (p, d)
        };
        assert_eq!(
            dec_parts[0].offset_px[1] - plain_parts[0].offset_px[1],
            plain.canvas[1] - dec.canvas[1],
            "phase_parts must adjust mask offsets for each layout's canvas origin"
        );
        assert!(
            ((plain_parts[0].offset(1.0)[1] - plain.origin[1])
                - (dec_parts[0].offset(1.0)[1] - dec.origin[1]))
                .abs()
                < 1e-4,
            "glyphs must land at identical layout-box coordinates in both orders"
        );
    };
    run_order(false);
    run_order(true);
}

#[test]
fn decoration_bounds_preserve_exact_physical_width_and_fit_cache_isolation() {
    // At scale 1.25 and font_size 33.6, advance_a = 500 produces an exact
    // 21.0 physical-pixel advance whose logical-f32 roundtrip previously
    // ceiled to 22 physical pixels.
    let face = synthetic_face(400, 5, false, 500, None);
    let source = FontSource::fixed(face.clone(), face).unwrap();
    for decorated_first in [false, true] {
        let mut service = TextService::with_test_source(&source).unwrap();
        let plain_fmt = TextFormat::new(TextStyle::Body);
        let dec_fmt = plain_fmt.with_underline(true).with_strikethrough(true);
        let plain = service
            .prepare_plain(
                "a",
                TextRequest::new(plain_fmt, 33.6, &crate::runtime::Roles::default()).scale(1.25),
            )
            .unwrap();
        let dec = service
            .prepare_plain(
                "a",
                TextRequest::new(dec_fmt, 33.6, &crate::runtime::Roles::default()).scale(1.25),
            )
            .unwrap();
        assert_eq!(plain.canvas[2], 21);
        assert_eq!(
            dec.canvas[2], 21,
            "exact physical decoration edge must not inflate canvas width"
        );
        assert_eq!(dec.size().width(), plain.size().width());

        let exact_width = plain.size().width();
        let (fit_first, fit_second) = if decorated_first {
            (
                service
                    .fit_plain(
                        "a",
                        TextRequest::new(dec_fmt, 33.6, &crate::runtime::Roles::default())
                            .scale(1.25),
                        exact_width,
                        TextOverflow::Ellipsis,
                    )
                    .unwrap(),
                service
                    .fit_plain(
                        "a",
                        TextRequest::new(plain_fmt, 33.6, &crate::runtime::Roles::default())
                            .scale(1.25),
                        exact_width,
                        TextOverflow::Ellipsis,
                    )
                    .unwrap(),
            )
        } else {
            (
                service
                    .fit_plain(
                        "a",
                        TextRequest::new(plain_fmt, 33.6, &crate::runtime::Roles::default())
                            .scale(1.25),
                        exact_width,
                        TextOverflow::Ellipsis,
                    )
                    .unwrap(),
                service
                    .fit_plain(
                        "a",
                        TextRequest::new(dec_fmt, 33.6, &crate::runtime::Roles::default())
                            .scale(1.25),
                        exact_width,
                        TextOverflow::Ellipsis,
                    )
                    .unwrap(),
            )
        };
        assert!(!fit_first.is_truncated());
        assert!(!fit_second.is_truncated());

        // Truncating fit must populate distinct `FitKey` cache entries for
        // decorated vs undecorated requests in both orders.
        let searches_before = service.probe.fit_searches.get();
        let fits_before = service.fits.len();
        let narrow = exact_width * 2.0;
        let (trunc_first, trunc_second) = if decorated_first {
            (
                service
                    .fit_plain(
                        "aaaa",
                        TextRequest::new(dec_fmt, 33.6, &crate::runtime::Roles::default())
                            .scale(1.25),
                        narrow,
                        TextOverflow::Ellipsis,
                    )
                    .unwrap(),
                service
                    .fit_plain(
                        "aaaa",
                        TextRequest::new(plain_fmt, 33.6, &crate::runtime::Roles::default())
                            .scale(1.25),
                        narrow,
                        TextOverflow::Ellipsis,
                    )
                    .unwrap(),
            )
        } else {
            (
                service
                    .fit_plain(
                        "aaaa",
                        TextRequest::new(plain_fmt, 33.6, &crate::runtime::Roles::default())
                            .scale(1.25),
                        narrow,
                        TextOverflow::Ellipsis,
                    )
                    .unwrap(),
                service
                    .fit_plain(
                        "aaaa",
                        TextRequest::new(dec_fmt, 33.6, &crate::runtime::Roles::default())
                            .scale(1.25),
                        narrow,
                        TextOverflow::Ellipsis,
                    )
                    .unwrap(),
            )
        };
        assert!(trunc_first.is_truncated());
        assert!(trunc_second.is_truncated());
        assert_eq!(
            service.fits.len(),
            fits_before + 2,
            "FitKey must keep separate remembered-cut entries for decorated vs undecorated text"
        );
        assert_eq!(
            service.probe.fit_searches.get(),
            searches_before + 2,
            "decorated and undecorated truncating fits must not reuse each other's FitKey"
        );
    }
}

#[test]
fn zero_valued_font_decoration_metrics_fall_back_off_baseline() {
    // `synthetic_face` leaves OS/2 strikeout position & size zeroed and has
    // no `post` underline table. Both decorations must fall back cleanly off
    // the baseline.
    let face = synthetic_face(400, 5, false, 500, None);
    let source = FontSource::fixed(face.clone(), face).unwrap();
    let mut service = TextService::with_test_source(&source).unwrap();
    let fmt = TextFormat::new(TextStyle::Body)
        .with_underline(true)
        .with_strikethrough(true);
    let layout = service
        .prepare_plain(
            "Hello",
            TextRequest::new(fmt, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert_eq!(layout.decorations.len(), 2);
    let baseline = layout.first_baseline().unwrap() - layout.origin[1];
    let (strike, under) = if layout.decorations[0].y < layout.decorations[1].y {
        (&layout.decorations[0], &layout.decorations[1])
    } else {
        (&layout.decorations[1], &layout.decorations[0])
    };
    assert!(
        strike.y < baseline - 1.0,
        "fallback strikethrough y={} must sit strictly above baseline={}",
        strike.y,
        baseline
    );
    assert!(
        under.y > baseline,
        "fallback underline y={} must sit strictly below baseline={}",
        under.y,
        baseline
    );
}

#[test]
fn decoration_merging_never_bridges_narrow_gaps_or_undecorated_spans() {
    let mut service = TextService::new().unwrap();
    let fmt = TextFormat::new(TextStyle::Body).with_underline(true);
    // Positive inline gap narrower than the 0.5 px merge tolerance.
    let gapped = RichText::new().text("a").gap().text("b");
    let gapped_layout = service
        .prepare_rich(
            &gapped,
            TextRequest::new(fmt, 14.0, &crate::runtime::Roles::default()).inline(16.0, 0.25),
        )
        .unwrap();
    assert_eq!(
        gapped_layout.decorations.len(),
        2,
        "explicit 0.25px inline gap must not be bridged by underline merging"
    );

    // Explicitly undecorated span whose glyph advance is <= 0.5 px.
    let narrow_face = synthetic_face(400, 5, false, 20, None);
    let narrow_source = FontSource::fixed(narrow_face.clone(), narrow_face).unwrap();
    let mut narrow_service = TextService::with_test_source(&narrow_source).unwrap();
    let split = RichText::new()
        .span(TextSpan::new("b").underline(true))
        .span(TextSpan::new("a").underline(false))
        .span(TextSpan::new("b").underline(true));
    let split_layout = narrow_service
        .prepare_rich(
            &split,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert_eq!(
        split_layout.decorations.len(),
        2,
        "narrow explicitly undecorated span must break underline merging"
    );
}
