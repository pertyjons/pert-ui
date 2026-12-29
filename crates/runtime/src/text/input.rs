//! Platform-independent text composition and clipboard contracts.
use crate::Rect;

/// Text content was rejected without changing the bound value.
///
/// An editor reports it for a refused edit, and every other text path reports
/// [`Self::TooLarge`] for text over [`Self::MAX_TEXT_BYTES`]:
/// labels, rich text, toasts and preedit share this one variant for that limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TextEditError {
    /// Text, combined rich text or combined composition exceeds
    /// [`Self::MAX_TEXT_BYTES`] of UTF-8.
    #[error("text exceeds the {} byte limit", Self::MAX_TEXT_BYTES)]
    TooLarge,
    /// The bound text of a text area exceeds the indicated preparation limit
    /// at its current width, typography and physical scale.
    #[error("text exceeds the layout limit ({0:?})")]
    PreparationLimit(crate::TextLimit),
    /// A single-line binding contains a line break, or text contains unsupported
    /// control characters. Tabs and LF are accepted only in multiline bindings.
    #[error("text contains unsupported control characters or line breaks")]
    InvalidText,
    /// The composition cursor's UTF-8 byte offsets held here are not ordered
    /// boundaries within the preedit text.
    #[error(
        "composition cursor {start_byte}..{end_byte} is not an ordered range of character boundaries"
    )]
    InvalidComposition {
        /// The rejected range's start.
        start_byte: usize,
        /// The rejected range's end.
        end_byte: usize,
    },
    /// The selection's UTF-8 byte offsets held here are not boundaries within
    /// the text they select, or not in the order the operation requires: a
    /// `DraftSelection::Range` needs ordered
    /// character boundaries, and [`TextSelection::new`](crate::TextSelection::new)
    /// needs grapheme boundaries of its layout in either order.
    #[error("selection {anchor_byte}..{focus_byte} is not a valid range of boundaries in the text")]
    InvalidSelection {
        /// The rejected offset where the selection starts.
        anchor_byte: usize,
        /// The rejected offset where the selection ends.
        focus_byte: usize,
    },
}
impl TextEditError {
    /// Maximum UTF-8 byte length of one prepared text or bound editor string (16 KiB).
    ///
    /// It lives on this error because it bounds every text path, not one widget:
    /// [`Self::TooLarge`] is the one variant that reports it.
    ///
    /// Use `str::len`, not a character count, when checking a value before writing
    /// a `TextField` or `TextArea` binding. The editors reject
    /// oversized external values without truncating or rewriting the binding.
    /// This is also the combined byte limit of a rich text request. Every text over
    /// it, whether edited, prepared for a label or queued in a toast, is rejected
    /// with [`Self::TooLarge`]. Passing this check does not bypass character
    /// validation or the raster limits named by [`TextLimit`](crate::TextLimit).
    pub const MAX_TEXT_BYTES: usize = 16 * 1024;

    /// Validates `text` against the byte and character rules of a single-line
    /// text editor: at most [`Self::MAX_TEXT_BYTES`] UTF-8 bytes, no control
    /// characters (including `\n`, `\r` and `\t`) and no Unicode line or
    /// paragraph separators (`U+2028`, `U+2029`).
    ///
    /// Performs no text layout or glyph preparation, so it needs no runtime and
    /// does not check raster [`TextLimit`](crate::TextLimit) caps.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::TextEditError;
    ///
    /// assert_eq!(TextEditError::check_single_line("hello"), Ok(()));
    /// assert_eq!(
    ///     TextEditError::check_single_line("a\nb"),
    ///     Err(TextEditError::InvalidText)
    /// );
    /// assert_eq!(
    ///     TextEditError::check_single_line("a\u{2028}b"),
    ///     Err(TextEditError::InvalidText)
    /// );
    /// assert_eq!(
    ///     TextEditError::check_single_line(&"x".repeat(TextEditError::MAX_TEXT_BYTES + 1)),
    ///     Err(TextEditError::TooLarge)
    /// );
    /// ```
    ///
    /// # Errors
    /// Returns [`Self::TooLarge`] when `text.len() > Self::MAX_TEXT_BYTES` and
    /// [`Self::InvalidText`] when `text` contains a disallowed control
    /// character or Unicode line/paragraph separator.
    pub fn check_single_line(text: &str) -> Result<(), Self> {
        check_text_rules(text, &[])
    }

