//! Lines cut to a width or to the byte limit.

use super::*;

fn fit(
    service: &mut TextService,
    text: &str,
    width: f32,
    scale: f64,
    overflow: TextOverflow,
) -> FittedText {
    let reads = crate::runtime::Roles::default();
    service
        .fit_plain(
            text,
            TextRequest::new(TextStyle::Body, 14.0, &reads).scale(scale),
            width,
            overflow,
        )
        .unwrap()
}

/// The grapheme cluster boundaries of `text`, including its end.
fn cluster_bounds(text: &str) -> Vec<usize> {
    unicode_segmentation::UnicodeSegmentation::grapheme_indices(text, true)
        .map(|(index, _)| index)
        .chain([text.len()])
        .collect()
}

#[test]
fn a_line_beyond_the_byte_limit_is_cut_on_its_own_cluster_boundaries() {
    let limit = crate::TextEditError::MAX_TEXT_BYTES;
    let budget = limit - fit::ELLIPSIS.len();
    // Exactly the limit is not cut; one byte more is.
    assert!(fit::bounded(&"a".repeat(limit), TextOverflow::Ellipsis).is_none());
    let (cut, bounds) = fit::bounded(&"a".repeat(limit + 1), TextOverflow::Ellipsis).unwrap();
    assert_eq!(cut.len(), budget);
    assert_eq!(bounds, cluster_bounds(&cut));
    // A line break ends the line before the limit applies.
    let broken = format!("short\n{}", "a".repeat(2 * limit));
    assert!(fit::bounded(&broken, TextOverflow::Ellipsis).is_none());
    // One cluster longer than the budget leaves nothing.
    let huge = format!("e{}", "\u{301}".repeat(limit));
    let (cut, bounds) = fit::bounded(&huge, TextOverflow::Ellipsis).unwrap();
    assert_eq!((cut.as_str(), bounds.as_slice()), ("", &[0][..]));
    assert_eq!(
        fit::candidate(&cut, &bounds, 0, TextOverflow::Ellipsis),
        fit::ELLIPSIS
    );
    // Regional-indicator flags and combining marks across both shares,
    // after an odd and an even number of leading indicators.
    for lead in ["", "\u{1F1F8}"] {
        let flags = "\u{1F1F8}\u{1F1EA}".repeat(limit / 8 + 1);
        let marks = "e\u{301}\u{302}".repeat(limit / 5 + 1);
        let text = format!("{lead}{flags} {marks}x{flags}");
        let whole = cluster_bounds(&text);
        for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
            let (cut, bounds) = fit::bounded(&text, overflow).unwrap();
            assert!(cut.len() <= budget, "{overflow:?}");
            assert_eq!(*bounds.last().unwrap(), cut.len());
            let count = bounds.len() - 1;
            let shown = fit::candidate(&cut, &bounds, count, overflow);
            assert!(shown.len() <= limit);
            let (head, tail) = shown.split_once(fit::ELLIPSIS).unwrap();
            assert!(text.starts_with(head) && text.ends_with(tail));
            assert!(whole.contains(&head.len()), "{overflow:?} head");
            assert!(
                whole.contains(&(text.len() - tail.len())),
                "{overflow:?} tail"
            );
            if overflow == TextOverflow::MiddleEllipsis {
                // As many clusters from each end, and the ellipsis at the join.
                let join = bounds.iter().position(|b| *b == head.len()).unwrap();
                assert_eq!(join, count - join);
                assert!(!tail.is_empty());
            } else {
                assert!(tail.is_empty());
            }
        }
    }
}

