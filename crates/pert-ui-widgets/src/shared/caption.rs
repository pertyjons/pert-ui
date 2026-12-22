//! Text or bound captions with icons, and refusal of text beyond a limit.

use crate::*;
use pert_ui_runtime::{IconSource, RichText, RuntimeError, TextSource, UpdateContext};

/// A component's caption: its source, the content last read from it and the
/// explicit icon slots, applying the [`TextSource`] contract in one place.
#[derive(Debug)]
pub(crate) struct Caption {
    source: TextSource,
    content: RichText,
    text: String,
    pub(crate) leading: Option<IconSource>,
    pub(crate) trailing: Option<IconSource>,
}

impl Caption {
    pub(crate) fn new(source: impl Into<TextSource>) -> Self {
        let source = source.into();
        let content = source.initial_content();
        Self {
            text: content.plain_text(),
            content,
            source,
            leading: None,
            trailing: None,
        }
    }
    pub(crate) fn source(&self) -> &TextSource {
        &self.source
    }
    /// The caption's plain text, for names and inspection.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
    /// Unstyled text before adding the control's icon slots.
    pub(crate) fn as_plain(&self) -> Option<&str> {
        self.content.as_plain()
    }
    /// The caption with its icon slots.
    pub(crate) fn display(&self) -> std::borrow::Cow<'_, RichText> {
        crate::shared::caption::adorned_content(
            &self.content,
            self.leading.as_ref(),
            self.trailing.as_ref(),
        )
    }
    /// Replaces the source, keeping the read text for the same binding.
    /// Icon slots are left alone. Returns whether the shown content changed.
    pub(crate) fn set_source(&mut self, source: TextSource) -> bool {
        if self.source.same_as(&source) {
            return false;
        }
        self.source = source;
        self.set_content(self.source.initial_content());
        true
    }
    /// Adopts a new description: its source and its icon slots. Returns
    /// whether the presentation changed.
    pub(crate) fn reconcile(&mut self, next: Self) -> bool {
        let slots = self.leading != next.leading || self.trailing != next.trailing;
        self.leading = next.leading;
        self.trailing = next.trailing;
        self.set_source(next.source) | slots
    }
    /// Reads a bound source for measured text. Returns whether the content
    /// changed.
    pub(crate) fn update(&mut self, cx: &mut UpdateContext) -> Result<bool, RuntimeError> {
        if !self.source.is_bound() {
            return Ok(false);
        }
        let content = self.source.read(cx)?;
        Ok(self.set_content(content))
    }
    /// Reads a bound source for measured text that must not be blank.
    pub(crate) fn update_nonblank(
        &mut self,
        cx: &mut UpdateContext,
        blank: impl FnOnce() -> RuntimeError,
    ) -> Result<bool, RuntimeError> {
        if !self.source.is_bound() {
            return Ok(false);
        }
        let content = self.source.read(cx)?;
        if content.plain_text().trim().is_empty() {
            return Err(blank());
        }
        Ok(self.set_content(content))
    }
    /// Reads a bound source for text that is not measured, such as a name.
    pub(crate) fn update_paint(&mut self, cx: &mut UpdateContext) -> Result<bool, RuntimeError> {
        if !self.source.is_bound() {
            return Ok(false);
        }
        let content = self.source.read_paint(cx)?;
        Ok(self.set_content(content))
    }
    /// Shows `content` directly, for a caption that follows another value.
    pub(crate) fn set_content(&mut self, content: RichText) -> bool {
        if self.content == content {
            return false;
        }
        self.text = content.plain_text();
        self.content = content;
        true
    }
}

/// Adds replaceable control adornments without changing the caption itself.
pub(crate) fn adorned_content<'a>(
    content: &'a RichText,
    leading: Option<&IconSource>,
    trailing: Option<&IconSource>,
) -> std::borrow::Cow<'a, RichText> {
    if leading.is_none() && trailing.is_none() {
        return std::borrow::Cow::Borrowed(content);
    }
    let mut result = content.clone();
    if let Some(icon) = leading {
        result = result.leading_icon(icon.clone());
    }
    if let Some(icon) = trailing {
        result = result.trailing_icon(icon.clone());
    }
    std::borrow::Cow::Owned(result)
}

/// Whether a preparation error refuses the text rather than failing: the
/// size limits, which a later text, width, style or scale can meet.
pub(crate) fn refused(error: &RuntimeError) -> bool {
    matches!(
        error,
        RuntimeError::Text(TextError::TooLarge(_))
            | RuntimeError::TextEdit(TextEditError::TooLarge)
    )
}
