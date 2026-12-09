//! A rectangle's rows as runs of one coverage. A snapped rectangle's edges
//! are whole pixels, so a pixel that no corner reaches is wholly outside,
//! wholly on the border or wholly inside it: its coverages are exactly 0 or 1
//! and need no distance. Only pixels near corners are evaluated one by one.
use super::*;
use pert_ui_runtime::{Boundary, CornerKind, Inner, ShapeParameters};
use std::ops::Range;

/// The columns of a row, relative to the span, that a boundary encloses
/// before its corners, and those of them no corner reaches.
struct Row {
    inside: Range<u32>,
    plain: Range<u32>,
}

impl Row {
    /// `center` is the row's pixel center and `width` the span's width.
    fn new(boundary: &Boundary, center: f32, width: u32) -> Self {
        let [x0, y0, x1, y1] = boundary.edges();
        // Edges are whole pixels, or lie outside the span by at least the
        // corners' reach, so the clamp decides no pixel.
        let column = |x: f32| x.clamp(0.0, width as f32) as u32;
        if center <= y0 || center >= y1 {
            return Self {
                inside: 0..0,
                plain: 0..width,
            };
        }
        let inside = column(x0.ceil())..column(x1.floor());
        let mut plain = 0..width;
        for (index, corner) in boundary.corners().iter().enumerate() {
            let size = corner.size();
            // A round corner bends the distance within its size; a cut one's
            // coverage ends within `√½` of its diagonal, so within a pixel.
            let reach = match corner.kind() {
                _ if size <= 0.0 => continue,
                CornerKind::Square => continue,
                CornerKind::Round => size,
                CornerKind::Cut => size + 1.0,
                // A kind added to the runtime later: evaluate the whole row.
                _ => f32::INFINITY,
            };
            let from_edge = if index < 2 { center - y0 } else { y1 - center };
            if from_edge >= reach {
                continue;
            }
            // Clockwise from the top left: 1 and 2 are on the right.
            if index == 1 || index == 2 {
                plain.end = plain.end.min(column((x1 - reach).floor()));
            } else {
                plain.start = plain.start.max(column((x0 + reach).ceil()));
            }
        }
        Self { inside, plain }
    }
}

/// Calls `draw` with each row's runs of columns of one coverage and that
/// coverage, in row order and left to right, leaving out pixels of zero
/// coverage. Only rows inside `rows` are evaluated.
pub(super) fn for_each_in_rows(
    shape: &PreparedShape,
    rows: Range<u32>,
    mut draw: impl FnMut(u32, Range<u32>, ShapeCoverage),
) {
    let [x0, y0, x1, y1] = shape.span();
    let row_start = y0.max(rows.start);
    let row_end = y1.min(rows.end);
    if row_end <= row_start {
        return;
    }
    let ShapeParameters::Rect { outer, inner } = shape.parameters() else {
        for row in row_start..row_end {
            evaluate(shape, row, x0..x1, &mut draw);
        }
        return;
    };
    for row in row_start..row_end {
        let center = (row - y0) as f32 + 0.5;
        let Row { inside, mut plain } = Row::new(&outer, center, x1 - x0);
        if inside.is_empty() {
            continue;
        }
        // Without an inner area the silhouette has one border coverage.
        let mut area = inside.clone();
        if let Inner::Area(inner) = &inner {
            let inner = Row::new(inner, center, x1 - x0);
            area = inner.inside;
            plain = plain.start.max(inner.plain.start)..plain.end.min(inner.plain.end);
        }
        let start = plain.start.clamp(inside.start, inside.end);
        let end = plain.end.clamp(start, inside.end);
        let near_corner = start > inside.start || end < inside.end;
        let solid = near_corner.then(|| shape.solid_run(row)).flatten();
        near(shape, row, x0 + inside.start..x0 + start, solid, &mut draw);
        // The plain columns, split at the inner area.
        let left = area.start.clamp(start, end);
        let right = area.end.clamp(left, end);
        for columns in [start..left, left..right, right..end] {
            uniform(shape, row, x0 + columns.start..x0 + columns.end, &mut draw);
        }
        near(shape, row, x0 + end..x0 + inside.end, solid, &mut draw);
    }
}

/// Calls `draw` over all rows of `shape`.
#[cfg(test)]
pub(super) fn for_each(shape: &PreparedShape, draw: impl FnMut(u32, Range<u32>, ShapeCoverage)) {
    for_each_in_rows(shape, 0..u32::MAX, draw);
}

/// Draws `columns`, which have one coverage, as one run.
fn uniform(
    shape: &PreparedShape,
    row: u32,
    columns: Range<u32>,
    draw: &mut impl FnMut(u32, Range<u32>, ShapeCoverage),
) {
    if !columns.is_empty() {
        let coverage = shape.coverage(columns.start, row);
        if coverage.outer() > 0.0 {
            draw(row, columns, coverage);
        }
    }
}

/// Draws columns a corner may reach: those of the row's solid run as one run,
/// the others one by one.
fn near(
    shape: &PreparedShape,
    row: u32,
    columns: Range<u32>,
    solid: Option<[u32; 2]>,
    draw: &mut impl FnMut(u32, Range<u32>, ShapeCoverage),
) {
    let [first, past] = solid.unwrap_or([columns.end; 2]);
    let first = first.clamp(columns.start, columns.end);
    let past = past.clamp(first, columns.end);
    evaluate(shape, row, columns.start..first, draw);
    uniform(shape, row, first..past, draw);
    evaluate(shape, row, past..columns.end, draw);
}

/// Draws `columns` one by one, each with its own coverage.
fn evaluate(
    shape: &PreparedShape,
    row: u32,
    columns: Range<u32>,
    draw: &mut impl FnMut(u32, Range<u32>, ShapeCoverage),
) {
    for column in columns {
        uniform(shape, row, column..column + 1, draw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pert_ui_runtime::{
        Border, Corner, CornerPosition, Length, Paint, Rect, Shape, ShapeGeometry, Viewport,
    };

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
            let Some(prepared) = PreparedShape::new(&geometry, border.as_ref(), clip, &mapping)?
            else {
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
}
