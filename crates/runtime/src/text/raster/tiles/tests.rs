use super::*;

#[test]
fn cache_identity_and_phase_independent_admission() {
    use skrifa::MetadataProvider;
    let mut raster = GlyphRasterizer::default();
    let mut cache = Outlines(LruCache::new(8, 1024 * 1024));
    for bytes in [pert_ui_noto::SANS, pert_ui_noto::SANS_MONO] {
        let data = parley::fontique::Blob::new(Arc::new(bytes));
        let glyph = skrifa::FontRef::from_index(bytes, 0)
            .unwrap()
            .charmap()
            .map('g')
            .unwrap()
            .to_u32() as u16;
        for coords in [&[0i16][..], &[8192][..]] {
            let font = FontInstance::new(&data, 0, 28., coords, 0.0);
            let mut fetch = || {
                let Some(Shape::Ink(outline)) = cache.get(&mut raster, &font, glyph) else {
                    panic!("expected ink")
                };
                outline
            };
            let outline = fetch();
            assert!(Arc::ptr_eq(&outline, &fetch()));
            let pen = Vector::new(1018.3, 1.2);
            let bounds = outline.bounds(pen);
            let mut grid = Admission::default();
            assert!(grid.admit(bounds, &outline));
            for phase in [0., 0.25, 0.5, 0.75] {
                let [l, t, r, b] = bounds;
                let image =
                    outline.render([l - 1, t - 1, r + 1, b + 1], pen + Vector::new(phase, 0.));
                let stride = (r - l + 2) as usize;
                assert!(
                    image[..stride]
                        .iter()
                        .chain(&image[image.len() - stride..])
                        .all(|&p| p == 0)
                );
                assert!(
                    image
                        .chunks(stride)
                        .all(|row| row[0] == 0 && row[stride - 1] == 0)
                );
            }
        }
    }
    assert_eq!(cache.0.len(), 4);
}