#[test]
fn the_cut_keeps_whole_source_clusters_at_each_share_boundary() {
    let limit = crate::TextEditError::MAX_TEXT_BYTES;
    let budget = limit - fit::ELLIPSIS.len();
    let filler = "x".repeat(limit);
    // A combining sequence across the end of the head's share is left out.
    let text = format!("{}e\u{301}\u{302}{filler}", "a".repeat(budget - 2));
    let (cut, _) = fit::bounded(&text, TextOverflow::Ellipsis).unwrap();
    assert_eq!(cut, "a".repeat(budget - 2));
    // Middle: the head's share is budget - budget / 2 bytes, the tail's
    // budget / 2. Whitespace beside the join is trimmed by the cluster
    // boundaries; the kept counts are equal.
    let (head, tail) = (budget - budget / 2, budget / 2);
    let text = format!("{} {filler} {}", "h".repeat(head - 1), "t".repeat(tail - 1));
    let (cut, bounds) = fit::bounded(&text, TextOverflow::MiddleEllipsis).unwrap();
    let count = bounds.len() - 1;
    assert_eq!(count % 2, 0);
    let shown = fit::candidate(&cut, &bounds, count, TextOverflow::MiddleEllipsis);
    let (start, end) = shown.split_once(fit::ELLIPSIS).unwrap();
    assert!(
        !start.ends_with(' ') && !end.starts_with(' '),
        "{:?}",
        &shown[..8]
    );
    assert!(start.chars().all(|c| c == 'h') && end.chars().all(|c| c == 't'));
    // Fewer kept clusters come from both ends, on source boundaries.
    for kept in [1, 2, 7, count / 3] {
        let shown = fit::candidate(&cut, &bounds, kept, TextOverflow::MiddleEllipsis);
        let (start, end) = shown.split_once(fit::ELLIPSIS).unwrap();
        assert!(text.starts_with(start) && text.ends_with(end), "{kept}");
    }
    // A tail run of regional indicators of either parity: pairs from the
    // run's start, so an odd run ends in a single indicator.
    for run in [3, 4, 2001, 2002] {
        let text = format!("{filler}x{}", "\u{1F1F8}".repeat(run));
        let whole = cluster_bounds(&text);
        let (cut, bounds) = fit::bounded(&text, TextOverflow::MiddleEllipsis).unwrap();
        let count = bounds.len() - 1;
        for kept in [count, count - 1, 2] {
            let shown = fit::candidate(&cut, &bounds, kept, TextOverflow::MiddleEllipsis);
            let (_, end) = shown.split_once(fit::ELLIPSIS).unwrap();
            assert!(text.ends_with(end));
            assert!(
                whole.contains(&(text.len() - end.len())),
                "run {run}, kept {kept}"
            );
        }
    }
    // One cluster longer than the budget on both sides leaves "…" alone.
    let huge = format!("e{}", "\u{301}".repeat(limit));
    let (cut, bounds) = fit::bounded(&huge, TextOverflow::MiddleEllipsis).unwrap();
    assert_eq!(
        fit::candidate(&cut, &bounds, 0, TextOverflow::MiddleEllipsis),
        fit::ELLIPSIS
    );
}

#[test]
fn a_line_at_the_limit_is_truncated_within_it() {
    // Not cut by the bound, but no candidate with its ellipsis may pass
    // the byte limit either: zero-width clusters fit any width.
    let mut service = TextService::new().unwrap();
    let limit = crate::TextEditError::MAX_TEXT_BYTES;
    for text in [
        format!("{}a\n", "\u{200B}".repeat(limit / 3)),
        format!("{}a", "\u{200B}".repeat(limit / 3)),
        format!("{}\n", "\u{200B}".repeat(limit / 3 - 1)),
    ] {
        for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
            let fitted = fit(&mut service, &text, 120.0, 1.0, overflow);
            if let Some(shown) = fitted.shown() {
                assert!(shown.len() <= limit, "{overflow:?}");
            }
        }
    }
}

#[test]
fn a_cut_line_is_fitted_with_its_ellipsis_and_never_shaped_whole() {
    let mut service = TextService::new().unwrap();
    let limit = crate::TextEditError::MAX_TEXT_BYTES;
    // A long log line, and zero-width clusters whose whole cut would fit
    // the width: the ellipsis shows either way.
    let words = "word ".repeat(200_000);
    let invisible = "\u{200B}".repeat(20_000);
    for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
        for text in [&words, &invisible] {
            let fitted = fit(&mut service, text, 120.0, 1.0, overflow);
            let shown = fitted.shown().expect("cut text is truncated");
            assert!(shown.contains(fit::ELLIPSIS));
            assert!(shown.len() <= limit);
        }
    }
    assert!(service.probe.longest_shaped.get() <= limit);
    // A cut and an ordinary text of the same bytes keep separate entries,
    // warm or cold: the ordinary one fits whole at the same width.
    let (cut, _) = fit::bounded(&invisible, TextOverflow::Ellipsis).unwrap();
    for _ in 0..2 {
        let ordinary = fit(&mut service, &cut, 120.0, 1.0, TextOverflow::Ellipsis);
        assert_eq!(ordinary.shown(), None);
        let again = fit(&mut service, &invisible, 120.0, 1.0, TextOverflow::Ellipsis);
        assert!(again.shown().is_some());
    }
}