    /// Validates `text` against the byte and character rules of a multiline
    /// text editor: at most [`Self::MAX_TEXT_BYTES`] UTF-8 bytes, no control
    /// characters except LF (`'\n'`) and horizontal tab (`'\t'`), and no
    /// Unicode line or paragraph separators (`U+2028`, `U+2029`).
    ///
    /// Performs no text layout or glyph preparation, so it needs no runtime and
    /// does not check raster [`TextLimit`](crate::TextLimit) caps.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::TextEditError;
    ///
    /// assert_eq!(TextEditError::check_multiline("a\nb\tc"), Ok(()));
    /// assert_eq!(
    ///     TextEditError::check_multiline("a\rb"),
    ///     Err(TextEditError::InvalidText)
    /// );
    /// assert_eq!(
    ///     TextEditError::check_multiline("a\u{2029}b"),
    ///     Err(TextEditError::InvalidText)
    /// );
    /// ```
    ///
    /// # Errors
    /// Returns [`Self::TooLarge`] when `text.len() > Self::MAX_TEXT_BYTES` and
    /// [`Self::InvalidText`] when `text` contains a disallowed control
    /// character or Unicode line/paragraph separator.
    pub fn check_multiline(text: &str) -> Result<(), Self> {
        check_text_rules(text, &['\n', '\t'])
    }
}

/// Checks the byte limit and that `text` has no line or paragraph separator and
/// no control character but those `allowed`.
pub(super) fn check_text_rules(text: &str, allowed: &[char]) -> Result<(), TextEditError> {
    if text.len() > TextEditError::MAX_TEXT_BYTES {
        return Err(TextEditError::TooLarge);
    }
    let refused =
        |c: char| (c.is_control() && !allowed.contains(&c)) || matches!(c, '\u{2028}' | '\u{2029}');
    if text.contains(refused) {
        return Err(TextEditError::InvalidText);
    }
    Ok(())
}

/// Temporary IME text, kept separate from the committed binding.
///
/// The cursor is a UTF-8 byte range within this text, from the start of the
/// composition's selection to its caret; `None` hides the composition caret.
/// Empty text clears the composition shown without ending its session. Delivery never changes physical key state.
#[derive(Clone, Debug, Eq, PartialEq)]
#[must_use]
pub struct TextPreedit {
    text: String,
    cursor: Option<std::ops::Range<usize>>,
}
impl TextPreedit {
    /// Validates the 16 KiB limit and the optional cursor byte range, whose
    /// `start` and `end` must be ordered UTF-8 boundaries within `text`. An
    /// empty range is a caret with no selection.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// # use pert_ui::{TextEditError, TextPreedit};
    /// let preedit = TextPreedit::new("åä", Some(2..4))?;
    /// assert_eq!(preedit.cursor_byte_range(), Some(2..4));
    /// // Byte 1 is inside `å`, and a reversed range is not ordered.
    /// assert_eq!(
    ///     TextPreedit::new("å", Some(1..2)),
    ///     Err(TextEditError::InvalidComposition { start_byte: 1, end_byte: 2 })
    /// );
    /// let reversed = std::ops::Range { start: 2, end: 1 };
    /// assert_eq!(
    ///     TextPreedit::new("ab", Some(reversed)),
    ///     Err(TextEditError::InvalidComposition { start_byte: 2, end_byte: 1 })
    /// );
    /// # Ok::<(), TextEditError>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`TextEditError::TooLarge`] above 16 KiB and
    /// [`TextEditError::InvalidComposition`] for an unordered range or one that
    /// does not lie on character boundaries.
    pub fn new(
        text: impl Into<String>,
        cursor_byte_range: Option<std::ops::Range<usize>>,
    ) -> Result<Self, TextEditError> {
        let cursor = cursor_byte_range;
        let text = text.into();
        if text.len() > crate::TextEditError::MAX_TEXT_BYTES {
            return Err(TextEditError::TooLarge);
        }
        if let Some(range) = &cursor
            && (range.start > range.end
                || !text.is_char_boundary(range.start)
                || !text.is_char_boundary(range.end))
        {
            return Err(TextEditError::InvalidComposition {
                start_byte: range.start,
                end_byte: range.end,
            });
        }
        Ok(Self { text, cursor })
    }
    /// Empty preedit with no cursor range, used to clear the composition shown
    /// without ending its session.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::TextPreedit;
    ///
    /// let empty = TextPreedit::empty();
    /// assert_eq!(empty.text(), "");
    /// assert_eq!(empty.cursor_byte_range(), None);
    /// ```
    pub fn empty() -> Self {
        Self {
            text: String::new(),
            cursor: None,
        }
    }
    /// Uncommitted UTF-8 content.
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Optional selected UTF-8 byte range within preedit, whose `end` is the
    /// caret.
    #[must_use]
    pub fn cursor_byte_range(&self) -> Option<std::ops::Range<usize>> {
        self.cursor.clone()
    }
}

