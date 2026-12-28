//! Deterministic unit tests for `FontDiscovery`, lazy role resolution,
//! `.notdef` & covered-blank cluster fallback, session budgets and caches.

use super::*;
use crate::{
    RuntimeError,
    host::{
        DiscoveredFamily, FallbackDiscovery, FontDiscovery, FontDiscoveryError,
        FontDiscoveryRequest,
    },
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

/// Builds a minimal valid TrueType font covering `' '..='~'` plus optional
/// `extra_char` (with real outline ink unless `extra_blank` is `true`) and an
/// optional extra SFNT table (such as `b"sbix"` or `b"CBDT"`).
fn build_synthetic_font(
    extra_char: Option<(char, bool)>,
    extra_table: Option<(&[u8; 4], Vec<u8>)>,
    ascii_advance: u16,
) -> FontData {
    let be = |values: &[i32]| -> Vec<u8> {
        values
            .iter()
            .flat_map(|v| (*v as u16).to_be_bytes())
            .collect()
    };
    let mut chars: Vec<(char, bool)> = (' '..='~').map(|c| (c, c == ' ')).collect();
    if let Some((ch, blank)) = extra_char {
        assert!(!chars.iter().any(|(c, _)| *c == ch));
        chars.push((ch, blank));
    }
    // Glyph 0 (.notdef) has a visible box contour so `.notdef` is drawable.
    let mut metrics = be(&[500, 0]);
    let mut glyphs = Vec::new();
    let mut offsets = Vec::new();
    offsets.extend(0u32.to_be_bytes());
    // Drawable `.notdef` box
    glyphs.extend(be(&[1, 50, 0, 450, 650, 3, 0]));
    glyphs.extend([1; 4]);
    glyphs.extend(be(&[50, 0, 400, 0, 0, 650, -400, 0]));
    offsets.extend((glyphs.len() as u32).to_be_bytes());

    let mut widest = 500;
    for &(c, blank) in &chars {
        let width = i32::from(if c == 'A' { ascii_advance } else { 500 });
        widest = widest.max(width);
        metrics.extend(be(&[width, 0]));
        if !blank {
            glyphs.extend(be(&[1, 0, 0, width, 700, 3, 0]));
            glyphs.extend([1; 4]);
            glyphs.extend(be(&[0, 0, width, 0, 0, 700, -width, 0]));
        }
        offsets.extend((glyphs.len() as u32).to_be_bytes());
    }

    // Build format 4 cmap with segments: ASCII (0x20..=0x7E), optional single
    // extra BMP char, plus 0xFFFF sentinel.
    let mut segs: Vec<(u16, u16, i16)> = vec![(0x0020, 0x007E, 1 - 0x0020)];
    if let Some((ch, _)) = extra_char {
        let cp = u16::try_from(u32::from(ch)).expect("BMP test char");
        let gid = (chars.len()) as i32; // 1-based after .notdef
        let delta = (gid - i32::from(cp)) as i16;
        segs.push((cp, cp, delta));
    }
    segs.sort_by_key(|s| s.0);
    segs.push((0xFFFF, 0xFFFF, 1));
    let seg_count = segs.len() as u16;
    let seg_count_x2 = seg_count * 2;
    let mut search_range = 2u16;
    let mut entry_selector = 0u16;
    while search_range * 2 <= seg_count_x2 {
        search_range *= 2;
        entry_selector += 1;
    }
    let range_shift = seg_count_x2 - search_range;
    let subtable_len = 16 + seg_count * 8;
    let mut cmap = be(&[
        0,
        1, // version 0, 1 encoding record
        3,
        1, // platform 3, encoding 1 (Unicode BMP)
        0,
        12, // offset 12
        4,  // format 4
        i32::from(subtable_len),
        0, // language
        i32::from(seg_count_x2),
        i32::from(search_range),
        i32::from(entry_selector),
        i32::from(range_shift),
    ]);
    for &(_, end, _) in &segs {
        cmap.extend(end.to_be_bytes());
    }
    cmap.extend(0u16.to_be_bytes()); // reservedPad
    for &(start, _, _) in &segs {
        cmap.extend(start.to_be_bytes());
    }
    for &(_, _, delta) in &segs {
        cmap.extend(delta.to_be_bytes());
    }
    for _ in &segs {
        cmap.extend(0u16.to_be_bytes()); // idRangeOffset
    }

    let count = chars.len() as i32 + 1;
    let mut os2 = vec![0u8; 78];
    os2[4..6].copy_from_slice(&400u16.to_be_bytes());
    os2[6..8].copy_from_slice(&5u16.to_be_bytes());
    os2[62..64].copy_from_slice(&0x0040u16.to_be_bytes());

    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"OS/2", os2),
        (b"cmap", cmap),
        (b"glyf", glyphs),
        (
            b"head",
            be(&[
                1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, widest,
                700, 0, 8, 2, 1, 0,
            ]),
        ),
        (
            b"hhea",
            be(&[
                1, 0, 800, -200, 0, widest, 0, 0, widest, 1, 0, 0, 0, 0, 0, 0, 0, count,
            ]),
        ),
        (b"hmtx", metrics),
        (b"loca", offsets),
        (
            b"maxp",
            be(&[1, 0, count, 4, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]),
        ),
        (b"name", be(&[0, 0, 6])),
        (
            b"post",
            be(&[3, 0, 0, 0, -100, 50, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        ),
    ];
    if let Some((tag, data)) = extra_table {
        tables.push((tag, data));
    }
    tables.sort_by_key(|(tag, _)| **tag);

    let n = tables.len() as u16;
    let mut sr = 16u16;
    let mut es = 0u16;
    while sr * 2 <= n * 16 {
        sr *= 2;
        es += 1;
    }
    let mut font = be(&[
        1,
        0,
        i32::from(n),
        i32::from(sr),
        i32::from(es),
        i32::from(n * 16 - sr),
    ]);
    let mut offset = (12 + tables.len() * 16) as u32;
    for (tag, data) in &tables {
        font.extend_from_slice(*tag);
        font.extend_from_slice(&0u32.to_be_bytes());
        font.extend_from_slice(&offset.to_be_bytes());
        font.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += (data.len() as u32 + 3) & !3;
    }
    for (_, data) in &tables {
        font.extend_from_slice(data);
        font.resize((font.len() + 3) & !3, 0);
    }
    FontData::from_owned(font)
}

#[derive(Debug, Default)]
struct MockLog {
    factory_calls: AtomicUsize,
    role_calls: Mutex<Vec<FontRole>>,
    fallback_calls: Mutex<Vec<String>>,
}

#[derive(Debug)]
struct ScriptedDiscovery {
    log: Arc<MockLog>,
    body: Option<DiscoveredFamily>,
    mono: Option<DiscoveredFamily>,
    fallbacks: Vec<(char, DiscoveredFamily)>,
    exhaust_budget: bool,
    role_error: Option<FontDiscoveryError>,
}

impl FontDiscovery for ScriptedDiscovery {
    fn role(&mut self, role: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
        self.log.role_calls.lock().unwrap().push(role);
        if let Some(err) = &self.role_error {
            return Err(err.clone());
        }
        Ok(match role {
            FontRole::Body | FontRole::Heading => self.body.clone(),
            FontRole::Monospace => self.mono.clone(),
        })
    }

    fn fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        self.log
            .fallback_calls
            .lock()
            .unwrap()
            .push(request.text().to_owned());
        if self.exhaust_budget {
            return Ok(FallbackDiscovery::budget_exhausted(
                request.candidate_budget(),
            ));
        }
        let mut checked = 0;
        for (ch, family) in &self.fallbacks {
            if request.rejected_families().contains(&family.id()) {
                continue;
            }
            checked += 1;
            if checked > request.candidate_budget() {
                return Ok(FallbackDiscovery::budget_exhausted(checked - 1));
            }
            if request.text().contains(*ch) {
                return Ok(FallbackDiscovery::found(family.clone(), checked));
            }
        }
        Ok(FallbackDiscovery::not_found(checked))
    }
}

