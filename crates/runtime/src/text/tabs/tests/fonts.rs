//! Tabs in rich text and in registered fonts.

use super::*;

#[test]
fn rich_spans_gaps_and_icons_keep_reference_color_size_and_alignment() {
    let red = Color::from_srgb8(220, 20, 20, 255);
    let blue = Color::from_srgb8(20, 20, 220, 255);
    let big = Length::new(22.0).unwrap();
    let small = Length::new(10.0).unwrap();
    let hebrew = "\u{5d0}\u{5d1}\u{5d2}";
    let contents = [
        RichText::new()
            .text("Name\t")
            .span(TextSpan::new("\tValue").color(red).size(big))
            .gap()
            .text("\tafter\t")
            .icon(Icon::Save)
            .text("\tend"),
        // The hidden tab is the only text an icon can align with.
        RichText::new().text("\t").icon(Icon::Save),
        RichText::new().icon(Icon::Add).text("\tX\tY"),
        RichText::new()
            .text("abc\t")
            .icon(Icon::Save)
            .text(format!("\t{hebrew}")),
        RichText::new()
            .text(format!("{hebrew}\t"))
            .icon(Icon::Close)
            .text("\tabc"),
        RichText::new()
            .span(TextSpan::new("a\t").size(big).color(blue))
            .span(TextSpan::new("\tb").size(small).color(red))
            .gap()
            .span(TextSpan::new("\t").color(red))
            .text("c"),
    ];
    for scale in [1.0, 1.25, 2.0] {
        let (mut fixed, mut reference) = services();
        for (index, content) in contents.iter().enumerate() {
            let text = shaped_text(&mut fixed, content);
            for width in [None, Some(70.0)] {
                let actual = rich(&mut fixed, content, width, scale);
                let expected = rich(&mut reference, content, width, scale);
                assert_matches_reference(&actual, &expected, &text);
                let alignments = |layout: &TextLayout| {
                    layout
                        .signature
                        .runs
                        .iter()
                        .filter_map(|run| run.alignment.map(|a| (run.brush, a)))
                        .collect::<Vec<_>>()
                };
                // All but the last content have an icon.
                assert_eq!(
                    alignments(&expected).is_empty(),
                    index == contents.len() - 1
                );
                assert_eq!(alignments(&actual), alignments(&expected), "{text:?}");
                let regions = tab_regions(&actual);
                let a = coverage(&actual, &actual.parts);
                let e = coverage(&expected, &expected.parts);
                assert!(
                    difference_outside(&regions, &a, &e) <= 1,
                    "{text:?} {scale}"
                );
                assert!(!ink_inside(&regions, &a), "{text:?} {scale}");
                assert_eq!(*actual.colors, *expected.colors);
            }
        }
    }
}

