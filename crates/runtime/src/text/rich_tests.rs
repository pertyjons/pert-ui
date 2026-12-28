use super::{
    MAX_SIDE,
    cache::LruCache,
    coverage::{MaskPart, RasterPass},
    error::{TextError, TextLimit},
    fallback,
    fit::{FIT_MEMORY, FittedText, TextOverflow},
    fonts::{self, FONT_ROLES, FontData, FontError, FontRole, FontSource},
    format::{FontStyle, FontWeight, TextFormat},
    highlight::HighlightError,
    icons::{Icon, IconSource},
    layout::TextLayout,
    raster::{self, FontInstance, tiles::ParagraphDirection},
    rich::{RichText, TextColor, TextSpan},
    service::{TextRequest, TextService},
    style::TextStyle,
};
use super::{fit, prepared, rich};
use crate::{Color, MaskImage, RuntimeError};
use std::sync::Arc;
fn rich(
    service: &mut TextService,
    content: &RichText,
    width: Option<f32>,
    scale: f64,
) -> TextLayout {
    service
        .prepare_rich(
            content,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default())
                .width(width)
                .scale(scale)
                .inline(16.0, 6.0),
        )
        .unwrap()
}
fn ink_center(part: &MaskPart, scale: f32) -> f32 {
    let width = part.image.width() as usize;
    let rows: Vec<_> = part
        .image
        .pixels()
        .chunks(width)
        .enumerate()
        .filter(|(_, row)| row.iter().any(|p| *p != 0))
        .map(|(y, _)| y)
        .collect();
    part.offset(scale)[1] * scale + (rows[0] + rows[rows.len() - 1] + 1) as f32 * 0.5
}

#[test]
fn plain_cache_hits_skip_resolution_and_recollect_current_font_roles() {
    for caption in ["Cache me", ""] {
        let mut service = TextService::new().unwrap();
        let content = RichText::from(caption);
        let first = rich(&mut service, &content, None, 1.0);
        let resolutions = service.probe.resolutions.get();
        let reads = crate::runtime::Roles::default();
        let second = service
            .prepare_rich(
                &content,
                TextRequest::new(TextStyle::Heading, 14.0, &reads).inline(16.0, 6.0),
            )
            .unwrap();
        assert_eq!(reads.mask(), FontRole::Heading.mask());
        assert_eq!(service.probe.resolutions.get(), resolutions);
        assert!(Arc::ptr_eq(&first.parts, &second.parts));
        let plain = service
            .prepare(caption, None, 1.0, TextStyle::Body)
            .unwrap();
        assert!(Arc::ptr_eq(&first.parts, &plain.parts));
        assert_eq!(service.probe.resolutions.get(), resolutions);
        let mono = service
            .registry
            .default_family_id(&mut service.fonts, FontRole::Monospace)
            .unwrap()
            .unwrap();
        service
            .registry
            .set_default(&mut service.fonts, FontRole::Body, Some(&mono))
            .unwrap();
        let changed = rich(&mut service, &content, None, 1.0);
        assert!(!Arc::ptr_eq(&first.parts, &changed.parts));
        service
            .registry
            .set_default(&mut service.fonts, FontRole::Body, None)
            .unwrap();
        let restored = rich(&mut service, &content, None, 1.0);
        assert!(Arc::ptr_eq(&first.parts, &restored.parts));
    }
}

#[test]
fn named_span_style_replaces_both_slots_and_keeps_tint() {
    let mut service = TextService::new().unwrap();
    let mut other = TextService::new().unwrap();
    let foreign = other
        .registry
        .default_family_id(&mut other.fonts, FontRole::Body)
        .unwrap()
        .unwrap();
    let content = RichText::new()
        .span(
            TextSpan::new("")
                .font_family(foreign)
                .size(crate::Length::from(0))
                .style(TextStyle::MonospaceMicro),
        )
        .span(
            TextSpan::new("abc")
                .color_role(crate::ColorRole::Muted)
                .style(TextStyle::Micro)
                .font_role(FontRole::Heading),
        )
        .span(
            TextSpan::new("123")
                .style(TextStyle::MonospaceMicro)
                .size(crate::Length::from(19)),
        );
    let metrics = crate::ThemeMetrics::default();
    let (icon, gap, sizes) = content.metrics(|role| metrics.metric(role));
    assert_eq!(sizes, [(crate::MetricRole::MicroSize, 10.0)]);
    let reads = crate::runtime::Roles::default();
    let runs = service
        .resolve(
            &content,
            TextRequest::new(TextStyle::Body, 14.0, &reads)
                .inline(icon, gap)
                .span_sizes(&sizes),
        )
        .unwrap();
    let mono = service
        .registry
        .peek_default_family_index(FontRole::Monospace)
        .unwrap();
    assert_eq!((runs.default.font, runs.default.size), (mono, 10.0));
    assert_eq!(
        (runs.spans[0].face.font, runs.spans[0].face.size),
        (
            service
                .registry
                .peek_default_family_index(FontRole::Heading)
                .unwrap(),
            10.0
        )
    );
    assert_eq!(
        runs.colors[runs.spans[0].brush],
        TextColor::Role(crate::ColorRole::Muted)
    );
    assert_eq!(
        (runs.spans[1].face.font, runs.spans[1].face.size),
        (mono, 19.0)
    );
    assert_eq!(
        reads.mask(),
        FontRole::Heading.mask() | FontRole::Monospace.mask()
    );
}

#[test]
fn empty_styled_spans_keep_paragraph_defaults_and_validate_fonts() {
    let mut service = TextService::new().unwrap();
    let content = RichText::new()
        .span(TextSpan::new("").size(crate::Length::new(28.0).unwrap()))
        .icon(Icon::Add);
    let actual = rich(&mut service, &content, None, 1.0);
    let reads = crate::runtime::Roles::default();
    let expected = service
        .prepare_rich(
            &RichText::new().icon(Icon::Add),
            TextRequest::new(TextStyle::Body, 28.0, &reads).inline(16.0, 6.0),
        )
        .unwrap();
    assert_eq!(actual.size(), expected.size());
    assert_eq!(actual.shaped.height(), expected.shaped.height());
    let mut other = TextService::new().unwrap();
    let foreign = other
        .registry
        .default_family_id(&mut other.fonts, FontRole::Body)
        .unwrap()
        .unwrap();
    let invalid = RichText::new()
        .icon(Icon::Add)
        .span(TextSpan::new("").font_family(foreign));
    assert!(matches!(
        service.prepare_rich(
            &invalid,
            TextRequest::new(TextStyle::Body, 14.0, &reads).inline(16.0, 6.0),
        ),
        Err(RuntimeError::Font(FontError::ForeignFont))
    ));
}

