//! The editor owns the list so navigating it never transfers text focus.
use super::super::{DocumentRevision, TextDocumentError};
use super::*;

const DEFAULT_LIMIT: usize = 8;
type Request = dyn Fn(&TextDocument, usize, CompletionTrigger) -> Vec<DocumentCompletion>;

pub(super) struct Provider {
    triggers: String,
    request: Box<Request>,
}

/// Why [Document::completion_provider] is being called during editor input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionTrigger {
    /// A word grapheme precedes the caret after typing or after deleting
    /// backwards with suggestions open.
    Word,
    /// The last character typed, or the character immediately before
    /// the caret after Backspace with suggestions visible, is a trigger.
    /// This takes precedence over [Self::Word].
    Character(char),
    /// The user requested completion with Ctrl+Space or the primary modifier and Space.
    Explicit,
}

/// Why [DocumentCompletion::new] rejected a proposed edit before display.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CompletionError {
    /// A blank label, control character, or line or paragraph separator.
    #[error("invalid completion label")]
    InvalidLabel,
    /// A reversed, out-of-bounds or grapheme-splitting byte range.
    #[error("invalid completion byte range {0:?}")]
    InvalidRange(Range<usize>),
    /// The insertion-relative byte offset is outside the insertion or
    /// splits a grapheme in the resulting document.
    #[error("invalid completion caret byte offset {0}")]
    InvalidCaret(usize),
    /// The replacement violates the document's text or size limits.
    #[error(transparent)]
    Document(#[from] TextDocumentError),
}

/// An immutable suggestion for one exact snapshot. Its single-line label
/// can describe a signature while the edit inserts a call with the caret
/// between parentheses. Owns the label, optional icon and insertion,
/// retaining only the revision identity of the source. The edit is built on
/// acceptance. See [Document::completion_provider] for an example.
///
/// `DocumentCompletion` is a UI-thread value (neither `Send` nor `Sync`),
/// because [`Self::icon`] can hold a runtime-registered
/// [`IconGlyph`](pert_ui::IconGlyph); providers already run synchronously on
/// the UI thread.
#[derive(Clone, Debug)]
#[must_use]
pub struct DocumentCompletion {
    base: DocumentRevision,
    label: String,
    icon: Option<IconSource>,
    range: Range<usize>,
    insert: String,
    caret: usize,
}

impl DocumentCompletion {
    /// Prepares a replacement without publishing it. `range` is a half-open
    /// UTF-8 byte range in `doc`, empty for insertion. Both ends must be
    /// grapheme boundaries. `caret` counts UTF-8 bytes from the start of
    /// `insert`, including zero and `insert.len()`. It must land on a
    /// grapheme boundary after joining the surrounding text.
    ///
    /// The label needs a non-whitespace character. Control characters and
    /// line or paragraph separators are forbidden. Insertion follows [TextDocument::replace],
    /// including LF and tab support. Equal replacements can move the caret
    /// without creating an undo entry. Validation may assemble the caret's
    /// paragraph for Unicode boundary checks. It never edits the document tree.
    ///
    /// # Errors
    /// Returns [CompletionError] for an invalid label, range, replacement
    /// or caret. No offset is rounded.
    pub fn new(
        doc: &TextDocument,
        range: Range<usize>,
        label: impl Into<String>,
        insert: &str,
        caret: usize,
    ) -> Result<Self, CompletionError> {
        let label = label.into();
        if label.trim().is_empty()
            || label
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err(CompletionError::InvalidLabel);
        }
        if range.start > range.end
            || !doc.grapheme_boundary(range.start)
            || !doc.grapheme_boundary(range.end)
        {
            return Err(CompletionError::InvalidRange(range));
        }
        let (before, after) = doc.validate_replacement(&range, insert)?;
        if !valid_caret(before, insert, after, caret) {
            return Err(CompletionError::InvalidCaret(caret));
        }
        Ok(Self {
            base: doc.revision(),
            label,
            icon: None,
            caret: range.start + caret,
            range,
            insert: insert.to_owned(),
        })
    }

    /// Attaches a leading icon shown before the suggestion's label, for
    /// example to distinguish functions, variables and keywords.
    ///
    /// Repeating this call replaces the icon. The icon is presentation only:
    /// it does not affect deduplication, insertion text, inspection or copied
    /// text. When any retained suggestion in the list has an icon and the
    /// popup has room for at least 24 logical pixels of label text beside it,
    /// rows without an icon reserve the same icon and gap so labels stay
    /// aligned; in narrower popups the icon column is omitted so labels remain
    /// legible. A custom [`IconGlyph`](pert_ui::IconGlyph) from another
    /// runtime fails when the popup paints with
    /// [`FontError::ForeignFont`](pert_ui::FontError::ForeignFont).
    ///
    /// ```
    /// use pert_ui::Icon;
    /// use pert_ui_extras::document::{DocumentCompletion, TextDocument};
    /// let doc = TextDocument::new("file.")?;
    /// let item = DocumentCompletion::new(&doc, 5..5, "open(path)", "open()", 5)?
    ///     .icon(Icon::File);
    /// # let _ = item;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

