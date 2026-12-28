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

mod searches;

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
    let body_blob_ptr = svc2.registry.faces[svc2.registry.families[body_idx].faces.start]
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
                                &raster::FontInstance::of(&run),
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