#[test]
fn bundled_fonts_are_embedded_once_and_registered_by_role() {
    let service = TextService::new().unwrap();
    assert_eq!(
        service.registry.faces[service.registry.icon_face_id().index]
            .data
            .bytes()
            .as_ptr(),
        fonts::MATERIAL_ICONS.as_ptr()
    );
    for (role, expected) in [
        (FontRole::Body, pert_ui_noto::SANS),
        (FontRole::Heading, pert_ui_noto::SANS),
        (FontRole::Monospace, pert_ui_noto::SANS_MONO),
    ] {
        let family = service.registry.peek_default_family_index(role).unwrap();
        let face = service.registry.families[family].faces.start;
        assert_eq!(
            service.registry.faces[face].data.bytes().as_ptr(),
            expected.as_ptr()
        );
    }
}

#[test]
fn collection_with_two_readable_faces_is_rejected_before_registration() {
    let font = pert_ui_noto::SANS;
    let mut bytes = b"ttcf\0\x01\0\0\0\0\0\x02\0\0\0\x14\0\0\0\x14".to_vec();
    bytes.extend_from_slice(font);
    let tables = u16::from_be_bytes([font[4], font[5]]) as usize;
    for index in 0..tables {
        let start = 20 + 12 + index * 16 + 8;
        let offset = u32::from_be_bytes(bytes[start..start + 4].try_into().unwrap());
        bytes[start..start + 4].copy_from_slice(&(offset + 20).to_be_bytes());
    }
    assert!(swash::FontRef::from_index(&bytes, 1).is_some());
    let mut service = TextService::new().unwrap();
    let before_faces = service.registry.faces.len();
    let before_families = service.registry.families.len();
    assert_eq!(
        service
            .registry
            .register(&mut service.fonts, FontData::from_owned(bytes)),
        Err(FontError::InvalidData)
    );
    assert_eq!(service.registry.faces.len(), before_faces);
    assert_eq!(service.registry.families.len(), before_families);
    assert!(
        service
            .prepare("Still usable", None, 1.0, TextStyle::Body)
            .is_ok()
    );
}

#[test]
fn wrapped_bidi_icons_use_their_own_alignment_and_reuse_coverage() {
    let content = RichText::new()
        .icon(Icon::Close)
        .gap()
        .text("ABC אבג ")
        .icon(Icon::Save)
        .gap()
        .text("דהו XYZ ")
        .icon(Icon::Settings);
    for scale in [1.0, 1.25, 2.0] {
        let mut service = TextService::new().unwrap();
        let layout = rich(&mut service, &content, Some(90.0), scale);
        assert!(layout.shaped.lines().count() > 1);
        let signature = &service.cache.newest().unwrap().signature;
        for run in &signature.runs {
            if let Some([center, _, _]) = run.alignment {
                let part = layout
                    .parts
                    .iter()
                    .find(|part| part.brush == run.brush)
                    .unwrap();
                assert!((ink_center(part, scale as f32) - f32::from_bits(center)).abs() <= 1.0);
            }
        }
        let again = rich(&mut service, &content, Some(90.0), scale);
        assert!(Arc::ptr_eq(&layout.parts, &again.parts));
    }
}

#[test]
fn inline_icon_ink_aligns_with_neighboring_text_at_each_scale_and_font() {
    for scale in [1.0, 1.25, 2.0] {
        let mut service = TextService::new().unwrap();
        for (role, bytes) in [
            (FontRole::Body, pert_ui_noto::SANS),
            (FontRole::Monospace, pert_ui_noto::SANS_MONO),
        ] {
            let family = service
                .registry
                .default_family_id(&mut service.fonts, role)
                .unwrap()
                .unwrap();
            let face = service
                .registry
                .register(&mut service.fonts, FontData::from_static(bytes))
                .unwrap();
            let custom = service.registry.glyph(&face, 'A').unwrap();
            for icon in [
                Icon::Settings.into(),
                Icon::Power.into(),
                Icon::ChevronDown.into(),
                IconSource::Custom(custom),
            ] {
                for trailing in [false, true] {
                    for size in [14.0, 22.0] {
                        let content = RichText::new().span(
                            TextSpan::new("HI")
                                .font_family(family.clone())
                                .size(crate::Length::new(size).unwrap()),
                        );
                        let content = if trailing {
                            content.trailing_icon(icon.clone())
                        } else {
                            content.leading_icon(icon.clone())
                        };
                        let layout = rich(&mut service, &content, Some(200.0), scale);
                        assert_eq!(layout.parts.len(), 2);
                        let delta = (ink_center(&layout.parts[0], scale as f32)
                            - ink_center(&layout.parts[1], scale as f32))
                        .abs();
                        assert!(
                            delta <= 1.0,
                            "ink center delta {delta}, scale {scale}, size {size}"
                        );
                        // Width-independent reuse retains the aligned pixels.
                        let wider = rich(&mut service, &content, Some(240.0), scale);
                        assert!(Arc::ptr_eq(&layout.parts, &wider.parts));
                    }
                }
            }
        }
        let standalone = rich(
            &mut service,
            &RichText::new().icon(Icon::Settings),
            None,
            scale,
        );
        let material = service.registry.icon_face_id();
        let baseline = rich(
            &mut service,
            &RichText::new().span(
                TextSpan::new("\u{e8b8}")
                    .font(material)
                    .size(crate::Length::new(16.0).unwrap()),
            ),
            None,
            scale,
        );
        let text = rich(&mut service, &RichText::from("HI"), None, scale);
        assert_eq!(standalone.size().height(), text.size().height());
        assert_eq!(standalone.size().width(), baseline.size().width());
        let ink_rows = |image: &MaskImage| {
            image
                .pixels()
                .chunks(image.width() as usize)
                .filter(|row| row.iter().any(|alpha| *alpha != 0))
                .flatten()
                .copied()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ink_rows(&standalone.parts[0].image),
            ink_rows(&baseline.parts[0].image)
        );
    }
}

