use super::*;
use skrifa::MetadataProvider;

fn bundled_body() -> (Blob<u8>, u16) {
    let bytes = pert_ui_noto::SANS;
    let font = skrifa::FontRef::from_index(bytes, 0).expect("bundled Noto Sans must parse");
    let gid = font
        .charmap()
        .map('H')
        .expect("bundled Noto Sans must map 'H'")
        .to_u32() as u16;
    (Blob::new(std::sync::Arc::new(bytes)), gid)
}

fn render(
    rasterizer: &mut GlyphRasterizer,
    data: &Blob<u8>,
    size: f32,
    coords: &[i16],
    gid: u16,
) -> GlyphRaster {
    rasterizer
        .run(&FontInstance::new(data, 0, size, coords, 0.0))
        .and_then(|mut run| run.render(gid, Vector::ZERO))
        .expect("glyph must rasterize")
}

#[test]
fn hinting_cache_opens_a_font_once_and_evicts_scalers_cleanly() {
    let mut rasterizer = GlyphRasterizer::default();
    let (data, gid) = bundled_body();
    // Cycle through more distinct sizes than MAX_CACHED_SCALERS to force
    // LRU eviction and reconfiguration.
    for step in 0..(MAX_CACHED_SCALERS + 6) {
        let glyph = render(&mut rasterizer, &data, 10.0 + step as f32, &[], gid);
        assert!(glyph.placement.width > 0 && glyph.placement.height > 0);
    }
    // The font is opened once for every size, keeping the autohinter's
    // per-font data, and the scalers stay bounded.
    assert_eq!(rasterizer.hinters.fonts.len(), 1);
    assert!(matches!(rasterizer.hinters.fonts[0].font, Some((_, true))));
    assert_eq!(rasterizer.hinters.scalers.len(), MAX_CACHED_SCALERS);
    // A reconfigured scaler draws as a new one does.
    let size = 10.0 + MAX_CACHED_SCALERS as f32 + 5.0;
    let reused = render(&mut rasterizer, &data, size, &[], gid);
    let fresh = render(&mut GlyphRasterizer::default(), &data, size, &[], gid);
    assert_eq!(reused.data, fresh.data);
}

#[test]
fn a_used_scaler_keeps_its_font_opened() {
    let mut rasterizer = GlyphRasterizer::default();
    let (data, gid) = bundled_body();
    render(&mut rasterizer, &data, 14.0, &[], gid);
    // Fill the font cache with other data while the scaler stays in use.
    let others: Vec<_> = (0..MAX_CACHED_FONTS)
        .map(|_| Blob::new(std::sync::Arc::new(pert_ui_noto::SANS_MONO)))
        .collect();
    for other in &others {
        render(&mut rasterizer, &data, 14.0, &[], gid);
        render(&mut rasterizer, other, 14.0, &[], gid);
    }
    assert!(
        rasterizer
            .hinters
            .fonts
            .iter()
            .any(|entry| entry.key == (data.id(), 0)),
        "the font of a scaler in use must not be evicted"
    );
}

#[test]
fn a_font_evicted_under_a_live_scaler_is_not_opened_twice() {
    let mut rasterizer = GlyphRasterizer::default();
    let (data, gid) = bundled_body();
    render(&mut rasterizer, &data, 14.0, &[], gid);
    // Outline-less data fills the font cache without taking scalers, so
    // the font's entry goes while its scaler stays.
    let empty: &'static [u8] = &[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for _ in 0..MAX_CACHED_FONTS {
        let other = Blob::new(std::sync::Arc::new(empty));
        assert!(
            rasterizer
                .run(&FontInstance::new(&other, 0, 14.0, &[], 0.0))
                .is_none()
        );
    }
    let key = (data.id(), 0);
    assert!(
        rasterizer
            .hinters
            .fonts
            .iter()
            .all(|entry| entry.key != key)
    );
    render(&mut rasterizer, &data, 18.0, &[], gid);
    let slot = rasterizer
        .hinters
        .fonts
        .iter()
        .position(|entry| entry.key == key)
        .expect("the font is cached again");
    let Some((reopened, _)) = &rasterizer.hinters.fonts[slot].font else {
        panic!("the font has outlines");
    };
    // Both scalers point at the new entry and share its opened font,
    // whose metrics live with the shared tables.
    for scaler in &rasterizer.hinters.scalers {
        assert_eq!(scaler.font_slot, slot);
        assert!(std::ptr::eq(
            scaler.scaler.font().metrics(),
            reopened.metrics()
        ));
    }
}

#[test]
fn sizes_at_one_variation_location_share_its_font_instance() {
    let mut rasterizer = GlyphRasterizer::default();
    let (data, gid) = bundled_body();
    let bold = [8192_i16];
    let default = render(&mut rasterizer, &data, 14.0, &[], gid);
    let varied = render(&mut rasterizer, &data, 14.0, &bold, gid);
    assert_ne!(
        default.data, varied.data,
        "the location must change the glyph"
    );
    render(&mut rasterizer, &data, 18.0, &bold, gid);
    let [_, first, second] = &rasterizer.hinters.scalers[..] else {
        panic!("three scalers expected");
    };
    // A location's metrics live with its instance, so equal addresses
    // mean one shared instance.
    assert!(std::ptr::eq(
        first.scaler.font().metrics(),
        second.scaler.font().metrics()
    ));
    // The shared instance draws as a separately built one does.
    let fresh = render(&mut GlyphRasterizer::default(), &data, 18.0, &bold, gid);
    assert_eq!(
        render(&mut rasterizer, &data, 18.0, &bold, gid).data,
        fresh.data
    );
}