// The join can change a grapheme even when all original offsets were
// boundaries. Paragraph separators are LF only. No CR can join an LF.
fn valid_caret(before: &str, insert: &str, after: &str, caret: usize) -> bool {
    let Some((left, right)) = insert.split_at_checked(caret) else {
        return false;
    };
    let previous = left.as_bytes().last().or_else(|| before.as_bytes().last());
    let following = right
        .as_bytes()
        .first()
        .or_else(|| after.as_bytes().first());
    let (Some(a), Some(b)) = (previous, following) else {
        return true;
    };
    if a.is_ascii() && b.is_ascii() {
        return true;
    }
    let (before, left) = left
        .rsplit_once('\n')
        .map_or((before, left), |(_, tail)| ("", tail));
    let (right, after) = right
        .split_once('\n')
        .map_or((right, after), |(head, _)| (head, ""));
    let line = [before, left, right, after].concat();
    unicode_segmentation::GraphemeCursor::new(before.len() + left.len(), line.len(), true)
        .is_boundary(&line, 0)
        == Ok(true)
}

impl Document {
    /// Offers application-defined edits, including inside words. Off by default.
    /// The last provider wins. Use [word_completions] for simple suffixes.
    ///
    /// The UI thread calls `provider` synchronously in the input with the
    /// committed snapshot, absolute UTF-8 caret byte and [CompletionTrigger].
    /// The string `triggers` lists extra characters such as `".:"` (empty
    /// for none). Typing a trigger requests suggestions even after punctuation.
    /// Ctrl+Space (also Command+Space on macOS if delivered) works at any
    /// collapsed caret in an editable document. A selection suppresses requests,
    /// and so does an edit that joined characters into one grapheme cluster and
    /// ended inside it, until the caret moves or typing leaves the cluster.
    /// Committing IME preedit does not trigger a request.
    /// Keep the callback fast and side-effect free. It owns parsing and ranking.
    ///
    /// By default the first eight distinct labels for the current revision
    /// are kept in provider order. See [Self::completion_limit] and
    /// [Self::completion_visible_rows]. Backspace refreshes only a visible
    /// list, including when it exposes a trigger. Up and Down cycle through
    /// all retained items. Escape dismisses, and Enter
    /// or a primary press accepts through the ordinary edit and undo path.
    /// Acceptance rechecks write permission and revision. Stale results are
    /// ignored. Focus stays in the editor. Moving the caret, scrolling, focus
    /// loss, preedit, redescription, a new revision or revoked edit permission
    /// closes the list. The list is dismissed if no row fits above or below
    /// the caret. Long labels use a middle ellipsis. Inspection exposes only
    /// the zero-based `completion_index` while the list is visible.
    ///
    /// ```
    /// use pert_ui::{Element, KeyAction, KeyCode, Runtime, Viewport};
    /// use pert_ui_extras::document::{
    ///     CompletionTrigger, Document, DocumentCompletion, TextDocument,
    /// };
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(320., 160., 1.)?)?;
    /// let text = ui.signal(TextDocument::new("")?);
    /// let editor = Document::edit(text.clone()).completion_provider(".", |doc, at, why| {
    ///     if why == CompletionTrigger::Character('.') {
    ///         // Skip proposals that exceed the document limits.
    ///         DocumentCompletion::new(doc, at..at, "open(path)", "open()", 5)
    ///             .into_iter().collect()
    ///     } else {
    ///         Vec::new()
    ///     }
    /// });
    /// let id = ui.mount_tree(Element::new("editor", editor))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.focus(&id)?;
    /// ui.text_input("file.")?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
    /// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
    /// ui.text_input("name")?;
    /// assert_eq!(text.get()?.to_string(), "file.open(name)");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn completion_provider(
        mut self,
        triggers: impl Into<String>,
        provider: impl Fn(&TextDocument, usize, CompletionTrigger) -> Vec<DocumentCompletion> + 'static,
    ) -> Self {
        self.0.provider = Some(Provider {
            triggers: triggers.into(),
            request: Box::new(provider),
        });
        self
    }

    /// Sets how many distinct current-revision suggestions the editor retains
    /// per request (1 to 255, default 8). The last setting wins independently
    /// of provider order and [Self::completion_visible_rows]. Arrow keys wrap
    /// at this limit or the end of the results, whichever comes first.
    /// The provider owns lookup costs and can stop its search early.
    ///
    /// ```
    /// use std::num::NonZeroU8;
    /// use pert_ui::{Element, KeyAction, KeyCode, Runtime, Viewport};
    /// use pert_ui_extras::document::{Document, TextDocument, word_completions};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    /// let text = ui.signal(TextDocument::new("")?);
    /// let editor = Document::edit(text.clone())
    ///     .completion_limit(NonZeroU8::new(10).unwrap())
    ///     .completion_visible_rows(NonZeroU8::new(2).unwrap())
    ///     .completion_provider("", word_completions(|_, _, _| {
    ///         (1..=10).map(|i| format!("item{i}")).collect()
    ///     }));
    /// let id = ui.mount_tree(Element::new("editor", editor))?;
    /// ui.flush(ui.now())?;
    /// ui.focus(&id)?;
    /// ui.text_input("it")?;
    /// ui.flush(ui.now())?;
    /// for key in [KeyCode::ArrowUp, KeyCode::Enter] {
    ///     ui.key_input(key, KeyAction::Press)?;
    ///     ui.key_input(key, KeyAction::Release)?;
    ///     ui.flush(ui.now())?;
    /// }
    /// assert_eq!(text.get()?.to_string(), "item10");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn completion_limit(mut self, limit: NonZeroU8) -> Self {
        self.0.completion_limit = Some(limit);
        self
    }

    /// Caps the number of visible suggestion rows (1 to 255, last call wins).
    /// By default as many whole rows as fit above or below the caret are
    /// shown. A cap cannot force extra space or discard results. Only visible
    /// labels are laid out. Navigation scrolls the list to keep the selection
    /// in view. See [Self::completion_limit] for an example.
    pub fn completion_visible_rows(mut self, rows: NonZeroU8) -> Self {
        self.0.completion_visible_rows = Some(rows);
        self
    }
}