#[test]
fn lazy_discovery_stays_dormant_for_icons_overrides_and_cloned_sources() {
    let log = Arc::new(MockLog::default());
    let log_factory = Arc::clone(&log);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let mono = DiscoveredFamily::new(2, [build_synthetic_font(None, None, 600)]).unwrap();
    let source = FontSource::with_discovery(move || {
        log_factory.factory_calls.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&log_factory),
            body: Some(body.clone()),
            mono: Some(mono.clone()),
            fallbacks: Vec::new(),
            exhaust_budget: false,
            role_error: None,
        }))
    });

    // Runtime construction never calls factory.
    let ui = crate::Runtime::with_fonts(source.clone());
    assert_eq!(log.factory_calls.load(Ordering::SeqCst), 0);

    // Custom registration + overriding Body & Monospace never triggers discovery!
    let custom = ui
        .fonts()
        .register(FontData::from_static(pert_ui_noto::SANS))
        .unwrap();
    ui.fonts()
        .set_default(FontRole::Body, custom.clone())
        .unwrap();
    ui.fonts().set_default(FontRole::Monospace, custom).unwrap();
    assert_eq!(log.factory_calls.load(Ordering::SeqCst), 0);
    assert!(log.role_calls.lock().unwrap().is_empty());

    // Icon-only service with discovery never triggers discovery.
    let mut service = TextService::with_test_source(&source).unwrap();
    let icon_layout = service
        .prepare_rich(
            &RichText::new().icon(Icon::Add),
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default())
                .inline(16.0, 4.0),
        )
        .unwrap();
    assert!(icon_layout.size().width() > 0.0);
    assert_eq!(log.factory_calls.load(Ordering::SeqCst), 0);

    // Explicit-font text fully covered by that font never triggers discovery.
    let explicit = service
        .registry
        .register(&mut service.fonts, build_synthetic_font(None, None, 500))
        .unwrap();
    let _ = service
        .prepare_rich(
            &RichText::new().span(TextSpan::new("Hello 123").font(explicit)),
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
        )
        .unwrap();
    assert_eq!(log.factory_calls.load(Ordering::SeqCst), 0);

    // Heading resolves Body only, never Monospace.
    let heading = service
        .registry
        .default_family_id(&mut service.fonts, FontRole::Heading)
        .unwrap();
    assert!(heading.is_some());
    assert_eq!(log.factory_calls.load(Ordering::SeqCst), 1);
    assert_eq!(*log.role_calls.lock().unwrap(), vec![FontRole::Body]);

    // A second runtime from a cloned FontSource gets its own independent session.
    let ui2 = crate::Runtime::with_fonts(source);
    assert!(ui2.fonts().default_font(FontRole::Monospace).is_ok());
    assert_eq!(log.factory_calls.load(Ordering::SeqCst), 2);
}

#[test]
fn empty_partial_and_erroring_discovery_keep_typed_errors_and_atomic_reset() {
    // 1. Factory failure returns FontDiscoveryError::Unavailable (not NoFont).
    let failing =
        FontSource::with_discovery(|| Err(FontDiscoveryError::Unavailable("tripwire".to_owned())));
    let ui = crate::Runtime::with_fonts(failing);
    assert_eq!(
        ui.fonts().default_font(FontRole::Body).unwrap_err(),
        RuntimeError::Font(FontError::Discovery(FontDiscoveryError::Unavailable(
            "tripwire".to_owned()
        )))
    );

    // 2. Partial roles: Body present, Monospace absent -> NoFont for Monospace.
    let log = Arc::new(MockLog::default());
    let log_factory = Arc::clone(&log);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let partial = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&log_factory),
            body: Some(body.clone()),
            mono: None,
            fallbacks: Vec::new(),
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let ui = crate::Runtime::with_fonts(partial);
    assert!(ui.fonts().default_font(FontRole::Body).is_ok());
    assert!(ui.fonts().default_font(FontRole::Heading).is_ok());
    assert_eq!(
        ui.fonts().default_font(FontRole::Monospace).unwrap_err(),
        RuntimeError::Text(TextError::NoFont)
    );
    let mono_binding = ui
        .fonts()
        .default_font_binding(FontRole::Monospace)
        .unwrap();
    assert_eq!(mono_binding.get().unwrap(), None);

    // 3. Atomic reset_default: if discovery fails on reset, prior override stays intact!
    let fail_on_role = Arc::new(MockLog::default());
    let f_log = Arc::clone(&fail_on_role);
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&f_log),
            body: None,
            mono: None,
            fallbacks: Vec::new(),
            exhaust_budget: false,
            role_error: Some(FontDiscoveryError::Backend("boom".to_owned())),
        }))
    });
    let ui = crate::Runtime::with_fonts(source);
    let custom = ui
        .fonts()
        .register(build_synthetic_font(None, None, 500))
        .unwrap();
    ui.fonts()
        .set_default(FontRole::Body, custom.clone())
        .unwrap();
    assert_eq!(
        ui.fonts().reset_default(FontRole::Body).unwrap_err(),
        RuntimeError::Font(FontError::Discovery(FontDiscoveryError::Backend(
            "boom".to_owned()
        )))
    );
    // Override was NOT cleared on failure!
    assert_eq!(
        ui.fonts().default_font(FontRole::Body).unwrap(),
        FontFamilyId::from(custom)
    );
}