#[test]
fn segment_boundaries_preserve_clusters_bidi_and_wrapping() {
    for scale in [1.0, 1.25, 2.0] {
        for text in ["office e\u{301} אבג 123", "abc\n\nשלום", "Åäö café"] {
            let split = text
                .chars()
                .fold(RichText::new(), |t, ch| t.text(ch.to_string()));
            let mut service = TextService::new().unwrap();
            for width in [None, Some(200.0), Some(60.0), Some(10.0)] {
                let plain = service
                    .prepare(text, width, scale, TextStyle::Body)
                    .unwrap();
                let split = rich(&mut service, &split, width, scale);
                assert_eq!(plain.size(), split.size());
                let masks = |t: &TextLayout| {
                    t.parts
                        .iter()
                        .map(|p| (p.offset_px, p.image.clone()))
                        .collect::<Vec<_>>()
                };
                assert_eq!(masks(&plain), masks(&split));
                for index in 0..=text.len() {
                    assert_eq!(
                        crate::TextSelection::snapped(&plain, index, index).caret(&plain),
                        crate::TextSelection::snapped(&split, index, index).caret(&split)
                    );
                }
            }
        }
    }
}
#[test]
fn all_builtin_icon_roles_exist_and_custom_font_names_do_not_alias() {
    let mut service = TextService::new().unwrap();
    let icon_face = service.registry.icon_face_id();
    for &role in crate::Icon::ALL {
        let _ = service
            .registry
            .glyph(&icon_face, role.character())
            .unwrap();
    }
    let first = service
        .registry
        .register(
            &mut service.fonts,
            FontData::from_static(pert_ui_noto::SANS),
        )
        .unwrap();
    let second = service
        .registry
        .register(
            &mut service.fonts,
            FontData::from_static(pert_ui_noto::SANS),
        )
        .unwrap();
    let a = rich(
        &mut service,
        &RichText::new().span(TextSpan::new("Test").font(first)),
        None,
        1.0,
    );
    let b = rich(
        &mut service,
        &RichText::new().span(TextSpan::new("Test").font(second)),
        None,
        1.0,
    );
    let font = |t: &TextLayout| {
        t.shaped
            .lines()
            .flat_map(|l| l.items())
            .find_map(|i| {
                if let parley::PositionedLayoutItem::GlyphRun(r) = i {
                    Some(r.run().font().data.id())
                } else {
                    None
                }
            })
            .unwrap()
    };
    assert_ne!(font(&a), font(&b));
    assert_eq!(a.parts[0].image, b.parts[0].image);
}
#[test]
fn text_fallback_uses_bundled_text_and_icon_sources_stay_exact() {
    let mut service = TextService::new().unwrap();
    let icon_font = service.registry.icon_face_id();
    let normal = service.prepare("ΩЖ", None, 1.0, TextStyle::Body).unwrap();
    let fallback = rich(
        &mut service,
        &RichText::new().span(TextSpan::new("ΩЖ").font(icon_font)),
        None,
        1.0,
    );
    assert_eq!(normal.size(), fallback.size());
    // Parley's line boxes can place the same fallback glyph ink at a
    // different baseline when the requested family changes. The actual
    // glyph coverage must still come from the bundled text font.
    let ink_rows = |image: &MaskImage| {
        image
            .pixels()
            .chunks(image.width() as usize)
            .filter(|row| row.iter().any(|alpha| *alpha != 0))
            .flatten()
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        normal.parts[0].image.width(),
        fallback.parts[0].image.width()
    );
    assert_eq!(
        ink_rows(&normal.parts[0].image),
        ink_rows(&fallback.parts[0].image)
    );
    let body_face = service
        .registry
        .register(
            &mut service.fonts,
            FontData::from_static(pert_ui_noto::SANS),
        )
        .unwrap();
    let custom = service.registry.glyph(&body_face, 'A').unwrap();
    service
        .registry
        .set_icon(Icon::Close, Some(custom))
        .unwrap();
    let actual = rich(&mut service, &RichText::new().icon(Icon::Close), None, 1.0);
    assert!(!actual.parts.is_empty());
}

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
fn a_text_beyond_the_raster_limit_truncates_unless_the_cut_is_too() {
    let mut service = TextService::new().unwrap();
    let text = "W".repeat(1000);
    let reads = crate::runtime::Roles::default();
    let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
    let mut budget = fallback::FallbackBudget::new();
    assert!(service.plain_shape(&text, request, &mut budget).unwrap().0 > MAX_SIDE as f32);
    let fitted = fit(&mut service, &text, 100.0, 1.0, TextOverflow::Ellipsis);
    assert!(fitted.is_truncated());
    assert_eq!(
        fit_at(&mut service, &text, 14.0, 9000.0, 1.0).err(),
        Some(RuntimeError::Text(TextError::TooLarge(
            TextLimit::RasterSide
        )))
    );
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

#[test]
fn highlights_validate_boundaries_and_merge_ranges() {
    let text = "Reverb send";
    let content = RichText::highlighted(text, [7..11, 0..3, 2..6, 4..4]).unwrap();
    assert_eq!(content.plain_text(), text);
    let spans: Vec<_> = content
        .parts
        .iter()
        .map(|part| match part {
            rich::Inline::Text(span) => (span.text.clone(), span.color),
            _ => unreachable!(),
        })
        .collect();
    let lit = TextColor::Role(crate::ColorRole::Highlight);
    assert_eq!(
        spans,
        vec![
            ("Reverb".to_owned(), lit),
            (" ".to_owned(), TextColor::Inherit),
            ("send".to_owned(), lit),
        ]
    );
    assert_eq!(
        RichText::highlighted(text, std::iter::once(3..20)),
        Err(HighlightError::OutOfBounds {
            start: 3,
            end: 20,
            len: 11
        })
    );
    assert_eq!(
        RichText::highlighted("e\u{301}x", std::iter::once(0..1)),
        Err(HighlightError::NotGraphemeBoundary { index: 1 })
    );
    assert_eq!(
        RichText::highlighted("", std::iter::once(0..0))
            .unwrap()
            .plain_text(),
        ""
    );
}

#[test]
fn fractional_baseline_bounds_coverage_and_zero_phase_agree()
-> Result<(), Box<dyn std::error::Error>> {
    let mut service = TextService::new()?;
    // Fractional scales put glyph baselines at non-integer physical Y.
    for scale in [1.15, 1.25, 1.33, 1.5, 1.75] {
        let layout = service.prepare("Agpy\nAgpy", None, scale, TextStyle::Body)?;
        let (bounds_glyphs, bounds_box) =
            service.rasterize_glyphs(&layout.shaped, &layout.signature, RasterPass::Bounds)?;
        let (cov_glyphs, cov_box) =
            service.rasterize_glyphs(&layout.shaped, &layout.signature, RasterPass::Coverage)?;
        let (phase_glyphs, _) = service.rasterize_glyphs(
            &layout.shaped,
            &layout.signature,
            RasterPass::Phase([0, 0]),
        )?;
        assert_eq!(bounds_box, cov_box, "scale {scale}: bounds vs coverage box");
        assert_eq!(bounds_glyphs.len(), cov_glyphs.len());
        for (b, c) in bounds_glyphs.iter().zip(&cov_glyphs) {
            let (bp, cp) = (b.image.placement, c.image.placement);
            assert_eq!(
                (b.x, b.y, bp.left, bp.top, bp.width, bp.height),
                (c.x, c.y, cp.left, cp.top, cp.width, cp.height),
                "scale {scale}: Bounds and Coverage glyph placements must match"
            );
        }
        for (c, p) in cov_glyphs.iter().zip(&phase_glyphs) {
            // Phase quantizes to quarter pixels, so vertical offset differs by at most 1 px.
            assert!(
                (c.y - p.y).abs() <= 1,
                "scale {scale}: Coverage y={} vs Phase([0,0]) y={}",
                c.y,
                p.y
            );
        }
    }
    Ok(())
}

#[test]
fn bundled_noto_fonts_use_skrifa_autohinter() {
    use skrifa::raw::TableProvider;
    for (name, bytes) in [
        ("Noto Sans", pert_ui_noto::SANS),
        ("Noto Sans Mono", pert_ui_noto::SANS_MONO),
    ] {
        let parsed = skrifa::FontRef::from_index(bytes, 0).unwrap();
        assert!(parsed.data_for_tag(skrifa::Tag::new(b"fpgm")).is_none());
        assert!(parsed.data_for_tag(skrifa::Tag::new(b"cvt ")).is_none());
        // Compare autohinted raster from our rasterizer against raw swash
        // (which selects skrifa's no-op bytecode interpreter because of the
        // 7-byte prep stub): autohinting snaps stems and changes coverage.
        let mut rasterizer = raster::GlyphRasterizer::default();
        let gid = skrifa::MetadataProvider::charmap(&parsed)
            .map('H')
            .unwrap()
            .to_u32() as u16;
        let data = parley::fontique::Blob::new(std::sync::Arc::new(bytes));
        let hinted = rasterizer
            .run(&FontInstance::new(&data, 0, 14.0, &[], 0.0))
            .unwrap()
            .render(gid, swash::zeno::Vector::ZERO)
            .unwrap();
        let mut swash_ctx = swash::scale::ScaleContext::new();
        let swash_ref = swash::FontRef::from_index(bytes, 0).unwrap();
        let mut scaler = swash_ctx.builder(swash_ref).size(14.0).hint(true).build();
        let unhinted = swash::scale::Render::new(&[swash::scale::Source::Outline])
            .format(swash::zeno::Format::Alpha)
            .render(&mut scaler, gid)
            .unwrap();
        assert_ne!(
            hinted.data, unhinted.data,
            "{name} must be autohinted rather than left unhinted"
        );
    }
}

#[test]
fn phase_lru_evicts_least_recently_used_entry() {
    let mut cache = LruCache::new(2, 1024);
    cache.insert("a", 1usize, 10);
    cache.insert("b", 2usize, 10);
    // Touch "a" so "b" becomes least recently used.
    assert_eq!(cache.get(&"a"), Some(&1));
    cache.insert("c", 3usize, 10);
    assert!(cache.peek(&"a").is_some());
    assert!(cache.peek(&"b").is_none());
    assert!(cache.peek(&"c").is_some());
    assert_eq!(cache.bytes, 20);
}

#[test]
fn multiline_body_keeps_uniform_whole_pixel_baseline_cadence() {
    let mut service = TextService::new().unwrap();
    let layout = service
        .prepare("one\ntwo\nthree\nfour\nfive", None, 1.0, TextStyle::Body)
        .unwrap();
    let baselines: Vec<f32> = layout
        .shaped
        .lines()
        .map(|line| line.metrics().baseline)
        .collect();
    assert_eq!(baselines.len(), 5);
    for pair in baselines.windows(2) {
        assert_eq!(
            pair[1] - pair[0],
            20.0,
            "expected even 20 px cadence, got {baselines:?}"
        );
    }
}

#[test]
fn mask_blend_text_contrast_is_monotonic_finite_and_luminance_aware() {
    use crate::MaskBlend;
    let white = Color::WHITE;
    let black = Color::from_srgb8(0, 0, 0, 255);
    assert_eq!(MaskBlend::Linear.contrast_factor(white), 0.0);
    assert_eq!(MaskBlend::Linear.contrast_factor(black), 0.0);
    let k_white = MaskBlend::Text.contrast_factor(white);
    let k_black = MaskBlend::Text.contrast_factor(black);
    assert!(k_white.is_finite() && k_white < 0.0);
    assert!(k_black.is_finite() && k_black > 0.0);
    for color in [white, black, Color::from_srgb8(120, 140, 180, 255)] {
        assert_eq!(MaskBlend::Text.adjust_coverage(0.0, color), 0.0);
        assert_eq!(MaskBlend::Text.adjust_coverage(1.0, color), 1.0);
        let mut prev = 0.0;
        for step in 1..=100 {
            let a = step as f32 / 100.0;
            let adj = MaskBlend::Text.adjust_coverage(a, color);
            assert!(adj.is_finite() && adj >= prev && adj <= 1.0);
            prev = adj;
        }
    }
    // Dark-on-light strengthens mid-coverage; light-on-dark attenuates halos.
    assert!(MaskBlend::Text.adjust_coverage(0.5, black) > 0.5);
    assert!(MaskBlend::Text.adjust_coverage(0.5, white) < 0.5);
}

#[test]
fn font_source_fixed_rejects_invalid_and_oversized_data() {
    let valid = || FontData::from_static(pert_ui_noto::SANS);
    let invalid_cases = [
        FontData::from_owned(Vec::new()),
        FontData::from_owned(b"not a font".to_vec()),
        FontData::from_owned(b"ttcf\0\x01\0\0\0\0\0\x01".to_vec()),
        FontData::from_owned(vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ];
    for bad in invalid_cases {
        assert_eq!(
            FontSource::fixed(bad.clone(), valid()).unwrap_err(),
            FontError::InvalidData
        );
        assert_eq!(
            FontSource::fixed(valid(), bad).unwrap_err(),
            FontError::InvalidData
        );
    }
    let oversized = FontData::from_owned(vec![0u8; FontData::MAX_BYTES + 1]);
    assert_eq!(
        FontSource::fixed(oversized.clone(), valid()).unwrap_err(),
        FontError::TooLarge
    );
    assert_eq!(
        FontSource::fixed(valid(), oversized).unwrap_err(),
        FontError::TooLarge
    );
}

#[test]
fn empty_font_source_decouples_icons_and_explicit_fonts_from_text_roles() {
    let mut service = TextService::with_test_source(&FontSource::none()).unwrap();
    for role in FONT_ROLES {
        assert_eq!(service.registry.peek_default_family_index(role), None);
        assert_eq!(
            service
                .registry
                .default_family_id(&mut service.fonts, role)
                .unwrap(),
            None
        );
    }
    // Plain text (non-empty and empty), fitting and paragraphs require the role.
    for text in ["Hello", ""] {
        let reads = crate::runtime::Roles::default();
        assert_eq!(
            service
                .prepare_plain(text, TextRequest::new(TextStyle::Body, 14.0, &reads))
                .unwrap_err(),
            RuntimeError::Text(TextError::NoFont)
        );
        assert_eq!(reads.mask(), FontRole::Body.mask());
    }
    assert_eq!(
        service
            .fit_plain(
                "Hello",
                TextRequest::new(
                    TextStyle::Monospace,
                    14.0,
                    &crate::runtime::Roles::default()
                ),
                40.0,
                TextOverflow::Ellipsis,
            )
            .unwrap_err(),
        RuntimeError::Text(TextError::NoFont)
    );
    assert_eq!(
        service
            .paragraph(
                "Paragraph",
                TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
                ParagraphDirection::Auto,
            )
            .unwrap_err(),
        RuntimeError::Text(TextError::NoFont)
    );
    // Empty RichText still checks role availability.
    let reads = crate::runtime::Roles::default();
    assert_eq!(
        service
            .prepare_rich(
                &RichText::new(),
                TextRequest::new(TextStyle::Heading, 18.0, &reads).inline(16.0, 4.0),
            )
            .unwrap_err(),
        RuntimeError::Text(TextError::NoFont)
    );
    assert_eq!(reads.mask(), FontRole::Heading.mask());

    // Icon-only RichText works without any text font and does not read a text role.
    let icon_reads = crate::runtime::Roles::default();
    let icon_layout = service
        .prepare_rich(
            &RichText::new().icon(Icon::Add),
            TextRequest::new(TextStyle::Body, 14.0, &icon_reads).inline(16.0, 4.0),
        )
        .unwrap();
    assert!(icon_layout.size().width() > 0.0 && icon_layout.size().height() > 0.0);
    assert_eq!(icon_reads.mask() & FontRole::Body.mask(), 0);
    assert_eq!(icon_reads.mask(), Icon::Add.mask());

    // Explicit-font text spans also work without any default text roles.
    let explicit = service
        .registry
        .register(
            &mut service.fonts,
            FontData::from_static(pert_ui_noto::SANS),
        )
        .unwrap();
    let explicit_reads = crate::runtime::Roles::default();
    let explicit_layout = service
        .prepare_rich(
            &RichText::new().span(TextSpan::new("Explicit").font(explicit)),
            TextRequest::new(TextStyle::Body, 14.0, &explicit_reads).inline(16.0, 4.0),
        )
        .unwrap();
    assert!(explicit_layout.size().width() > 0.0);
    assert_eq!(explicit_reads.mask(), 0);
}

/// Minimal valid TrueType outline font with explicit `OS/2` weight, width
/// class and italic bit, optionally padded to an exact byte size.
fn synthetic_face(
    weight: u16,
    width_class: u16,
    italic: bool,
    advance_a: u16,
    exact_bytes: Option<usize>,
) -> FontData {
    synthetic_face_with_strikeout(weight, width_class, italic, advance_a, exact_bytes, None)
}

/// Minimal valid TrueType outline font with optional `OS/2` strikeout
/// `(size, position)` in font design units.
fn synthetic_face_with_strikeout(
    weight: u16,
    width_class: u16,
    italic: bool,
    advance_a: u16,
    exact_bytes: Option<usize>,
    strikeout: Option<(i16, i16)>,
) -> FontData {
    let be = |values: &[i32]| -> Vec<u8> {
        values
            .iter()
            .flat_map(|v| (*v as u16).to_be_bytes())
            .collect()
    };
    let characters: Vec<char> = (' '..='~').collect();
    let count = characters.len() as i32 + 1;
    let (mut low, mut high, mut widest) = (0, 0, 500);
    let (mut metrics, mut glyphs, mut offsets) = (be(&[500, 0]), Vec::new(), be(&[0, 0, 0, 0]));
    for &c in &characters {
        let width = i32::from(if c == 'a' || c == 'A' { advance_a } else { 500 });
        widest = widest.max(width);
        metrics.extend(be(&[width, 0]));
        if c != ' ' {
            (low, high) = (low.min(0), high.max(width));
            glyphs.extend(be(&[1, 0, 0, width, 700, 3, 0]));
            glyphs.extend([1; 4]);
            glyphs.extend(be(&[0, 0, width, 0, 0, 700, 0, -700]));
        }
        offsets.extend((glyphs.len() as u32).to_be_bytes());
    }
    let mut cmap = be(&[0, 1, 3, 1, 0, 12, 4, 32, 0, 4, 4, 1, 0]);
    cmap.extend(be(&[0x7e, 0xffff, 0, 0x20, 0xffff, 1 - 0x20, 1, 0, 0]));
    let mut os2 = vec![0u8; 78];
    os2[4..6].copy_from_slice(&weight.to_be_bytes());
    os2[6..8].copy_from_slice(&width_class.to_be_bytes());
    if let Some((strike_size, strike_pos)) = strikeout {
        os2[26..28].copy_from_slice(&strike_size.to_be_bytes());
        os2[28..30].copy_from_slice(&strike_pos.to_be_bytes());
    }
    let fs_selection: u16 = if italic { 0x0001 } else { 0x0040 };
    os2[62..64].copy_from_slice(&fs_selection.to_be_bytes());
    let mac_style = if italic { 2 } else { 0 } | if weight >= 700 { 1 } else { 0 };
    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"OS/2", os2),
        (b"cmap", cmap),
        (b"glyf", glyphs),
        (
            b"head",
            be(&[
                1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, low, 0, high,
                700, mac_style, 8, 2, 1, 0,
            ]),
        ),
        (
            b"hhea",
            be(&[
                1, 0, 800, -200, 0, widest, low, low, high, 1, 0, 0, 0, 0, 0, 0, 0, count,
            ]),
        ),
        (b"hmtx", metrics),
        (b"loca", offsets),
        (
            b"maxp",
            be(&[1, 0, count, 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]),
        ),
        (b"name", be(&[0, 0, 6])),
    ];
    if let Some(target) = exact_bytes {
        // Add an extra non-essential table at the end (sorted after `name`)
        // sized so the final buffer hits `target` bytes exactly.
        let num_tables = tables.len() + 1;
        let header = 12 + 16 * num_tables;
        let base_body: usize = tables
            .iter()
            .map(|(_, data)| data.len().next_multiple_of(4))
            .sum();
        let base_total = header + base_body;
        assert!(target >= base_total, "target {target} < base {base_total}");
        tables.push((b"zzzz", vec![0u8; target - base_total]));
    }
    let num_tables = tables.len() as u16;
    let max_pow2 = 1u16 << num_tables.ilog2();
    let search_range = max_pow2 * 16;
    let entry_selector = num_tables.ilog2() as u16;
    let range_shift = num_tables * 16 - search_range;
    let mut font = be(&[
        1,
        0,
        i32::from(num_tables),
        i32::from(search_range),
        i32::from(entry_selector),
        i32::from(range_shift),
    ]);
    let mut body = Vec::new();
    let start = 12 + 16 * tables.len();
    let last = tables.len() - 1;
    for (idx, (tag, data)) in tables.into_iter().enumerate() {
        font.extend(tag);
        font.extend([0; 4]);
        font.extend(((start + body.len()) as u32).to_be_bytes());
        font.extend((data.len() as u32).to_be_bytes());
        body.extend(data);
        if idx != last || exact_bytes.is_none() {
            body.resize(body.len().next_multiple_of(4), 0);
        }
    }
    font.extend(body);
    if let Some(target) = exact_bytes {
        assert_eq!(font.len(), target);
    }
    FontData::from_owned(font)
}