/// Adapts a word lookup to [Document::completion_provider]. Pass an empty
/// trigger string to complete words while typing and on Ctrl+Space.
/// The lookup runs synchronously on the UI thread during input. It receives
/// the snapshot, absolute UTF-8 caret byte and prefix of alphanumeric or
/// underscore graphemes. It never runs inside a word. Explicit requests
/// and extra trigger characters also allow an empty prefix.
///
/// Return full words in preference order. The adapter returns up to 255
/// distinct, valid single-line labels that extend the case-sensitive prefix.
/// The editor applies [Document::completion_limit] after this validation.
/// Bound the lookup itself to avoid validating unused results during input.
/// Acceptance inserts only the suffix. Invalid labels and edits, including
/// those that would split a joined grapheme at the final caret, are skipped.
///
/// ```
/// use pert_ui::{Element, KeyAction, KeyCode, Runtime, Viewport};
/// use pert_ui_extras::document::{Document, TextDocument, word_completions};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(320., 160., 1.)?)?;
/// let text = ui.signal(TextDocument::new("")?);
/// let editor = Document::edit(text.clone()).completion_provider("", word_completions(|_, _, prefix| {
///     ["print", "println"].into_iter().filter(|s| s.starts_with(prefix))
///         .map(String::from).collect()
/// }));
/// let id = ui.mount_tree(Element::new("editor", editor))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// ui.focus(&id)?;
/// ui.text_input("pri")?;
/// ui.flush(std::time::Duration::ZERO)?;
/// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
/// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
/// assert_eq!(text.get()?.to_string(), "print");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn word_completions(
    lookup: impl Fn(&TextDocument, usize, &str) -> Vec<String>,
) -> impl Fn(&TextDocument, usize, CompletionTrigger) -> Vec<DocumentCompletion> {
    move |doc, at, trigger| {
        let Some((i, k)) = doc.paragraph_at(at) else {
            return Vec::new();
        };
        let line = doc.tree.line(i);
        if line[k..].graphemes(true).next().is_some_and(word) {
            return Vec::new();
        }
        let length: usize = line[..k]
            .graphemes(true)
            .rev()
            .take_while(|g| word(g))
            .map(str::len)
            .sum();
        if length == 0 && trigger == CompletionTrigger::Word {
            return Vec::new();
        }
        let prefix = &line[k - length..k];
        let mut items: Vec<DocumentCompletion> = Vec::new();
        for label in lookup(doc, at, prefix) {
            if label.len() <= length
                || !label.starts_with(prefix)
                || items.iter().any(|item| item.label == label)
            {
                continue;
            }
            let suffix = &label[length..];
            if let Ok(edit) =
                DocumentCompletion::new(doc, at..at, label.as_str(), suffix, suffix.len())
            {
                items.push(edit);
                if items.len() == usize::from(u8::MAX) {
                    break;
                }
            }
        }
        items
    }
}