#[test]
fn notdef_cluster_fallback_works_in_text_layout_and_paragraph_layout() {
    let log = Arc::new(MockLog::default());
    let log_factory = Arc::clone(&log);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let star_fb =
        DiscoveredFamily::new(10, [build_synthetic_font(Some(('★', false)), None, 500)]).unwrap();
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&log_factory),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: vec![('★', star_fb.clone())],
            exhaust_budget: false,
            role_error: None,
        }))
    });

    let mut service = TextService::with_test_source(&source).unwrap();
    let layout = service
        .prepare("Hi ★!", None, 1.0, TextStyle::Body)
        .unwrap();
    // Every glyph in the shaped layout must be non-zero (no `.notdef`).
    let mut glyph_ids = Vec::new();
    for line in layout.shaped.lines() {
        for run in line.runs() {
            for cluster in run.clusters() {
                for g in cluster.glyphs() {
                    glyph_ids.push(g.id);
                }
            }
        }
    }
    assert!(!glyph_ids.is_empty());
    assert!(
        glyph_ids.iter().all(|&id| id != 0),
        "expected fallback to resolve ★ with zero .notdef, got {glyph_ids:?}"
    );
    assert!(layout.ink.is_some());
    assert!(service.registry.discovered_bytes() > 0);
    let calls_after_first = log.fallback_calls.lock().unwrap().len();
    assert_eq!(calls_after_first, 1);

    // Preparing a new string with ★ reuses the already-admitted fallback family on pass 0!
    let para = service
        .paragraph(
            "A ★ B",
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            ParagraphDirection::Auto,
        )
        .unwrap();
    assert_eq!(
        log.fallback_calls.lock().unwrap().len(),
        calls_after_first,
        "already-admitted fallback family should resolve without a second discovery call"
    );
    assert_eq!(
        para.selection(0, "A ★ B".len()).unwrap().byte_range(),
        0.."A ★ B".len()
    );

    // Ignorable scalars (tabs, spaces, ZWJ, VS16, soft hyphen) trigger zero fallback queries.
    let _ = service
        .prepare("A\tB \u{200D}\u{FE0F}\u{00AD}C", None, 1.0, TextStyle::Body)
        .unwrap();
    assert_eq!(log.fallback_calls.lock().unwrap().len(), calls_after_first);
}

#[test]
fn covered_blank_glyph_repairs_via_range_override_and_bitmap_color_is_rejected() {
    // 1. Bitmap-color font carrying `sbix` or `CBDT` is rejected at discovered admission.
    let log = Arc::new(MockLog::default());
    let log_factory = Arc::clone(&log);
    let sbix_font = build_synthetic_font(Some(('★', false)), Some((b"sbix", vec![0; 16])), 500);
    let cbdt_font = build_synthetic_font(Some(('★', false)), Some((b"CBDT", vec![0; 16])), 500);
    let real_body = build_synthetic_font(None, None, 500);
    let mixed_body = DiscoveredFamily::new(1, [sbix_font, cbdt_font, real_body]).unwrap();

    // 2. Covered-blank primary font maps `★` to a non-zero gid with empty `glyf`,
    //    while fallback family 20 provides real outline ink for `★`.
    let covered_blank = build_synthetic_font(Some(('★', true)), None, 500);
    let blank_body = DiscoveredFamily::new(2, [covered_blank]).unwrap();
    let drawable_star =
        DiscoveredFamily::new(20, [build_synthetic_font(Some(('★', false)), None, 500)]).unwrap();

    // First verify bitmap-color faces are filtered out while real face in the same family admits.
    let lf1 = Arc::clone(&log_factory);
    let s1 = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&lf1),
            body: Some(mixed_body.clone()),
            mono: None,
            fallbacks: Vec::new(),
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut svc1 = TextService::with_test_source(&s1).unwrap();
    let body_id = svc1
        .registry
        .default_family_id(&mut svc1.fonts, FontRole::Body)
        .unwrap()
        .unwrap();
    assert_eq!(
        svc1.registry.families[body_id.index].faces.len(),
        1,
        "sbix and CBDT faces must be filtered out at discovered admission"
    );

    // Now test covered-blank repair via range-scoped override across TextLayout & ParagraphLayout.
    let lf2 = Arc::clone(&log);
    let s2 = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&lf2),
            body: Some(blank_body.clone()),
            mono: Some(blank_body.clone()),
            fallbacks: vec![('★', drawable_star.clone())],
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut svc2 = TextService::with_test_source(&s2).unwrap();
    let layout = svc2.prepare("A★B", None, 1.0, TextStyle::Body).unwrap();
    // Collect fonts used per glyph: `★` must come from fallback (not blank_body) and have ink!
    let body_idx = svc2
        .registry
        .peek_default_family_index(FontRole::Body)
        .unwrap();
    let body_blob_ptr = svc2.registry.faces[svc2.registry.families[body_idx].faces[0]]
        .data
        .bytes()
        .as_ptr();
    // Helper verifying `★` is repaired to the fallback font with non-empty outline ink.
    let assert_star_repaired = |svc: &mut TextService, layout: &TextLayout, text: &str| {
        let mut saw_fallback_for_star = false;
        for line in layout.shaped.lines() {
            for run in line.runs() {
                let ptr = run.font().data.as_ref().as_ptr();
                for cluster in run.clusters() {
                    if text.get(cluster.text_range()) == Some("★") {
                        assert_ne!(
                            ptr, body_blob_ptr,
                            "covered-blank ★ in {text:?} must be repaired to fallback font via range override"
                        );
                        for g in cluster.glyphs() {
                            assert_ne!(g.id, 0);
                            assert!(!svc.rasterizer.is_glyph_outline_empty(
                                &run.font().data,
                                run.font().index,
                                run.font_size(),
                                &[],
                                0.0,
                                g.id as u16,
                            ));
                        }
                        saw_fallback_for_star = true;
                    }
                }
            }
        }
        assert!(saw_fallback_for_star, "missing ★ cluster in {text:?}");
    };
    assert_star_repaired(&mut svc2, &layout, "A★B");
    let calls_after_first = log.fallback_calls.lock().unwrap().len();
    assert_eq!(calls_after_first, 1);

    // Regression: a second distinct string with ★ MUST still repair
    // covered-blank ★ using the session-remembered override with zero new provider calls!
    let second = svc2.prepare("X★Y", None, 1.0, TextStyle::Body).unwrap();
    assert_star_repaired(&mut svc2, &second, "X★Y");
    assert_eq!(log.fallback_calls.lock().unwrap().len(), calls_after_first);

    // Regression: preparation after cache eviction MUST still repair ★!
    svc2.cache.clear();
    let evicted = svc2.prepare("A★B", None, 1.0, TextStyle::Body).unwrap();
    assert_star_repaired(&mut svc2, &evicted, "A★B");
    assert_eq!(log.fallback_calls.lock().unwrap().len(), calls_after_first);

    // ParagraphLayout uses the same shared `build_directed` path and MUST repair
    // ★ to a drawable outline (check actual shaped font + ink, not just raster_markers == 0).
    let para = svc2
        .paragraph(
            "A★B",
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            ParagraphDirection::Auto,
        )
        .unwrap();
    assert_eq!(para.raster_markers(), 0);
    let para_only_star = svc2
        .paragraph(
            "★",
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default()),
            ParagraphDirection::Auto,
        )
        .unwrap();
    let boxes = para_only_star
        .cluster_boxes(crate::Rect::from_size(para_only_star.size()))
        .unwrap();
    assert_eq!(boxes.len(), 1);
    assert_eq!(boxes[0].0, 0.."★".len());
    // Also verify `★` in paragraph layout used the fallback font (not blank body).
    let star_text = svc2.prepare("★", None, 1.0, TextStyle::Body).unwrap();
    assert_star_repaired(&mut svc2, &star_text, "★");
    let has_ink = star_text
        .ink
        .is_some_and(|[x0, y0, x1, y1]| (x1 - x0) > 0.0 && (y1 - y0) > 0.0);
    assert!(has_ink, "repaired ★ must produce non-empty ink bounds");
}

