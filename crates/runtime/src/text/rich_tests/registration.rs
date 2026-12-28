//! Which fonts are bundled, registered and refused.

use super::*;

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
