//! Keys and pointer input of an editor.

use super::{
    draft::DraftAlign,
    editor::{Editor, Horizontal},
    keys::{command_modifier, key_movement, word_modifier},
    selecting::extension,
};
use crate::shared::{keys::plain_or_shift, support::centered, thumb_drag::ThumbInput};
use crate::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

impl<M: Copy + Default + PartialEq> Editor<M> {
    /// Whether `e` presses the clear button, which an owner that clears in its
    /// own way answers first.
    pub(super) fn presses_clear(&self, cx: &EventContext, e: PointerEvent) -> bool {
        e.kind() == PointerKind::Press(PointerButton::Primary)
            && !e.is_outside()
            && self.clear_shown()
            && self.clear_button.contains(Self::local(cx, e))
    }

    /// Applies a requested reveal of the displayed `caret` and clamps the
    /// scroll offsets, returning the painted text origin. When the viewport is
    /// narrower than the caret, the caret's end wins and its start is clipped.
    pub(crate) fn position(
        &self,
        layout: &TextLayout,
        inner: Rect,
        caret: Rect,
        horizontal: Horizontal,
    ) -> [f32; 2] {
        let [px, py, w, h] = inner.values();
        let [x, y, cw, ch] = caret.values();
        let mut scroll = self.scroll.get();
        if self.reveal.replace(false) {
            for (axis, start, end, space) in [(0, x, x + cw, w), (1, y, y + ch, h)] {
                if start < scroll[axis] {
                    scroll[axis] = start;
                }
                if end > scroll[axis] + space {
                    scroll[axis] = (end - space).max(0.0);
                }
            }
        }
        scroll[0] = scroll[0].clamp(0.0, horizontal.max_scroll);
        scroll[1] = scroll[1].clamp(0.0, (layout.size().height() - h).max(0.0));
        self.scroll.set(scroll);
        let spare = w - layout.size().width() - cw;
        // `spare` keeps room for the caret after the text, so a centered line
        // is centered in the width the caret leaves.
        let x = match self.align {
            DraftAlign::End if !self.multi && spare > 0.0 => px + spare,
            DraftAlign::Center if !self.multi && spare > 0.0 => px + spare / 2.0,
            _ => px - scroll[0],
        };
        let y = if self.multi {
            py - scroll[1]
        } else if self.embedded {
            let (above, below) = layout.first_line_box().unwrap_or((0.0, 0.0));
            py + ((h - above - below).max(0.0) / 2.0) + above
                - layout.first_baseline().unwrap_or(0.0)
                - scroll[1]
        } else {
            py + centered(h, layout.size().height()) - scroll[1]
        };
        [x, y]
    }

    /// Scrolls to where a held thumb was moved.
    fn scroll_to_thumb(&self, cx: &mut EventContext, offset: f64) {
        let [x, old] = self.scroll.get();
        let next = offset as f32;
        if next != old {
            self.scroll.set([x, next]);
            self.reveal.set(false);
            cx.invalidate(Invalidation::Paint);
        }
    }

    pub(crate) fn set_hover(&mut self, cx: &mut EventContext, hovered: bool) {
        let hovered = hovered && !self.embedded;
        if self.hovered != hovered {
            self.hovered = hovered;
            if self.enabled() {
                cx.invalidate(Invalidation::Paint);
            }
        }
        if !hovered {
            self.point_at_buttons(cx, PointerKind::Leave, None);
            self.thumb.leave(cx);
        }
    }

    /// Whether a pointer event at the local `point` presses the reveal button,
    /// and whether the clear button.
    fn point_at_buttons(
        &mut self,
        cx: &mut EventContext,
        kind: PointerKind,
        point: Option<Point>,
    ) -> (bool, bool) {
        let reveal = self.enabled() && self.reveal_shown();
        let clear = self.enabled() && self.clear_shown();
        (
            self.reveal_button.pointer(cx, kind, point, reveal),
            self.clear_button.pointer(cx, kind, point, clear),
        )
    }

    // Local pointer position relative to this editor's own bounds. An unarranged
    // editor has no origin to subtract, so the window position is already local.
    fn local(cx: &EventContext, e: PointerEvent) -> Point {
        cx.to_local(e.position()).unwrap_or(e.position())
    }

    pub(crate) fn cursor(&self, point: Point) -> Option<CursorIcon> {
        if !self.enabled() {
            return None;
        }
        if (self.reveal_shown() && self.reveal_button.contains(point))
            || (self.clear_shown() && self.clear_button.contains(point))
        {
            return Some(CursorIcon::Default);
        }
        let over_bar = self
            .bar()
            .ok()
            .flatten()
            .is_some_and(|bar| self.thumb.is_held() || bar.track.contains(point));
        Some(if over_bar {
            CursorIcon::Default
        } else {
            CursorIcon::Text
        })
    }

