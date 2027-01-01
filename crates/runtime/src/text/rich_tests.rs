use super::{
    MAX_SIDE,
    cache::LruCache,
    coverage::{MaskPart, RasterPass},
    error::TextError,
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

mod decorations;
mod registration;
mod styles;
mod truncation;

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
/// Prepares unwrapped plain text at 14 logical pixels and scale one.
fn prepare(service: &mut TextService, text: &str, format: impl Into<TextFormat>) -> TextLayout {
    let reads = crate::runtime::Roles::default();
    service
        .prepare_plain(text, TextRequest::new(format, 14.0, &reads))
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
