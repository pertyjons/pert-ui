//! Persistent UTF-8 documents with LF paragraph boundaries.
//!
//! The application owns the value, file I/O and saving. Enable `document`
//! on `pert-ui-extras` to use these types.
//!
//! ```
//! use pert_ui_extras::document::{ChangeKind, TextDocument};
//! let original = TextDocument::new("one\ntwo")?;
//! let (next, change) = original.replace(4..7, "three")?;
//! let change = change.unwrap();
//! assert_eq!(change.kind, ChangeKind::Edit);
//! assert_eq!(change.base, original.revision());
//! assert_eq!(next.slice(change.inserted)?, "three");
//! assert_eq!(original.paragraph(1), Some("two"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
mod tree;
use std::{fmt, ops::Range, sync::Arc};
use tree::Tree;

/// Process-local identity of one document state. Clones retain it and
/// independently created documents have different identities even if equal.
#[derive(Clone)]
pub struct DocumentRevision(Arc<()>);
impl PartialEq for DocumentRevision {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for DocumentRevision {}
impl std::hash::Hash for DocumentRevision {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state)
    }
}
impl fmt::Debug for DocumentRevision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocumentRevision").finish_non_exhaustive()
    }
}

/// Origin of a transition between exact document states.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeKind {
    /// A new replacement.
    Edit,
    /// Restoration of an earlier state.
    Undo,
    /// Restoration of an undone change.
    Redo,
}

/// Byte ranges in the two states of one successful edit. Retains the
/// identities, without keeping the contents alive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextChange {
    /// Revision before the change.
    pub base: DocumentRevision,
    /// Revision after the change.
    pub result: DocumentRevision,
    /// Half-open range in the old state.
    pub removed: Range<usize>,
    /// Half-open range in the new state.
    pub inserted: Range<usize>,
    /// How this change arose.
    pub kind: ChangeKind,
}

/// Rejection of a document or edit. The original state is always retained.
#[derive(Debug, Clone, Copy, Eq, PartialEq, thiserror::Error)]
pub enum TextDocumentError {
    /// Unordered, out of bounds or inside a UTF-8 scalar.
    #[error("invalid UTF-8 byte range {start}..{end}")]
    InvalidRange {
        /// Requested first byte.
        start: usize,
        /// Requested exclusive end.
        end: usize,
    },
    /// Control character other than LF or tab, or a Unicode line or paragraph separator.
    #[error("unsupported document character")]
    InvalidText,
    /// The resulting document exceeds its capacity.
    #[error("document exceeds its capacity")]
    TooLarge,
    /// At least one resulting paragraph exceeds the byte limit.
    #[error("paragraph exceeds its byte limit")]
    ParagraphTooLong,
}

/// Immutable, application-owned UTF-8 text. Newlines are LF and the final
/// paragraph can be empty. Cloning shares the tree. Equality compares
/// contents and skips shared subtrees, so use [`Self::revision`] for identity.
///
/// # Serialization
/// With `document-serde`, the representation is one string.
/// Deserializing validates it and assigns a fresh process-local revision.
#[must_use]
#[derive(Clone)]
pub struct TextDocument {
    tree: Tree,
    revision: DocumentRevision,
}
impl fmt::Debug for TextDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextDocument")
            .field("bytes", &self.len())
            .field("paragraphs", &self.paragraph_count())
            .finish_non_exhaustive()
    }
}
impl PartialEq for TextDocument {
    fn eq(&self, b: &Self) -> bool {
        self.tree == b.tree
    }
}
impl Eq for TextDocument {}
impl fmt::Display for TextDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, s) in self.paragraphs().enumerate() {
            if i > 0 {
                f.write_str("\n")?
            }
            f.write_str(s)?
        }
        Ok(())
    }
}

impl TextDocument {
    /// Maximum total UTF-8 bytes including LF separators, 16 MiB.
    pub const MAX_BYTES: usize = 16 << 20;
    /// Maximum paragraphs, including the last empty one, to bound node storage.
    pub const MAX_PARAGRAPHS: usize = 262144;
    /// Maximum UTF-8 bytes in one paragraph, excluding its LF.
    pub const MAX_PARAGRAPH_BYTES: usize = pert_ui::TextEditError::MAX_TEXT_BYTES;

