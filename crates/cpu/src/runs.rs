//! A rectangle's rows as runs of one coverage. A snapped rectangle's edges
//! are whole pixels, so a pixel that no corner reaches is wholly outside,
//! wholly on the border or wholly inside it: its coverages are exactly 0 or 1
//! and need no distance. Only pixels near corners are evaluated one by one.
use pert_ui_scene::{Boundary, CornerKind, Inner, ShapeParameters};
use pert_ui_scene::{PreparedShape, ShapeCoverage};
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
mod tests;