/// An action a text editor performs on its own text: a clipboard or selection
/// action on its selection and caret, beginning an edit or discarding a draft.
///
/// This is the contract behind the built-in editors' clipboard chords and their
/// context menu, and the same one a custom editor implements through
/// [`Component::text_command`](crate::Component::text_command). Requesting a
/// command never reads the clipboard on the caller's behalf; the receiving
/// editor decides what its own selection means. Only two commands request
/// focus: [`Self::BeginEdit`], which the editor answers by requesting focus
/// for its editing part, and [`Self::DiscardDraft`], with which an in-place
/// control whose editor holds focus returns it to the control (an
/// `InlineText` in row mode
/// leaves it to its nearest focusable ancestor instead); neither moves focus
/// out of the target control.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TextCommand {
    /// Writes the selection to the clipboard, leaving the text unchanged.
    Copy,
    /// Writes the selection to the clipboard, then deletes it as one undo step.
    /// A failed clipboard write preserves the text.
    Cut,
    /// Replaces the selection with the clipboard text, or inserts it at the caret
    /// when nothing is selected.
    Paste,
    /// Inserts the clipboard text immediately before the word or selection at the
    /// caret, as a separate word.
    ///
    /// "Before" is logical order, not a visual side, so the result is the same in
    /// right-to-left runs. The clipboard text is trimmed and a single space is
    /// added on a side whose neighbor is neither whitespace nor the end of the
    /// text. With no word at the caret the nearest preceding word is used, which
    /// may be on an earlier line; with no such word the caret is. Any selection
    /// stays selected.
    PasteBefore,
    /// Inserts the clipboard text immediately after the word or selection at the
    /// caret, as a separate word. Mirrors [`Self::PasteBefore`] in every respect,
    /// searching forward when the caret touches no word.
    PasteAfter,
    /// Selects all text, without changing it or touching the clipboard. A
    /// text editor and a `SelectableText` answer it;
    /// an empty text reports `Unavailable`.
    SelectAll,
    /// Begins editing in an editor that has a resting state, as its own
    /// editing key (Enter or F2) does, without depending on the keyboard's
    /// state. This is how code starts a rename, for example from a list's
    /// `on_activate` or a menu command.
    ///
    /// It is the one command that moves focus. `Handled` means the editor
    /// began editing: its draft is open with the text selected, inspection
    /// reports it, and the editor has requested focus for its editing part.
    /// That request settles at a flush:
    /// [`Runtime::text_command`](crate::Runtime::text_command) delivers at
    /// once and does not flush, so focus moves at the next flush;
    /// [`EventContext::request_text_command`](crate::EventContext::request_text_command)
    /// is delivered in the event phase of a flush, and its focus request
    /// settles at the end of that flush when the flush succeeds (see
    /// [`EventContext::request_focus`](crate::EventContext::request_focus)).
    /// Inspection reports editing in the
    /// editor's own property: `InlineText` reports
    /// `editing: true`, and the inline rows
    /// (`InlineInteger`,
    /// `InlineDecimal`,
    /// `InlineSlider` and
    /// `InlineReadout`) report `text_editing: true`.
    ///
    /// A resting editor does exactly what its Enter/F2 path does and answers
    /// `Unavailable` wherever that path does nothing, such as while it is
    /// disabled. `InlineText`,
    /// `InlineInteger`,
    /// `InlineDecimal`,
    /// `InlineSlider` and
    /// `InlineReadout` answer it at rest, each as its
    /// own documentation states; an editor that is already editing, and one
    /// that has no resting state, such as a
    /// `TextField`, answers `Unavailable`, as
    /// `SelectableText` does. A component without a
    /// text-command handler answers `NotAnEditor`. A custom editor answers it
    /// from [`Component::text_command`](crate::Component::text_command) like
    /// the other commands.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, Element, EventContext, Runtime, RuntimeError, Signal, TextCommand,
    ///     TextCommandOutcome, UpdateContext,
    /// };
    /// use std::time::Duration;
    /// struct InlineEditor {
    ///     value: Signal<String>,
    ///     editing: bool,
    /// }
    /// impl Component for InlineEditor {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn focusable(&self) -> bool { true }
    ///     fn text_command(
    ///         &mut self,
    ///         cx: &mut EventContext,
    ///         command: TextCommand,
    ///     ) -> Result<TextCommandOutcome, RuntimeError> {
    ///         if command == TextCommand::BeginEdit {
    ///             self.editing = true;
    ///             cx.request_focus();
    ///             return Ok(TextCommandOutcome::Handled);
    ///         }
    ///         Ok(TextCommandOutcome::Unavailable)
    ///     }
    ///     fn text_input(&mut self, _: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
    ///         if self.editing {
    ///             self.value.set(text.to_owned())?;
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let name = ui.signal(String::from("Draft"));
    /// let label = ui.mount_tree(Element::new(
    ///     "name",
    ///     InlineEditor { value: name.clone(), editing: false },
    /// ))?;
    /// ui.flush(Duration::ZERO)?;
    /// let outcome = ui.text_command(&label, TextCommand::BeginEdit)?;
    /// assert_eq!(outcome, TextCommandOutcome::Handled);
    /// ui.flush(Duration::ZERO)?;
    /// ui.text_input("Final")?;
    /// assert_eq!(name.get()?, "Final");
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    BeginEdit,
    /// Discards the editor's draft, as Escape does, without writing.
    ///
    /// The shown text returns to the value at rest; nothing is written, saved
    /// or proposed, and the local undo history is cleared as after Escape. A
    /// composition and a selection drag end first. An in-place editing
    /// session (`InlineText`, the text mode of
    /// `InlineInteger`,
    /// `InlineDecimal` and
    /// `InlineSlider`) ends unsaved; a parameter draft
    /// and its gesture are cancelled; a `SearchField`'s
    /// pending debounced query is dropped unwritten. The editor's
    /// `on_modified` reports `false`, and `on_rejection` reports `None` when
    /// a refusal was shown. An [`EditorSession`](crate::EditorSession)
    /// receives nothing and its edit stays open, as after an application
    /// write: its next completion reports
    /// [`EditorOutcome::Unchanged`](crate::EditorOutcome::Unchanged).
    ///
    /// It is how an application drops a draft a field keeps, for example one
    /// a disabled field holds (see the
    /// [draft policy](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/text-drafts.md#draft-policy)),
    /// without touching the binding: writing the bound value the field
    /// already shows changes nothing. Because it changes no application data,
    /// an editor answers it also while it is disabled or read-only. It
    /// answers `Handled` when there was a draft and `Unavailable` when there
    /// was none; `TextField` and
    /// `TextArea` hold one only in draft mode.
    /// `SelectableText` answers `Unavailable` and
    /// a component without a text-command handler `NotAnEditor`.
    ///
    /// [`Runtime::text_command`](crate::Runtime::text_command) and
    /// [`EventContext::request_text_command`](crate::EventContext::request_text_command)
    /// deliver it without focus, so it reaches an unfocused or disabled
    /// field. It moves no focus out of the control: an in-place session that
    /// holds focus returns it to its control, as Escape does, at the next
    /// flush after `Runtime::text_command` and at the end of the delivering
    /// flush after `request_text_command`. The exception is an
    /// `InlineText` in row mode,
    /// which is not focusable at rest: as when Escape ends its session, it
    /// requests no focus, and at that flush focus falls back to its nearest
    /// focusable ancestor, such as its list.
    ///
    /// The command belongs to the control that owns the draft, which decides
    /// what discarding means; aim it at that control. The in-place controls
    /// answer it themselves, whether or not their session holds focus. A
    /// `DraftEditor` answers `Unavailable` and changes
    /// nothing, so a command aimed at the focused editor inside a control
    /// does nothing, and a custom owner of a `DraftEditor` keeps its own
    /// policy unless its [`text_command`](crate::Component::text_command)
    /// answers this command, for example with
    /// `DraftEditorController::end`.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, ComponentDetails, Element, EventContext, InspectValue, Runtime, RuntimeError,
    ///     Signal, TextCommand, TextCommandOutcome, UpdateContext,
    /// };
    /// use std::time::Duration;
    /// struct DraftField {
    ///     bound: Signal<i64>,
    ///     draft: Option<String>,
    /// }
    /// impl Component for DraftField {
    ///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         let _ = cx.read(&self.bound)?;
    ///         Ok(())
    ///     }
    ///     fn text_command(
    ///         &mut self,
    ///         _: &mut EventContext,
    ///         command: TextCommand,
    ///     ) -> Result<TextCommandOutcome, RuntimeError> {
    ///         if command == TextCommand::DiscardDraft && self.draft.take().is_some() {
    ///             return Ok(TextCommandOutcome::Handled);
    ///         }
    ///         Ok(TextCommandOutcome::Unavailable)
    ///     }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         let shown = self.draft.clone().unwrap_or_else(|| self.bound.get().unwrap_or(0).to_string());
    ///         ComponentDetails {
    ///             properties: [("text".to_owned(), InspectValue::Text(shown))].into(),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let count = ui.signal(7_i64);
    /// let field = ui.mount_tree(Element::new(
    ///     "count",
    ///     DraftField { bound: count.clone(), draft: Some("42".into()) },
    /// ))?;
    /// ui.flush(Duration::ZERO)?;
    /// let text = |ui: &Runtime| ui.inspect().components.into_iter()
    ///     .find(|c| c.key == "count").map(|c| c.details.properties["text"].clone());
    /// assert_eq!(text(&ui), Some(InspectValue::Text("42".into())));
    /// let outcome = ui.text_command(&field, TextCommand::DiscardDraft)?;
    /// assert_eq!(outcome, TextCommandOutcome::Handled);
    /// assert_eq!(count.get()?, 7); // nothing was written
    /// assert_eq!(text(&ui), Some(InspectValue::Text("7".into())));
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    DiscardDraft,
}

