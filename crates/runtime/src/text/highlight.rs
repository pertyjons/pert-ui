//! Rich text with byte ranges highlighted, for what a search matched.
use super::{RichText, TextSpan, fit::cluster_bounds};
use crate::ColorRole;
use std::ops::Range;

/// A text range could not be highlighted.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum HighlightError {
    /// The range ends after the text or starts after it ends.
    #[error("highlight range {start}..{end} is outside the text of {len} bytes")]
    OutOfBounds {
        /// The range's start byte.
        start: usize,
        /// The range's end byte.
        end: usize,
        /// The text's length in bytes.
        len: usize,
    },
    /// A range boundary falls inside a grapheme cluster.
    #[error("highlight boundary {index} is not a grapheme cluster boundary")]
    NotGraphemeBoundary {
        /// The offending byte offset.
        index: usize,
    },
}

impl RichText {
    /// Builds text with `byte_ranges` highlighted, for showing what a search
    /// or a filter matched.
    ///
    /// Ranges are UTF-8 byte offsets into `text` and must lie on grapheme
    /// cluster boundaries. They may come in any order and may overlap or touch; they
    /// are merged, and empty ranges are ignored. Highlighted text follows the
    /// [`ColorRole::Highlight`] theme role, so a theme change only repaints;
    /// the rest inherits the containing label's color. The plain text of the
    /// result is `text` unchanged, so inspection and names see the same text.
    ///
    /// # Errors
    /// Returns [`HighlightError::OutOfBounds`] for a range past the end or
    /// with its start after its end, and
    /// [`HighlightError::NotGraphemeBoundary`] for a boundary inside a
    /// grapheme cluster; nothing is built then.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{HighlightError, RichText};
    ///
    /// let text = RichText::highlighted("Reverb send", [0..3, 7..11])?;
    /// assert_eq!(text.plain_text(), "Reverb send");
    /// assert!(RichText::highlighted("e\u{301}cho", [0..1]).is_err());
    /// # Ok::<(), HighlightError>(())
    /// ```
    pub fn highlighted(
        text: &str,
        byte_ranges: impl IntoIterator<Item = Range<usize>>,
    ) -> Result<Self, HighlightError> {
        let mut ranges: Vec<Range<usize>> = byte_ranges.into_iter().collect();
        for range in &ranges {
            if range.start > range.end || range.end > text.len() {
                return Err(HighlightError::OutOfBounds {
                    start: range.start,
                    end: range.end,
                    len: text.len(),
                });
            }
        }
        let boundaries = cluster_bounds(text);
        for range in &ranges {
            for index in [range.start, range.end] {
                if boundaries.binary_search(&index).is_err() {
                    return Err(HighlightError::NotGraphemeBoundary { index });
                }
            }
        }
        ranges.retain(|range| !range.is_empty());
        ranges.sort_by_key(|range| range.start);
        ranges.dedup_by(|next, last| {
            let joined = next.start <= last.end;
            if joined {
                last.end = last.end.max(next.end);
            }
            joined
        });
        let mut content = Self::new();
        let mut at = 0;
        for range in ranges {
            if at < range.start {
                content = content.text(&text[at..range.start]);
            }
            content = content.span(
                TextSpan::new(&text[range.start..range.end]).color_role(ColorRole::Highlight),
            );
            at = range.end;
        }
        if at < text.len() || text.is_empty() {
            content = content.text(&text[at..]);
        }
        Ok(content)
    }
}
