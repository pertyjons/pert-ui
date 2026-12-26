//! Placement of tick labels along an axis whose gutters are fitted.

/// The clear logical pixels between neighboring labels.
const GAP: f32 = 6.;

/// Chooses an offset within `span` for each label, given in tick order as
/// (center, length) along the axis, or `None` for those left out.
///
/// A label is centered on its tick and moved inward where it would leave the
/// span. One longer than the span is left out. The lowest and the highest tick
/// come before those between them, so a crowded axis keeps its ends, and every
/// label keeps [`GAP`] to those placed before it.
pub(super) fn place(labels: &[(f32, f32)], span: f32) -> Vec<Option<f32>> {
    let mut offsets = vec![None; labels.len()];
    let last = labels.len().saturating_sub(1);
    let mut placed: Vec<(f32, f32)> = Vec::with_capacity(labels.len());
    for index in [0, last].into_iter().chain(1..last) {
        let Some(&(center, length)) = labels.get(index) else {
            continue;
        };
        if offsets[index].is_some() || length > span {
            continue;
        }
        // Limited before the origin is added, so rounding cannot reverse the
        // limits.
        let start = (center - length / 2.).clamp(0., span - length);
        let end = start + length;
        if placed
            .iter()
            .all(|&(from, to)| start >= to + GAP || end + GAP <= from)
        {
            placed.push((start, end));
            offsets[index] = Some(start);
        }
    }
    offsets
}

#[cfg(test)]
mod tests;