#[test]
fn ellipsis_fits_the_width_keeps_whole_graphemes_and_is_remembered() {
    let mut service = TextService::new().unwrap();
    let text = "Cafe\u{301} au lait with oat milk and e\u{301}clairs";
    for scale in [1.0, 1.5, 2.0] {
        for width in [40.0, 75.0, 120.0, 170.0] {
            for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
                let fitted = fit(&mut service, text, width, scale, overflow);
                let shown = fitted.shown().expect("narrower than the text");
                assert!(
                    fitted.layout().size().width() <= width,
                    "{shown:?} at {width}"
                );
                assert!(shown.contains(fit::ELLIPSIS));
                // Every kept cluster is whole: removing the ellipsis leaves
                // a prefix and a suffix of the text on cluster boundaries.
                let (head, tail) = shown.split_once(fit::ELLIPSIS).unwrap();
                assert!(text.starts_with(head) && text.ends_with(tail));
                let boundaries: Vec<usize> =
                    unicode_segmentation::UnicodeSegmentation::grapheme_indices(text, true)
                        .map(|(index, _)| index)
                        .chain([text.len()])
                        .collect();
                assert!(boundaries.contains(&head.len()));
                assert!(boundaries.contains(&(text.len() - tail.len())));
                if overflow == TextOverflow::Ellipsis {
                    assert!(tail.is_empty());
                }
            }
        }
    }
    // A wider width keeps more text, and the whole text fits untouched.
    let narrow = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
    let wide = fit(&mut service, text, 160.0, 1.0, TextOverflow::Ellipsis);
    assert!(wide.shown().unwrap().len() > narrow.shown().unwrap().len());
    let whole = fit(&mut service, text, 2000.0, 1.0, TextOverflow::Ellipsis);
    assert!(!whole.is_truncated());
    // The same text, font, size, scale and width reuse the cut.
    let searches = service.probe.fit_searches.get();
    let again = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
    assert_eq!(again.shown(), narrow.shown());
    assert_eq!(service.probe.fit_searches.get(), searches);
    let _ = fit(&mut service, text, 81.0, 1.0, TextOverflow::Ellipsis);
    assert_eq!(service.probe.fit_searches.get(), searches + 1);
}

fn fit_at(
    service: &mut TextService,
    text: &str,
    size: f32,
    width: f32,
    scale: f64,
) -> Result<FittedText, RuntimeError> {
    let reads = crate::runtime::Roles::default();
    service.fit_plain(
        text,
        TextRequest::new(TextStyle::Body, size, &reads).scale(scale),
        width,
        TextOverflow::Ellipsis,
    )
}

#[test]
fn a_fitting_ellipsis_text_is_shaped_once_and_then_not_at_all() {
    let mut service = TextService::new().unwrap();
    let text = "A short cell";
    let before = service.probe.shapings.get();
    let first = fit(&mut service, text, 400.0, 1.0, TextOverflow::Ellipsis);
    assert!(!first.is_truncated());
    assert_eq!(
        service.probe.shapings.get(),
        before + 1,
        "cold: shaped once"
    );
    // Measure, arrange and repaint at the same width, and a narrower
    // width at which it still fits.
    for width in [400.0, 400.0, 400.0, 200.0] {
        let again = fit(&mut service, text, width, 1.0, TextOverflow::Ellipsis);
        assert!(!again.is_truncated());
        assert_eq!(again.layout().size(), first.layout().size());
    }
    assert_eq!(service.probe.shapings.get(), before + 1, "warm: not shaped");
}

#[test]
fn a_truncated_text_measures_the_whole_string_once() {
    let mut service = TextService::new().unwrap();
    let text = "A message far too long for its narrow table column";
    let first = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
    assert!(first.is_truncated());
    let shaped = service.probe.shapings.get();
    for _ in 0..3 {
        let again = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
        assert_eq!(again.shown(), first.shown());
    }
    assert_eq!(
        service.probe.shapings.get(),
        shaped,
        "the remembered cut answers"
    );
}

