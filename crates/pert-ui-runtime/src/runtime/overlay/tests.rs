use super::*;

fn marker(bounds: Option<[f32; 4]>) -> crate::ValidationMarker {
    crate::ValidationMarker {
        component: 1,
        bounds,
        color: [1.0, 0.0, 0.0, 1.0],
        codes: Vec::new(),
    }
}

fn lit(glyph: &[u8; 5]) -> usize {
    glyph.iter().map(|row| row.count_ones() as usize).sum()
}

#[test]
fn outline_stays_inside_bounds_and_degenerates_without_overdraw() {
    let mut out = Vec::new();
    outline(&mut out, [10.0, 20.0, 30.0, 40.0], 2.0, ISSUE);
    assert_eq!(out.len(), 4);
    for command in &out {
        let DrawCommand::FillRect { rect, .. } = command else {
            panic!("outline draws rectangles only");
        };
        assert!(rect.x() >= 10.0 && rect.x() + rect.width() <= 40.0);
        assert!(rect.y() >= 20.0 && rect.y() + rect.height() <= 60.0);
    }
    // Thinner than two strokes: the horizontal edges cover it, no sides.
    let mut thin = Vec::new();
    outline(&mut thin, [0.0, 0.0, 30.0, 3.0], 2.0, ISSUE);
    assert_eq!(thin.len(), 2);
}

#[test]
fn badge_counts_unplaced_and_excess_markers() {
    let viewport = Viewport::new(200.0, 100.0, 1.0).unwrap();
    let placed = marker(Some([0.0, 0.0, 10.0, 10.0]));
    let unplaced = marker(None);
    let mut out = Vec::new();
    issues(&mut out, viewport, [&placed, &placed].into_iter(), 64);
    assert_eq!(out.len(), 8, "no badge without uncounted markers");

    // One outline fits the limit; one placed and one unplaced are counted.
    let mut out = Vec::new();
    issues(
        &mut out,
        viewport,
        [&placed, &placed, &unplaced].into_iter(),
        1,
    );
    assert_eq!(out.len(), 4 + 1 + lit(&DIGITS[2]));
    let DrawCommand::FillRect { rect, .. } = out[4] else {
        panic!("badge background");
    };
    assert_eq!(rect.x() + rect.width(), 200.0);
    assert_eq!(rect.y(), 0.0);
}

#[test]
fn badge_numerals_saturate() {
    assert_eq!(glyphs(7), [DIGITS[7]]);
    assert_eq!(glyphs(64), [DIGITS[6], DIGITS[4]]);
    assert_eq!(glyphs(999), [DIGITS[9]; 3]);
    assert_eq!(glyphs(1000), [DIGITS[9], DIGITS[9], DIGITS[9], PLUS]);
}
