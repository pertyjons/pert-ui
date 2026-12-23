//! Commands, typing, composition and undo.

use super::{
    conceal::{CONCEAL_DOT, concealed_offset, revealed_offset},
    editor::{Availability, Editor, Snapshot},
    spaced_paste,
};
use crate::*;
use std::{collections::VecDeque, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

impl<M: Copy + Default + PartialEq> Editor<M> {
    /// Replaces the selected value with a typed start's text, which may be
    /// empty, as one undoable edit. Text this editor cannot hold fails with
    /// its text error and leaves the value selected; a read-only editor keeps
    /// its value.
    pub(crate) fn type_start(
        &mut self,
        cx: &mut EventContext,
        text: &str,
    ) -> Result<(), RuntimeError> {
        self.validate(text)?;
        if !self.enabled || self.locked() {
            return Ok(());
        }
        self.cancel_composition();
        let range = self.real_range();
        self.replace(cx, range, text, true).map(|_| ())
    }

    /// Clipboard text as the editor inserts it: every line break, including
    /// NEL, vertical tab and form feed, becomes LF (a space in a single-line
    /// field), a tab stays a tab in a multiline field and becomes a space
    /// otherwise, and every other control character is dropped.
    fn paste_text(&self, text: &str) -> String {
        let text: String = text
            .replace("\r\n", "\n")
            .chars()
            .filter_map(|c| match c {
                '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => Some('\n'),
                '\n' | '\t' => Some(c),
                c if c.is_control() => None,
                c => Some(c),
            })
            .collect();
        self.line_breaks(&text)
    }

    /// Ends what a newly refused edit or input leaves behind: a composition
    /// and the drags in progress.
    pub(crate) fn lock_edits(&mut self) {
        self.cancel_composition();
        self.dragging = false;
        self.bar_drag = None;
    }

    /// Applies the effective availability and editability, cancelling what a
    /// revocation ends. Drafts are never touched here.
    pub(crate) fn set_availability(&mut self, enabled: bool, editable: bool) -> Availability {
        let read_only = !editable || self.owner_lock;
        let disabled = self.enabled && !enabled;
        let locked = !self.read_only && read_only;
        if disabled || locked {
            self.lock_edits();
        }
        let changed = self.enabled != enabled || self.read_only != read_only;
        self.enabled = enabled;
        self.editable = editable;
        self.read_only = read_only;
        Availability {
            changed,
            disabled,
            locked,
        }
    }

    pub(crate) fn cancel_composition(&mut self) {
        self.preedit = None;
        self.ime_session = self.ime_session.and_then(|n| n.checked_add(1));
    }

    pub(crate) fn reset(&mut self) {
        self.cancel_composition();
        self.dragging = false;
        self.bar_drag = None;
        self.bar_hover = false;
        self.hovered = false;
        self.reveal_hover = false;
        self.clear_hover = false;
        self.click_series.reset();
        self.clicks = 0;
        self.focused = false;
        self.blink_at = None;
        self.restart_blink = true;
    }

    pub(crate) fn changed(&mut self, cx: &mut EventContext) {
        self.reveal.set(true);
        self.restart_blink = true;
        cx.invalidate(Invalidation::Paint);
    }

    /// Whether `command` would do something in the editor's current state.
    ///
    /// `clipboard` is whether the clipboard currently holds text; the caller reads
    /// it once when it needs the answer, so this never performs clipboard I/O.
    pub(crate) fn command_available(&self, command: crate::TextCommand, clipboard: bool) -> bool {
        use crate::TextCommand as C;
        if !self.enabled {
            return false;
        }
        match command {
            // Concealed text never reaches the clipboard, and a spaced paste
            // would place text by word boundaries the dots do not show.
            C::Copy | C::Cut | C::PasteBefore | C::PasteAfter if self.concealed => false,
            C::Copy => !self.selection.get().byte_range().is_empty(),
            C::Cut => !self.locked() && !self.selection.get().byte_range().is_empty(),
            C::Paste | C::PasteBefore | C::PasteAfter => !self.locked() && clipboard,
            C::SelectAll => !self.text.is_empty(),
            // The editor is always editing; nothing begins.
            C::BeginEdit => false,
            C::DiscardDraft => self.dirty(),
            _ => false,
        }
    }

    pub(crate) fn command(
        &mut self,
        cx: &mut EventContext,
        command: crate::TextCommand,
    ) -> Result<crate::TextCommandOutcome, RuntimeError> {
        use crate::{TextCommand as C, TextCommandOutcome as R};
        if command == C::DiscardDraft {
            // Changes no application data, so a disabled or read-only editor
            // answers it too.
            return self.discard_draft(cx);
        }
        if !self.enabled {
            return Ok(R::Unavailable);
        }
        // A clipboard read failure other than an empty clipboard must propagate
        // rather than silently becoming an unavailable command.
        let read = |cx: &mut EventContext| match cx.clipboard_text() {
            Ok(text) => Ok(Some(text)),
            Err(RuntimeError::Clipboard(ClipboardError::NoText)) => Ok(None),
            Err(error) => Err(error),
        };
        match command {
            C::Copy | C::Cut | C::PasteBefore | C::PasteAfter if self.concealed => {
                Ok(R::Unavailable)
            }
            C::Copy | C::Cut => {
                let cut = command == C::Cut;
                let range = self.selection.get().byte_range();
                if range.is_empty() || (cut && self.locked()) {
                    return Ok(R::Unavailable);
                }
                // Cut deletes only after the write succeeds, so a clipboard
                // failure cannot lose the text.
                cx.set_clipboard_text(&self.text[range.clone()])?;
                if cut {
                    // An edit during composition starts a new IME session, so
                    // the host resets native composition before its next commit.
                    self.cancel_composition();
                    self.replace(cx, range, "", true)?;
                }
                Ok(R::Handled)
            }
            C::Paste => {
                if self.locked() {
                    return Ok(R::Unavailable);
                }
                let text = read(cx)?.map(|text| self.paste_text(&text));
                match text {
                    Some(text) if !text.is_empty() => {
                        self.cancel_composition();
                        Ok(if self.insert(cx, &text)? {
                            R::Handled
                        } else {
                            // The cancelled composition leaves the picture.
                            self.changed(cx);
                            R::Unavailable
                        })
                    }
                    _ => Ok(R::Unavailable),
                }
            }
            C::PasteBefore | C::PasteAfter => {
                if self.locked() {
                    return Ok(R::Unavailable);
                }
                let Some(text) = read(cx)? else {
                    return Ok(R::Unavailable);
                };
                let normalized = self.paste_text(&text);
                let Some((at, insert, keep)) = spaced_paste::resolve(
                    &self.text,
                    self.selection.get().byte_range(),
                    &normalized,
                    command == C::PasteAfter,
                ) else {
                    return Ok(R::Unavailable);
                };
                self.cancel_composition();
                if !Self::fitting(self.replace(cx, at..at, &insert, true))?.unwrap_or(false) {
                    // The cancelled composition leaves the picture.
                    self.changed(cx);
                    return Ok(R::Unavailable);
                }
                // `replace` leaves a collapsed caret after the insertion; a spaced
                // paste places text beside its target and keeps that target selected.
                let layout = self.layout(cx)?;
                self.selection
                    .set(TextSelection::snapped(&layout, keep.start, keep.end));
                self.changed(cx);
                Ok(R::Handled)
            }
            C::SelectAll => {
                if self.text.is_empty() {
                    return Ok(R::Unavailable);
                }
                let layout = self.layout(cx)?;
                self.selection
                    .set(TextSelection::snapped(&layout, 0, usize::MAX));
                self.changed(cx);
                Ok(R::Handled)
            }
            // The editor has no resting state: it is always editing.
            C::BeginEdit => Ok(R::Unavailable),
            C::DiscardDraft => self.discard_draft(cx),
            _ => Ok(R::Unavailable),
        }
    }

    /// [`TextCommand::DiscardDraft`]: discards a draft as Escape does, ending
    /// a composition and a selection drag first, without writing; `Unavailable`
    /// without a draft. A session's edit stays open, and its next completion
    /// reports `Unchanged`, as after an application write.
    fn discard_draft(
        &mut self,
        cx: &mut EventContext,
    ) -> Result<crate::TextCommandOutcome, RuntimeError> {
        if !self.dirty() {
            return Ok(crate::TextCommandOutcome::Unavailable);
        }
        self.cancel_composition();
        if std::mem::take(&mut self.dragging) {
            cx.release_pointer();
        }
        self.discard();
        self.changed(cx);
        self.report.clear(cx)?;
        Ok(crate::TextCommandOutcome::Handled)
    }

    /// Empties the text as one undoable edit, through the same path as typing:
    /// written at once without draft mode, kept as a draft until saved in it.
    pub(crate) fn clear_text(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if !self.clear_shown() {
            return Ok(());
        }
        self.dragging = false;
        self.click_series.reset();
        self.clicks = 0;
        let len = self.text.len();
        self.replace(cx, 0..len, "", true)?;
        Ok(())
    }

    pub(crate) fn input_state(&self) -> Option<TextInputState> {
        // A concealed editor asks for no IME, so no candidate window ever
        // shows its text; typed key text still arrives as committed text.
        if !self.enabled || self.locked() || !self.active || self.concealed {
            return None;
        }
        let prepared = self.prepared.borrow();
        let p = prepared.as_ref()?;
        // The current selection on the prepared layout, as before, pinned
        // like the painted caret.
        let caret = self.display_selection(&p.layout).caret(&p.layout).ok()?;
        let [x, y, w, h] = p
            .horizontal
            .caret(caret)
            .ok()?
            .offset(p.origin[0], p.origin[1])
            .ok()?
            .values();
        let [ix, iy, iw, ih] = p.inner.values();
        let w = w.min(iw);
        let h = h.min(ih);
        // Rounding can put the far bound a fraction below the near one when
        // the caret fills the inner box; `clamp` panics on such bounds.
        let caret = Rect::new(
            x.clamp(ix, (ix + iw - w).max(ix)),
            y.clamp(iy, (iy + ih - h).max(iy)),
            w,
            h,
        )
        .ok()?;
        Some(TextInputState {
            caret,
            session: self.ime_session?,
        })
    }

    pub(crate) fn replace(
        &mut self,
        cx: &mut EventContext,
        range: Range<usize>,
        insert: &str,
        history: bool,
    ) -> Result<bool, RuntimeError> {
        self.replace_with_payload(cx, range, insert, history, M::default())
    }

    pub(crate) fn replace_with_payload(
        &mut self,
        cx: &mut EventContext,
        range: Range<usize>,
        insert: &str,
        history: bool,
        payload: M,
    ) -> Result<bool, RuntimeError> {
        let mut candidate = self.text.clone();
        candidate.replace_range(range.clone(), insert);
        if candidate.len() > crate::TextEditError::MAX_TEXT_BYTES
            || self.shown(&candidate).len() > crate::TextEditError::MAX_TEXT_BYTES
            || (self.concealed
                && candidate
                    .graphemes(true)
                    .count()
                    .saturating_mul(CONCEAL_DOT.len())
                    > crate::TextEditError::MAX_TEXT_BYTES)
        {
            // A full field refuses the edit like any editor at its limit;
            // valid input is not a component failure.
            return Ok(false);
        }
        self.validate(&candidate)?;
        let layout = self.layout_of(cx, &candidate)?;
        self.publish_text(&candidate)?;
        if candidate != self.text {
            self.rejection = None;
        }
        if history && (candidate != self.text || payload != self.payload) {
            let masked = self.masked();
            Self::push(
                &mut self.undo,
                Snapshot {
                    payload: self.payload,
                    text: self.text.clone(),
                    selection: self.selection.get(),
                    insertion: self.selection.insertion(),
                    masked,
                },
            );
            self.redo.clear();
        }
        let end = range.start + insert.len();
        let caret = self.shown_offset(&candidate, end);
        self.text = candidate;
        self.payload = payload;
        self.selection
            .set(TextSelection::snapped(&layout, caret, caret));
        if self.real_range().start != end {
            self.selection.set_insertion(Some(end));
        }
        self.preedit = None;
        self.changed(cx);
        Ok(true)
    }

    fn push(queue: &mut VecDeque<Snapshot<M>>, snapshot: Snapshot<M>) {
        if queue.len() == 32 {
            queue.pop_front();
        }
        queue.push_back(snapshot);
    }

    /// Inserts at the composition or selection; `false` when nothing changed,
    /// including an edit refused at the byte limit or a preparation limit
    /// without an error.
    pub(crate) fn insert(
        &mut self,
        cx: &mut EventContext,
        text: &str,
    ) -> Result<bool, RuntimeError> {
        if !self.enabled || self.locked() || text.is_empty() {
            return Ok(false);
        }
        let normalized = self.line_breaks(text);
        let range = self
            .preedit
            .as_ref()
            .map_or_else(|| self.real_range(), |(_, r)| r.clone());
        // The preparation precedes every change, so a refusal leaves the
        // text, selection and history as they were.
        let inserted = Self::fitting(self.replace(cx, range, &normalized, true))?.unwrap_or(false);
        if !inserted && self.preedit.take().is_some() {
            // A refused commit still ends the composition it came from.
            self.changed(cx);
        }
        Ok(inserted)
    }

    pub(crate) fn compose(
        &mut self,
        cx: &mut EventContext,
        text: &TextPreedit,
    ) -> Result<(), RuntimeError> {
        if !self.enabled || self.locked() || self.concealed {
            return Ok(());
        }
        if text.text().is_empty() {
            self.preedit = None;
            self.changed(cx);
            return Ok(());
        }
        let range = self
            .preedit
            .as_ref()
            .map_or_else(|| self.real_range(), |(_, r)| r.clone());
        let mut candidate = self.text.clone();
        candidate.replace_range(range.clone(), text.text());
        // A composition that would not fit, in bytes or in what one text
        // preparation holds, is not shown, like a refused edit, until one
        // that fits or the commit arrives.
        let fits = candidate.len() <= crate::TextEditError::MAX_TEXT_BYTES && {
            self.validate(text.text())?;
            self.validate(&candidate)?;
            Self::fitting(cx.text(&candidate, self.width(), self.style))?.is_some()
        };
        if !fits {
            if self.preedit.take().is_some() {
                self.changed(cx);
            }
            return Ok(());
        }
        self.preedit = Some((text.clone(), range));
        self.changed(cx);
        Ok(())
    }

    pub(crate) fn undo(&mut self, cx: &mut EventContext, redo: bool) -> Result<(), RuntimeError> {
        let snapshot = if redo {
            self.redo.back()
        } else {
            self.undo.back()
        }
        .cloned();
        if let Some(snapshot) = snapshot {
            let layout = self.layout_of(cx, &snapshot.text)?;
            self.publish_text(&snapshot.text)?;
            self.rejection = None;
            // A snapshot taken while the text was shown in the other form
            // (concealed or revealed) moves its selection into this form.
            let selection = if snapshot.masked == self.masked() {
                snapshot.selection
            } else {
                let convert = |offset| {
                    if snapshot.masked {
                        revealed_offset(&snapshot.text, offset)
                    } else {
                        concealed_offset(&snapshot.text, offset)
                    }
                };
                TextSelection::snapped(
                    &layout,
                    convert(snapshot.selection.anchor_byte()),
                    convert(snapshot.selection.focus_byte()),
                )
            };
            let old = Snapshot {
                payload: std::mem::replace(&mut self.payload, snapshot.payload),
                text: std::mem::replace(&mut self.text, snapshot.text),
                selection: self.selection.get(),
                insertion: self.selection.insertion(),
                masked: self.masked(),
            };
            self.selection.set(selection);
            self.selection.set_insertion(snapshot.insertion);
            if redo {
                self.redo.pop_back();
                Self::push(&mut self.undo, old);
            } else {
                self.undo.pop_back();
                Self::push(&mut self.redo, old);
            }
            self.changed(cx);
        }
        Ok(())
    }
}