#[test]
fn missing_glyph_negative_cache_budget_exhaustion_and_custom_counters() {
    // 1. Definitive not_found is negative-cached and leaves graceful .notdef (no TextError::Font).
    let log = Arc::new(MockLog::default());
    let lf = Arc::clone(&log);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&lf),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: Vec::new(),
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    // Repeated identical missing clusters in one pass deduplicate to a single query!
    let _ = service
        .prepare("★ ★ ★ ★", None, 1.0, TextStyle::Body)
        .unwrap();
    assert_eq!(log.fallback_calls.lock().unwrap().len(), 1);
    // Different text containing the same missing ★ hits negative cache (0 new provider calls).
    let _ = service.prepare("B★", None, 1.0, TextStyle::Body).unwrap();
    assert_eq!(log.fallback_calls.lock().unwrap().len(), 1);

    // 2. Budget exhaustion is NOT permanently negative-cached and NOT permanently cached.
    let log2 = Arc::new(MockLog::default());
    let lf2 = Arc::clone(&log2);
    let body2 = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let exhausted_source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&lf2),
            body: Some(body2.clone()),
            mono: Some(body2.clone()),
            fallbacks: Vec::new(),
            exhaust_budget: true,
            role_error: None,
        }))
    });
    let mut svc2 = TextService::with_test_source(&exhausted_source).unwrap();
    let _ = svc2.prepare("A★", None, 1.0, TextStyle::Body).unwrap();
    assert_eq!(
        svc2.cache.len(),
        0,
        "budget-exhausted layout must not be cached"
    );
    svc2.search.next_turn();
    let _ = svc2.prepare("A★", None, 1.0, TextStyle::Body).unwrap();
    assert_eq!(
        log2.fallback_calls.lock().unwrap().len(),
        2,
        "budget exhaustion must not be permanently negative-cached"
    );

    // 3. Discovered families do NOT eat FontManager's custom family/face budgets.
    let custom_face = build_synthetic_font(None, None, 500);
    for _ in 0..crate::FontManager::MAX_CUSTOM_FAMILIES {
        let _ = service
            .registry
            .register(&mut service.fonts, custom_face.clone())
            .unwrap();
    }
    assert_eq!(
        service
            .registry
            .register(&mut service.fonts, custom_face)
            .unwrap_err(),
        FontError::TooLarge
    );
}

