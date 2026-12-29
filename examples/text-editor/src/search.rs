//! Text matching and the completion candidates around the caret.
use pert_ui_extras::document::TextDocument;
use unicode_segmentation::UnicodeSegmentation;

// Keep byte positions in the original document. Lowercasing the entire
// string first could change offsets (for example, Kelvin sign versus k).
pub(super) fn find_match(text: &str, query: &str, match_case: bool) -> Option<(usize, usize)> {
    if query.is_empty() {
        return None;
    }
    if match_case {
        return text.find(query).map(|at| (at, query.len()));
    }
    text.char_indices().find_map(|(at, _)| {
        let mut rest = text[at..].chars();
        for expected in query.chars() {
            if !rest.next()?.to_lowercase().eq(expected.to_lowercase()) {
                return None;
            }
        }
        Some((at, text.len() - at - rest.as_str().len()))
    })
}

/// Whether `range` neither starts nor ends inside a word.
pub(super) fn is_whole_word(text: &str, range: std::ops::Range<usize>) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let splits = |at: usize| {
        text[..at].chars().next_back().is_some_and(word)
            && text[at..].chars().next().is_some_and(word)
    };
    !splits(range.start) && !splits(range.end)
}

// Limit the synchronous search to nearby text even for large files.
pub(super) fn nearby_words(doc: &TextDocument, at: usize, prefix: &str) -> Vec<String> {
    let Some((line, _)) = doc.paragraph_at(at) else {
        return Vec::new();
    };
    let mut matches = Vec::new();
    for index in (line.saturating_sub(32)..=line).rev() {
        let Some(text) = doc.paragraph(index) else {
            break;
        };
        for word in text.unicode_words().take(256) {
            if word.len() > prefix.len()
                && word.starts_with(prefix)
                && !matches.iter().any(|known| known == word)
            {
                matches.push(word.to_owned());
                if matches.len() == 8 {
                    return matches;
                }
            }
        }
    }
    matches
}
