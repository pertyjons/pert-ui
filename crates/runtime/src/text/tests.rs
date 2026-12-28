use super::{
    MAX_FONT_PIXELS,
    cache::{CACHE_BYTES, Key, PHASE_LINE_ENTRIES, PhaseLineKey},
    coverage::{PlacedGlyph, RasterPass, raster_signature},
    fallback,
    icons::Icon,
    layout::TextLayout,
    prepared,
    rich::{RichText, TextSpan},
    service::{TextRequest, TextService},
    style::TextStyle,
};
use crate::MaskImage;
use std::sync::Arc;
fn image(layout: &TextLayout) -> &MaskImage {
    &layout.parts.first().unwrap().image
}

#[test]
fn phase_cache_reuses_visible_rows_across_vertical_scroll_phases()
-> Result<(), Box<dyn std::error::Error>> {
    let mut service = TextService::new()?;
    let layouts = (0..60)
        .map(|row| {
            service.prepare(
                &format!("Hamburgefonts 0123456789 — Il1 O0 row {row}"),
                None,
                0.9,
                TextStyle::Body,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut warmed = Vec::new();
    for y_phase in 0..4 {
        for layout in &layouts {
            warmed.push(service.phase_parts(layout, [0, y_phase])?);
        }
    }
    for y_phase in 0..4 {
        for (row, layout) in layouts.iter().enumerate() {
            let cached = service.phase_parts(layout, [0, y_phase])?;
            assert!(Arc::ptr_eq(&cached, &warmed[y_phase as usize * 60 + row]));
        }
    }
    assert!(service.phase_lines.bytes <= CACHE_BYTES);
    Ok(())
}

#[test]
#[ignore = "opt-in release-profile measurement of phase-cache reuse"]
fn phase_cache_scroll_profile() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};

    for scale in [0.75, 0.9, 1.25] {
        for rows in [20, 60, 100] {
            for (motion, phases) in [("vertical", 4usize), ("two-axis", 16usize)] {
                let mut service = TextService::new()?;
                let layouts = (0..rows)
                    .map(|row| {
                        service.prepare(
                            &format!("Hamburgefonts 0123456789 — Il1 O0 row {row}"),
                            None,
                            scale,
                            TextStyle::Body,
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let mut samples = Vec::with_capacity(32);
                let mut hits = 0usize;
                let mut misses = 0usize;
                let mut evictions = 0usize;
                let mut peak_line_bytes = 0usize;
                let mut peak_glyph_bytes = 0usize;
                for frame in 0..(phases + 32) {
                    let step = frame % phases;
                    let phase = if phases == 4 {
                        [0, step as u8]
                    } else {
                        [(step % 4) as u8, (step / 4) as u8]
                    };
                    let start = Instant::now();
                    for layout in &layouts {
                        let key = PhaseLineKey {
                            signature: layout.signature.clone(),
                            scale: layout.scale.to_bits(),
                            phase,
                            canvas_origin: [layout.canvas[0], layout.canvas[1]],
                        };
                        let hit = service.phase_lines.peek(&key).is_some();
                        let before = service.phase_lines.len();
                        let parts = service.phase_parts(layout, phase)?;
                        std::hint::black_box(parts);
                        if frame >= phases {
                            if hit {
                                hits += 1;
                            } else {
                                misses += 1;
                                if service.phase_lines.peek(&key).is_some() {
                                    evictions += before + 1 - service.phase_lines.len();
                                }
                            }
                        }
                    }
                    if frame >= phases {
                        samples.push(start.elapsed());
                    }
                    peak_line_bytes = peak_line_bytes.max(service.phase_lines.bytes);
                    peak_glyph_bytes = peak_glyph_bytes.max(service.phase_glyphs.bytes);
                    assert!(service.phase_lines.bytes <= CACHE_BYTES);
                    assert!(service.phase_glyphs.bytes <= CACHE_BYTES);
                    assert!(service.phase_lines.len() <= PHASE_LINE_ENTRIES);
                    assert!(service.phase_glyphs.len() <= 4096);
                }
                samples.sort_unstable();
                let percentile =
                    |rank: usize| -> Duration { samples[(samples.len() - 1) * rank / 100] };
                println!(
                    "phase cache scale={scale:.2} rows={rows} motion={motion}: hit={hits} miss={misses} evict={evictions}, line={peak_line_bytes} B/{} entries, glyph={peak_glyph_bytes} B/{} entries, update median/p95={}/{} us",
                    service.phase_lines.len(),
                    service.phase_glyphs.len(),
                    percentile(50).as_micros(),
                    percentile(95).as_micros(),
                );
            }
        }
    }
    Ok(())
}

#[test]
fn width_changes_reuse_identical_rasters_but_reflow_matches_fresh_preparation() {
    let mut service = TextService::new().unwrap();
    for scale in [1.0, 1.25, 2.0] {
        for style in [TextStyle::Body, TextStyle::Monospace] {
            let first = service
                .prepare("Count: 42", Some(180.0), scale, style)
                .unwrap();
            let wider = service
                .prepare("Count: 42", Some(220.0), scale, style)
                .unwrap();
            assert_eq!(
                image(&first).pixels().as_ptr(),
                image(&wider).pixels().as_ptr()
            );
            for text in [
                "A longer label with several words",
                "Åäö e\u{301} ffi",
                "abc אבג 123",
                "אבג 123",
                "a\n\nb  ",
                "",
            ] {
                let mut fresh = TextService::new().unwrap();
                for width in [220.0, 80.0, 81.0, 20.0, 0.0, 180.0] {
                    let actual = service.prepare(text, Some(width), scale, style).unwrap();
                    // Empty the comparison cache so equivalence cannot mask stale reuse.
                    fresh.cache.clear();
                    let expected = fresh.prepare(text, Some(width), scale, style).unwrap();
                    assert_eq!(actual.size(), expected.size());
                    assert_eq!(
                        actual.parts.first().map(|p| &p.image).map(|i| (
                            i.width(),
                            i.height(),
                            i.pixels()
                        )),
                        expected.parts.first().map(|p| &p.image).map(|i| (
                            i.width(),
                            i.height(),
                            i.pixels()
                        ))
                    );
                }
            }
            let narrow = service
                .prepare("Count: 42", Some(30.0), scale, style)
                .unwrap();
            assert!(narrow.size().height() > first.size().height());
        }
    }
}
#[test]
fn sizes_above_the_raster_limit_lower_the_scale_instead_of_failing() {
    let mut service = TextService::new().unwrap();
    let reads = crate::runtime::Roles::default();
    // A plain 200-pixel label at scale 2 rasterizes at 256 pixels.
    let plain = service
        .prepare_plain(
            "Aa",
            TextRequest::new(TextStyle::Body, 200.0, &reads).scale(2.0),
        )
        .unwrap();
    assert_eq!(plain.scale, (MAX_FONT_PIXELS / 200.0) as f32);
    let limit = service
        .prepare_plain(
            "Aa",
            TextRequest::new(TextStyle::Body, 128.0, &reads).scale(2.0),
        )
        .unwrap();
    assert_eq!(limit.scale, 2.0, "exactly at the limit keeps the scale");
    // The largest rich span decides, even when the style's size is small.
    let content = RichText::new()
        .text("a")
        .span(TextSpan::new("B").size(crate::Length::new(400.0).unwrap()));
    let rich = service
        .prepare_rich(
            &content,
            TextRequest::new(TextStyle::Body, 14.0, &reads).scale(1.0),
        )
        .unwrap();
    assert_eq!(rich.scale, (MAX_FONT_PIXELS / 400.0) as f32);
    // Logical size tracks the text, not its raster: about 400 * 1.4 tall.
    assert!(
        (rich.size().height() - 560.0).abs() < 60.0,
        "{:?}",
        rich.size()
    );
    let again = service
        .prepare_rich(
            &content,
            TextRequest::new(TextStyle::Body, 14.0, &reads).scale(3.0),
        )
        .unwrap();
    assert!(
        Arc::ptr_eq(&rich.parts, &again.parts),
        "scales above the limit share one preparation"
    );
}
#[test]
fn cache_budget_and_entry_limit_include_owned_metadata() {
    let mut service = TextService::new().unwrap();
    let live = service
        .prepare("Keep alive", Some(180.0), 1.0, TextStyle::Body)
        .unwrap();
    let pixels = image(&live).pixels().to_vec();
    for index in 0..prepared::TEXT_ENTRIES + 12 {
        service
            .prepare(&format!("Label {index}"), Some(180.0), 1.0, TextStyle::Body)
            .unwrap();
        assert!(service.cache.len() <= prepared::TEXT_ENTRIES);
        assert!(service.cache.bytes() <= CACHE_BYTES);
        assert_eq!(
            service.cache.bytes(),
            service.cache.iter().map(|entry| entry.bytes).sum()
        );
    }
    assert!(
        !service
            .cache
            .iter()
            .any(|entry| entry.key.resolved.text == "Keep alive")
    );
    assert_eq!(image(&live).pixels(), pixels);
}
#[test]
fn a_working_set_above_the_old_entry_limit_keeps_hitting() {
    let mut service = TextService::new().unwrap();
    let labels: Vec<_> = (0..1000)
        .map(|index| format!("Control {index:04}"))
        .collect();
    // Three measure passes interleaved over every label, as a wrap of a
    // thousand checkboxes measures them.
    for _ in 0..3 {
        for label in &labels {
            service
                .prepare(label, Some(180.0), 1.0, TextStyle::Body)
                .unwrap();
        }
    }
    assert_eq!(service.probe.shapings.get(), labels.len());
}
#[test]
fn measured_text_renders_its_coverage_only_when_painted() {
    let mut lazy = TextService::new().unwrap();
    lazy.probe.eager_coverage = false;
    let mut eager = TextService::new().unwrap();
    for scale in [1.0, 1.5] {
        let layout = lazy
            .prepare("Lazy coverage", Some(180.0), scale, TextStyle::Body)
            .unwrap();
        assert!(layout.parts.0.get().is_none(), "measuring renders nothing");
        let expected = eager
            .prepare("Lazy coverage", Some(180.0), scale, TextStyle::Body)
            .unwrap();
        assert_eq!(layout.size(), expected.size());
        assert_eq!(layout.ink, expected.ink);
        assert_eq!(layout.coverage_bytes, expected.coverage_bytes);
        let parts = lazy.coverage(&layout).unwrap();
        assert_eq!(parts.len(), expected.parts.len());
        for (part, expected) in parts.iter().zip(expected.parts.iter()) {
            assert_eq!(part.image, expected.image);
            assert_eq!(part.offset_px, expected.offset_px);
        }
        let again = lazy
            .prepare("Lazy coverage", Some(180.0), scale, TextStyle::Body)
            .unwrap();
        assert!(
            Arc::ptr_eq(&lazy.coverage(&again).unwrap(), &parts),
            "the cached layout shares the rendered coverage"
        );
    }
}
#[test]
fn measured_placements_equal_rendered_placements() {
    let mut service = TextService::new().unwrap();
    let reads = crate::runtime::Roles::default();
    let texts = [
        "Hamburgefonts 0123456789 — Il1 O0 ,.;:!?'\"()[]{}",
        "abc אבג 123 ﻼ",
        "WAVE fi fl ffi Tj Ty Yo",
        "jgpqy ÅÄÖ åäö ß Ñ ç",
    ];
    for style in [TextStyle::Body, TextStyle::Heading, TextStyle::Monospace] {
        for scale in [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            for text in texts {
                let content = RichText::new()
                    .icon(Icon::Close)
                    .gap()
                    .text(text)
                    .icon(Icon::Settings);
                for content in [RichText::from(text), content] {
                    let request = TextRequest::new(style, style.pixels(), &reads)
                        .width(Some(160.0))
                        .scale(scale)
                        .inline(16.0, 6.0);
                    let resolved = service.resolve(&content, request).unwrap();
                    let key = Key {
                        resolved,
                        width: Some(160.0),
                        scale,
                        fallback_generation: service.registry.fallback_generation(),
                    };
                    let mut budget = fallback::FallbackBudget::new();
                    let shaped = service
                        .shape(&key, parley::BaseDirection::Auto, &mut budget)
                        .unwrap();
                    let layout = shaped.layout;
                    let canvas = [layout.width().ceil() as i64, layout.height().ceil() as i64];
                    let signature = raster_signature(&key.resolved, &layout, canvas);
                    let (measured, measured_bounds) = service
                        .rasterize_glyphs(&layout, &signature, RasterPass::Bounds)
                        .unwrap();
                    let (rendered, rendered_bounds) = service
                        .rasterize_glyphs(&layout, &signature, RasterPass::Coverage)
                        .unwrap();
                    let context = format!("{text:?} {style:?} at {scale}");
                    assert_eq!(measured_bounds, rendered_bounds, "{context}");
                    assert_eq!(measured.len(), rendered.len(), "{context}");
                    for (m, r) in measured.iter().zip(&rendered) {
                        assert_eq!((m.x, m.y, m.brush), (r.x, r.y, r.brush), "{context}");
                        let place = |g: &PlacedGlyph| {
                            let p = g.image.placement;
                            (p.left, p.top, p.width, p.height)
                        };
                        assert_eq!(place(m), place(r), "{context}");
                    }
                }
            }
        }
    }
}
#[test]
fn a_hit_refreshes_the_entry_before_eviction() {
    let mut service = TextService::new().unwrap();
    service
        .prepare("Keep alive", None, 1.0, TextStyle::Body)
        .unwrap();
    for index in 0..prepared::TEXT_ENTRIES + 12 {
        service
            .prepare("Keep alive", None, 1.0, TextStyle::Body)
            .unwrap();
        service
            .prepare(&format!("Label {index}"), None, 1.0, TextStyle::Body)
            .unwrap();
    }
    assert!(
        service
            .cache
            .iter()
            .any(|entry| entry.key.resolved.text == "Keep alive"),
        "the most recently used entry survives eviction"
    );
    assert!(
        !service
            .cache
            .iter()
            .any(|entry| entry.key.resolved.text == "Label 0"),
        "the least recently used entry is evicted"
    );
}
#[test]
fn invalid_geometry_asks_no_font_source() {
    let mut service = TextService::with_test_source(&crate::FontSource::none()).unwrap();
    let reads = crate::runtime::Roles::default();
    let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
    let geometry = crate::TextError::Geometry;
    assert_eq!(
        service
            .prepare_plain("x", request.width(Some(-1.0)))
            .unwrap_err(),
        geometry.into()
    );
    assert_eq!(
        service
            .fit_plain("x", request, -1.0, crate::TextOverflow::Ellipsis)
            .unwrap_err(),
        geometry.into()
    );
    let sizeless = TextRequest::new(TextStyle::Body, f32::NAN, &reads);
    assert_eq!(
        service.prepare_plain("x", sizeless).unwrap_err(),
        geometry.into()
    );
    let direction = crate::ParagraphDirection::Auto;
    assert_eq!(
        service
            .paragraph("x", request.width(Some(-1.0)), direction)
            .unwrap_err(),
        geometry.into()
    );
}