#[test]
fn cold_and_warm_fits_agree_around_the_advance_width() {
    let reads = crate::runtime::Roles::default();
    let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
    let mut texts = vec!["Wide Words", "fff", "ƒjord"];
    // A text whose glyphs overhang their advance fits by advance and not
    // by ink at its advance width; the bundled font has some.
    let mut probe = TextService::new().unwrap();
    let overhanging = ["ƒ", "j", "f", "ʃ", "y", "Ψ"]
        .into_iter()
        .find(|text| {
            let mut budget = fallback::FallbackBudget::new();
            let advance = probe.plain_shape(text, request, &mut budget).unwrap().0;
            probe.prepare_plain(text, request).unwrap().size().width() > advance
        })
        .expect("a glyph that overhangs its advance");
    texts.push(overhanging);
    for text in texts {
        let mut budget = fallback::FallbackBudget::new();
        let advance = TextService::new()
            .unwrap()
            .plain_shape(text, request, &mut budget)
            .unwrap()
            .0;
        for width in [advance - 0.5, advance, advance + 0.5] {
            let cold = fit(
                &mut TextService::new().unwrap(),
                text,
                width,
                1.0,
                TextOverflow::Ellipsis,
            );
            let mut service = TextService::new().unwrap();
            service.prepare_plain(text, request).unwrap();
            let _ = fit(&mut service, text, width, 1.0, TextOverflow::Ellipsis);
            let warm = fit(&mut service, text, width, 1.0, TextOverflow::Ellipsis);
            assert_eq!(cold.shown(), warm.shown(), "{text:?} at {width}");
            assert_eq!(cold.layout().size(), warm.layout().size());
            // Font handles differ between services; the raster and the
            // positioned glyphs do not.
            let glyphs = |layout: &TextLayout| {
                let signature = &layout.signature;
                (
                    signature.canvas.to_vec(),
                    signature
                        .runs
                        .iter()
                        .map(|run| run.glyphs.clone())
                        .collect::<Vec<_>>(),
                )
            };
            assert_eq!(glyphs(cold.layout()), glyphs(warm.layout()));
        }
    }
}

#[test]
fn only_a_plain_unwrapped_entry_under_the_same_key_answers_the_width() {
    let reads = crate::runtime::Roles::default();
    let text = "Cached text";
    // Wrapped and rich preparations of the same text do not answer it.
    let mut service = TextService::new().unwrap();
    let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
    service
        .prepare_plain(text, request.width(Some(500.0)))
        .unwrap();
    service
        .prepare_rich(
            &RichText::new()
                .span(TextSpan::new(text).color(Color::from_linear(1.0, 0.0, 0.0, 1.0).unwrap())),
            request,
        )
        .unwrap();
    // Entries with an icon or a gap after the same text neither.
    service
        .prepare_rich(
            &RichText::from(text).icon(Icon::Check),
            request.inline(16.0, 6.0),
        )
        .unwrap();
    service
        .prepare_rich(
            &RichText::from(text).gap().span(TextSpan::new("")),
            request.inline(16.0, 6.0),
        )
        .unwrap();
    let before = service.probe.shapings.get();
    let _ = fit_at(&mut service, text, 14.0, 400.0, 1.0).unwrap();
    assert_eq!(service.probe.shapings.get(), before + 1);
    // Another size or scale misses.
    let _ = fit_at(&mut service, text, 15.0, 400.0, 1.0).unwrap();
    let _ = fit_at(&mut service, text, 14.0, 400.0, 2.0).unwrap();
    assert_eq!(service.probe.shapings.get(), before + 3);
    // Scales that reduce to the same effective scale hit: 200 px is
    // rasterized at 256 at both 2× and 3×.
    let _ = fit_at(&mut service, "Big", 200.0, 4000.0, 2.0).unwrap();
    let shaped = service.probe.shapings.get();
    let _ = fit_at(&mut service, "Big", 200.0, 4000.0, 3.0).unwrap();
    assert_eq!(service.probe.shapings.get(), shaped);
}

