//! Placement and spacing for `TextCommand::PasteBefore`/`PasteAfter`.
//!
//! Offsets are logical UTF-8 byte offsets, never visual positions, so the result
//! is the same for left-to-right and right-to-left runs.

use std::ops::Range;

/// A maximal run of non-whitespace characters, in logical byte offsets.
type Word = Range<usize>;

/// Whether nothing but whitespace or the end of the text is on each side of `at`.
fn blank_sides(text: &str, at: usize) -> (bool, bool) {
    let before = text[..at].chars().next_back();
    let after = text[at..].chars().next();
    (
        before.is_none_or(char::is_whitespace),
        after.is_none_or(char::is_whitespace),
    )
}

/// Returns the word containing `caret`, treating a caret touching either side of
/// a run as inside it. Returns `None` when both neighbors are whitespace or edges.
fn word_at(text: &str, caret: usize) -> Option<Word> {
    if blank_sides(text, caret) == (true, true) {
        return None;
    }
    let start = text[..caret]
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let end = text[caret..]
        .char_indices()
        .find(|(_, c)| c.is_whitespace())
        .map_or(text.len(), |(i, _)| caret + i);
    Some(start..end)
}

/// Returns the last word ending at or before `caret`.
fn word_before(text: &str, caret: usize) -> Option<Word> {
    let end = text[..caret]
        .char_indices()
        .rev()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, c)| i + c.len_utf8())?;
    word_at(text, end)
}

/// Returns the first word starting at or after `caret`.
fn word_after(text: &str, caret: usize) -> Option<Word> {
    let start = text[caret..]
        .char_indices()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, _)| caret + i)?;
    word_at(text, start)
}

/// Returns the insertion offset for a paste placed beside the word or selection
/// at `selection`, and the span that stays selected afterwards.
///
/// A nonempty selection is the target span. Otherwise the word under the caret is,
/// and when the caret touches no word the nearest word in the chosen direction is
/// used, which may be on an adjacent line. Without any such word the caret itself
/// is the insertion point.
fn target(text: &str, selection: Range<usize>, after: bool) -> (usize, Range<usize>) {
    let caret = selection.start;
    let span = if selection.is_empty() {
        let nearest = || {
            if after {
                word_after(text, caret)
            } else {
                word_before(text, caret)
            }
        };
        word_at(text, caret).or_else(nearest).unwrap_or(selection)
    } else {
        selection
    };
    (if after { span.end } else { span.start }, span)
}

/// The text to splice in at `at` so the pasted content stays a separate word.
///
/// A single space is added on a side whose neighbor is neither whitespace nor the
/// end of the text, so a paste at a line start or beside existing spacing does not
/// double them. Line breaks count as whitespace.
fn spaced(text: &str, at: usize, insert: &str) -> String {
    let (blank_before, blank_after) = blank_sides(text, at);
    let mut out = String::with_capacity(insert.len() + 2);
    if !blank_before {
        out.push(' ');
    }
    out.push_str(insert);
    if !blank_after {
        out.push(' ');
    }
    out
}

/// Resolves a spaced paste into the replacement to apply and the span to reselect.
///
/// `clipboard` is trimmed, because the surrounding spacing is supplied here rather
/// than taken from whatever produced the clipboard text. Returns `None` when the
/// trimmed clipboard is empty, which is not an edit.
pub(super) fn resolve(
    text: &str,
    selection: Range<usize>,
    clipboard: &str,
    after: bool,
) -> Option<(usize, String, Range<usize>)> {
    let trimmed = clipboard.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (at, keep) = target(text, selection, after);
    let insert = spaced(text, at, trimmed);
    let shift = if at <= keep.start { insert.len() } else { 0 };
    Some((at, insert, keep.start + shift..keep.end + shift))
}

#[cfg(test)]
mod tests;
