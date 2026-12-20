//! The editor owns the list so navigating it never transfers text focus.
use super::*;

use super::super::{DocumentRevision, TextDocumentError};

type Words = dyn Fn(&TextDocument, usize, &str) -> Vec<String>;
type Edits = dyn Fn(&TextDocument, usize, CompletionTrigger) -> Vec<DocumentCompletion>;

pub(super) enum Provider {
    Words(Box<Words>),
    Edits {
        triggers: String,
        request: Box<Edits>,
    },
}

/// Why [Document::completion_provider] is being called during editor input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionTrigger {
    /// A word grapheme precedes the caret after typing or after deleting
    /// backwards with suggestions open.
    Word,
    /// The last character of committed typing was an opted-in trigger.
    /// This takes precedence over [Self::Word].
    Character(char),
    /// The user pressed the primary modifier and Space.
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
/// between parentheses. The prepared result shares unchanged document storage.
/// See [Document::completion_provider] for an example.
#[derive(Clone, Debug)]
#[must_use]
pub struct DocumentCompletion {
    base: DocumentRevision,
    label: String,
    next: TextDocument,
    change: Option<TextChange>,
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
    /// without creating an undo entry. Preparing an item costs one persistent
    /// edit, so rank and limit candidates before construction.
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
        let start = range.start;
        let (next, change) = doc.replace(range, insert)?;
        if caret > insert.len() || !next.grapheme_boundary(start + caret) {
            return Err(CompletionError::InvalidCaret(caret));
        }
        Ok(Self {
            base: doc.revision(),
            label,
            next,
            change,
            caret: start + caret,
        })
    }
}

enum Candidate {
    Word { label: String, prefix: usize },
    Edit(DocumentCompletion),
}

impl Candidate {
    fn label(&self) -> &str {
        match self {
            Self::Word { label, .. } => label,
            Self::Edit(edit) => &edit.label,
        }
    }
}

impl Document {
    /// Offers application-defined edits, including inside words. This and
    /// [Self::completions] replace one another. Both are off by default.
    ///
    /// The UI thread calls `provider` synchronously in the input with the
    /// committed snapshot, absolute UTF-8 caret byte and [CompletionTrigger].
    /// The string `triggers` lists extra characters such as `".:"` (empty
    /// for none). Typing a trigger requests suggestions even after punctuation.
    /// The primary modifier + Space works at any collapsed caret. Requests
    /// require an editable document and a collapsed selection at invocation.
    /// Committing IME preedit does not trigger a request.
    /// Keep the callback fast and side-effect free. It owns parsing and ranking.
    ///
    /// The first eight distinct labels for the current revision are shown
    /// in provider order. The list shares [Self::completions] navigation,
    /// cancellation and focus behavior. Acceptance rechecks write permission
    /// and revision, then applies the range and caret together through the
    /// ordinary edit and undo path. Stale results are ignored.
    ///
    /// ```
    /// use pert_ui::{Element, KeyAction, KeyCode, Runtime, Viewport};
    /// use pert_ui_extras::document::{
    ///     CompletionTrigger, Document, DocumentCompletion, TextDocument,
    /// };
    /// let mut ui = Runtime::new();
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
        self.0.provider = Some(Provider::Edits {
            triggers: triggers.into(),
            request: Box::new(provider),
        });
        self
    }
}