    /// Copies validated text into a new tree. No newline conversion occurs.
    ///
    /// # Errors
    /// Returns [`TextDocumentError`] for unsupported characters or exceeded limits.
    pub fn new(text: &str) -> Result<Self, TextDocumentError> {
        Self::validate(text, 0, 0, 0, 0)?;
        Ok(Self::from_tree(Tree::new(text)))
    }
    fn from_tree(tree: Tree) -> Self {
        Self {
            tree,
            revision: DocumentRevision(Arc::new(())),
        }
    }
    fn validate(
        text: &str,
        kept: usize,
        other_lines: usize,
        prefix: usize,
        suffix: usize,
    ) -> Result<(), TextDocumentError> {
        if text.len() > Self::MAX_BYTES - kept {
            return Err(TextDocumentError::TooLarge);
        }
        let mut length = prefix;
        for (i, s) in text.split('\n').enumerate() {
            if i + other_lines >= Self::MAX_PARAGRAPHS {
                return Err(TextDocumentError::TooLarge);
            }
            length += s.len();
            if length > Self::MAX_PARAGRAPH_BYTES {
                return Err(TextDocumentError::ParagraphTooLong);
            }
            if s.chars()
                .any(|c| (c.is_control() && c != '\t') || matches!(c, '\u{2028}' | '\u{2029}'))
            {
                return Err(TextDocumentError::InvalidText);
            }
            length = 0;
        }
        let tail = text
            .rsplit_once('\n')
            .map_or(prefix + text.len(), |(_, s)| s.len());
        if tail + suffix > Self::MAX_PARAGRAPH_BYTES {
            return Err(TextDocumentError::ParagraphTooLong);
        }
        Ok(())
    }
    /// Length in UTF-8 bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tree.bytes
    }
    /// True for the single empty paragraph with no LF.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Number of LF separators plus one.
    #[must_use]
    pub fn paragraph_count(&self) -> usize {
        self.tree.lines
    }
    /// Borrows a zero-based paragraph without its LF in logarithmic time.
    /// Returns `None` beyond the final paragraph.
    #[must_use]
    pub fn paragraph(&self, index: usize) -> Option<&str> {
        (index < self.tree.lines).then(|| self.tree.line(index))
    }
    /// Borrows all paragraphs in text order, including empty ones.
    pub fn paragraphs(&self) -> impl ExactSizeIterator<Item = &str> {
        (0..self.tree.lines).map(|i| self.tree.line(i))
    }
    /// Identity of this state. Possible to observe again after undo.
    #[must_use]
    pub fn revision(&self) -> DocumentRevision {
        self.revision.clone()
    }
    /// Returns the absolute UTF-8 start of a zero-based paragraph, or
    /// `None` if it is absent. Lookup descends the balanced tree.
    pub fn paragraph_start(&self, index: usize) -> Option<usize> {
        (index < self.paragraph_count()).then(|| self.tree.start(index))
    }
    /// Maps a UTF-8 boundary to a zero-based paragraph and local byte
    /// offset. LF belongs to the preceding paragraph. The byte after LF
    /// starts the next paragraph. Invalid offsets return `None`.
    pub fn paragraph_at(&self, byte: usize) -> Option<(usize, usize)> {
        if byte > self.len() {
            return None;
        }
        let (i, k) = self.tree.locate(byte);
        self.tree.line(i).is_char_boundary(k).then_some((i, k))
    }
    fn grapheme_boundary(&self, at: usize) -> bool {
        self.paragraph_at(at).is_some_and(|(i, k)| {
            let text = self.tree.line(i);
            unicode_segmentation::GraphemeCursor::new(k, text.len(), true).is_boundary(text, 0)
                == Ok(true)
        })
    }

    fn check(&self, range: &Range<usize>) -> Result<(), TextDocumentError> {
        if range.start > range.end
            || range.end > self.len()
            || [range.start, range.end].iter().any(|&p| {
                let (i, k) = self.tree.locate(p);
                !self.tree.line(i).is_char_boundary(k)
            })
        {
            return Err(TextDocumentError::InvalidRange {
                start: range.start,
                end: range.end,
            });
        }
        Ok(())
    }
    /// Copies a half-open UTF-8 byte range, preserving intervening LF bytes.
    ///
    /// # Errors
    /// Returns [`TextDocumentError::InvalidRange`] for invalid endpoints.
    pub fn slice(&self, range: Range<usize>) -> Result<String, TextDocumentError> {
        self.check(&range)?;
        let (first, a) = self.tree.locate(range.start);
        let (last, b) = self.tree.locate(range.end);
        let mut result = String::with_capacity(range.len());
        for i in first..=last {
            if i > first {
                result.push('\n')
            }
            let line = self.tree.line(i);
            result.push_str(
                &line[if i == first { a } else { 0 }..if i == last { b } else { line.len() }],
            );
        }
        Ok(result)
    }
    // Validate without editing the tree. The retained text on either side
    // also supplies the grapheme context for a proposed completion caret.
    fn validate_replacement(
        &self,
        range: &Range<usize>,
        text: &str,
    ) -> Result<(&str, &str), TextDocumentError> {
        self.check(range)?;
        let (first, a) = self.tree.locate(range.start);
        let (last, b) = self.tree.locate(range.end);
        Self::validate(
            text,
            self.len() - range.len(),
            self.tree.lines - (last - first + 1),
            a,
            self.tree.line(last).len() - b,
        )?;
        Ok((&self.tree.line(first)[..a], &self.tree.line(last)[b..]))
    }

    /// Returns a persistent replacement of the given UTF-8 byte range.
    /// Equal replacements keep the old revision and return no change.
    ///
    /// # Errors
    /// Rejects invalid ranges and content, including a merged paragraph
    /// exceeding [`Self::MAX_PARAGRAPH_BYTES`].
    pub fn replace(
        &self,
        range: Range<usize>,
        text: &str,
    ) -> Result<(Self, Option<TextChange>), TextDocumentError> {
        self.validate_replacement(&range, text)?;
        if range.len() == text.len() && self.slice(range.clone())? == text {
            return Ok((self.clone(), None));
        }
        let next = Self::from_tree(self.tree.edit(range.start, range.end, text));
        let change = TextChange {
            base: self.revision(),
            result: next.revision(),
            inserted: range.start..range.start + text.len(),
            removed: range,
            kind: ChangeKind::Edit,
        };
        Ok((next, Some(change)))
    }
}