/// Outcome of a [`TextCommand`] delivered to a component.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TextCommandOutcome {
    /// The component is not a text editor and ignored the command.
    NotAnEditor,
    /// The editor understood the command but had nothing to do: no selection to
    /// copy, no clipboard text to paste, a read-only or disabled field, or a
    /// paste the field refused because its text would exceed
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES).
    Unavailable,
    /// The editor carried out the command.
    Handled,
}

/// What came of [`Runtime::set_number`](crate::Runtime::set_number). More
/// outcomes may follow; treat an unknown one as [`Self::Unavailable`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SetNumberOutcome {
    /// The component has no number of its own to set. The default of
    /// [`Component::set_number`](crate::Component::set_number).
    NotOffered,
    /// It has one that cannot be set now: it is disabled or read-only, its
    /// parameter takes no edits, a typed draft is in progress in it, or a gesture
    /// is, for a parameter also in another view. What is in progress stays as it
    /// is.
    Unavailable,
    /// The number is not finite, outside the range, not a whole step, has more
    /// decimals than the parameter keeps
    /// ([`ParameterSpec::with_decimals`](crate::ParameterSpec::with_decimals)), or
    /// is one that the application refuses or would store as another. The value is what it was.
    Refused,
    /// The number was submitted as one complete edit, which ends a draft typed in
    /// another view of the value as any other write does, or was the value already,
    /// in which case there was no edit. A parameter with a remote authority can
    /// still turn it down later, and a callback that hears of the edit can have
    /// written something else since.
    Set,
}

