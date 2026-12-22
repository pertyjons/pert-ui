//! Literal tabs are non-printing: each keeps its shaped advance and all Unicode
//! analysis of the original text, but its coverage is skipped.
//!
//! Shaping always sees the unchanged text. Only the private brush of each exact
//! U+0009 byte range is replaced with [`TextBrush::HiddenTab`], after the
//! ordinary span properties, so fonts, sizes, line heights, bidi, grapheme and
//! word boundaries and line breaking are those of the text itself.
//!
//! A registered font may ligate a tab with printable text. Such a shaped atom
//! cannot be split faithfully, and Parley styles a glyph run by its atom's
//! first character, so hiding the tab would erase the neighbor. [`mixed_tabs`]
//! finds those tabs in one walk of the shaped atoms; the layout is then built
//! once more without their overrides and keeps the atom's original ink.

use std::ops::Range;

/// The brush of every Parley style: an index into a prepared text's colors, or
/// a literal tab whose glyphs are skipped before rasterization.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum TextBrush {
    /// The resolved color at this index, which may also mark an inline icon.
    Color(usize),
    /// A literal tab outside any mixed shaped atom: shaped and measured, with
    /// no coverage.
    HiddenTab,
}
impl Default for TextBrush {
    /// The inherited foreground, which every resolved text has at index 0.
    fn default() -> Self {
        Self::Color(0)
    }
}

/// A conservative bound on the Parley style table of one admitted text.
///
/// Style runs begin and end only at resolved-span boundaries, at most one per
/// rich segment and the text's ends, and at the two ends of each tab override,
/// with at most one override per admitted byte. The root style and the
/// remaining constant are slack. Parley panics beyond `u16::MAX` styles, and
/// the admission limits keep this bound below that.
const MAX_STYLES: usize =
    2 * crate::TextEditError::MAX_TEXT_BYTES + super::RichText::MAX_SEGMENTS + 4;
const _: () = assert!(MAX_STYLES <= u16::MAX as usize);

/// The ascending byte ranges of `text`'s tabs to hide, consecutive tabs merged
/// into one range, except the tab bytes in `retained` (ascending), which split
/// a merged range. Text without tabs allocates nothing.
pub(super) fn hidden_ranges(text: &str, retained: &[usize]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut retained = retained.iter().copied().peekable();
    for (index, _) in text.match_indices('\t') {
        while retained.next_if(|kept| *kept < index).is_some() {}
        if retained.next_if_eq(&index).is_some() {
            continue;
        }
        match ranges.last_mut() {
            Some(last) if last.end == index => last.end = index + 1,
            _ => ranges.push(index..index + 1),
        }
    }
    ranges
}

/// The ascending tab byte offsets that share a shaped atom with anything but
/// tabs, found in one logical walk of every line's runs and clusters.
///
/// Atoms never cross a run or line, even in an emergency break, and a cluster
/// that is not a ligature continuation starts one. A tab is a grapheme of its
/// own, so a tab cluster's text is exactly one tab.
pub(super) fn mixed_tabs(layout: &parley::Layout<TextBrush>, text: &str) -> Vec<usize> {
    let mut mixed = Vec::new();
    let mut tabs = Vec::new();
    let mut other = false;
    let mut close = |tabs: &mut Vec<usize>, other: &mut bool| {
        if *other {
            mixed.append(tabs);
        }
        tabs.clear();
        *other = false;
    };
    for line in layout.lines() {
        for run in line.runs() {
            for cluster in run.clusters() {
                if !cluster.is_ligature_continuation() {
                    close(&mut tabs, &mut other);
                }
                let range = cluster.text_range();
                if text.get(range.clone()) == Some("\t") {
                    tabs.push(range.start);
                } else {
                    other = true;
                }
            }
            close(&mut tabs, &mut other);
        }
    }
    // Runs are visited in visual order, which bidi text reverses.
    mixed.sort_unstable();
    mixed
}

#[cfg(test)]
mod tests;