#[test]
fn role_error_is_latched_and_resumable_fallback_reaches_past_first_budget() {
    // 1. Role error latches so `FontDiscovery::role` is called at most once per distinct role.
    let role_calls = Arc::new(AtomicUsize::new(0));
    let rc = Arc::clone(&role_calls);
    #[derive(Debug)]
    struct FailRole(Arc<AtomicUsize>);
    impl FontDiscovery for FailRole {
        fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(FontDiscoveryError::Backend("transient".to_owned()))
        }
        fn fallback(
            &mut self,
            _: &FontDiscoveryRequest<'_>,
        ) -> Result<FallbackDiscovery, FontDiscoveryError> {
            Ok(FallbackDiscovery::not_found(0))
        }
    }
    let ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(FailRole(Arc::clone(&rc))))
    }));
    assert!(ui.fonts().default_font(FontRole::Body).is_err());
    assert!(ui.fonts().default_font(FontRole::Body).is_err());
    assert_eq!(role_calls.load(Ordering::SeqCst), 1);

    // 2. Resumable provider finds a candidate at index 35 (past the 32-candidate window).
    #[derive(Debug)]
    struct ResumableDiscovery {
        body: DiscoveredFamily,
        target: Option<DiscoveredFamily>,
        cursor: usize,
        total: usize,
        calls: Arc<AtomicUsize>,
    }
    impl FontDiscovery for ResumableDiscovery {
        fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
            Ok(Some(self.body.clone()))
        }
        fn fallback(
            &mut self,
            request: &FontDiscoveryRequest<'_>,
        ) -> Result<FallbackDiscovery, FontDiscoveryError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let mut checked = 0;
            while self.cursor < self.total {
                if checked >= request.candidate_budget() {
                    return Ok(FallbackDiscovery::budget_exhausted(checked));
                }
                let idx = self.cursor;
                self.cursor += 1;
                checked += 1;
                if idx == 35
                    && let Some(fam) = self.target.clone()
                {
                    return Ok(FallbackDiscovery::found(fam, checked));
                }
            }
            Ok(FallbackDiscovery::not_found(checked))
        }
    }

    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let star_fb =
        DiscoveredFamily::new(99, [build_synthetic_font(Some(('★', false)), None, 500)]).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let c1 = Arc::clone(&calls);
    let b1 = body.clone();
    let s_found = FontSource::with_discovery(move || {
        Ok(Box::new(ResumableDiscovery {
            body: b1.clone(),
            target: Some(star_fb.clone()),
            cursor: 0,
            total: 40,
            calls: Arc::clone(&c1),
        }))
    });
    let mut svc = TextService::with_test_source(&s_found).unwrap();
    // Call 1 exhausts the 32-candidate window (not cached).
    let _ = svc.prepare("A★", None, 1.0, TextStyle::Body).unwrap();
    assert_eq!(svc.cache.len(), 0);
    svc.search.next_turn();
    // Call 2 resumes from index 32, finds candidate 35, and caches cleanly!
    let repaired = svc.prepare("A★", None, 1.0, TextStyle::Body).unwrap();
    assert!(svc.cache.len() > 0);
    for line in repaired.shaped.lines() {
        for run in line.runs() {
            for cluster in run.clusters() {
                for g in cluster.glyphs() {
                    assert_ne!(g.id, 0, "resumed search must resolve ★ with zero .notdef");
                }
            }
        }
    }

    // 3. Exhaustive non-covering catalog terminates into negative cache on call 2.
    let miss_calls = Arc::new(AtomicUsize::new(0));
    let mc = Arc::clone(&miss_calls);
    let s_miss = FontSource::with_discovery(move || {
        Ok(Box::new(ResumableDiscovery {
            body: body.clone(),
            target: None,
            cursor: 0,
            total: 40,
            calls: Arc::clone(&mc),
        }))
    });
    let mut svc_miss = TextService::with_test_source(&s_miss).unwrap();
    let _ = svc_miss.prepare("A★", None, 1.0, TextStyle::Body).unwrap();
    svc_miss.search.next_turn();
    let _ = svc_miss.prepare("A★", None, 1.0, TextStyle::Body).unwrap();
    assert_eq!(miss_calls.load(Ordering::SeqCst), 2);
    // Third call hits negative cache: 0 additional provider calls!
    let _ = svc_miss.prepare("B★", None, 1.0, TextStyle::Body).unwrap();
    assert_eq!(miss_calls.load(Ordering::SeqCst), 2);
}

#[test]
fn multi_weight_fallback_family_preserves_regular_and_bold_in_both_orders() {
    let regular_star = build_synthetic_font_weighted(Some(('★', false)), 400, 400);
    let bold_star = build_synthetic_font_weighted(Some(('★', false)), 700, 750);
    let star_family = DiscoveredFamily::new(50, [regular_star, bold_star]).unwrap();
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();

    for bold_first in [false, true] {
        let log = Arc::new(MockLog::default());
        let lf = Arc::clone(&log);
        let b = body.clone();
        let sf = star_family.clone();
        let source = FontSource::with_discovery(move || {
            Ok(Box::new(ScriptedDiscovery {
                log: Arc::clone(&lf),
                body: Some(b.clone()),
                mono: Some(b.clone()),
                fallbacks: vec![('★', sf.clone())],
                exhaust_budget: false,
                role_error: None,
            }))
        });
        let mut svc = TextService::with_test_source(&source).unwrap();
        let reg_fmt = TextFormat::new(TextStyle::Body).with_weight(FontWeight::NORMAL);
        let bold_fmt = TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD);
        let (reg_w, bold_w) = if bold_first {
            let bw = svc
                .prepare_plain(
                    "★",
                    TextRequest::new(bold_fmt, 14.0, &crate::runtime::Roles::default()),
                )
                .unwrap()
                .size()
                .width();
            let rw = svc
                .prepare_plain(
                    "★",
                    TextRequest::new(reg_fmt, 14.0, &crate::runtime::Roles::default()),
                )
                .unwrap()
                .size()
                .width();
            (rw, bw)
        } else {
            let rw = svc
                .prepare_plain(
                    "★",
                    TextRequest::new(reg_fmt, 14.0, &crate::runtime::Roles::default()),
                )
                .unwrap()
                .size()
                .width();
            let bw = svc
                .prepare_plain(
                    "★",
                    TextRequest::new(bold_fmt, 14.0, &crate::runtime::Roles::default()),
                )
                .unwrap()
                .size()
                .width();
            (rw, bw)
        };
        assert!(
            bold_w > reg_w + 1.0,
            "bold_first={bold_first}: bold fallback width ({bold_w}) must exceed regular ({reg_w})"
        );
    }
}

fn build_synthetic_font_weighted(
    extra_char: Option<(char, bool)>,
    weight: u16,
    star_advance: u16,
) -> FontData {
    let mut data = build_synthetic_font(extra_char, None, 500)
        .as_bytes()
        .to_vec();
    // Patch OS/2 weight and hmtx advance for the last glyph (extra_char).
    let num_tables = u16::from_be_bytes([data[4], data[5]]) as usize;
    for i in 0..num_tables {
        let p = 12 + i * 16;
        let tag = &data[p..p + 4];
        let off = u32::from_be_bytes(data[p + 8..p + 12].try_into().unwrap()) as usize;
        let len = u32::from_be_bytes(data[p + 12..p + 16].try_into().unwrap()) as usize;
        if tag == b"OS/2" {
            data[off + 4..off + 6].copy_from_slice(&weight.to_be_bytes());
        } else if tag == b"hmtx" && len >= 4 {
            data[off + len - 4..off + len - 2].copy_from_slice(&star_advance.to_be_bytes());
        }
    }
    FontData::from_owned(data)
}

/// Shows "A★", prepared while it is measured or only while it is painted, and
/// counts how often and whether ★ has a glyph.
struct Star {
    paints: bool,
    prepared: Rc<Cell<usize>>,
    drawable: Rc<Cell<bool>>,
}
impl crate::Component for Star {
    fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &crate::MeasureContext<'_>,
        _: crate::Constraints,
    ) -> Result<crate::Size, RuntimeError> {
        if !self.paints {
            self.note(&cx.text("A★", None, TextStyle::Body)?);
        }
        Ok(crate::Size::new(50.0, 20.0).unwrap())
    }
    fn paint(&self, painter: &mut crate::Painter) -> Result<(), crate::DrawError> {
        if self.paints {
            self.note(&painter.text("A★", None, TextStyle::Body)?);
        }
        Ok(())
    }
}
impl Star {
    fn note(&self, layout: &TextLayout) {
        self.prepared.set(self.prepared.get() + 1);
        let missing = layout.shaped.lines().any(|line| {
            line.runs().any(|run| {
                run.clusters()
                    .any(|c| c.glyphs().any(|glyph| glyph.id == 0))
            })
        });
        self.drawable.set(!missing);
    }
}

