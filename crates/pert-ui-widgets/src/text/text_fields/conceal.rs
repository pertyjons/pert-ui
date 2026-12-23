//! Concealed text and its offsets.

use unicode_segmentation::UnicodeSegmentation;

/// The character a concealed editor shows for each grapheme of its text.
pub(super) const CONCEAL_DOT: &str = "\u{2022}";
/// The concealed form of `text`: one dot per grapheme cluster.
pub(super) fn concealed_text(text: &str) -> String {
    CONCEAL_DOT.repeat(text.graphemes(true).count())
}
/// The offset in [`concealed_text`] of the grapheme boundary at or before the
/// byte offset `real` of `text`.
pub(super) fn concealed_offset(text: &str, real: usize) -> usize {
    text.grapheme_indices(true)
        .take_while(|(index, grapheme)| index + grapheme.len() <= real)
        .count()
        * CONCEAL_DOT.len()
}
/// The byte offset in `text` of the grapheme a concealed offset points at.
pub(super) fn revealed_offset(text: &str, shown: usize) -> usize {
    text.grapheme_indices(true)
        .nth(shown / CONCEAL_DOT.len())
        .map_or(text.len(), |(index, _)| index)
}