impl Document {
    /// Offers word completions in an editable document. Off by default. The
    /// last provider wins. A viewer never calls it.
    ///
    /// The provider runs synchronously on the UI thread in the input, after
    /// committed typing (outside IME composition), after Backspace with the
    /// list open, or on primary modifier + Space. Keep it fast and side-effect
    /// free. It receives the current snapshot, caret byte offset and prefix
    /// of alphanumeric or underscore graphemes immediately before the caret.
    /// Automatic requests require a nonempty prefix. The shortcut also works
    /// with an empty prefix. Neither runs inside a word or with selected text.
    ///
    /// Return full single-line strings in preference order. The first eight
    /// distinct, valid, case-sensitive extensions of the prefix are offered.
    /// Up and Down cycle, Escape dismisses, and Enter or a primary press
    /// inserts just the suffix as one ordinary undoable edit. Input that
    /// moves the caret, scrolling, focus loss, preedit, redescription, a new
    /// revision or revoked edit permission closes the list. The list fits
    /// above or below the caret inside the editor and needs room for one row.
    /// Long labels use a middle ellipsis. Inspection exposes only the zero-based
    /// `completion_index` while the list is visible. Results are local to the
    /// current request. A rejected edit leaves the document unchanged.
    ///
    /// ```
    /// use pert_ui::{Element, KeyAction, KeyCode, Runtime, Viewport};
    /// use pert_ui_extras::document::{Document, TextDocument};
    /// let mut ui = Runtime::new();
    /// ui.set_viewport(Viewport::new(320., 160., 1.)?)?;
    /// let text = ui.signal(TextDocument::new("")?);
    /// let editor = Document::edit(text.clone()).completions(|_, _, prefix| {
    ///     ["print", "println"].into_iter().filter(|s| s.starts_with(prefix))
    ///         .map(String::from).collect()
    /// });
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
    pub fn completions(
        mut self,
        provider: impl Fn(&TextDocument, usize, &str) -> Vec<String> + 'static,
    ) -> Self {
        self.0.provider = Some(Provider::Words(Box::new(provider)));
        self
    }
}

pub(super) struct List {
    items: Vec<Candidate>,
    selected: usize,
    popup: RefCell<Option<Popup>>,
}

fn word(g: &str) -> bool {
    g.starts_with(|c: char| c == '_' || c.is_alphanumeric())
}

impl Control {
    pub(super) fn suggest_after_typing(
        &mut self,
        cx: &EventContext,
        text: &str,
    ) -> Result<(), RuntimeError> {
        let trigger = if let Some(Provider::Edits { triggers, .. }) = &self.provider
            && let Some(c) = text.chars().next_back()
            && triggers.contains(c)
        {
            CompletionTrigger::Character(c)
        } else {
            CompletionTrigger::Word
        };
        self.suggest(cx, trigger)
    }

    pub(super) fn suggest(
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
        let mut items: Vec<Candidate> = Vec::new();
        let mut push_until_full = |candidate: Candidate| {
            if !items.iter().any(|item| item.label() == candidate.label()) {
                items.push(candidate);
            }
            items.len() == 8
        };
        match provider {
            Provider::Words(request) => {
                if line[k..].graphemes(true).next().is_some_and(word) {
                    return Ok(());
                }
                let length: usize = before
                    .graphemes(true)
                    .rev()
                    .take_while(|g| word(g))
                    .map(str::len)
                    .sum();
                let prefix = &before[k - length..];
                for label in request(doc, at, prefix) {
                    if let Some(suffix) = label.strip_prefix(prefix)
                        && !suffix.is_empty()
                        && !label.contains(['\n', '\t'])
                        && TextDocument::validate(
                            suffix,
                            doc.len(),
                            doc.paragraph_count() - 1,
                            k,
                            line.len() - k,
                        )
                        .is_ok()
                        && push_until_full(Candidate::Word {
                            label,
                            prefix: length,
                        })
                    {
                        break;
                    }
                }
            }
            Provider::Edits { request, .. } => {
                for edit in request(doc, at, trigger) {
                    if edit.base == doc.revision && push_until_full(Candidate::Edit(edit)) {
                        break;
                    }
                }
            }
        }
        if !items.is_empty() {
            self.list = Some(List {
                items,
                selected: 0,
                popup: RefCell::default(),
            });
            self.view.get_mut().reveal = true;
            cx.invalidate(Invalidation::Layout);
        }
        Ok(())
    }

    pub(super) fn dismiss_list(&mut self, cx: &EventContext) {
        if self.list.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }

