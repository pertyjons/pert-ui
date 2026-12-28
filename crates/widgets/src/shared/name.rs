//! A name the application may give a control.

use crate::shared::adopt::SameSource;
use crate::{Caption, RuntimeError, Semantics, TextSource, UpdateContext};

/// A name from the application, for a control that has one of its own when it
/// is given none, or one that reads empty.
#[derive(Debug, Default)]
pub(crate) struct OptionalName {
    source: Option<TextSource>,
    /// The text last read, unless it is empty.
    text: Option<String>,
}

impl OptionalName {
    /// Names the control after `source`. Fixed empty text removes the name.
    pub(crate) fn set(&mut self, source: impl Into<TextSource>) {
        let source = source.into();
        let text = source.initial_content().plain_text();
        self.text = (!text.is_empty()).then_some(text);
        self.source = (self.text.is_some() || source.fixed().is_none()).then_some(source);
    }
    pub(crate) fn source(&self) -> Option<&TextSource> {
        self.source.as_ref()
    }
    pub(crate) fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
    /// Takes over another description's name, and returns whether its source
    /// differs. The same binding keeps the text already read.
    pub(crate) fn reconcile(&mut self, next: Self) -> bool {
        let changed = !self.source.is_same(&next.source);
        if changed {
            *self = next;
        }
        changed
    }
    /// Reads a bound name. It is not drawn, so a change only repaints.
    pub(crate) fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if let Some(source) = self.source.as_ref().filter(|source| source.is_bound()) {
            let text = source.read_paint(cx)?.plain_text();
            self.text = (!text.is_empty()).then_some(text);
        }
        Ok(())
    }
}

/// The name of a control that starts with one of the library's, until the
/// application chooses another.
#[derive(Debug)]
pub(crate) struct DefaultedName {
    caption: Caption,
    /// Whether the application chose it.
    chosen: bool,
}

impl DefaultedName {
    pub(crate) fn library(source: impl Into<TextSource>) -> Self {
        Self::new(source, false)
    }
    pub(crate) fn new(source: impl Into<TextSource>, chosen: bool) -> Self {
        Self {
            caption: Caption::new(source),
            chosen,
        }
    }
    pub(crate) fn choose(&mut self, source: TextSource) {
        self.caption.set_source(source);
        self.chosen = true;
    }
    pub(crate) fn source(&self) -> &TextSource {
        self.caption.source()
    }
    /// Takes over another description's name, and returns whether it changed.
    pub(crate) fn reconcile(&mut self, next: Self) -> bool {
        let chosen = std::mem::replace(&mut self.chosen, next.chosen) != next.chosen;
        self.caption.reconcile(next.caption) | chosen
    }
    /// Reads a bound name. It is not drawn, so a change only repaints.
    pub(crate) fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.caption.update_paint(cx)?;
        Ok(())
    }
    /// Names `semantics`. An element's label replaces only the library's name.
    pub(crate) fn report(&self, semantics: Semantics) -> Semantics {
        if self.chosen {
            semantics.name(self.caption.text())
        } else {
            semantics.default_name(self.caption.text())
        }
    }
}
