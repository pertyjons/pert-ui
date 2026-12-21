//! One shape for the text a control shows: fixed or bound, plain or rich.

use crate::{ReadSignal, RichText, RuntimeError, Signal, StringRole, UpdateContext};

/// The text a control shows: fixed plain or rich content, a
/// `ReadSignal<String>` or `ReadSignal<RichText>` the application owns, or a
/// [`StringRole`] of the installed [`UiStrings`](crate::UiStrings).
///
/// Control captions, titles, placeholders and builders that replace a library
/// text take `impl Into<TextSource>`, so `"Gain"`, a `String`, a [`RichText`], a
/// read signal of either and a [`StringRole`] can be passed directly. A
/// binding to text is how a caption follows a translation or a changing state
/// without describing the control again; a role follows the installed string
/// table ([`UiSettings::set_strings`](crate::UiSettings::set_strings)), which is
/// how a library default text is given back explicitly.
///
/// The shared contract:
///
/// - A component reads a binding or a role in its update with [`Self::read`],
///   which subscribes it to the binding or the string table, so a change
///   measures and paints it again without polling. Before the first update
///   such a caption is empty.
/// - Describing the component again with the same binding or role keeps the
///   text it has read; another source replaces it. Fixed text applies when the
///   description is adopted.
/// - Explicit icon slots, such as a `leading_icon` builder, are independent of
///   the caption: rich content from the source replaces only the caption, and
///   icons embedded in that rich content are part of it.
/// - A binding from another runtime fails the component's update with
///   [`RuntimeError::ForeignRuntime`].
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Runtime, StringRole, TextSource};
///
/// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let title = ui.signal(String::from("Mixer"));
/// let bound = TextSource::from(title.read_only());
/// assert!(bound.is_bound());
///
/// // Fixed text, plain or rich, converts the same way, and so does a role
/// // of the string table.
/// let fixed = TextSource::from("Mixer");
/// assert_eq!(fixed.fixed().map(|text| text.plain_text()).as_deref(), Some("Mixer"));
/// let library = TextSource::from(StringRole::SearchPlaceholder);
/// assert!(library.fixed().is_none());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct TextSource(Source);

#[derive(Clone, Debug)]
enum Source {
    Fixed(RichText),
    Plain(ReadSignal<String>),
    Rich(ReadSignal<RichText>),
    /// A role of the installed string table, with the library's initial
    /// text for a default whose current text is known before the first read.
    Role(StringRole, Option<RichText>),
}

impl Default for TextSource {
    /// Fixed empty text.
    fn default() -> Self {
        Self(Source::Fixed(RichText::default()))
    }
}

impl TextSource {
    /// The fixed content, or `None` for a binding or a role.
    #[must_use]
    pub fn fixed(&self) -> Option<&RichText> {
        match &self.0 {
            Source::Fixed(content) => Some(content),
            Source::Plain(_) | Source::Rich(_) | Source::Role(..) => None,
        }
    }
    /// The string-table role, or `None` for fixed text or a binding.
    #[must_use]
    pub fn role(&self) -> Option<StringRole> {
        match &self.0 {
            Source::Role(role, _) => Some(*role),
            _ => None,
        }
    }
    /// Follows `role` in the installed string table, showing `initial` until
    /// the first update read.
    pub fn from_role_initial(role: StringRole, initial: impl Into<String>) -> Self {
        Self(Source::Role(role, Some(RichText::from(initial.into()))))
    }
    /// The library's default text for `role`, showing `initial` (the role's
    /// current text) until the first read.
    pub(crate) fn library(role: StringRole, initial: String) -> Self {
        Self::from_role_initial(role, initial)
    }
    /// The content shown before the first read: fixed content, the library's
    /// initial text for a default role, or empty text for an application
    /// binding.
    pub fn initial_content(&self) -> RichText {
        self.initial()
    }
    /// The content shown before the first read: fixed content, the library's
    /// initial text, or nothing for an application binding.
    fn initial(&self) -> RichText {
        match &self.0 {
            Source::Fixed(content) | Source::Role(_, Some(content)) => content.clone(),
            Source::Plain(_) | Source::Rich(_) | Source::Role(_, None) => RichText::default(),
        }
    }
    /// Whether the text is read in an update: a binding or a string-table
    /// role, as opposed to fixed text.
    #[must_use]
    pub fn is_bound(&self) -> bool {
        self.fixed().is_none()
    }
    /// Whether both sources show the same text without reading anything:
    /// equal fixed content, the same role, or the same binding (see
    /// [`ReadSignal::same_source`]). A component uses it in its reconcile to
    /// keep text it has already read.
    #[must_use]
    pub fn same_as(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Source::Fixed(mine), Source::Fixed(theirs)) => mine == theirs,
            (Source::Plain(mine), Source::Plain(theirs)) => mine.same_source(theirs),
            (Source::Role(mine, _), Source::Role(theirs, _)) => mine == theirs,
            (Source::Rich(mine), Source::Rich(theirs)) => mine.same_source(theirs),
            _ => false,
        }
    }
    /// The current content, read in a component's update. A binding is read
    /// with [`UpdateContext::read`], so its changes measure the component
    /// again; fixed content is returned as it is.
    ///
    /// # Errors
    /// Returns the runtime error of reading the binding, such as
    /// [`RuntimeError::ForeignRuntime`] for a signal from another runtime or
    /// [`RuntimeError::Closed`] after the runtime closed.
    pub fn read(&self, cx: &mut UpdateContext) -> Result<RichText, RuntimeError> {
        match &self.0 {
            Source::Fixed(content) => Ok(content.clone()),
            Source::Plain(source) => Ok(RichText::from(cx.read(source)?)),
            Source::Rich(source) => cx.read(source),
            Source::Role(role, _) => Ok(RichText::from(cx.strings()?.text(*role))),
        }
    }
    /// Reads text whose changes leave the component's geometry unchanged,
    /// such as an accessible name that is not drawn, subscribing with
    /// [`UpdateContext::read_paint`]. Text that is measured must use
    /// [`Self::read`] or request layout when it changes.
    ///
    /// # Errors
    /// The read failures of [`Self::read`].
    pub fn read_paint(&self, cx: &mut UpdateContext) -> Result<RichText, RuntimeError> {
        match &self.0 {
            Source::Fixed(content) => Ok(content.clone()),
            Source::Plain(source) => Ok(RichText::from(cx.read_paint(source)?)),
            Source::Rich(source) => cx.read_paint(source),
            // The string table subscribes for layout; a role's text is short
            // and rarely changes.
            Source::Role(role, _) => Ok(RichText::from(cx.strings()?.text(*role))),
        }
    }
}