    fn complete(&mut self, cx: &EventContext, index: usize) -> Result<(), RuntimeError> {
        if let Some(mut list) = self.list.take() {
            cx.invalidate(Invalidation::Paint);
            match list.items.swap_remove(index) {
                Candidate::Word { label, prefix } => {
                    self.replace(cx, self.selection.range(), &label[prefix..])?;
                }
                Candidate::Edit(edit) => {
                    if self.can_write()?
                        && self
                            .doc
                            .as_ref()
                            .is_some_and(|doc| doc.revision == edit.base)
                    {
                        self.commit_edit(cx, edit.next, edit.change, Selection::caret(edit.caret))?;
                    }
                }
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
            && m.primary()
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
        let Some(list) = &mut self.list else {
            return Ok(false);
        };
        if !m.control && !m.alt && !m.super_key && !m.shift && list.popup.get_mut().is_some() {
            let count = list.items.len();
            match e.code {
                KeyCode::ArrowDown => list.selected = (list.selected + 1) % count,
                KeyCode::ArrowUp => list.selected = (list.selected + count - 1) % count,
                KeyCode::Enter => {
                    let index = list.selected;
                    self.complete(cx, index)?;
                    return Ok(true);
                }
                KeyCode::Escape => self.list = None,
                _ => return Ok(false),
            }
            cx.invalidate(Invalidation::Paint);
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
        if let Some(list) = &self.list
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
    rows: usize,
    height: f32,
}

impl List {
    pub(super) fn selected(&self) -> Option<usize> {
        self.popup.borrow().as_ref().map(|_| self.selected)
    }

    pub(super) fn arrange(
        &self,
        cx: &MeasureContext<'_>,
        v: &ViewportState,
        style: TextStyle,
    ) -> Result<(), RuntimeError> {
        *self.popup.borrow_mut() = self.prepare(cx, v, style)?;
        Ok(())
    }

    fn prepare(
        &self,
        cx: &MeasureContext<'_>,
        v: &ViewportState,
        style: TextStyle,
    ) -> Result<Option<Popup>, RuntimeError> {
        let Some(c) = v.caret else { return Ok(None) };
        let width = (v.size.width() - v.lane).min(260.);
        let height = c.height().max(18.) + 6.;
        let below = v.size.height() - c.y() - c.height();
        let above = c.y();
        if width < 24. || below < -0.5 || above < -0.5 {
            return Ok(None);
        }
        let rows = self.items.len().min((above.max(below) / height) as usize);
        if rows == 0 {
            return Ok(None);
        }
        let h = height * rows as f32;
        let y = if below >= h {
            c.y() + c.height()
        } else {
            above - h
        };
        let labels = self
            .items
            .iter()
            .map(|item| {
                cx.fitted_text(
                    item.label(),
                    width - 14.,
                    style,
                    TextOverflow::MiddleEllipsis,
                )
                .map(|fit| fit.into_layout())
            })
            .collect::<Result<_, _>>()?;
        Ok(Some(Popup {
            bounds: Rect::new(
                c.x().clamp(0., (v.size.width() - v.lane - width).max(0.)),
                y,
                width,
                h,
            )?,
            labels,
            rows,
            height,
        }))
    }

    fn first(&self, menu: &Popup) -> usize {
        self.selected.saturating_sub(menu.rows - 1)
    }

    pub(super) fn hit(&self, p: Point) -> Option<usize> {
        let popup = self.popup.borrow();
        let menu = popup.as_ref()?;
        menu.bounds.contains(p).then(|| {
            self.first(menu)
                + (((p.y() - menu.bounds.y()) / menu.height) as usize).min(menu.rows - 1)
        })
    }

    pub(super) fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let popup = self.popup.borrow();
        let Some(menu) = popup.as_ref() else {
            return Ok(());
        };
        let b = menu.bounds;
        p.fill_rect(b, p.color(ColorRole::Outline));
        for row in 0..menu.rows {
            let index = self.first(menu) + row;
            let area = Rect::new(
                b.x() + 1.,
                b.y() + row as f32 * menu.height + 1.,
                b.width() - 2.,
                menu.height - 2.,
            )?;
            let (bg, fg) = if index == self.selected {
                (ColorRole::Primary, ColorRole::OnPrimary)
            } else {
                (ColorRole::SurfaceContainer, ColorRole::OnSurface)
            };
            p.fill_rect(area, p.color(bg));
            p.with_clip(area, |p| -> Result<(), DrawError> {
                let text = &menu.labels[index];
                text.paint(
                    p,
                    Point::new(area.x() + 6., area.center().y() - text.size().height() / 2.)?,
                    p.color(fg),
                )?;
                Ok(())
            })?;
        }
        Ok(())
    }
}
