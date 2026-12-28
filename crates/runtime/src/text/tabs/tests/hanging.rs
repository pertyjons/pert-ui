//! White space that hangs at the end of a line.

use super::*;

/// One prepared case of the public-coordinate test: plain text in a
/// bundled style, or a span in the registered fixture font.
#[derive(Clone, Copy)]
enum Hanging {
    Plain(TextStyle),
    Fixture,
}

#[test]
fn hanging_tabs_shrink_the_extent_and_translate_right_to_left_public_coordinates() {
    let arabic = "\u{627}\u{628}\u{62c}\u{62f}\t\u{647}\u{648}\u{632}\u{62d}\t\u{637}\u{64a}";
    // (name, text, how, width, right-to-left, a tab hangs, the old tab
    // ink alone defined a canvas edge)
    type Case<'a> = (&'a str, &'a str, Hanging, Option<f32>, bool, bool, bool);
    let mono = Hanging::Plain(TextStyle::Monospace);
    let body = Hanging::Plain(TextStyle::Body);
    let cases: [Case<'_>; 8] = [
        (
            "LTR wrapped, hanging tab on a middle line",
            "aaaa\tbbbb\tcccc",
            mono,
            Some(38.0),
            false,
            true,
            true,
        ),
        (
            "LTR wrapped prose",
            "alpha beta\tgamma delta\tepsilon",
            body,
            Some(70.0),
            false,
            true,
            true,
        ),
        (
            "RTL wrapped, hanging tab on a middle line",
            arabic,
            mono,
            Some(38.0),
            true,
            true,
            true,
        ),
        (
            "RTL tab partly hanging past the text end",
            "\u{5d0}\u{5d1}\u{5d2}\u{5d3}\t",
            mono,
            Some(38.0),
            true,
            true,
            true,
        ),
        (
            "tab before an explicit newline, not overflowing",
            "ab\t\ncd",
            body,
            Some(220.0),
            false,
            false,
            false,
        ),
        (
            "unbounded LTR ending in a tab",
            "abc\t",
            body,
            None,
            false,
            false,
            false,
        ),
        (
            "unbounded RTL ending in a tab",
            "\u{5d0}\u{5d1}\u{5d2}\t",
            body,
            None,
            true,
            false,
            false,
        ),
        // Parley does not hang a tab that continues a ligature with text.
        (
            "fixture mixed atom ending a wrapped line",
            "A X\tB",
            Hanging::Fixture,
            Some(34.0),
            false,
            false,
            false,
        ),
    ];
    for scale in [1.0, 1.25] {
        let (mut fixed, mut reference) = services();
        let (font, reference_font) = (fixture(&mut fixed), fixture(&mut reference));
        let prepare = |service: &mut TextService, font: &FontId, case: &Case<'_>| {
            let (_, text, how, width, ..) = *case;
            match how {
                Hanging::Plain(style) => service.prepare(text, width, scale, style).unwrap(),
                Hanging::Fixture => rich(
                    service,
                    &RichText::new().span(TextSpan::new(text).font(font.clone())),
                    width,
                    scale,
                ),
            }
        };
        let (mut ltr_shrink, mut rtl_shift) = (false, false);
        let mut categories = std::collections::BTreeSet::new();
        let (mut differing, mut literal) = (0, false);
        for case in &cases {
            let (name, text, _, width, rtl, hangs, overhang) = *case;
            let actual = prepare(&mut fixed, &font, case);
            let expected = prepare(&mut reference, &reference_font, case);
            let context = format!("{name} at scale {scale}");
            assert_eq!(tab_hangs(&expected, text, rtl), hangs, "{context}");
            assert_eq!(
                assert_policy_canvas(&actual, &expected, text),
                overhang,
                "{context}"
            );
            if matches!(case.2, Hanging::Fixture) {
                assert_eq!(
                    drawn(&actual),
                    drawn(&expected),
                    "{context}: the atom keeps its ink"
                );
                assert!(drawn(&actual).contains(&FIXTURE_X_TAB), "{context}");
            }
            // Phase-line coverage is placed against the repaired origin:
            // in Parley coordinates it is the reference's, minus tab ink.
            let regions = tab_regions(&actual);
            for phase in [[0, 0], [1, 0], [2, 3], [3, 1]] {
                let a = coverage(&actual, &fixed.phase_parts(&actual, phase).unwrap());
                let e = coverage(&expected, &reference.phase_parts(&expected, phase).unwrap());
                assert!(
                    difference_outside(&regions, &a, &e) <= 1,
                    "{context}: phase {phase:?}"
                );
                assert!(!ink_inside(&regions, &a), "{context}: phase {phase:?}");
            }
            let (old, new) = (expected.origin, actual.origin);
            let shift = old[0] - new[0];
            let shrink = expected.size().width() - actual.size().width();
            if overhang && rtl {
                assert!(shift > 0.0, "{context}: {old:?} -> {new:?}");
                rtl_shift = true;
            } else {
                assert_eq!(shift, 0.0, "{context}");
            }
            if overhang && !rtl {
                assert!(shrink > 0.0, "{context}");
                ltr_shrink = true;
            }
            println!(
                "{context}: width {width:?}; size {:?} -> {:?}; origin {old:?} -> {new:?}; \
                     width delta {shrink}, x translation {}",
                [expected.size().width(), expected.size().height()],
                [actual.size().width(), actual.size().height()],
                -shift,
            );
            for (index, line) in actual.shaped.lines().enumerate() {
                let m = line.metrics();
                let bounds = |origin: [f32; 2]| {
                    [
                        m.offset / scale as f32 + origin[0],
                        m.block_min_coord / scale as f32 + origin[1],
                        m.advance / scale as f32,
                        (m.block_max_coord - m.block_min_coord) / scale as f32,
                    ]
                };
                println!(
                    "  line {index} {:?}: hanging advance {}, public line box {:?} -> {:?}",
                    line.text_range(),
                    m.hanging_advance / scale as f32,
                    bounds(old),
                    bounds(new),
                );
            }

            // Every caret and selection rectangle is the reference's,
            // moved from the old paint origin to the new one: none is
            // normalized away.
            let stops: Vec<usize> = (0..=text.len())
                .filter(|index| TextSelection::new(&actual, *index, *index).is_ok())
                .collect();
            for &from in &stops {
                let (a, e) = (
                    TextSelection::snapped(&actual, from, from),
                    TextSelection::snapped(&expected, from, from),
                );
                assert_eq!(a, e, "{context}");
                assert_near(
                    a.caret(&actual).unwrap(),
                    translated(e.caret(&expected).unwrap(), old, new),
                    &format!("{context}: caret at {from}"),
                );
                for &to in &stops {
                    let (a, e) = (
                        TextSelection::snapped(&actual, from, to),
                        TextSelection::snapped(&expected, from, to),
                    );
                    let (a, e) = (
                        a.rectangles(&actual).unwrap(),
                        e.rectangles(&expected).unwrap(),
                    );
                    assert_eq!(a.len(), e.len(), "{context}");
                    for (a, e) in a.into_iter().zip(e) {
                        assert_near(
                            a,
                            translated(e, old, new),
                            &format!("{context}: {from}..{to}"),
                        );
                    }
                }
                for movement in [
                    TextMovement::LineEnd,
                    TextMovement::LineStart,
                    TextMovement::Down,
                ] {
                    let collapse = crate::SelectionExtension::Collapse;
                    let (a, e) = (
                        TextSelection::snapped(&actual, from, from)
                            .moved(&actual, movement, collapse),
                        TextSelection::snapped(&expected, from, from)
                            .moved(&expected, movement, collapse),
                    );
                    assert_eq!(focus(a), focus(e), "{context}");
                    assert_near(
                        a.caret(&actual).unwrap(),
                        translated(e.caret(&expected).unwrap(), old, new),
                        &format!("{context}: {movement:?} from {from}"),
                    );
                }
            }
            // The literal values at each hanging line end.
            for (index, line) in actual.shaped.lines().enumerate() {
                if line.metrics().hanging_advance <= 0.0 {
                    continue;
                }
                let range = line.text_range();
                let end = |layout: &TextLayout| {
                    TextSelection::snapped(layout, range.start, range.start).moved(
                        layout,
                        TextMovement::LineEnd,
                        crate::SelectionExtension::Extend,
                    )
                };
                let (a, e) = (end(&actual), end(&expected));
                println!(
                    "  line {index} LineEnd {:?}: caret {:?} -> {:?}; selection {:?} -> {:?}",
                    focus(a),
                    e.caret(&expected).unwrap().values(),
                    a.caret(&actual).unwrap().values(),
                    e.rectangles(&expected)
                        .unwrap()
                        .iter()
                        .map(|r| r.values())
                        .collect::<Vec<_>>(),
                    a.rectangles(&actual)
                        .unwrap()
                        .iter()
                        .map(|r| r.values())
                        .collect::<Vec<_>>(),
                );
            }

            // Hit testing and word selection at fixed public points, in
            // four categories. Each layout's expectation comes from its
            // own clusters and its independently expected origin: the
            // repaired one from the policy canvas, the reference's from
            // the same calculation with its tab ink. At the identical
            // point the two may differ by the origin change; the
            // reference must agree with the repaired expectation at the
            // point moved by that change.
            let s = actual.scale;
            let (policy, _) = expected_canvas(&expected, text, false);
            let origin = [-policy[0] as f32 / s, -policy[1] as f32 / s];
            let (with_tab_ink, _) = expected_canvas(&expected, text, true);
            assert_eq!(
                canvas(&expected),
                with_tab_ink,
                "{context}: reference canvas"
            );
            let reference_origin = [-with_tab_ink[0] as f32 / s, -with_tab_ink[1] as f32 / s];
            let public =
                |x: f32, y: f32| crate::Point::new(x / s + origin[0], y / s + origin[1]).unwrap();
            let mut points: Vec<(String, usize, crate::Point)> = Vec::new();
            for (index, line) in actual.shaped.lines().enumerate() {
                let m = *line.metrics();
                let y = (m.block_min_coord + m.block_max_coord) / 2.0;
                let clusters: Vec<_> = line
                    .runs()
                    .flat_map(|run| run.visual_clusters().collect::<Vec<_>>())
                    .collect();
                // (a) Over a visible glyph, whose public x moved when the
                // origin did.
                if let Some(cluster) = clusters
                    .iter()
                    .find(|c| text.get(c.text_range()) != Some("\t") && c.advance() > 0.0)
                {
                    let x = cluster.visual_offset().unwrap() + cluster.advance() * 0.25;
                    points.push((
                        format!("a: glyph {:?} on line {index}", cluster.text_range()),
                        index,
                        public(x, y),
                    ));
                }
                // (b) Between the old and the new origin.
                if shift > 0.0 {
                    let p = crate::Point::new(origin[0] + shift / 2.0, y / s + origin[1]).unwrap();
                    assert!(p.x() >= new[0] && p.x() < old[0]);
                    points.push((format!("b: origin band on line {index}"), index, p));
                }
                // (c) Over the hanging region: negative public x in
                // right-to-left text, beyond the size in left-to-right.
                for cluster in &clusters {
                    let start = cluster.visual_offset().unwrap();
                    let hanging = if rtl {
                        start < 0.0
                    } else {
                        start + cluster.advance() > actual.shaped.width() + 0.01
                    };
                    if text.get(cluster.text_range()) == Some("\t") && hanging {
                        let x = start + cluster.advance() * if rtl { 0.25 } else { 0.75 };
                        let p = public(x, y);
                        if rtl {
                            assert!(p.x() < 0.0, "{context}: {p:?}");
                        } else {
                            assert!(p.x() > actual.size().width(), "{context}: {p:?}");
                        }
                        points.push((
                            format!("c: hanging tab {:?} on line {index}", cluster.text_range()),
                            index,
                            p,
                        ));
                    }
                }
                // (d) Outside points snap to the nearest caret.
                points.push((
                    format!("d: far left of line {index}"),
                    index,
                    public(-40.0 * s, y),
                ));
                points.push((
                    format!("d: far right of line {index}"),
                    index,
                    public(actual.size().width() * s + 40.0 * s, y),
                ));
            }
            // Above and below the text, 30% into a middle cluster of
            // the first and the last line, away from cluster boundaries.
            let lines = actual.shaped.len();
            for (name, index, y) in [
                ("d: above", 0, -20.0 * s),
                ("d: below", lines - 1, actual.shaped.height() + 20.0 * s),
            ] {
                let line = actual.shaped.get(index).unwrap();
                let clusters: Vec<_> = line
                    .runs()
                    .flat_map(|run| run.visual_clusters().collect::<Vec<_>>())
                    .collect();
                let cluster = &clusters[clusters.len() / 2];
                let x = cluster.visual_offset().unwrap() + cluster.advance() * 0.3;
                points.push((name.into(), index, public(x, y)));
            }
            let collapse = crate::SelectionExtension::Collapse;
            for (name, line, p) in &points {
                let x = (p.x() - origin[0]) * s;
                let (caret, word) = (
                    expected_hit(&actual, *line, x),
                    expected_word(&actual, text, *line, x),
                );
                let x = (p.x() - reference_origin[0]) * s;
                let (same_caret, same_word) = (
                    expected_hit(&expected, *line, x),
                    expected_word(&expected, text, *line, x),
                );
                // The reference at the identical point.
                let at = format!("{context}: {name}, reference at the same point {p:?}");
                let hit = TextSelection::default().at_point(&expected, *p, collapse);
                assert_eq!(focus(hit), same_caret, "{at}");
                assert_word(TextSelection::word_at_point(&expected, *p), same_word, &at);
                // The repaired layout.
                let at = format!("{context}: {name} at {p:?}");
                let hit = TextSelection::default().at_point(&actual, *p, collapse);
                assert_eq!(focus(hit), caret, "{at}");
                assert_word(TextSelection::word_at_point(&actual, *p), word, &at);
                // The reference at the point moved by the origin change.
                let moved =
                    crate::Point::new(p.x() - new[0] + old[0], p.y() - new[1] + old[1]).unwrap();
                let at = format!("{context}: {name}, reference at {moved:?}");
                let hit = TextSelection::default().at_point(&expected, moved, collapse);
                assert_eq!(focus(hit), caret, "{at}");
                assert_word(TextSelection::word_at_point(&expected, moved), word, &at);

                categories.insert(name[..1].to_owned());
                if (same_caret, same_word) != (caret, word) {
                    differing += 1;
                }
                // The literal values of the review's discriminating point,
                // at both scales.
                if case.0 == "RTL wrapped, hanging tab on a middle line"
                    && name.as_str() == "a: glyph 6..8 on line 0"
                {
                    use parley::Affinity::{Downstream, Upstream};
                    assert!((p.x() - 6.5).abs() < 1e-3 && p.y() == 10.0, "{p:?}");
                    assert_eq!(caret, (8, Upstream));
                    assert_eq!(same_caret, (8, Downstream));
                    assert_eq!(word, ((0, Downstream), (8, Upstream)));
                    assert_eq!(same_word, ((8, Upstream), (9, Upstream)));
                    literal = true;
                }
                println!(
                    "  hit {name} at {:?}: {caret:?}, word {word:?}; \
                         reference at the same point {same_caret:?}, word {same_word:?}; \
                         reference at {:?} agrees",
                    [p.x(), p.y()],
                    [moved.x(), moved.y()],
                );
            }
        }
        assert!(ltr_shrink && rtl_shift, "scale {scale} keeps both deltas");
        assert_eq!(
            categories,
            ["a", "b", "c", "d"].map(String::from).into(),
            "scale {scale} covers every point category"
        );
        assert!(
            differing > 0,
            "scale {scale}: the origin change moves some hits"
        );
        assert!(literal, "scale {scale}: the literal point was tested");
        println!(
            "scale {scale}: categories {categories:?}; {differing} points hit differently \
                 in the reference at the same point"
        );
    }
}