/// Finds its font only after `needs` whole budgets, or never without one.
#[derive(Debug)]
struct SlowDiscovery {
    body: DiscoveredFamily,
    star: DiscoveredFamily,
    needs: Option<usize>,
    calls: Arc<AtomicUsize>,
}
impl FontDiscovery for SlowDiscovery {
    fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
        Ok(Some(self.body.clone()))
    }
    fn fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(match self.needs {
            Some(needs) if call >= needs => FallbackDiscovery::found(self.star.clone(), 1),
            _ => FallbackDiscovery::budget_exhausted(request.candidate_budget()),
        })
    }
}

/// Runs one star until the runtime can sleep: the flushes it took, the
/// preparations, the provider calls and whether the star has a glyph.
fn run_star(needs: Option<usize>, paints: bool) -> (usize, usize, usize, bool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let star =
        DiscoveredFamily::new(2, [build_synthetic_font(Some(('★', false)), None, 500)]).unwrap();
    let mut ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(SlowDiscovery {
            body: body.clone(),
            star: star.clone(),
            needs,
            calls: Arc::clone(&seen),
        }))
    }));
    let (prepared, drawable) = (Rc::default(), Rc::default());
    let probe = Star {
        paints,
        prepared: Rc::clone(&prepared),
        drawable: Rc::clone(&drawable),
    };
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(crate::Element::new("star", probe)).unwrap();
    let (mut flushes, mut next) = (0, Some(std::time::Duration::ZERO));
    while let Some(due) = next {
        flushes += 1;
        assert!(flushes < 1000, "the search ends");
        let _ = ui.flush(due).unwrap();
        let _ = ui.paint().unwrap();
        next = ui.next_deadline();
        assert_ne!(next, Some(due), "the search leaves time between its turns");
    }
    let calls = calls.load(Ordering::SeqCst);
    (flushes, prepared.get(), calls, drawable.get())
}

#[test]
fn an_unfinished_font_search_goes_on_until_the_character_is_shown() {
    for paints in [false, true] {
        let (flushes, _, calls, drawable) = run_star(Some(3), paints);
        assert!(drawable, "paints: {paints}");
        assert_eq!((flushes, calls), (4, 4), "paints: {paints}");
    }
}

#[test]
fn a_provider_that_never_gets_further_is_given_up() {
    let (_, prepared, calls, drawable) = run_star(None, false);
    assert!(!drawable);
    let turns = usize::from(fallback::MAX_SEARCH_TURNS);
    assert_eq!((prepared, calls), (turns, turns));
}

#[test]
fn a_family_refused_at_admission_leaves_the_search_going() {
    let log = Arc::new(MockLog::default());
    let seen = Arc::clone(&log);
    let star = Some(('★', false));
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let bitmap = build_synthetic_font(star, Some((b"sbix", vec![0; 8])), 500);
    let refused = DiscoveredFamily::new(2, [bitmap]).unwrap();
    let good = DiscoveredFamily::new(3, [build_synthetic_font(star, None, 500)]).unwrap();
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&seen),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: vec![('★', refused.clone()), ('★', good.clone())],
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    let _ = service.prepare("A★", None, 1.0, TextStyle::Body).unwrap();
    assert_eq!(log.fallback_calls.lock().unwrap().len(), 2);
    // The two source roles and the one admitted fallback.
    assert_eq!(service.registry.fallback_generation(), 3);
    assert_eq!(service.cache.len(), 1, "the search ended, so it is cached");
}

#[test]
fn a_skipped_unreadable_fallback_font_is_listed_once() {
    #[derive(Debug)]
    struct Broken(DiscoveredFamily);
    impl FontDiscovery for Broken {
        fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
            Ok(Some(self.0.clone()))
        }
        fn fallback(
            &mut self,
            _: &FontDiscoveryRequest<'_>,
        ) -> Result<FallbackDiscovery, FontDiscoveryError> {
            Ok(FallbackDiscovery::not_found(1).with_unreadable([failure()]))
        }
    }
    fn failure() -> FontDiscoveryError {
        FontDiscoveryError::io(
            "/fonts/broken.ttf",
            &std::io::ErrorKind::PermissionDenied.into(),
        )
    }
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let source = FontSource::with_discovery(move || Ok(Box::new(Broken(body.clone()))));
    let mut service = TextService::with_test_source(&source).unwrap();
    for text in ["★", "☆"] {
        let _ = service.prepare(text, None, 1.0, TextStyle::Body).unwrap();
    }
    assert_eq!(service.registry.unreadable_fonts(), [failure()]);
}

/// Never gets further with ①, and finds ② in its second query.
#[derive(Debug)]
struct TwoDiscovery {
    body: DiscoveredFamily,
    second: DiscoveredFamily,
    calls: Arc<Mutex<Vec<String>>>,
}
impl FontDiscovery for TwoDiscovery {
    fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
        Ok(Some(self.body.clone()))
    }
    fn fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(request.text().to_owned());
        let asked = calls.iter().filter(|text| *text == "②").count();
        Ok(if request.text() == "②" && asked > 1 {
            FallbackDiscovery::found(self.second.clone(), 1)
        } else {
            FallbackDiscovery::budget_exhausted(request.candidate_budget())
        })
    }
}
fn two_searches() -> (TextService, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let second =
        DiscoveredFamily::new(2, [build_synthetic_font(Some(('②', false)), None, 500)]).unwrap();
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(TwoDiscovery {
            body: body.clone(),
            second: second.clone(),
            calls: Arc::clone(&seen),
        }))
    });
    (TextService::with_test_source(&source).unwrap(), calls)
}
/// Prepares `text`, and whether its search is unfinished.
fn unfinished(service: &mut TextService, text: &str) -> bool {
    service.search.unfinished = false;
    let _ = service.prepare(text, None, 1.0, TextStyle::Body).unwrap();
    service.search.unfinished
}