/// A platform clipboard operation failed; the edit must preserve its source text.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ClipboardError {
    /// No service or supported compositor clipboard protocol is available.
    #[error("clipboard is unavailable")]
    Unavailable,
    /// Clipboard has no UTF-8 text.
    #[error("clipboard contains no text")]
    NoText,
    /// Another client holds the platform clipboard right now; the same
    /// operation may succeed when retried later.
    #[error("clipboard is held by another client")]
    Busy,
    /// Reading or writing the clipboard failed for a reason the service does
    /// not classify, such as a display-server timeout. The text is the service's
    /// own description, which may be empty; it is diagnostic, not a stable value
    /// to match on.
    #[error("clipboard operation failed{}", describe(.0))]
    Failed(String),
}

/// The service's description after a separator, or nothing when it has none.
fn describe(description: &str) -> String {
    if description.is_empty() {
        String::new()
    } else {
        format!(": {description}")
    }
}

/// UI-thread plain-text clipboard service for custom hosts.
///
/// The native App installs its adapter automatically. Headless runtimes start
/// without a service. Implementations must return failures, retain ownership of
/// copied data as required by their platform, and never access live widgets.
/// Calls are synchronous ordinary UI operations, never safe for time-critical callbacks.
/// An implementation is `'static`, as
/// [`Runtime::set_clipboard`](crate::host::HostIntegration::set_clipboard) requires: it owns
/// its storage or shares it through an `Rc`, such as a struct holding an
/// `Rc<RefCell<String>>`, never borrowing from a local.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a clipboard service",
    label = "`{Self}` does not implement `Clipboard`",
    note = "implement `Clipboard` (`read_text`, `write_text`) on a type that owns its storage, such as a struct holding an `Rc<RefCell<String>>`"
)]
pub trait Clipboard {
    /// Reads owned UTF-8 text.
    /// The service may allocate the complete clipboard payload; editor limits
    /// bound accepted text, not operating-system or custom service allocations.
    ///
    /// # Errors
    /// An implementation returns [`ClipboardError::Unavailable`] when no clipboard service
    /// or protocol is reachable, [`ClipboardError::NoText`] when the clipboard holds no
    /// UTF-8 text, [`ClipboardError::Busy`] when another client holds it right now, and
    /// [`ClipboardError::Failed`] with its own description for any other failure.
    fn read_text(&mut self) -> Result<String, ClipboardError>;
    /// Writes text; cut must delete its selection only after this succeeds.
    ///
    /// # Errors
    /// An implementation returns [`ClipboardError::Unavailable`], [`ClipboardError::Busy`]
    /// or [`ClipboardError::Failed`] under the conditions of [`Self::read_text`]; the
    /// caller keeps its text.
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

/// Focused component's IME candidate anchor in local logical coordinates.
///
/// Return only for enabled editable components. The runtime translates and clips
/// this to the window; platform handles and composition text are never exposed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInputState {
    /// Component-local native composition session. Increase after canceling
    /// composition (including external replacement or caret repositioning during
    /// composition); never reuse a value. An empty preedit alone is no reason to
    /// increase it: window systems send one right before the commit, whose text
    /// the host delivers with the same session. On exhaustion disable IME by returning
    /// no state. Hosts must reset native composition when this or owner changes.
    pub session: u64,
    /// Current caret rectangle, relative to the component allocation.
    pub caret: Rect,
}