pub(super) struct List {
    items: Vec<DocumentCompletion>,
    selected: usize,
    row_cap: usize,
    popup: Option<Popup>,
}

fn word(g: &str) -> bool {
    g.starts_with(|c: char| c == '_' || c.is_alphanumeric())
}

impl Control {
    pub(super) fn suggest_after_edit(
        &mut self,
        cx: &EventContext,
        typed: Option<&str>,
    ) -> Result<(), RuntimeError> {
        let Some(provider) = &self.provider else {
            return Ok(());
        };
        // Backspace has no input payload. Look at the newly exposed prefix.
        let preceding = match typed {
            Some(text) => text.chars().next_back(),
            None => self.doc.as_ref().and_then(|doc| {
                let (line, byte) = doc.tree.locate(self.selection.focus);
                if byte == 0 && line > 0 {
                    Some('\n')
                } else {
                    doc.tree.line(line)[..byte].chars().next_back()
                }
            }),
        };
        let trigger = match preceding {
            Some(c) if provider.triggers.contains(c) => CompletionTrigger::Character(c),
            _ => CompletionTrigger::Word,
        };
        self.suggest(cx, trigger)
    }

    fn suggest(
        &mut self,
        cx: &EventContext,
        trigger: CompletionTrigger,
    ) -> Result<(), RuntimeError> {
        let (Some(provider), Some(doc)) = (&self.provider, &self.doc) else {
            return Ok(());
        };
        if self.composing
            || self.dragging
            || self.thumb.is_some()
            || self.menu.visible()
            || !self.selection.range().is_empty()
            // A completion replaces whole grapheme clusters, and typing goes on
            // inside one.
            || self.selection.insertion.is_some()
            || !self.can_write()?
        {
            return Ok(());
        }
        let at = self.selection.focus;
        let (i, k) = doc.tree.locate(at);
        let line = doc.tree.line(i);
        let before = &line[..k];
        if trigger == CompletionTrigger::Word
            && !before.graphemes(true).next_back().is_some_and(word)
        {
            return Ok(());
        }
        let limit = self
            .completion_limit
            .map_or(DEFAULT_LIMIT, |n| usize::from(n.get()));
        let mut items = (provider.request)(doc, at, trigger);
        let mut kept = 0;
        for i in 0..items.len() {
            if items[i].base == doc.revision
                && !items[..kept]
                    .iter()
                    .any(|item| item.label == items[i].label)
            {
                items.swap(kept, i);
                kept += 1;
                if kept == limit {
                    break;
                }
            }
        }
        items.truncate(kept);
        if !items.is_empty() {
            // Avoid retaining a provider's oversized buffer until dismissal.
            items.shrink_to(limit);
            *self.list.get_mut() = Some(List {
                items,
                selected: 0,
                row_cap: self
                    .completion_visible_rows
                    .map_or(limit, |n| usize::from(n.get())),
                popup: None,
            });
            self.view.get_mut().reveal = true;
            cx.invalidate(Invalidation::Layout);
        }
        Ok(())
    }