#[test]
fn a_search_gets_one_budget_a_turn_however_often_its_text_is_prepared() {
    let (mut service, calls) = two_searches();
    for _ in 0..5 {
        assert!(unfinished(&mut service, "①"));
    }
    assert_eq!(*calls.lock().unwrap(), ["①"]);
    service.search.next_turn();
    assert!(unfinished(&mut service, "①"));
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[test]
fn searches_that_share_a_text_do_not_starve_each_other_and_all_end() {
    let (mut service, calls) = two_searches();
    let mut turns = 0;
    while unfinished(&mut service, "①②") {
        turns += 1;
        assert!(turns <= usize::from(fallback::MAX_SEARCH_TURNS) + 1);
        service.search.next_turn();
    }
    assert!(calls.lock().unwrap().iter().any(|text| text == "②"));
    assert_eq!(service.registry.fallback_generation(), 3, "② was found");
}

#[test]
fn a_search_that_was_given_up_leaves_later_ones_their_turns() {
    let (mut service, _) = two_searches();
    while unfinished(&mut service, "①") {
        service.search.next_turn();
    }
    assert!(unfinished(&mut service, "②"));
    service.search.next_turn();
    assert!(!unfinished(&mut service, "②"));
    assert_eq!(service.registry.fallback_generation(), 3, "② was found");
}

#[test]
fn absence_is_remembered_after_admitted_families_stayed_blank() {
    let log = Arc::new(MockLog::default());
    let seen = Arc::clone(&log);
    // Every font maps the character to a blank glyph.
    let blank = |id| {
        DiscoveredFamily::new(id, [build_synthetic_font(Some(('★', true)), None, 500)]).unwrap()
    };
    let (body, other) = (blank(1), blank(2));
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&seen),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: vec![('★', other.clone())],
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    for text in ["★", "A★", "B★"] {
        let _ = service.prepare(text, None, 1.0, TextStyle::Body).unwrap();
    }
    assert_eq!(
        log.fallback_calls.lock().unwrap().len(),
        2,
        "found, then none"
    );
}

#[test]
fn a_removed_text_leaves_no_wake_for_its_search() {
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let mut ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(SlowDiscovery {
            body: body.clone(),
            star: body.clone(),
            needs: None,
            calls: Arc::default(),
        }))
    }));
    let star = Star {
        paints: false,
        prepared: Rc::default(),
        drawable: Rc::default(),
    };
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let id = ui.mount_tree(crate::Element::new("star", star)).unwrap();
    let _ = ui.flush(std::time::Duration::ZERO).unwrap();
    assert!(ui.next_deadline().is_some());
    ui.unmount(&id).unwrap();
    let _ = ui.flush(ui.now()).unwrap();
    assert_eq!(ui.next_deadline(), None);
}

/// Shows every text of `texts`, each measured by itself.
struct Many(Vec<String>);
impl crate::Component for Many {
    fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &crate::MeasureContext<'_>,
        _: crate::Constraints,
    ) -> Result<crate::Size, RuntimeError> {
        for text in &self.0 {
            let _ = cx.paragraph(text, None, TextStyle::Body, crate::ParagraphDirection::Auto)?;
        }
        Ok(crate::Size::new(50.0, 20.0).unwrap())
    }
}

/// How many turns `texts` took until the runtime could sleep, over a provider
/// that ends every search at once or never.
fn turns_of(texts: Vec<String>, ends: bool) -> usize {
    #[derive(Debug)]
    struct Nothing(DiscoveredFamily, bool);
    impl FontDiscovery for Nothing {
        fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
            Ok(Some(self.0.clone()))
        }
        fn fallback(
            &mut self,
            request: &FontDiscoveryRequest<'_>,
        ) -> Result<FallbackDiscovery, FontDiscoveryError> {
            Ok(if self.1 {
                FallbackDiscovery::not_found(1)
            } else {
                FallbackDiscovery::budget_exhausted(request.candidate_budget())
            })
        }
    }
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let mut ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(Nothing(body.clone(), ends)))
    }));
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(crate::Element::new("many", Many(texts)))
        .unwrap();
    let (mut turns, mut next) = (0, Some(std::time::Duration::ZERO));
    while let Some(due) = next {
        turns += 1;
        assert!(turns < 600, "the search ends");
        let _ = ui.flush(due).unwrap();
        next = ui.next_deadline();
    }
    turns
}
/// `count` distinct characters without a glyph.
fn missing(count: u32) -> impl Iterator<Item = char> {
    (0x4e00..0x4e00 + count).filter_map(char::from_u32)
}

#[test]
fn more_missing_characters_than_the_runtime_remembers_still_end() {
    let turns = turns_of(vec![missing(4_129).collect()], true);
    assert!(turns > 100, "most of them were searched for: {turns}");
}

/// The limits themselves, without preparing thousands of texts each turn.
#[test]
fn a_run_with_too_many_searches_refuses_new_ones_but_ends_the_old() {
    let key = |c: char| registry::NegativeKey {
        text: c.to_string(),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
        primary_family: 0,
    };
    let mut run = fallback::SearchRun::default();
    let mut turns = 0;
    loop {
        let mut left = 0;
        for c in missing(4_097) {
            let key = key(c);
            if !run.refuses(&key) {
                if run.wait(&key, true) {
                    left += 1;
                } else {
                    run.end_absent(&key);
                }
            }
        }
        if left == 0 {
            break;
        }
        turns += 1;
        assert!(turns < fallback::MAX_SEARCH_TURNS);
        run.next_turn();
    }
    assert_eq!(turns, fallback::MAX_SEARCH_TURNS - 1);
    run.end();
    assert!(!run.active() && !run.refuses(&key('a')));
}

#[test]
fn a_search_put_off_by_another_also_waits_for_the_next_turn() {
    let (mut service, calls) = two_searches();
    for _ in 0..3 {
        assert!(unfinished(&mut service, "①②"));
        assert!(unfinished(&mut service, "②"));
    }
    assert_eq!(*calls.lock().unwrap(), ["①"]);
}

/// A runtime whose provider never gets further, showing one star that is
/// painted or measured, and the count of the provider's calls.
fn endless_star(paints: bool) -> (crate::Runtime, crate::WidgetId, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let mut ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(SlowDiscovery {
            body: body.clone(),
            star: body.clone(),
            needs: None,
            calls: Arc::clone(&seen),
        }))
    }));
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let star = Star {
        paints,
        prepared: Rc::default(),
        drawable: Rc::default(),
    };
    let id = ui.mount_tree(crate::Element::new("star", star)).unwrap();
    (ui, id, calls)
}