#[test]
fn register_family_is_atomic_on_invalid_final_face_and_duplicate_attributes() {
    let mut service = TextService::new().unwrap();
    let snapshot = |service: &mut TextService| {
        let names: Vec<String> = service
            .fonts
            .collection
            .family_names()
            .map(str::to_owned)
            .collect();
        (
            service.registry.faces.len(),
            service.registry.families.len(),
            service.registry.retained_bytes(),
            names,
        )
    };
    let before = snapshot(&mut service);
    let fallback_before: Vec<String> = service
        .registry
        .fallback_families()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let defaults_before = FONT_ROLES.map(|r| {
        service
            .registry
            .default_family_id(&mut service.fonts, r)
            .unwrap()
    });

    let regular = synthetic_face(400, 5, false, 500, None);
    let bold = synthetic_face(700, 5, false, 650, None);
    let italic = synthetic_face(400, 5, true, 520, None);
    let duplicate_regular = synthetic_face(400, 5, false, 600, None);

    // Empty family is rejected without mutating anything.
    assert_eq!(
        service.registry.register_family(&mut service.fonts, vec![]),
        Err(FontError::EmptyFamily)
    );
    assert_eq!(snapshot(&mut service), before);

    // Invalid final face leaves both Registry and fontique::Collection untouched.
    assert_eq!(
        service.registry.register_family(
            &mut service.fonts,
            vec![
                regular.clone(),
                bold.clone(),
                FontData::from_owned(b"corrupt".to_vec())
            ],
        ),
        Err(FontError::InvalidData)
    );
    assert_eq!(snapshot(&mut service), before);

    // Duplicate (weight, width, style) attributes are rejected atomically.
    assert_eq!(
        service.registry.register_family(
            &mut service.fonts,
            vec![regular.clone(), bold.clone(), duplicate_regular],
        ),
        Err(FontError::DuplicateFace {
            first: 0,
            second: 2
        })
    );
    assert_eq!(snapshot(&mut service), before);

    // Valid multi-face family commits all faces under one fontique family name
    // without changing defaults or fallback.
    let family = service
        .registry
        .register_family(&mut service.fonts, vec![regular, bold, italic])
        .unwrap();
    assert_eq!(service.registry.faces.len(), before.0 + 3);
    assert_eq!(service.registry.families.len(), before.1 + 1);
    assert_eq!(service.registry.families[family.index].faces.len(), 3);
    let name = service.registry.families[family.index].name.clone();
    let info = service.fonts.collection.family_by_name(&name).unwrap();
    assert_eq!(info.fonts().len(), 3);
    // Caller order is preserved and fontique matches each attribute cleanly.
    let reg_match = info
        .match_index(
            parley::fontique::FontWidth::NORMAL,
            parley::fontique::FontStyle::Normal,
            parley::fontique::FontWeight::NORMAL,
            false,
        )
        .unwrap();
    let bold_match = info
        .match_index(
            parley::fontique::FontWidth::NORMAL,
            parley::fontique::FontStyle::Normal,
            parley::fontique::FontWeight::BOLD,
            false,
        )
        .unwrap();
    let italic_match = info
        .match_index(
            parley::fontique::FontWidth::NORMAL,
            parley::fontique::FontStyle::Italic,
            parley::fontique::FontWeight::NORMAL,
            false,
        )
        .unwrap();
    assert_eq!((reg_match, bold_match, italic_match), (0, 1, 2));
    assert_eq!(
        service
            .registry
            .fallback_families()
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        fallback_before
    );
    assert_eq!(
        FONT_ROLES.map(|r| service
            .registry
            .default_family_id(&mut service.fonts, r)
            .unwrap()),
        defaults_before
    );
}