/// A space and a hidden tab of the same advance both have no coverage, so
/// their layouts agree: size, origin and every public caret and selection
/// rectangle, wrapped or not, left to right or right to left.
#[test]
fn hanging_spaces_and_tabs_of_equal_advance_share_public_geometry() {
    let texts = [
        "aaaa\tbbbb\tcccc",
        "\u{627}\u{628}\u{62c}\u{62f}\t\u{647}\u{648}\u{632}\u{62d}\t\u{637}\u{64a}",
        "\u{5d0}\u{5d1}\u{5d2}\u{5d3}\t",
        "\t\u{5d0}\u{5d1}",
        "aaaa\t",
        "\t\taaaa\t\t",
        "abc\t\ndef\t\t",
    ];
    let rects = |layout: &TextLayout, selection: TextSelection| {
        selection
            .rectangles(layout)
            .unwrap()
            .iter()
            .map(|r| r.values())
            .collect::<Vec<_>>()
    };
    for scale in [1.0, 1.25] {
        let (mut fixed, mut reference) = services();
        for text in texts {
            let twin = text.replace('\t', " ");
            for width in [None, Some(38.0), Some(12.0)] {
                let style = TextStyle::Monospace;
                let tab = fixed.prepare(text, width, scale, style).unwrap();
                let space = fixed.prepare(&twin, width, scale, style).unwrap();
                let context = format!("{text:?} at {width:?}, scale {scale}");
                // The bundled monospace font gives both one cell.
                assert_eq!(tab.shaped.width(), space.shaped.width(), "{context}");
                // Each canvas is the independent one: the space's has no
                // tabs, so it is its own reference.
                let (policy, vertical) = expected_canvas(&space, &twin, true);
                assert!(vertical);
                assert_eq!(canvas(&space), policy, "{context}: space canvas");
                let expected = reference.prepare(text, width, scale, style).unwrap();
                assert_policy_canvas(&tab, &expected, text);
                assert_eq!(tab.size(), space.size(), "{context}");
                assert_eq!(tab.origin, space.origin, "{context}");
                for index in 0..=text.len() {
                    let (a, b) = (
                        TextSelection::snapped(&tab, index, index),
                        TextSelection::snapped(&space, index, index),
                    );
                    assert_eq!(focus(a), focus(b), "{context} at {index}");
                    assert_eq!(
                        a.caret(&tab).unwrap(),
                        b.caret(&space).unwrap(),
                        "{context}: caret at {index}"
                    );
                    let collapse = crate::SelectionExtension::Collapse;
                    let end = (
                        a.moved(&tab, TextMovement::LineEnd, collapse),
                        b.moved(&space, TextMovement::LineEnd, collapse),
                    );
                    assert_eq!(end.0.caret(&tab).unwrap(), end.1.caret(&space).unwrap());
                }
                assert_eq!(
                    rects(&tab, TextSelection::snapped(&tab, 0, text.len())),
                    rects(&space, TextSelection::snapped(&space, 0, text.len())),
                    "{context}"
                );
                println!(
                    "{context}: tab and space size {:?}, origin {:?}",
                    [space.size().width(), space.size().height()],
                    space.origin
                );
            }
        }
    }
}