/// Another window's flush comes between the turn and the measurement.
#[test]
fn a_search_in_a_second_window_keeps_count_of_its_turns() {
    let (mut ui, star, calls) = endless_star(false);
    let options = crate::NativeWindowOptions::new("Other").unwrap();
    let prepared = ui.prepare_detach(&star, options).unwrap();
    let _ = ui.commit_detach(prepared).unwrap();
    let mut next = Some(ui.now());
    let mut flushes = 0;
    while let Some(due) = next {
        flushes += 1;
        assert!(flushes < 1000, "the search ends");
        let _ = ui.flush_windows(due).unwrap();
        next = ui.application_deadline();
    }
    let calls = calls.load(Ordering::SeqCst);
    assert_eq!(calls, usize::from(fallback::MAX_SEARCH_TURNS));
}

#[test]
fn laying_out_again_before_the_next_turn_does_not_ask_again() {
    let (mut ui, _, calls) = endless_star(false);
    let _ = ui.flush(std::time::Duration::ZERO).unwrap();
    for width in 0..4_u8 {
        ui.set_viewport(crate::Viewport::new(150.0 + f32::from(width), 90.0, 1.0).unwrap())
            .unwrap();
        let _ = ui.flush(ui.now()).unwrap();
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let due = ui.next_deadline().unwrap();
    let _ = ui.flush(due).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_hidden_text_ends_the_run_and_goes_on_when_it_is_shown() {
    for paints in [false, true] {
        let (mut ui, star, calls) = endless_star(paints);
        let _ = ui.flush(std::time::Duration::ZERO).unwrap();
        let _ = ui.paint().unwrap();
        ui.set_visible(&star, false).unwrap();
        for seconds in 1..4 {
            let _ = ui.flush(std::time::Duration::from_secs(seconds)).unwrap();
            let _ = ui.paint().unwrap();
            assert_eq!(ui.next_deadline(), None);
        }
        let before = calls.load(Ordering::SeqCst);
        ui.set_visible(&star, true).unwrap();
        let _ = ui.flush(ui.now()).unwrap();
        let _ = ui.paint().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), before + 1);
        assert!(ui.next_deadline().is_some());
    }
}

#[test]
fn a_search_that_goes_on_leaves_a_drag_alone() {
    struct Drag(Rc<Cell<usize>>);
    impl crate::Component for Drag {
        fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn pointer_input(
            &mut self,
            cx: &mut crate::EventContext,
            _: crate::PointerEvent,
        ) -> Result<crate::InputOutcome, RuntimeError> {
            cx.capture_pointer()?;
            Ok(crate::InputOutcome::Handled)
        }
        fn cancel_input(&mut self, _: &mut crate::EventContext) {
            self.0.set(self.0.get() + 1);
        }
    }
    let (mut ui, _, calls) = endless_star(false);
    let cancelled = Rc::new(Cell::new(0));
    let drag = Drag(Rc::clone(&cancelled));
    ui.mount_tree(crate::Element::new("drag", drag)).unwrap();
    let _ = ui.flush(std::time::Duration::ZERO).unwrap();
    let press = crate::PointerKind::Press(crate::PointerButton::Primary);
    let event = crate::PointerEvent::new(crate::Point::new(5.0, 5.0).unwrap(), press);
    assert_eq!(
        ui.pointer_input(event).unwrap(),
        crate::InputOutcome::Handled
    );
    for _ in 0..3 {
        let due = ui.next_deadline().unwrap();
        let _ = ui.flush(due).unwrap();
    }
    assert!(calls.load(Ordering::SeqCst) > 1);
    assert_eq!(cancelled.get(), 0);
}

#[test]
fn a_search_that_misses_turns_keeps_its_count() {
    let key = |text: &str| registry::NegativeKey {
        text: text.to_owned(),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
        primary_family: 0,
    };
    let mut run = fallback::SearchRun::default();
    let mut turns = 0;
    // Two windows are painted in turn, so each prepares its text in every other.
    while run.wait(&key(["a", "b"][turns % 2]), true) {
        turns += 1;
        assert!(turns <= 2 * usize::from(fallback::MAX_SEARCH_TURNS));
        run.next_turn();
    }
}

/// The first flush after a pause already starts without the finished run.
#[test]
fn a_finished_run_is_forgotten_by_the_first_flush_after_a_pause() {
    let (mut ui, star, _) = endless_star(false);
    let _ = ui.flush(std::time::Duration::ZERO).unwrap();
    while let Some(due) = ui.next_deadline() {
        let _ = ui.flush(due).unwrap();
    }
    ui.unmount(&star).unwrap();
    assert!(ui.shared.font_search_active());
    let later = ui.now() + std::time::Duration::from_secs(2);
    let _ = ui.flush(later).unwrap();
    assert!(!ui.shared.font_search_active());
}

#[test]
fn admitted_families_that_do_not_map_a_blank_character_cost_no_pass() {
    let family = |id, ch, blank| {
        DiscoveredFamily::new(id, [build_synthetic_font(Some((ch, blank)), None, 500)]).unwrap()
    };
    let others: Vec<char> = ('①'..='⑮').collect();
    let mut fallbacks: Vec<_> = (100..)
        .zip(&others)
        .map(|(id, &ch)| (ch, family(id, ch, false)))
        .collect();
    fallbacks.push(('★', family(50, '★', false)));
    // The primary font maps the star to a blank glyph.
    let body = family(1, '★', true);
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::default(),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: fallbacks.clone(),
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    for ch in &others {
        let _ = service
            .prepare(&ch.to_string(), None, 1.0, TextStyle::Body)
            .unwrap();
    }
    let layout = service.prepare("★", None, 1.0, TextStyle::Body).unwrap();
    assert!(layout.ink.is_some(), "the star is drawn");
}

#[test]
fn an_admitted_family_that_has_a_letter_and_its_accent_repairs_the_blank_whole() {
    let family = |id, ch, blank| {
        DiscoveredFamily::new(id, [build_synthetic_font(Some((ch, blank)), None, 500)]).unwrap()
    };
    let (body, accent) = (family(1, 'é', true), family(2, '\u{301}', false));
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::default(),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: vec![('\u{301}', accent.clone())],
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    let mut ink = |text| {
        let layout = service.prepare(text, None, 1.0, TextStyle::Body).unwrap();
        layout.ink.is_some()
    };
    assert!(!ink("é"), "no family is admitted yet");
    assert!(ink("x\u{301}"));
    assert!(ink("é "), "drawn from its parts");
}