#[test]
fn postscript_outlines_take_the_fallback_hinting() {
    let bytes = crate::text::fonts::MATERIAL_ICONS;
    let (shared, _) = Blob::new(std::sync::Arc::new(bytes)).into_raw_parts();
    let font = Font::new(shared, 0).expect("bundled icons must open");
    let source = font.outline_glyphs().source().expect("icons have outlines");
    assert!(matches!(source, OutlineSource::Cff | OutlineSource::Cff2));
    assert!(!uses_autohinter(&font, source));
}

#[test]
fn data_without_outlines_is_remembered_and_takes_no_scaler() {
    // An SFNT header with no tables: it opens, but has no outlines.
    let empty: &'static [u8] = &[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let data = Blob::new(std::sync::Arc::new(empty));
    let mut rasterizer = GlyphRasterizer::default();
    for _ in 0..2 {
        assert!(
            rasterizer
                .run(&FontInstance::new(&data, 0, 14.0, &[], 0.0))
                .is_none()
        );
    }
    assert_eq!(rasterizer.hinters.fonts.len(), 1);
    assert!(rasterizer.hinters.fonts[0].font.is_none());
    assert!(rasterizer.hinters.scalers.is_empty());
}

#[test]
fn extract_outline_draws_with_an_unhinted_scaler() {
    let (data, gid) = bundled_body();
    let (shared, _) = data.into_raw_parts();
    let font = Font::new(shared, 0).expect("bundled Noto Sans must open");
    let scaler = ScalerFont::force_unhinted(font, Some(14.0));
    let mut pen = ZenoPen::default();
    let mut scratch = Scratch::new();
    let mut run = RunRasterizer {
        scaler: &scaler,
        pen: &mut pen,
        scratch: &mut scratch,
    };
    let glyph = run
        .render(gid, Vector::ZERO)
        .expect("unhinted outline must render");
    assert!(glyph.placement.width > 0 && glyph.placement.height > 0);
}

#[test]
fn synthetic_skew_placement_matches_render_and_slants_clockwise() {
    let mut rasterizer = GlyphRasterizer::default();
    let (noto, gid_h) = bundled_body();
    let icons = Blob::new(std::sync::Arc::new(crate::text::fonts::MATERIAL_ICONS));
    let icon_font = skrifa::FontRef::from_index(crate::text::fonts::MATERIAL_ICONS, 0).unwrap();
    let icon_gid = icon_font
        .charmap()
        .map('\u{e5ca}') // check icon
        .unwrap()
        .to_u32() as u16;

    // Check TrueType (default + variable bold) and CFF across subpixel offsets.
    for (data, coords, gid) in [
        (&noto, &[][..], gid_h),
        (&noto, &[8192_i16][..], gid_h),
        (&icons, &[][..], icon_gid),
    ] {
        for offset in [
            Vector::ZERO,
            Vector::new(0.25, 0.0),
            Vector::new(0.5, -0.25),
        ] {
            let placed = rasterizer
                .run(&FontInstance::new(data, 0, 24.0, coords, 14.0))
                .unwrap()
                .placement(gid, offset)
                .unwrap();
            let rendered = rasterizer
                .run(&FontInstance::new(data, 0, 24.0, coords, 14.0))
                .unwrap()
                .render(gid, offset)
                .unwrap();
            assert_eq!(
                (
                    placed.placement.left,
                    placed.placement.top,
                    placed.placement.width,
                    placed.placement.height,
                ),
                (
                    rendered.placement.left,
                    rendered.placement.top,
                    rendered.placement.width,
                    rendered.placement.height,
                ),
            );
            assert_eq!(
                rendered.data.len(),
                (rendered.placement.width * rendered.placement.height) as usize
            );
        }
    }

    // Verify clockwise lean: top rows of sheared 'H' shift strictly right
    // compared to its bottom rows (and further right than upright 'H').
    let upright = rasterizer
        .run(&FontInstance::new(&noto, 0, 32.0, &[], 0.0))
        .unwrap()
        .render(gid_h, Vector::ZERO)
        .unwrap();
    let skewed = rasterizer
        .run(&FontInstance::new(&noto, 0, 32.0, &[], 14.0))
        .unwrap()
        .render(gid_h, Vector::ZERO)
        .unwrap();
    assert!(
        skewed.placement.width > upright.placement.width,
        "14° sheared 'H' must be wider than upright"
    );
    let row_center = |glyph: &GlyphRaster, row: usize| -> f64 {
        let w = glyph.placement.width as usize;
        let slice = &glyph.data[row * w..(row + 1) * w];
        let (mut sum_x, mut sum_w) = (0.0, 0.0);
        for (x, &a) in slice.iter().enumerate() {
            sum_x += (f64::from(glyph.placement.left) + x as f64) * f64::from(a);
            sum_w += f64::from(a);
        }
        assert!(sum_w > 0.0);
        sum_x / sum_w
    };
    let top_x = row_center(&skewed, 1);
    let bottom_x = row_center(&skewed, skewed.placement.height as usize - 2);
    assert!(
        top_x > bottom_x + 2.0,
        "clockwise italic must lean top right of bottom: top={top_x}, bottom={bottom_x}"
    );
}