#[test]
fn cropped_counter_keeps_winding_across_all_phases() {
    use Command::*;
    let p = Vector::new;
    let outline = Outline::flatten(&[
        MoveTo(p(-100., -100.)),
        LineTo(p(100., -100.)),
        LineTo(p(100., 100.)),
        LineTo(p(-100., 100.)),
        Close,
        MoveTo(p(-2., -2.)),
        LineTo(p(-2., 2.)),
        LineTo(p(2., 2.)),
        LineTo(p(2., -2.)),
        Close,
    ])
    .unwrap();
    for phase in [0., 0.25, 0.5, 0.75] {
        let offset = p(phase, 0.);
        let image = outline.render([-8, -8, 8, 8], offset);
        assert_eq!(image[0], 255);
        assert_eq!(image[8 * 16 + 8], 0);
        assert_eq!(image[8 * 16 + 10], ((1. - phase) * 255.).round() as u8);
        for x in -8..8 {
            assert_eq!(
                outline.render([x, -8, x + 1, 8], offset),
                image
                    .chunks(16)
                    .map(|row| row[(x + 8) as usize])
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn hinted_curves_have_no_tile_seams() {
    let mut raster = super::GlyphRasterizer::default();
    use skrifa::MetadataProvider;
    let check_outline = |outline: &Outline| {
        for phase in [0., 0.25, 0.5, 0.75, 0.37] {
            let offset = Vector::new(phase, 0.17);
            let full = outline.render([-4, -12, 28, 36], offset);
            assert!(full.iter().any(|&v| v > 100));
            for y in [-12, 0, 12, 24] {
                for x in [-4, 4, 12, 20] {
                    let crop = outline.render([x, y, x + 8, y + 12], offset);
                    for (i, row) in crop.chunks(8).enumerate() {
                        let start = ((y + 12) as usize + i) * 32 + (x + 4) as usize;
                        assert_eq!(row, &full[start..start + 8]);
                    }
                }
            }
        }
    };
    // Test Noto Sans, Noto Sans Mono (TrueType outlines) and Material Icons (CFF outlines).
    for (bytes, chars) in [
        (pert_ui_noto::SANS, &['S', 'g', 'é', 'O'][..]),
        (pert_ui_noto::SANS_MONO, &['S', 'g', 'é', 'O'][..]),
        (
            crate::text::fonts::MATERIAL_ICONS,
            &['\u{e8b8}', '\u{e5cd}', '\u{e161}'][..],
        ),
    ] {
        let data = parley::fontique::Blob::new(Arc::new(bytes));
        let font = skrifa::FontRef::from_index(bytes, 0).unwrap();
        for size in [14., 17.5, 28.] {
            let mut run = raster
                .run(&FontInstance::new(&data, 0, size, &[], 0.0))
                .unwrap();
            for &c in chars {
                let id = font.charmap().map(c).unwrap().to_u32() as u16;
                assert!(run.extract_outline(id));
                let outline = Outline::flatten(&run.pen.commands).unwrap();
                check_outline(&outline);
            }
        }
    }
    // Synthetic outline with slanted edges to the left of tile boundary x=4 and a
    // vertical stem landing on exact half-pixel coverage (127.5 / 255) at x=4:
    // non-associative f64 prefix sums flipped this pixel by 1/255 across the seam.
    use Command::*;
    let p = Vector::new;
    let half_boundary = Outline::flatten(&[
        MoveTo(p(0.1, 0.0)),
        LineTo(p(3.7, 0.3)),
        LineTo(p(4.5, 10.0)),
        LineTo(p(0.3, 9.7)),
        Close,
        MoveTo(p(4.5, 0.0)),
        LineTo(p(12.0, 0.0)),
        LineTo(p(12.0, 10.0)),
        LineTo(p(4.5, 10.0)),
        Close,
    ])
    .unwrap();
    for phase in [0.0, 0.25, 0.5, 0.75] {
        let offset = Vector::new(phase, 0.0);
        let full = half_boundary.render([-4, -12, 28, 36], offset);
        for y in [-12, 0, 12, 24] {
            for x in [-4, 4, 12, 20] {
                let crop = half_boundary.render([x, y, x + 8, y + 12], offset);
                for (i, row) in crop.chunks(8).enumerate() {
                    let start = ((y + 12) as usize + i) * 32 + (x + 4) as usize;
                    assert_eq!(row, &full[start..start + 8]);
                }
            }
        }
    }
}

#[test]
fn over_budget_glyph_does_not_consume_adjacent_cells() {
    let mut cells = Admission::default();
    let edge = [Vector::ZERO, Vector::new(1., 10.)];
    let mut outline = Outline::default();
    outline.push(edge[0], edge[1]).unwrap();
    assert!(cells.admit([-1, 0, 1, 10], &outline));
    cells.0.insert((0, 0), BUDGET);
    let before = cells.0.clone();
    assert!(!cells.admit([-1, 0, 1, 10], &outline));
    assert_eq!(before, cells.0);
    assert!(!cells.admit([0, 0, 8193, 10], &outline));
    assert!(
        Outline::default()
            .cubic([Vector::ZERO, edge[1], edge[1], Vector::ZERO], 0)
            .is_none()
    );
}

#[test]
fn markers_survive_displacement_and_frame_rounding() {
    assert_eq!(rounded([0.9, 0.9, 1.1, 1.1]), [0, 0, 2, 2]);
    assert_eq!(rounded([-1.1, -1.1, -0.9, -0.9]), [-2, -2, 0, 0]);
    assert_eq!(
        marker([0, -40, 1, -20], [0, 2, 0, 4], [0, -30], 16),
        [0, 2, 4, 4]
    );
    assert_eq!(marker([3, 5, 4, 6], [1, 1, 7, 7], [6, 6], 16), [3, 3, 7, 7]);
    assert_eq!(
        marker([1, 1, 10, 10], [3, 2, 9, 7], [6, 6], 16),
        [3, 2, 9, 7]
    );
}