#[cfg(feature = "document-serde")]
impl serde::Serialize for TextDocument {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
#[cfg(feature = "document-serde")]
impl<'de> serde::Deserialize<'de> for TextDocument {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::new(&text).map_err(serde::de::Error::custom)
    }
}

mod control;
mod heights;
pub use control::{
    CompletionError, CompletionTrigger, DecorationError, Document, DocumentCompletion,
    DocumentController, DocumentDecoration, DocumentDecorations, DocumentLayout, DocumentSelection,
    DocumentSource, word_completions,
};

#[cfg(test)]
mod tests {
    use super::*;
    use pert_ui::ParagraphDirection;
    #[test]
    fn lf_and_unicode_boundaries() {
        for text in ["", "\n", "a\n", "a\n\nb", "å\n🦀"] {
            let doc = TextDocument::new(text).unwrap();
            assert_eq!(doc.to_string(), text);
            assert_eq!(doc.paragraph_count(), text.split('\n').count());
            for i in 0..=text.len() {
                let (p, b) = doc.tree.locate(i);
                assert_eq!(doc.tree.start(p) + b, i);
                assert_eq!(
                    doc.paragraph_at(i),
                    text.is_char_boundary(i).then_some((p, b))
                );
                assert_eq!(doc.paragraph_start(p), Some(i - b));
                assert_eq!(doc.slice(0..i).ok().as_deref(), text.get(..i));
            }
        }
    }
    #[test]
    fn branches_limits_and_neutral_inheritance() {
        let doc = TextDocument::new("א\n123\n\nabc").unwrap();
        assert_eq!(doc.tree.direction(2), Some(ParagraphDirection::RightToLeft));
        let (same, none) = doc.replace(0..2, "א").unwrap();
        assert_eq!(same.revision(), doc.revision());
        assert!(none.is_none());
        let (a, _) = doc.replace(0..2, "a").unwrap();
        let (b, _) = doc.replace(0..2, "a").unwrap();
        assert_eq!(a, b);
        assert_ne!(a.revision(), b.revision());
        assert_eq!(a.tree.direction(2), Some(ParagraphDirection::LeftToRight));
        assert!(doc.replace(1..2, "").is_err());
        assert!(TextDocument::new("\r").is_err());
        let max = "x".repeat(TextDocument::MAX_PARAGRAPH_BYTES);
        let long = TextDocument::new(&(max.clone() + "\ny")).unwrap();
        assert_eq!(
            long.replace(max.len()..max.len() + 1, ""),
            Err(TextDocumentError::ParagraphTooLong)
        );
        assert_eq!(
            TextDocument::new(&"a".repeat(65536)),
            Err(TextDocumentError::ParagraphTooLong)
        );
    }
    #[cfg(feature = "document-serde")]
    #[test]
    fn serialization_revalidates_and_renews() {
        let a = TextDocument::new("x\n").unwrap();
        let encoded = serde_json::to_string(&a).unwrap();
        assert_eq!(encoded, r#""x\n""#);
        let b: TextDocument = serde_json::from_str(&encoded).unwrap();
        assert_eq!(a, b);
        assert_ne!(a.revision(), b.revision());
        assert!(serde_json::from_str::<TextDocument>(r#""\r""#).is_err());
    }
}