    pub(crate) fn key(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.enabled() || !e.transition.is_down() {
            return Ok(InputOutcome::Ignored);
        }
        if let Some(outcome) = self.session_key(cx, e)? {
            return Ok(outcome);
        }
        let m = cx.modifiers();
        let command = command_modifier(m);
        if e.code == KeyCode::Escape {
            return self.escape(cx);
        }
        if self.preedit.is_some() {
            return Ok(InputOutcome::Handled);
        }
        if e.requests_context_menu(m) {
            return self.open_menu(cx, None);
        }
        if self.reveal_shown() && e.code == KeyCode::F8 && m.alt && !m.control && !m.super_key {
            if e.transition == KeyTransition::Pressed {
                self.set_revealed(cx, !self.revealed)?;
            }
            return Ok(InputOutcome::Handled);
        }
        let layout = self.layout(cx)?;
        if command && !m.shift && e.code == KeyCode::KeyA {
            self.select(&layout, 0, usize::MAX);
            self.changed(cx);
            return Ok(InputOutcome::Handled);
        }
        // The chords and the context menu share one implementation, so a custom
        // editor reproducing the contract behaves identically for both.
        if command && !m.shift && matches!(e.code, KeyCode::KeyC | KeyCode::KeyX) {
            let which = if e.code == KeyCode::KeyX {
                crate::TextCommand::Cut
            } else {
                crate::TextCommand::Copy
            };
            self.command(cx, which)?;
            return Ok(InputOutcome::Handled);
        }
        if command && !m.shift && e.code == KeyCode::KeyV {
            self.command(cx, crate::TextCommand::Paste)?;
            return Ok(InputOutcome::Handled);
        }
        if command
            && (e.code == KeyCode::KeyZ
                || (!cfg!(target_os = "macos") && !m.shift && e.code == KeyCode::KeyY))
        {
            if self.accepts_edits() {
                self.undo(cx, m.shift || e.code == KeyCode::KeyY)?;
            }
            return Ok(InputOutcome::Handled);
        }
        // A single line has no line to move to: modified Up/Down chords that
        // have no single-line editing meaning are left to ancestors and
        // command bindings (Option/Control on macOS, Alt/Super elsewhere).
        if !self.multi
            && matches!(e.code, KeyCode::ArrowUp | KeyCode::ArrowDown)
            && if cfg!(target_os = "macos") {
                m.alt || m.control
            } else {
                m.alt || m.super_key
            }
        {
            return Ok(InputOutcome::Ignored);
        }
        if let Some(movement) = key_movement(e.code, m) {
            self.selection.set(
                self.selection
                    .get()
                    .moved(&layout, movement, extension(m.shift)),
            );
            self.changed(cx);
            return Ok(InputOutcome::Handled);
        }
        if !self.accepts_edits() {
            return Ok(InputOutcome::Ignored);
        }
        match e.code {
            KeyCode::Backspace | KeyCode::Delete => {
                let mut range = self.real_range();
                if range.is_empty() {
                    range = self.deletion(&layout, range.start, e.code == KeyCode::Backspace, m);
                }
                self.replace(cx, range, "", true)?;
            }
            KeyCode::Enter if plain_or_shift(m) => {
                if self.multi {
                    self.insert(cx, "\n")?;
                } else if e.transition == KeyTransition::Pressed
                    && self.submit_save(cx)?
                    && let Some(submit) = &mut self.submit
                {
                    (submit)(cx, &self.text)?;
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }

    /// Escape ends one thing: a scroll drag, a composition, a selection (with
    /// the drag making it), or else the draft. With nothing to end it is left
    /// to the owner.
    fn escape(&mut self, cx: &mut EventContext) -> Result<InputOutcome, RuntimeError> {
        if self.thumb.end(cx, self.shown_bar()?) {
            return Ok(InputOutcome::Handled);
        }
        let selection = self.selection.get();
        if self.preedit.is_none() && !self.dragging && selection.byte_range().is_empty() {
            if !self.dirty() && self.rejection.is_none() {
                // A refusal whose draft an application write discarded
                // ends here; Escape still bubbles to the owner.
                self.report.clear(cx)?;
                return Ok(InputOutcome::Ignored);
            }
            self.discard();
            self.changed(cx);
            self.report.clear(cx)?;
            return Ok(InputOutcome::Handled);
        }
        if self.preedit.is_some() {
            self.cancel_composition();
        } else {
            let caret = selection.focus_byte();
            let layout = self.layout(cx)?;
            self.select(&layout, caret, caret);
        }
        self.dragging = false;
        cx.release_pointer();
        self.changed(cx);
        Ok(InputOutcome::Handled)
    }

    /// What Backspace (`back`) or Delete removes at a `caret` without a
    /// selection: a grapheme, or with a modifier a word or the rest of the line.
    fn deletion(
        &self,
        layout: &TextLayout,
        caret: usize,
        back: bool,
        m: Modifiers,
    ) -> Range<usize> {
        let (before, after) = self.text.split_at(caret);
        let word = word_modifier(m);
        let line = cfg!(target_os = "macos") && command_modifier(m);
        // Word and line boundaries of concealed text are secret, so
        // modified deletion takes everything before or after the caret.
        if self.concealed && (word || line) {
            return if back {
                0..caret
            } else {
                caret..self.text.len()
            };
        }
        if line {
            let selection = self.selection.get();
            let edge = |movement| {
                selection
                    .moved(layout, movement, SelectionExtension::Collapse)
                    .focus_byte()
            };
            let (start, end) = (edge(TextMovement::LineStart), edge(TextMovement::LineEnd));
            return if back {
                start.min(end).min(caret)..caret
            } else {
                caret..start.max(end).max(caret)
            };
        }
        if back {
            let start = if word {
                before.unicode_word_indices().next_back()
            } else {
                before.grapheme_indices(true).next_back()
            };
            return start.map_or(0, |(start, _)| start)..caret;
        }
        let length = if word {
            after
                .unicode_word_indices()
                .next()
                .map_or(after.len(), |(start, word)| start + word.len())
        } else {
            after.graphemes(true).next().map_or(0, str::len)
        };
        caret..caret + length
    }

    /// Scrolls by a wheel's `delta`; at the end of the range it is left to an
    /// ancestor.
    fn wheel(&self, cx: &mut EventContext, delta: Point) -> InputOutcome {
        // The range the last arrangement or paint stored with its layout,
        // the one caret reveal clamps to.
        let range = self.prepared.borrow().as_ref().map(|p| {
            let below = p.layout.size().height() - p.inner.height();
            [p.horizontal.max_scroll, below.max(0.0)]
        });
        let Some([max_x, max_y]) = range else {
            return InputOutcome::Ignored;
        };
        let old = self.scroll.get();
        let next = [
            (old[0] + delta.x()).clamp(0.0, max_x),
            (old[1] + delta.y()).clamp(0.0, max_y),
        ];
        if next == old {
            return InputOutcome::Ignored;
        }
        self.scroll.set(next);
        self.reveal.set(false);
        cx.invalidate(Invalidation::Paint);
        InputOutcome::Handled
    }

    pub(crate) fn pointer(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let inside = (!e.is_outside()).then(|| Self::local(cx, e));
        let (reveal, clear) = self.point_at_buttons(cx, e.kind(), inside);
        if !self.enabled() {
            return Ok(InputOutcome::Ignored);
        }
        if reveal {
            // The button toggles without moving the caret or starting a
            // selection drag.
            self.presses.reset();
            self.set_revealed(cx, !self.revealed)?;
            return Ok(InputOutcome::Handled);
        }
        if clear {
            self.clear_text(cx)?;
            return Ok(InputOutcome::Handled);
        }
        let held = self.thumb.is_held();
        let input = self.thumb.pointer(cx, e, self.shown_bar()?)?;
        if let ThumbInput::Scroll((), offset) = input {
            self.scroll_to_thumb(cx, offset);
        }
        if input != ThumbInput::Unused {
            if !held {
                // A scroll gesture must not extend a word/select-all click run.
                self.presses.reset();
            }
            return Ok(InputOutcome::Handled);
        }
        match e.kind() {
            PointerKind::Press(PointerButton::Secondary) => {
                // Right-clicking keeps the caret and any selection exactly as they
                // are, so the menu acts on what the field already shows as selected.
                let local = cx.to_local(e.position());
                self.open_menu(cx, local)
            }
            PointerKind::Scroll(delta) => Ok(self.wheel(cx, delta)),
            PointerKind::Release(PointerButton::Primary) => {
                self.dragging = false;
                cx.release_pointer();
                Ok(InputOutcome::Handled)
            }
            PointerKind::Press(PointerButton::Primary) => {
                self.cancel_composition();
                self.select_at(cx, e, true)
            }
            PointerKind::Move if self.dragging => self.select_at(cx, e, false),
            _ => Ok(InputOutcome::Ignored),
        }
    }

    /// Selects at the pointer: a press starts a selection and its drag, and a
    /// drag extends it.
    fn select_at(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
        press: bool,
    ) -> Result<InputOutcome, RuntimeError> {
        let layout = self.layout(cx)?;
        let origin = self
            .prepared
            .borrow()
            .as_ref()
            .map_or([0.0; 2], |p| p.origin);
        // Local, then relative to the prepared text's own origin inside the field.
        let point = Self::local(cx, e).offset(-origin[0], -origin[1])?;
        let current = self.selection.get();
        if press {
            let secret = self.concealed;
            let selected = self.presses.press(cx, e, &layout, point, current, secret);
            self.selection.set(selected);
            self.dragging = true;
            cx.capture_pointer()?;
        } else {
            self.selection
                .set(self.presses.drag(&layout, point, current));
        }
        self.changed(cx);
        Ok(InputOutcome::Handled)
    }
}