#[test]
fn register_family_enforces_family_face_and_shared_byte_budgets() {
    // 1. Shared FontData accounting in Registry and FontSource.
    let mut service = TextService::with_test_source(&FontSource::none()).unwrap();
    let base_bytes = service.registry.retained_bytes();
    assert_eq!(base_bytes, fonts::MATERIAL_ICONS.len());
    let shared = synthetic_face(400, 5, false, 500, None);
    let shared_len = shared.bytes().len();
    let _ = service
        .registry
        .register(&mut service.fonts, shared.clone())
        .unwrap();
    assert_eq!(service.registry.retained_bytes(), base_bytes + shared_len);
    // Cloning the same FontData adds 0 retained bytes.
    let _ = service
        .registry
        .register(&mut service.fonts, shared.clone())
        .unwrap();
    assert_eq!(service.registry.retained_bytes(), base_bytes + shared_len);
    // A separate heap allocation with identical content is accounted separately.
    let distinct_copy = FontData::from_owned(shared.bytes().to_vec());
    let _ = service
        .registry
        .register(&mut service.fonts, distinct_copy)
        .unwrap();
    assert_eq!(
        service.registry.retained_bytes(),
        base_bytes + shared_len * 2
    );
    // Repeated FontData::from_static over the same static slice is counted once.
    let _ = service
        .registry
        .register(
            &mut service.fonts,
            FontData::from_static(pert_ui_noto::SANS),
        )
        .unwrap();
    let after_noto = service.registry.retained_bytes();
    assert_eq!(
        after_noto,
        base_bytes + shared_len * 2 + pert_ui_noto::SANS.len()
    );
    let _ = service
        .registry
        .register(
            &mut service.fonts,
            FontData::from_static(pert_ui_noto::SANS),
        )
        .unwrap();
    assert_eq!(service.registry.retained_bytes(), after_noto);

    // FontSource::fixed deduplicates shared FontData across body and monospace.
    let source = FontSource::fixed(shared.clone(), shared.clone()).unwrap();
    let fixed_service = TextService::with_test_source(&source).unwrap();
    assert_eq!(
        fixed_service.registry.retained_bytes(),
        fonts::MATERIAL_ICONS.len() + shared_len
    );

    // FontSource::fixed_families validation (empty, duplicate, invalid final face).
    let bold = synthetic_face(700, 5, false, 600, None);
    assert_eq!(
        FontSource::fixed_families([], [shared.clone()]).unwrap_err(),
        FontError::EmptyFamily
    );
    assert_eq!(
        FontSource::fixed_families([shared.clone()], []).unwrap_err(),
        FontError::EmptyFamily
    );
    assert_eq!(
        FontSource::fixed_families(
            [shared.clone(), bold.clone(), shared.clone()],
            [shared.clone()]
        )
        .unwrap_err(),
        FontError::DuplicateFace {
            first: 0,
            second: 2
        }
    );
    assert_eq!(
        FontSource::fixed_families(
            [shared.clone(), FontData::from_owned(b"bad".to_vec())],
            [shared.clone()]
        )
        .unwrap_err(),
        FontError::InvalidData
    );
    let multi_source =
        FontSource::fixed_families([shared.clone(), bold.clone()], [shared.clone()]).unwrap();
    let multi_service = TextService::with_test_source(&multi_source).unwrap();
    assert_eq!(
        multi_service.registry.retained_bytes(),
        fonts::MATERIAL_ICONS.len() + shared_len + bold.bytes().len()
    );

    // 2. MAX_CUSTOM_FAMILIES boundary (256).
    let mut fam_service = TextService::with_test_source(&FontSource::none()).unwrap();
    for _ in 0..crate::FontManager::MAX_CUSTOM_FAMILIES {
        let _ = fam_service
            .registry
            .register(&mut fam_service.fonts, shared.clone())
            .unwrap();
    }
    let fam_faces_before = fam_service.registry.faces.len();
    let fam_families_before = fam_service.registry.families.len();
    let fam_names_before = fam_service.fonts.collection.family_names().count();
    assert_eq!(
        fam_service
            .registry
            .register(&mut fam_service.fonts, shared.clone()),
        Err(FontError::TooLarge)
    );
    assert_eq!(
        fam_service
            .registry
            .register_family(&mut fam_service.fonts, vec![shared.clone()]),
        Err(FontError::TooLarge)
    );
    assert_eq!(fam_service.registry.faces.len(), fam_faces_before);
    assert_eq!(fam_service.registry.families.len(), fam_families_before);
    assert_eq!(
        fam_service.fonts.collection.family_names().count(),
        fam_names_before
    );

    // 3. MAX_CUSTOM_FACES boundary (1024), reached before MAX_CUSTOM_FAMILIES (256).
    let mut face_service = TextService::with_test_source(&FontSource::none()).unwrap();
    let eight_weights: Vec<FontData> = (1..=8)
        .map(|i| synthetic_face(i * 100, 5, false, 500, None))
        .collect();
    for _ in 0..127 {
        let _ = face_service
            .registry
            .register_family(&mut face_service.fonts, eight_weights.clone())
            .unwrap();
    }
    // 127 * 8 = 1016 custom faces; add 4 more to reach 1020.
    let _ = face_service
        .registry
        .register_family(&mut face_service.fonts, eight_weights[..4].to_vec())
        .unwrap();
    let before_limit = (
        face_service.registry.faces.len(),
        face_service.registry.families.len(),
        face_service.fonts.collection.family_names().count(),
    );
    // 1020 + 5 = 1025 > MAX_CUSTOM_FACES: rejected atomically.
    assert_eq!(
        face_service
            .registry
            .register_family(&mut face_service.fonts, eight_weights[..5].to_vec()),
        Err(FontError::TooLarge)
    );
    assert_eq!(
        (
            face_service.registry.faces.len(),
            face_service.registry.families.len(),
            face_service.fonts.collection.family_names().count(),
        ),
        before_limit
    );
    // 1020 + 4 = 1024: succeeds at exact boundary.
    let _ = face_service
        .registry
        .register_family(&mut face_service.fonts, eight_weights[..4].to_vec())
        .unwrap();
    // 1024 + 1 = 1025: rejected.
    assert_eq!(
        face_service
            .registry
            .register(&mut face_service.fonts, shared.clone()),
        Err(FontError::TooLarge)
    );

    // 4. MAX_TOTAL_BYTES boundary (64 MiB) with exact-fit and shared-clone check.
    let mut byte_service = TextService::with_test_source(&FontSource::none()).unwrap();
    let chunk_size = 15 * 1024 * 1024;
    let mut chunks = Vec::new();
    for i in 0..4 {
        let chunk = synthetic_face(400 + i * 10, 5, false, 500, Some(chunk_size));
        let _ = byte_service
            .registry
            .register(&mut byte_service.fonts, chunk.clone())
            .unwrap();
        chunks.push(chunk);
    }
    let remaining = crate::FontManager::MAX_TOTAL_BYTES - byte_service.registry.retained_bytes();
    // One byte past MAX_TOTAL_BYTES is rejected atomically.
    let too_big = synthetic_face(500, 5, false, 500, Some(remaining + 1));
    let bytes_before = (
        byte_service.registry.faces.len(),
        byte_service.registry.families.len(),
        byte_service.registry.retained_bytes(),
        byte_service.fonts.collection.family_names().count(),
    );
    assert_eq!(
        byte_service
            .registry
            .register(&mut byte_service.fonts, too_big),
        Err(FontError::TooLarge)
    );
    assert_eq!(
        (
            byte_service.registry.faces.len(),
            byte_service.registry.families.len(),
            byte_service.registry.retained_bytes(),
            byte_service.fonts.collection.family_names().count(),
        ),
        bytes_before
    );
    // Exact remaining bytes succeeds.
    let exact_fit = synthetic_face(510, 5, false, 500, Some(remaining));
    let _ = byte_service
        .registry
        .register(&mut byte_service.fonts, exact_fit)
        .unwrap();
    assert_eq!(
        byte_service.registry.retained_bytes(),
        crate::FontManager::MAX_TOTAL_BYTES
    );
    // A shared clone of an already-retained chunk still succeeds at the byte limit.
    let _ = byte_service
        .registry
        .register(&mut byte_service.fonts, chunks[0].clone())
        .unwrap();
    // Any brand-new allocation fails with TooLarge.
    assert_eq!(
        byte_service.registry.register(
            &mut byte_service.fonts,
            synthetic_face(520, 5, false, 500, None)
        ),
        Err(FontError::TooLarge)
    );
}