#[test]
fn a_cache_hit_records_the_font_read_and_another_font_misses() {
    let mut service = TextService::new().unwrap();
    let text = "Read tracking";
    let _ = fit_at(&mut service, text, 14.0, 400.0, 1.0).unwrap();
    let reads = crate::runtime::Roles::default();
    let before = service.probe.shapings.get();
    let hit = service
        .fit_plain(
            text,
            TextRequest::new(TextStyle::Body, 14.0, &reads),
            400.0,
            TextOverflow::Ellipsis,
        )
        .unwrap();
    assert!(!hit.is_truncated());
    assert_eq!(service.probe.shapings.get(), before, "a hit");
    assert_ne!(reads.mask() & FontRole::Body.mask(), 0);
    // The body role now resolves to the monospace font.
    let monospace = service
        .registry
        .default_family_id(&mut service.fonts, FontRole::Monospace)
        .unwrap()
        .unwrap();
    service
        .registry
        .set_default(&mut service.fonts, FontRole::Body, Some(&monospace))
        .unwrap();
    let _ = fit_at(&mut service, text, 14.0, 400.0, 1.0).unwrap();
    assert_eq!(service.probe.shapings.get(), before + 1);
}

#[test]
fn evicting_the_layout_or_the_cut_keeps_the_result() {
    let mut service = TextService::new().unwrap();
    let text = "A message far too long for its narrow table column";
    let first = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
    let searches = service.probe.fit_searches.get();
    // Preparing other texts evicts the prepared candidate from the
    // bounded layout cache; the cut is still remembered.
    let reads = crate::runtime::Roles::default();
    for index in 0..prepared::TEXT_ENTRIES + 2 {
        service
            .prepare_plain(
                &format!("filler {index}"),
                TextRequest::new(TextStyle::Body, 14.0, &reads),
            )
            .unwrap();
    }
    let shaped = service.probe.shapings.get();
    let again = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
    assert_eq!(again.shown(), first.shown());
    assert_eq!(service.probe.fit_searches.get(), searches, "no new search");
    assert_eq!(
        service.probe.shapings.get(),
        shaped + 1,
        "the candidate again"
    );
    // Fitting more texts than `FIT_MEMORY` forgets the cut; the search
    // finds it again.
    for index in 0..FIT_MEMORY {
        let _ = fit(
            &mut service,
            &format!("another long text that is cut, number {index}"),
            80.0,
            1.0,
            TextOverflow::Ellipsis,
        );
    }
    let searches = service.probe.fit_searches.get();
    let again = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
    assert_eq!(again.shown(), first.shown());
    assert_eq!(service.probe.fit_searches.get(), searches + 1);
}

#[test]
fn a_text_beyond_the_raster_limit_truncates_at_any_width() {
    let mut service = TextService::new().unwrap();
    let text = "W".repeat(1000);
    let reads = crate::runtime::Roles::default();
    let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
    let mut budget = fallback::FallbackBudget::new();
    assert!(service.plain_shape(&text, request, &mut budget).unwrap().0 > MAX_SIDE as f32);
    let fitted = fit(&mut service, &text, 100.0, 1.0, TextOverflow::Ellipsis);
    assert!(fitted.is_truncated());
    for (width, scale) in [(9000.0, 1.0), (f32::MAX, 1.0), (4500.0, 2.0)] {
        let fitted = fit_at(&mut service, &text, 14.0, width, scale).unwrap();
        assert!(fitted.is_truncated());
        let side = f64::from(fitted.layout().size().width()) * scale;
        assert!(side > 0.95 * MAX_SIDE as f64 && side <= MAX_SIDE as f64);
        let shaped = service.probe.shapings.get();
        let again = fit_at(&mut service, &text, 14.0, width, scale).unwrap();
        assert_eq!(again.shown(), fitted.shown());
        assert_eq!(service.probe.shapings.get(), shaped, "remembered");
    }
}

#[test]
fn ellipsis_handles_line_breaks_tiny_widths_and_invalid_widths() {
    let mut service = TextService::new().unwrap();
    let broken = fit(
        &mut service,
        "First\nsecond",
        500.0,
        1.0,
        TextOverflow::Ellipsis,
    );
    assert_eq!(broken.shown(), Some("First\u{2026}"));
    let tiny = fit(
        &mut service,
        "Overflowing",
        1.0,
        1.0,
        TextOverflow::Ellipsis,
    );
    assert_eq!(tiny.shown(), Some("\u{2026}"));
    let wrapped = fit(&mut service, "Two words", 30.0, 1.0, TextOverflow::Wrap);
    assert!(!wrapped.is_truncated());
    let reads = crate::runtime::Roles::default();
    for width in [f32::NAN, -1.0, f32::INFINITY] {
        assert!(
            service
                .fit_plain(
                    "x",
                    TextRequest::new(TextStyle::Body, 14.0, &reads),
                    width,
                    TextOverflow::Ellipsis,
                )
                .is_err()
        );
    }
}