    pub(super) fn dismiss_list(&mut self, cx: &EventContext) {
        if self.list.get_mut().take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }

    fn complete(&mut self, cx: &EventContext, index: usize) -> Result<(), RuntimeError> {
        if let Some(mut list) = self.list.get_mut().take() {
            cx.invalidate(Invalidation::Paint);
            let edit = list.items.swap_remove(index);
            if self.can_write()?
                && let Some(doc) = &self.doc
                && doc.revision == edit.base
            {
                // Validation ran against this exact immutable revision.
                let (next, change) = doc
                    .replace(edit.range, &edit.insert)
                    .map_err(ApplicationError::new)?;
                self.commit_edit(cx, next, change, Selection::caret(edit.caret))?;
            }
        }
        Ok(())
    }

    pub(super) fn list_key(
        &mut self,
        cx: &EventContext,
        e: KeyEvent,
    ) -> Result<bool, RuntimeError> {
        let m = cx.modifiers();
        if e.code == KeyCode::Space
            && (m.control || m.primary())
            && !m.shift
            && !m.alt
            && !(m.super_key && m.control)
            && self.provider.is_some()
            && self.can_write()?
            && !self.composing
        {
            self.dismiss_list(cx);
            self.suggest(cx, CompletionTrigger::Explicit)?;
            return Ok(true);
        }
        let Some(list) = self.list.get_mut() else {
            return Ok(false);
        };
        if !m.control && !m.alt && !m.super_key && !m.shift && list.popup.is_some() {
            let count = list.items.len();
            match e.code {
                KeyCode::ArrowDown => list.selected = (list.selected + 1) % count,
                KeyCode::ArrowUp => list.selected = (list.selected + count - 1) % count,
                KeyCode::Enter => {
                    let index = list.selected;
                    self.complete(cx, index)?;
                    return Ok(true);
                }
                KeyCode::Escape => {
                    self.dismiss_list(cx);
                    return Ok(true);
                }
                _ => return Ok(false),
            }
            let visible = list.popup.as_ref().is_some_and(|menu| {
                (menu.first..menu.first + menu.labels.len()).contains(&list.selected)
            });
            cx.invalidate(if visible {
                Invalidation::Paint
            } else {
                Invalidation::Layout
            });
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn list_pointer(
        &mut self,
        cx: &EventContext,
        e: PointerEvent,
        p: Point,
    ) -> Result<bool, RuntimeError> {
        if let Some(list) = self.list.get_mut()
            && matches!(e.kind(), PointerKind::Press(PointerButton::Primary))
            && !e.is_outside()
            && let Some(index) = list.hit(p)
        {
            self.complete(cx, index)?;
            return Ok(true);
        }
        if matches!(e.kind(), PointerKind::Press(_) | PointerKind::Scroll(_)) {
            self.dismiss_list(cx);
        }
        Ok(false)
    }
}

struct Popup {
    bounds: Rect,
    labels: Vec<TextLayout>,
    icons: Vec<Option<IconSource>>,
    icon_slot: f32,
    icon_size: f32,
    first: usize,
    height: f32,
}

impl List {
    pub(super) fn selected(&self) -> Option<usize> {
        self.popup.as_ref().map(|_| self.selected)
    }

    pub(super) fn arrange(
        &mut self,
        cx: &MeasureContext<'_>,
        v: &ViewportState,
        style: TextStyle,
    ) -> Result<bool, RuntimeError> {
        self.popup = self.prepare(cx, v, style)?;
        Ok(self.popup.is_some())
    }

    fn prepare(
        &self,
        cx: &MeasureContext<'_>,
        v: &ViewportState,
        style: TextStyle,
    ) -> Result<Option<Popup>, RuntimeError> {
        const MIN_TEXT_WIDTH: f32 = 24.;
        let Some(c) = v.caret else { return Ok(None) };
        let width = (v.size.width() - v.lane).min(260.);
        let has_icons = self.items.iter().any(|item| item.icon.is_some());
        let raw_icon_size = if has_icons {
            cx.metric(MetricRole::IconSize)
        } else {
            0.0
        };
        let raw_icon_slot = if has_icons {
            raw_icon_size + cx.metric(MetricRole::IconGap)
        } else {
            0.0
        };
        let show_icons = has_icons && width - 14. - raw_icon_slot >= MIN_TEXT_WIDTH;
        let (icon_size, icon_slot) = if show_icons {
            (raw_icon_size, raw_icon_slot)
        } else {
            (0.0, 0.0)
        };
        let height = c.height().max(icon_size.max(18.)) + 6.;
        let below = v.size.height() - c.y() - c.height();
        let above = c.y();
        if width < 24. || below < -0.5 || above < -0.5 {
            return Ok(None);
        }
        let rows = self
            .items
            .len()
            .min(self.row_cap)
            .min((above.max(below) / height) as usize);
        if rows == 0 {
            return Ok(None);
        }
        let h = height * rows as f32;
        let y = if below >= h {
            c.y() + c.height()
        } else {
            above - h
        };
        let first = self.popup.as_ref().map_or(0, |menu| menu.first).clamp(
            self.selected.saturating_sub(rows - 1),
            self.selected.min(self.items.len() - rows),
        );
        let text_width = (width - 14. - icon_slot).max(0.);
        let visible = &self.items[first..first + rows];
        let labels = visible
            .iter()
            .map(|item| {
                cx.fitted_text(&item.label, text_width, style, TextOverflow::MiddleEllipsis)
                    .map(|fit| fit.into_layout())
            })
            .collect::<Result<_, _>>()?;
        let icons = visible
            .iter()
            .map(|item| show_icons.then(|| item.icon.clone()).flatten())
            .collect();
        Ok(Some(Popup {
            bounds: Rect::new(
                c.x().clamp(0., (v.size.width() - v.lane - width).max(0.)),
                y,
                width,
                h,
            )?,
            labels,
            icons,
            icon_slot,
            icon_size,
            first,
            height,
        }))
    }

    pub(super) fn hit(&self, p: Point) -> Option<usize> {
        let menu = self.popup.as_ref()?;
        menu.bounds.contains(p).then(|| {
            menu.first
                + (((p.y() - menu.bounds.y()) / menu.height) as usize).min(menu.labels.len() - 1)
        })
    }

    pub(super) fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some(menu) = self.popup.as_ref() else {
            return Ok(());
        };
        let b = menu.bounds;
        p.fill_rect(b, p.color(ColorRole::Outline));
        for (row, text) in menu.labels.iter().enumerate() {
            let index = menu.first + row;
            let area = Rect::new(
                b.x() + 1.,
                b.y() + row as f32 * menu.height + 1.,
                b.width() - 2.,
                menu.height - if row + 1 == menu.labels.len() { 2. } else { 1. },
            )?;
            let (bg, fg) = if index == self.selected {
                (ColorRole::Primary, ColorRole::OnPrimary)
            } else {
                (ColorRole::SurfaceContainer, ColorRole::OnSurface)
            };
            p.fill_rect(area, p.color(bg));
            let color = p.color(fg);
            p.with_clip(area, |p| -> Result<(), DrawError> {
                if let Some(icon) = &menu.icons[row] {
                    let icon_rect = Rect::new(
                        area.x() + 6.,
                        (area.center().y() - menu.icon_size / 2.).max(area.y()),
                        menu.icon_size,
                        menu.icon_size.min(area.height()),
                    )?;
                    p.icon(icon.clone(), icon_rect, color)?;
                }
                text.paint(
                    p,
                    Point::new(
                        area.x() + 6. + menu.icon_slot,
                        area.center().y() - text.size().height() / 2.,
                    )?,
                    color,
                )?;
                Ok(())
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