#[test]
fn registration_rejects_unreadable_outlines_atomically() {
    fn find_table_entry(bytes: &[u8], tag: [u8; 4]) -> usize {
        let count = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
        (0..count)
            .map(|i| 12 + i * 16)
            .find(|&pos| bytes[pos..pos + 4] == tag)
            .expect("expected SFNT table")
    }

    // 1. TrueType font with `loca` renamed to `locb`: table directory stays
    // sorted and `glyf`/`cmap`/`name` remain readable to swash/fontique,
    // while skrifa cannot open its outline collection.
    let regular = synthetic_face(400, 5, false, 500, None);
    let bold = synthetic_face(700, 5, false, 650, None);
    let mut missing_loca_bytes = regular.bytes().to_vec();
    let loca_entry = find_table_entry(&missing_loca_bytes, *b"loca");
    missing_loca_bytes[loca_entry..loca_entry + 4].copy_from_slice(b"locb");
    let missing_loca = FontData::from_owned(missing_loca_bytes);
    assert!(
        swash::FontRef::from_index(missing_loca.bytes(), 0)
            .and_then(|f| f.table(swash::Tag::from_be_bytes(*b"glyf")))
            .is_some(),
        "test fixture should keep a readable glyf table"
    );
    assert!(
        skrifa::Font::new(missing_loca.0.clone(), 0)
            .expect("skrifa parses outer table directory")
            .outline_glyphs()
            .source()
            .is_none(),
        "test fixture should lack a skrifa outline source"
    );

    // 2. OpenType CFF font with a truncated/corrupt `CFF ` table: swash still
    // sees the `CFF ` table tag, while skrifa cannot open its CFF outlines.
    let mut corrupt_cff_bytes = fonts::MATERIAL_ICONS.to_vec();
    let cff_entry = find_table_entry(&corrupt_cff_bytes, *b"CFF ");
    let cff_offset = u32::from_be_bytes(
        corrupt_cff_bytes[cff_entry + 8..cff_entry + 12]
            .try_into()
            .unwrap(),
    ) as usize;
    corrupt_cff_bytes[cff_entry + 12..cff_entry + 16].copy_from_slice(&2u32.to_be_bytes());
    corrupt_cff_bytes[cff_offset..cff_offset + 2].copy_from_slice(&[0xFF, 0xFF]);
    let corrupt_cff = FontData::from_owned(corrupt_cff_bytes);
    assert!(
        swash::FontRef::from_index(corrupt_cff.bytes(), 0)
            .and_then(|f| f.table(swash::Tag::from_be_bytes(*b"CFF ")))
            .is_some(),
        "test fixture should keep a readable CFF table entry"
    );
    assert!(
        skrifa::Font::new(corrupt_cff.0.clone(), 0)
            .expect("skrifa parses outer table directory")
            .outline_glyphs()
            .source()
            .is_none(),
        "test fixture should lack a skrifa CFF outline source"
    );

    let mut service = TextService::new().unwrap();
    let snapshot = |service: &mut TextService| {
        let names: Vec<String> = service
            .fonts
            .collection
            .family_names()
            .map(str::to_owned)
            .collect();
        (
            service.registry.faces.len(),
            service.registry.families.len(),
            service.registry.retained_bytes(),
            names,
            FONT_ROLES.map(|r| {
                service
                    .registry
                    .default_family_id(&mut service.fonts, r)
                    .unwrap()
            }),
        )
    };
    let before = snapshot(&mut service);

    for bad in [missing_loca, corrupt_cff] {
        assert_eq!(
            FontSource::fixed(bad.clone(), regular.clone()).unwrap_err(),
            FontError::InvalidData
        );
        assert_eq!(
            FontSource::fixed(regular.clone(), bad.clone()).unwrap_err(),
            FontError::InvalidData
        );
        assert_eq!(
            FontSource::fixed_families(
                [regular.clone(), bold.clone(), bad.clone()],
                [regular.clone()]
            )
            .unwrap_err(),
            FontError::InvalidData
        );
        assert_eq!(
            service.registry.register(&mut service.fonts, bad.clone()),
            Err(FontError::InvalidData)
        );
        assert_eq!(snapshot(&mut service), before);
        assert_eq!(
            service
                .registry
                .register_family(&mut service.fonts, vec![regular.clone(), bold.clone(), bad]),
            Err(FontError::InvalidData)
        );
        assert_eq!(snapshot(&mut service), before);
    }
}