impl From<&str> for TextSource {
    fn from(text: &str) -> Self {
        Self(Source::Fixed(RichText::from(text)))
    }
}
impl From<String> for TextSource {
    fn from(text: String) -> Self {
        Self(Source::Fixed(RichText::from(text)))
    }
}
impl From<&String> for TextSource {
    fn from(text: &String) -> Self {
        Self::from(text.as_str())
    }
}
impl From<StringRole> for TextSource {
    /// Follows the role's text in the installed string table.
    fn from(role: StringRole) -> Self {
        Self(Source::Role(role, None))
    }
}
impl From<RichText> for TextSource {
    fn from(content: RichText) -> Self {
        Self(Source::Fixed(content))
    }
}
impl From<ReadSignal<String>> for TextSource {
    fn from(source: ReadSignal<String>) -> Self {
        Self(Source::Plain(source))
    }
}
impl From<ReadSignal<RichText>> for TextSource {
    fn from(source: ReadSignal<RichText>) -> Self {
        Self(Source::Rich(source))
    }
}
impl From<&Signal<String>> for TextSource {
    /// Follows the signal read-only; the control never writes it.
    fn from(source: &Signal<String>) -> Self {
        Self::from(source.read_only())
    }
}
impl From<&Signal<RichText>> for TextSource {
    /// Follows the signal read-only; the control never writes it.
    fn from(source: &Signal<RichText>) -> Self {
        Self::from(source.read_only())
    }
}
impl From<Signal<String>> for TextSource {
    /// Follows the signal read-only; the control never writes it.
    fn from(source: Signal<String>) -> Self {
        Self::from(source.read_only())
    }
}
impl From<Signal<RichText>> for TextSource {
    /// Follows the signal read-only; the control never writes it.
    fn from(source: Signal<RichText>) -> Self {
        Self::from(source.read_only())
    }
}
impl From<&ReadSignal<String>> for TextSource {
    /// Follows the binding; the source is shared, not copied.
    fn from(source: &ReadSignal<String>) -> Self {
        Self::from(source.clone())
    }
}
impl From<&ReadSignal<RichText>> for TextSource {
    /// Follows the binding; the source is shared, not copied.
    fn from(source: &ReadSignal<RichText>) -> Self {
        Self::from(source.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_library_defaults_show_text_before_the_first_read() {
        let ui = crate::text::fonts::test_runtime();
        let table = ui.signal("Close".to_owned());
        let role = StringRole::WindowClose;
        let library = TextSource::library(role, "Close".into());
        assert_eq!(library.initial_content().plain_text(), "Close");
        assert_eq!(
            TextSource::from(table.read_only())
                .initial_content()
                .plain_text(),
            ""
        );
        assert_eq!(
            TextSource::from(role).initial_content().plain_text(),
            "",
            "an application role is read first"
        );
    }
}