#[test]
fn a_registered_font_ligating_a_tab_keeps_that_glyph_and_hides_pure_tab_atoms() {
    let (mut fixed, mut reference) = services();
    let font = fixture(&mut fixed);
    let reference_font = fixture(&mut reference);
    // (text, its real shaped glyphs, tabs in mixed atoms, glyphs drawn)
    type Case<'a> = (&'a str, &'a [u32], &'a [usize], &'a [u32]);
    let cases: [Case<'_>; 7] = [
        ("\t", &[FIXTURE_TAB], &[], &[]),
        ("\tX", &[FIXTURE_TAB_X], &[0], &[FIXTURE_TAB_X]),
        ("X\t", &[FIXTURE_X_TAB], &[1], &[FIXTURE_X_TAB]),
        ("\t\t", &[FIXTURE_TAB_TAB], &[], &[]),
        (
            "\t\t\tX",
            &[FIXTURE_TAB_TAB, FIXTURE_TAB_X],
            &[2],
            &[FIXTURE_TAB_X],
        ),
        (
            "A\tB",
            &[FIXTURE_A, FIXTURE_TAB, FIXTURE_B],
            &[],
            &[FIXTURE_A, FIXTURE_B],
        ),
        (
            "A\tB X\t\t\tX \t\tA\t",
            &[
                FIXTURE_A,
                FIXTURE_TAB,
                FIXTURE_B,
                FIXTURE_SPACE,
                FIXTURE_X_TAB,
                FIXTURE_TAB_TAB,
                FIXTURE_X,
                FIXTURE_SPACE,
                FIXTURE_TAB_TAB,
                FIXTURE_A,
                FIXTURE_TAB,
            ],
            &[5],
            &[
                FIXTURE_A,
                FIXTURE_B,
                FIXTURE_SPACE,
                FIXTURE_X_TAB,
                FIXTURE_X,
                FIXTURE_SPACE,
                FIXTURE_A,
            ],
        ),
    ];
    for (text, shaped, mixed, shown) in cases {
        let content = RichText::new().span(TextSpan::new(text).font(font.clone()));
        let reference_content =
            RichText::new().span(TextSpan::new(text).font(reference_font.clone()));
        let expected = rich(&mut reference, &reference_content, None, 1.0);
        // Real GSUB shaping of the fixture, not an assumed ligature.
        let ids: Vec<u32> = glyphs(&expected).iter().map(|g| g.0).collect();
        assert_eq!(ids, shaped, "{text:?}");
        assert_eq!(mixed_tabs(&expected.shaped, text), mixed, "{text:?}");
        let (shapings, builds) = (fixed.probe.shapings.get(), fixed.probe.parley_builds.get());
        let actual = rich(&mut fixed, &content, None, 1.0);
        assert_eq!(fixed.probe.shapings.get() - shapings, 1);
        let fallback = usize::from(!mixed.is_empty());
        assert_eq!(
            fixed.probe.parley_builds.get() - builds,
            1 + fallback,
            "{text:?}"
        );
        assert_eq!(drawn(&actual), shown, "{text:?}");
        assert_eq!(actual.ink.is_none(), shown.is_empty(), "{text:?}");
        assert_final_purity(&actual, text);
        assert_eq!(actual.size(), expected.size());
        for index in 0..=text.len() {
            assert_eq!(
                TextSelection::snapped(&actual, index, index).caret(&actual),
                TextSelection::snapped(&expected, index, index).caret(&expected)
            );
        }
        // A cache hit reaches neither build.
        let builds = fixed.probe.parley_builds.get();
        let again = rich(&mut fixed, &content, None, 1.0);
        assert!(Arc::ptr_eq(&again.parts, &actual.parts));
        assert_eq!(fixed.probe.parley_builds.get(), builds);
    }

    // A mixed atom across a color boundary keeps the color of its first
    // character, exactly as before, and every other pixel.
    let red = Color::from_srgb8(220, 20, 20, 255);
    let blue = Color::from_srgb8(20, 20, 220, 255);
    let colored = |font: &FontId| {
        RichText::new()
            .span(TextSpan::new("A\t").font(font.clone()).color(red))
            .span(TextSpan::new("X B").font(font.clone()).color(blue))
    };
    let expected = rich(&mut reference, &colored(&reference_font), None, 1.0);
    let actual = rich(&mut fixed, &colored(&font), None, 1.0);
    assert_eq!(
        drawn(&expected),
        [FIXTURE_A, FIXTURE_TAB_X, FIXTURE_SPACE, FIXTURE_B]
    );
    assert_eq!(drawn(&actual), drawn(&expected));
    let parts = |layout: &TextLayout| {
        layout
            .parts
            .iter()
            .map(|part| (part.brush, part.offset_px, part.image.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(parts(&actual), parts(&expected));
    let red_index = actual
        .colors
        .iter()
        .position(|c| *c == TextColor::Literal(red))
        .unwrap();
    let mixed_run = actual
        .signature
        .runs
        .iter()
        .find(|run| run.glyphs.iter().any(|glyph| glyph.0 == FIXTURE_TAB_X));
    assert_eq!(mixed_run.unwrap().brush, red_index);
}

/// Which font a tab of the mixed-font test is shaped in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TabFont {
    Body,
    Monospace,
    Fixture,
}

/// Body, Monospace and the registered fixture in one rich layout, with
/// tabs at every kind of font boundary, an icon whose nearest text is a
/// hidden tab, wrapping and phase rendering.
fn mixed_fonts(font: &FontId) -> RichText {
    let mono = crate::FontRole::Monospace;
    RichText::new()
        .text("ab\t")
        .span(TextSpan::new("\tcd").font_role(mono))
        .text(" e")
        .span(
            TextSpan::new("\t")
                .font(font.clone())
                .size(Length::new(26.0).unwrap()),
        )
        .icon(Icon::Save)
        .span(TextSpan::new("h").size(Length::new(10.0).unwrap()))
        .text(" i\t")
        .span(TextSpan::new("\tAB").font(font.clone()))
        .text(" z")
        .span(TextSpan::new("\t\t").font(font.clone()))
        .text(" ")
        .span(TextSpan::new("A X\tB").font(font.clone()))
        .text(" end")
        .span(TextSpan::new("\t").font_role(mono))
        .text("next")
}

#[test]
fn mixed_fonts_keep_each_tab_s_font_size_and_advance_and_icons_use_hidden_tab_metrics() {
    // (tab byte, where it is, its font, its logical size)
    type Tab = (usize, &'static str, TabFont, f32);
    let tabs: [Tab; 9] = [
        (2, "last byte of a Body span", TabFont::Body, 14.0),
        (
            3,
            "first byte of a Monospace span, after a Body tab",
            TabFont::Monospace,
            14.0,
        ),
        (
            8,
            "a fixture span's only content, the icon's nearest text",
            TabFont::Fixture,
            26.0,
        ),
        (
            15,
            "last byte of a Body span, before a fixture tab",
            TabFont::Body,
            14.0,
        ),
        (16, "first byte of a fixture span", TabFont::Fixture, 14.0),
        (
            21,
            "fixture tab-tab ligature beside Body",
            TabFont::Fixture,
            14.0,
        ),
        (
            22,
            "fixture tab-tab ligature continuation",
            TabFont::Fixture,
            14.0,
        ),
        (27, "fixture X+tab mixed atom", TabFont::Fixture, 14.0),
        (
            33,
            "a Monospace span's only content after Body",
            TabFont::Monospace,
            14.0,
        ),
    ];
    let mixed = 27;
    for scale in [1.0, 1.25] {
        let (mut fixed, mut reference) = services();
        let (font, reference_font) = (fixture(&mut fixed), fixture(&mut reference));
        let text = shaped_text(&mut fixed, &mixed_fonts(&font));
        let bytes: Vec<usize> = text.match_indices('\t').map(|(index, _)| index).collect();
        assert_eq!(bytes, tabs.map(|tab| tab.0));
        // The font data each service shapes Body, Monospace and the
        // fixture with; a registered font has an identity per service.
        let fonts = |service: &mut TextService, font: &FontId| {
            let first = |layout: &TextLayout| {
                let run = layout.shaped.lines().next().unwrap().runs().next().unwrap();
                (run.font().data.id(), run.font().index)
            };
            let body = first(&service.prepare("x", None, scale, TextStyle::Body).unwrap());
            let mono = first(
                &service
                    .prepare("x", None, scale, TextStyle::Monospace)
                    .unwrap(),
            );
            let registered = first(&rich(
                service,
                &RichText::new().span(TextSpan::new("A").font(font.clone())),
                None,
                scale,
            ));
            move |kind: TabFont| match kind {
                TabFont::Body => body,
                TabFont::Monospace => mono,
                TabFont::Fixture => registered,
            }
        };
        let (fixed_fonts, reference_fonts) = (
            fonts(&mut fixed, &font),
            fonts(&mut reference, &reference_font),
        );
        let (mut wrapped_atom, mut boundary_hang, mut icon_on_tab) = (false, false, false);
        for width in [None, Some(64.0), Some(120.0)] {
            let actual = rich(&mut fixed, &mixed_fonts(&font), width, scale);
            let expected = rich(&mut reference, &mixed_fonts(&reference_font), width, scale);
            let context = format!("scale {scale} width {width:?}");
            // Each tab's own font, size, coordinates and advance first, so
            // an override touching them fails here.
            for (byte, place, kind, size) in tabs {
                let facts = |layout: &TextLayout| {
                    let cluster = parley::Cluster::from_byte_index(&layout.shaped, byte).unwrap();
                    let run = cluster.run();
                    (
                        (run.font().data.id(), run.font().index),
                        run.font_size(),
                        run.normalized_coords()
                            .iter()
                            .map(|c| c.to_bits())
                            .collect::<Vec<_>>(),
                        cluster.advance(),
                        cluster.path().line_index(),
                        cluster.visual_offset().unwrap(),
                        cluster.style().brush,
                    )
                };
                let (a, e) = (facts(&actual), facts(&expected));
                assert_eq!(a.0, fixed_fonts(kind), "{context}: {place}");
                assert_eq!(e.0, reference_fonts(kind), "{context}: {place}");
                assert_eq!(a.1, size * scale as f32, "{context}: {place}");
                assert_eq!(
                    (a.1, &a.2, a.3, a.4),
                    (e.1, &e.2, e.3, e.4),
                    "{context}: {place}"
                );
                assert!((a.5 - e.5).abs() < 0.01, "{context}: {place}");
                assert_eq!(
                    a.6 == TextBrush::HiddenTab,
                    byte != mixed,
                    "{context}: {place}"
                );
                println!(
                    "{context}: tab {byte} ({place}): {kind:?} font {:?}, size {}, coordinates {:?}, \
                         advance {}, line {}, x {}, brush {:?}",
                    a.0, a.1, a.2, a.3, a.4, a.5, a.6
                );
            }
            assert_matches_reference(&actual, &expected, &text);
            assert!(drawn(&actual).contains(&FIXTURE_X_TAB), "{context}");
            assert!(!drawn(&actual).contains(&FIXTURE_TAB_TAB), "{context}");
            // Wrapping places the mixed atom at a line end and hangs tabs
            // at font boundaries.
            for line in actual.shaped.lines() {
                if line.text_range().end == mixed + 1
                    && line.break_reason() == parley::BreakReason::Regular
                {
                    wrapped_atom = true;
                }
            }
            for byte in [8, 16, 33] {
                let cluster = parley::Cluster::from_byte_index(&actual.shaped, byte).unwrap();
                let x = cluster.visual_offset().unwrap();
                if width.is_some() && x + cluster.advance() > actual.shaped.width() + 0.01 {
                    boundary_hang = true;
                }
            }

            // The icon aligns with its nearest text run. Where that is the
            // hidden size-26 tab rather than the size-10 text after the
            // icon, the two centers differ by at least a physical pixel,
            // so skipping hidden runs would move the icon.
            let icon = actual
                .signature
                .runs
                .iter()
                .find(|run| run.alignment.is_some())
                .unwrap();
            let reference_icon = expected
                .signature
                .runs
                .iter()
                .find(|run| run.alignment.is_some())
                .unwrap();
            assert_eq!(icon.alignment, reference_icon.alignment, "{context}");
            for line in actual.shaped.lines() {
                let runs: Vec<_> = line
                    .items()
                    .filter_map(|item| match item {
                        parley::PositionedLayoutItem::GlyphRun(run) => Some(run),
                        parley::PositionedLayoutItem::InlineBox(_) => None,
                    })
                    .collect();
                let Some(at) = runs
                    .iter()
                    .position(|run| run.style().brush == TextBrush::Color(icon.brush))
                else {
                    continue;
                };
                let center = |run: &parley::GlyphRun<'_, TextBrush>| {
                    let metrics = run.run().font_metrics();
                    let cap = metrics
                        .cap_height
                        .filter(|h| h.is_finite() && *h > 0.0)
                        .unwrap_or(run.run().font_size() * 0.7);
                    run.baseline() - cap * 0.5
                };
                let target = f32::from_bits(icon.alignment.unwrap()[0]);
                let text_runs = |hidden: bool| {
                    runs.iter()
                        .enumerate()
                        .filter(|(index, run)| {
                            *index != at && (hidden || run.style().brush != TextBrush::HiddenTab)
                        })
                        .min_by_key(|(index, _)| index.abs_diff(at))
                        .map(|(_, run)| run)
                };
                let nearest = text_runs(true).unwrap();
                if nearest.style().brush == TextBrush::HiddenTab {
                    icon_on_tab = true;
                    assert_eq!(target, center(nearest), "{context}");
                    let visible = center(text_runs(false).unwrap());
                    assert!(
                        (target - visible).abs() >= 1.0,
                        "{context}: {target} vs {visible}"
                    );
                    println!(
                        "{context}: icon aligns to the hidden tab's center {target}; \
                             the nearest visible run's is {visible}"
                    );
                }
            }
            // The icon's own coverage is the reference's, pixel for pixel.
            let a = coverage(&actual, &actual.parts);
            let e = coverage(&expected, &expected.parts);
            assert_eq!(
                a.get(&icon.brush),
                e.get(&reference_icon.brush),
                "{context}"
            );
        }
        assert!(
            wrapped_atom && boundary_hang && icon_on_tab,
            "scale {scale}"
        );

        // Phase-line rendering of the wrapped layout, in both orders
        // against a twin whose tabs are a missing character instead.
        let twin = RichText::from(text.replace('\t', "\u{E000}"));
        let expected = rich(
            &mut reference,
            &mixed_fonts(&reference_font),
            Some(64.0),
            scale,
        );
        let phases = [[1, 0], [2, 3], [3, 1], [0, 2]];
        let mut orders = Vec::new();
        for tab_first in [true, false] {
            let (mut service, _) = services();
            let font = fixture(&mut service);
            let actual = rich(&mut service, &mixed_fonts(&font), Some(64.0), scale);
            let twin = rich(&mut service, &twin, Some(64.0), scale);
            let regions = tab_regions(&actual);
            let mut seen = Vec::new();
            for phase in phases {
                let mut render = |layout: &TextLayout| {
                    coverage(layout, &service.phase_parts(layout, phase).unwrap())
                };
                let (a, _) = if tab_first {
                    let a = render(&actual);
                    (a, render(&twin))
                } else {
                    let t = render(&twin);
                    (render(&actual), t)
                };
                let e = coverage(&expected, &reference.phase_parts(&expected, phase).unwrap());
                assert!(difference_outside(&regions, &a, &e) <= 1, "phase {phase:?}");
                assert!(!ink_inside(&regions, &a), "phase {phase:?}");
                seen.push(a);
            }
            orders.push(seen);
        }
        assert_eq!(
            orders[0], orders[1],
            "phase coverage does not depend on cache order"
        );
    }
}

#[test]
fn a_tab_and_a_missing_character_never_share_phase_coverage() {
    let text_style = TextStyle::Body;
    let (_, mut reference) = services();
    let tab = reference.prepare("A\tB", None, 1.0, text_style).unwrap();
    let private = reference
        .prepare("A\u{E000}B", None, 1.0, text_style)
        .unwrap();
    // Before the fix both shape to the same glyph tuples and canvas.
    assert_eq!(tab.signature, private.signature);
    for tab_first in [true, false] {
        let (mut service, _) = services();
        let tab = service.prepare("A\tB", None, 1.0, text_style).unwrap();
        let private = service
            .prepare("A\u{E000}B", None, 1.0, text_style)
            .unwrap();
        assert_ne!(tab.signature, private.signature);
        for _ in 0..2 {
            for phase in [[0, 0], [1, 2], [3, 1]] {
                let order = if tab_first {
                    [&tab, &private]
                } else {
                    [&private, &tab]
                };
                let parts: Vec<_> = order
                    .iter()
                    .map(|layout| service.phase_parts(layout, phase).unwrap())
                    .collect();
                let (tab_parts, private_parts) = if tab_first {
                    (&parts[0], &parts[1])
                } else {
                    (&parts[1], &parts[0])
                };
                let regions = tab_regions(&tab);
                assert!(!ink_inside(&regions, &coverage(&tab, tab_parts)));
                assert!(ink_inside(&regions, &coverage(&private, private_parts)));
            }
        }
    }
}

#[test]
fn other_unsupported_characters_keep_their_fallback_ink() {
    let (mut fixed, mut reference) = services();
    for text in ["a\u{0B}b", "a\u{E000}b", "a\u{0378}b", "\u{0B}"] {
        for style in [TextStyle::Body, TextStyle::Monospace] {
            let actual = fixed.prepare(text, None, 1.0, style).unwrap();
            let expected = reference.prepare(text, None, 1.0, style).unwrap();
            assert!(actual.ink.is_some(), "{text:?}");
            assert_eq!(positioned(&actual), positioned(&expected), "{text:?}");
            assert_eq!(
                coverage(&actual, &actual.parts),
                coverage(&expected, &expected.parts)
            );
            assert_eq!(drawn(&actual).len(), glyphs(&actual).len());
        }
    }
}

#[test]
fn cached_measured_and_ellipsized_tabs_stay_hidden() {
    let (mut fixed, mut reference) = services();
    let reads = crate::runtime::Roles::default();
    let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
    // The plain cache answers before resolution: no marker in its key.
    let first = fixed.prepare_plain("A\tB", request).unwrap();
    let (resolutions, shapings, builds) = (
        fixed.probe.resolutions.get(),
        fixed.probe.shapings.get(),
        fixed.probe.parley_builds.get(),
    );
    let again = fixed.prepare_plain("A\tB", request).unwrap();
    assert!(Arc::ptr_eq(&first.parts, &again.parts));
    assert_eq!(fixed.probe.resolutions.get(), resolutions);
    assert_eq!(fixed.probe.shapings.get(), shapings);
    assert_eq!(fixed.probe.parley_builds.get(), builds);
    assert_eq!(
        fixed.cache.newest().unwrap().key.resolved.spans[0].brush,
        0,
        "resolved spans keep ordinary color indices"
    );

    // fit_whole measures once and reuses that tagged shaping.
    let fit = |service: &mut TextService, text: &str, width: f32| {
        service
            .fit_plain(text, request, width, TextOverflow::Ellipsis)
            .unwrap()
    };
    let text = "Name\tValue";
    let (shapings, builds) = (fixed.probe.shapings.get(), fixed.probe.parley_builds.get());
    let whole = fit(&mut fixed, text, 400.0);
    assert!(!whole.is_truncated());
    assert_eq!(fixed.probe.shapings.get() - shapings, 1);
    assert_eq!(fixed.probe.parley_builds.get() - builds, 1);
    let expected = fit(&mut reference, text, 400.0);
    assert_matches_reference(whole.layout(), expected.layout(), text);
    let regions = tab_regions(whole.layout());
    assert!(!ink_inside(
        &regions,
        &coverage(whole.layout(), &whole.layout().parts)
    ));

    // Fitting compares prepared sizes. A candidate never ends at a tab
    // before the ellipsis, which drops whitespace there; the comparison
    // that meets a trailing tab is the whole text ending in one, at
    // exactly its width, which does not hang. Both choose alike.
    let long = "Name\tValue that is far too long for its column";
    let width = reference
        .prepare("Name\t\u{2026}", None, 1.0, TextStyle::Body)
        .unwrap()
        .size()
        .width();
    let whole = reference
        .prepare("Name\t", None, 1.0, TextStyle::Body)
        .unwrap();
    for (text, width, shown) in [
        (long, width, Some("Name\u{2026}")),
        ("Name\t", whole.size().width(), None),
    ] {
        let actual = fixed
            .fit_plain(text, request, width, TextOverflow::Ellipsis)
            .unwrap();
        let expected = reference
            .fit_plain(text, request, width, TextOverflow::Ellipsis)
            .unwrap();
        assert_eq!(expected.shown(), shown, "{text:?}");
        assert_eq!(actual.shown(), expected.shown(), "{text:?}");
        let fitted = shown.unwrap_or(text);
        assert_matches_reference(actual.layout(), expected.layout(), fitted);
        assert_eq!(actual.layout().size(), expected.layout().size());
        println!(
            "fit {text:?} at width {width}: shown {:?} with size {:?}; reference {:?} with {:?}",
            actual.shown(),
            actual.layout().size(),
            expected.shown(),
            expected.layout().size()
        );
    }

    // An ellipsis candidate keeping a tab, measured by the same boundary.
    let long = "Name\tValue that is far too long for its column";
    for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
        let actual = fixed.fit_plain(long, request, 110.0, overflow).unwrap();
        let expected = reference.fit_plain(long, request, 110.0, overflow).unwrap();
        let shown = actual.shown().unwrap();
        assert!(shown.contains('\t'), "{shown:?}");
        assert_eq!(actual.shown(), expected.shown());
        assert_matches_reference(actual.layout(), expected.layout(), shown);
        let layout = actual.layout();
        let regions = tab_regions(layout);
        assert!(!ink_inside(&regions, &coverage(layout, &layout.parts)));
        assert!(!ink_inside(
            &regions,
            &coverage(layout, &fixed.phase_parts(layout, [2, 1]).unwrap())
        ));
        assert!(ink_inside(
            &regions,
            &coverage(expected.layout(), &expected.layout().parts)
        ));
    }
}

#[test]
fn the_worst_admitted_alternating_tabs_stay_within_the_style_bound() {
    use std::time::Instant;
    let limit = crate::TextEditError::MAX_TEXT_BYTES;
    let plain = "a\t".repeat(limit / 2);
    assert_eq!(plain.len(), limit);
    let segment = "a\t".repeat(limit / RichText::MAX_SEGMENTS / 2);
    let red = Color::from_srgb8(220, 20, 20, 255);
    let blue = Color::from_srgb8(20, 20, 220, 255);
    let spans = (0..RichText::MAX_SEGMENTS).fold(RichText::new(), |content, index| {
        content.span(TextSpan::new(segment.clone()).color(if index % 2 == 0 { red } else { blue }))
    });
    assert_eq!(spans.plain_text().len(), limit);
    for (name, content) in [("plain", RichText::from(plain.as_str())), ("spans", spans)] {
        let (mut fixed, mut reference) = services();
        let start = Instant::now();
        let expected = rich(&mut reference, &content, Some(2000.0), 1.0);
        let reference_time = start.elapsed();
        let start = Instant::now();
        let actual = rich(&mut fixed, &content, Some(2000.0), 1.0);
        let time = start.elapsed();
        let styles = actual.shaped.styles().len();
        assert!(styles <= MAX_STYLES, "{styles}");
        assert_eq!(fixed.probe.parley_builds.get(), 1);
        assert!(actual.size().width() <= expected.size().width());
        assert_eq!(actual.shaped.width(), expected.shaped.width());
        assert_eq!(actual.shaped.height(), expected.shaped.height());
        assert_eq!(drawn(&actual).len(), limit / 2);
        println!(
            "worst admitted {name}: {} bytes, {styles} styles (bound {MAX_STYLES}), \
                 {} reference styles; prepare {time:?}, pre-fix reference {reference_time:?} \
                 (one observation, not a bound)",
            content.plain_text().len(),
            expected.shaped.styles().len(),
        );
    }
}
