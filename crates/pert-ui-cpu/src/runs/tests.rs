use super::*;
use pert_ui_runtime::{
    Border, Corner, CornerPosition, Length, Paint, Rect, Shape, ShapeGeometry, Viewport,
};
use pert_ui_scene::{Color, FrameMapping};

/// Every pixel's outer and border coverages, from the runs, in `frame`.
fn covered(shape: &PreparedShape, frame: u32) -> Vec<Option<[u32; 2]>> {
    let mut pixels = vec![None; (frame * frame) as usize];
    let mut last = None;
    for_each(shape, |row, columns, coverage| {
        assert!(!columns.is_empty(), "an empty run");
        // In row order, left to right, and no pixel twice.
        assert!(
            last < Some((row, columns.start)),
            "{last:?} {row} {columns:?}"
        );
        last = Some((row, columns.end - 1));
        for column in columns {
            pixels[(row * frame + column) as usize] =
                Some([coverage.outer().to_bits(), coverage.border().to_bits()]);
        }
    });
    pixels
}

#[test]
fn runs_have_exactly_the_reference_coverage() -> Result<(), Box<dyn std::error::Error>> {
    const FRAME: u32 = 40;
    let mapping = FrameMapping::new(FRAME, FRAME, Viewport::new(40.0, 40.0, 1.0)?)?;
    let corner = |kind: usize, size: f32| -> Result<Corner, Box<dyn std::error::Error>> {
        let size = Length::new(size)?;
        Ok(match kind {
            0 => Corner::SQUARE,
            1 => Corner::round(size),
            _ => Corner::cut(size),
        })
    };
    // A fixed pseudo-random sequence, so a failure is reproducible.
    let mut state = 0x9e37_79b9_u32;
    let mut next = |limit: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % limit
    };
    let mut drawn = 0;
    for case in 0..6000 {
        let mut shape = Shape::RECTANGLE;
        for position in [
            CornerPosition::TopLeft,
            CornerPosition::TopRight,
            CornerPosition::BottomRight,
            CornerPosition::BottomLeft,
        ] {
            let (kind, size) = (next(3) as usize, next(80) as f32 * 0.25);
            shape = shape.with_corner(position, corner(kind, size)?);
        }
        // Sizes up to a hundred times the frame, partly outside it.
        let scale = if case % 50 == 0 { 100.0 } else { 1.0 };
        let rect = Rect::new(
            (next(200) as f32 * 0.25 - 10.0) * scale,
            (next(200) as f32 * 0.25 - 10.0) * scale,
            next(180) as f32 * 0.25 * scale,
            next(180) as f32 * 0.25 * scale,
        )?;
        let border = match next(3) {
            0 => None,
            _ => Some(Border::new(
                Length::new(next(40) as f32 * 0.25)?,
                Paint::Solid(Color::WHITE),
            )),
        };
        let clip = match next(3) {
            0 => Some(Rect::new(
                next(30) as f32,
                next(30) as f32,
                next(30) as f32,
                next(30) as f32,
            )?),
            _ => None,
        };
        let geometry = ShapeGeometry::Rect { rect, shape };
        let Some(prepared) = PreparedShape::new(&geometry, border.as_ref(), clip, &mapping)? else {
            continue;
        };
        drawn += 1;
        let runs = covered(&prepared, FRAME);
        for row in 0..FRAME {
            for column in 0..FRAME {
                let reference = prepared.coverage(column, row);
                let expected = (reference.outer() > 0.0)
                    .then(|| [reference.outer().to_bits(), reference.border().to_bits()]);
                assert_eq!(
                    runs[(row * FRAME + column) as usize],
                    expected,
                    "case {case}: ({column}, {row}) of {prepared:?}"
                );
            }
        }
    }
    assert!(drawn > 3000, "{drawn}");
    Ok(())
}

#[test]
fn rows_without_corners_are_runs() -> Result<(), Box<dyn std::error::Error>> {
    let mapping = FrameMapping::new(60, 60, Viewport::new(60.0, 60.0, 1.0)?)?;
    let geometry = ShapeGeometry::Rect {
        rect: Rect::new(10.0, 10.0, 40.0, 40.0)?,
        shape: Shape::rounded(Length::new(6.0)?),
    };
    let border = Border::new(Length::new(2.0)?, Paint::Solid(Color::WHITE));
    let prepared = PreparedShape::new(&geometry, Some(&border), None, &mapping)?
        .ok_or("the shape draws nothing")?;
    let mut rows = std::collections::BTreeMap::<u32, Vec<Range<u32>>>::new();
    for_each(&prepared, |row, columns, _| {
        rows.entry(row).or_default().push(columns);
    });
    // The rows between the corners: border, inner area, border.
    for row in 16..44 {
        assert_eq!(rows[&row], [10..12, 12..48, 48..50], "{row}");
    }
    // The top border's row is one run between its corners.
    assert!(rows[&10].contains(&(16..44)));
    // Rows outside the rectangle draw nothing.
    assert_eq!(
        rows.keys().copied().collect::<Vec<_>>(),
        Vec::from_iter(10..50)
    );
    Ok(())
}