#[test]
fn shutdown_releases_fixed_source_font_data_even_with_surviving_signal() {
    for initialize_service in [false, true] {
        let body = synthetic_face(400, 5, false, 500, None);
        let mono = synthetic_face(400, 5, false, 600, None);
        let body_weak = Arc::downgrade(&body.0);
        let mono_weak = Arc::downgrade(&mono.0);
        let source = FontSource::fixed(body, mono).unwrap();

        let mut ui = crate::Runtime::with_fonts(source);
        let keep = ui.signal(42_u32);
        if initialize_service {
            let _ = ui.fonts().default_font(FontRole::Body).unwrap();
        }
        assert!(
            body_weak.upgrade().is_some() && mono_weak.upgrade().is_some(),
            "source bytes stay alive while runtime is active (initialized={initialize_service})"
        );

        ui.shutdown();
        assert!(
            body_weak.upgrade().is_none() && mono_weak.upgrade().is_none(),
            "shutdown must release fixed-source FontData even while a Signal keeps Shared alive (initialized={initialize_service})"
        );
        assert_eq!(keep.get(), Err(RuntimeError::Closed));
    }
}

#[test]
fn unbounded_family_iterators_fail_fast_with_too_large() {
    let face = synthetic_face(400, 5, false, 500, None);
    assert_eq!(
        FontSource::fixed_families(std::iter::repeat(face.clone()), [face.clone()]).unwrap_err(),
        FontError::TooLarge
    );
    assert_eq!(
        FontSource::fixed_families([face.clone()], std::iter::repeat(face.clone())).unwrap_err(),
        FontError::TooLarge
    );

    let mut ui = crate::Runtime::with_fonts(FontSource::none());
    let fonts = ui.fonts();
    assert_eq!(
        fonts.register_family(std::iter::repeat(face.clone())),
        Err(RuntimeError::Font(FontError::TooLarge))
    );
    ui.shutdown();
    assert_eq!(
        fonts.register_family(std::iter::repeat(face)),
        Err(RuntimeError::Closed)
    );
}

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
