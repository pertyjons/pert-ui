//! Keys and pointer input of an editor.

use super::{
    draft::DraftAlign,
    editor::{Editor, Horizontal},
    keys::{command_modifier, key_movement, word_modifier},
};
use crate::*;
use unicode_segmentation::UnicodeSegmentation;

impl<M: Copy + Default + PartialEq> Editor<M> {
    /// Whether a point in local coordinates is over the shown clear button.
    fn over_clear(&self, point: Point) -> bool {
        self.clear_shown() && self.clear_rect.get().is_some_and(|r| r.contains(point))
    }

    /// Whether a point in local coordinates is over the reveal button.
    fn over_reveal(&self, point: Point) -> bool {
        self.concealed
            && self.revealable
            && self.reveal_rect.get().is_some_and(|r| r.contains(point))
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
            py + ((h - layout.size().height()).max(0.0) / 2.0) - scroll[1]
        };
        [x, y]
    }

    // Moves the scroll offset so the grabbed thumb position follows the pointer.
    fn bar_drag_to(&self, cx: &mut EventContext, point: Point) -> Result<(), RuntimeError> {
        let Some(grab) = self.bar_drag else {
            return Ok(());
        };
        let Some(next) = self.bar()?.and_then(|bar| {
            bar.offset_for_pointer(point, grab)
                .map(|offset| offset as f32)
        }) else {
            return Ok(());
        };
        let old = self.scroll.get();
        if next != old[1] {
            self.scroll.set([old[0], next]);
            self.reveal.set(false);
            cx.invalidate(Invalidation::Paint);
        }
        Ok(())
    }

    /// Whether the pointer of `e` rests over this editor's scrollbar track.
    fn over_bar(&self, cx: &EventContext, e: PointerEvent) -> Result<bool, RuntimeError> {
        if e.is_outside() || !cx.pointer_inside() {
            return Ok(false);
        }
        let point = Self::local(cx, e)?;
        Ok(self.bar()?.is_some_and(|bar| bar.track.contains(point)))
    }

    fn set_bar_hover(&mut self, cx: &mut EventContext, hover: bool) {
        if self.bar_hover != hover {
            self.bar_hover = hover;
            cx.invalidate(Invalidation::Paint);
        }
    }

    pub(crate) fn set_hover(&mut self, cx: &mut EventContext, hovered: bool) {
        let hovered = hovered && self.enabled && !self.embedded;
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.invalidate(Invalidation::Paint);
        }
    }

    // Local pointer position relative to this editor's own bounds. An unarranged
    // editor has no origin to subtract, so the window position is already local.
    fn local(cx: &EventContext, e: PointerEvent) -> Result<Point, RuntimeError> {
        Ok(cx.to_local(e.position()).unwrap_or(e.position()))
    }

    pub(crate) fn cursor(&self, point: Point) -> Option<CursorIcon> {
        if !self.enabled {
            return None;
        }
        if self.over_reveal(point) || self.over_clear(point) {
            return Some(CursorIcon::Default);
        }
        let over_bar = self
            .bar()
            .ok()
            .flatten()
            .is_some_and(|bar| self.bar_drag.is_some() || bar.track.contains(point));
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
        if !self.enabled {
            return Ok(InputOutcome::Ignored);
        }
        if !matches!(
            e.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            return Ok(InputOutcome::Ignored);
        }
        if let Some(outcome) = self.session_key(cx, e)? {
            return Ok(outcome);
        }
        let m = cx.modifiers();
        let command = command_modifier(m);
        let word = word_modifier(m);
        if e.code == KeyCode::Escape {
            if self.bar_drag.take().is_some() {
                // The drag's emphasis ends; as on release, the bar stays
                // emphasized only if the stationary pointer is still over it.
                cx.release_pointer();
                let over = match cx.pointer_position() {
                    Some(point) => {
                        self.over_bar(cx, PointerEvent::new(point, PointerKind::Move))?
                    }
                    None => false,
                };
                self.set_bar_hover(cx, over);
                cx.invalidate(Invalidation::Paint);
                return Ok(InputOutcome::Handled);
            }
            if self.preedit.is_none()
                && !self.dragging
                && self.selection.get().byte_range().is_empty()
            {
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
                let caret = self.selection.get().focus_byte();
                let layout = self.layout(cx)?;
                self.selection
                    .set(TextSelection::snapped(&layout, caret, caret));
            }
            self.dragging = false;
            cx.release_pointer();
            self.changed(cx);
            return Ok(InputOutcome::Handled);
        }
        if self.preedit.is_some() {
            return Ok(InputOutcome::Handled);
        }
        if e.requests_context_menu(m) {
            return self.open_menu(cx, None);
        }
        if self.concealed
            && self.revealable
            && e.code == KeyCode::F8
            && m.alt
            && !m.control
            && !m.super_key
        {
            if e.transition == KeyTransition::Pressed {
                self.set_revealed(cx, !self.revealed)?;
            }
            return Ok(InputOutcome::Handled);
        }
        let layout = self.layout(cx)?;
        if command && !m.shift && e.code == KeyCode::KeyA {
            self.selection
                .set(TextSelection::snapped(&layout, 0, usize::MAX));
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
            if !self.locked() {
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
            self.selection.set(self.selection.get().moved(
                &layout,
                movement,
                if m.shift {
                    crate::SelectionExtension::Extend
                } else {
                    crate::SelectionExtension::Collapse
                },
            ));
            self.changed(cx);
            return Ok(InputOutcome::Handled);
        }
        if self.locked() {
            return Ok(InputOutcome::Ignored);
        }
        match e.code {
            KeyCode::Backspace | KeyCode::Delete => {
                let line_delete = cfg!(target_os = "macos") && command;
                let mut range = self.real_range();
                if range.is_empty() {
                    // Word and line boundaries of concealed text are secret, so
                    // modified deletion takes everything before or after the caret.
                    if self.concealed && (word || line_delete) {
                        if e.code == KeyCode::Backspace {
                            range.start = 0;
                        } else {
                            range.end = self.text.len();
                        }
                    } else if line_delete {
                        let sel = self.selection.get();
                        let a = sel
                            .moved(
                                &layout,
                                TextMovement::LineStart,
                                crate::SelectionExtension::Collapse,
                            )
                            .focus_byte();
                        let b = sel
                            .moved(
                                &layout,
                                TextMovement::LineEnd,
                                crate::SelectionExtension::Collapse,
                            )
                            .focus_byte();
                        let (line_start, line_end) = (a.min(b), a.max(b));
                        if e.code == KeyCode::Backspace {
                            range.start = line_start.min(range.start);
                        } else {
                            range.end = line_end.max(range.end);
                        }
                    } else if word {
                        if e.code == KeyCode::Backspace {
                            range.start = self.text[..range.start]
                                .unicode_word_indices()
                                .next_back()
                                .map_or(0, |(i, _)| i);
                        } else {
                            range.end = self.text[range.end..]
                                .unicode_word_indices()
                                .next()
                                .map_or(self.text.len(), |(i, w)| range.end + i + w.len());
                        }
                    } else if e.code == KeyCode::Backspace {
                        range.start = self.text[..range.start]
                            .grapheme_indices(true)
                            .next_back()
                            .map_or(0, |(i, _)| i);
                    } else {
                        range.end = self.text[range.end..]
                            .graphemes(true)
                            .next()
                            .map_or(range.end, |s| range.end + s.len());
                    }
                }
                self.replace(cx, range, "", true)?;
            }
            KeyCode::Enter if !(m.control || m.alt || m.super_key) => {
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

    pub(crate) fn pointer(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.enabled {
            return Ok(InputOutcome::Ignored);
        }
        if self.concealed && self.revealable {
            if matches!(e.kind(), PointerKind::Move | PointerKind::Leave) {
                let over = e.kind() == PointerKind::Move
                    && !e.is_outside()
                    && self.over_reveal(Self::local(cx, e)?);
                if self.reveal_hover != over {
                    self.reveal_hover = over;
                    cx.invalidate(Invalidation::Paint);
                }
            }
            if e.kind() == PointerKind::Press(PointerButton::Primary)
                && !e.is_outside()
                && self.over_reveal(Self::local(cx, e)?)
            {
                // The button toggles without moving the caret or starting a
                // selection drag; it is part of the field's own Tab stop.
                self.click_series.reset();
                self.clicks = 0;
                self.set_revealed(cx, !self.revealed)?;
                return Ok(InputOutcome::Handled);
            }
        }
        if self.clearable && !self.multi {
            if matches!(e.kind(), PointerKind::Move | PointerKind::Leave) {
                let over = e.kind() == PointerKind::Move
                    && !e.is_outside()
                    && self.over_clear(Self::local(cx, e)?);
                if self.clear_hover != over {
                    self.clear_hover = over;
                    cx.invalidate(Invalidation::Paint);
                }
            }
            if e.kind() == PointerKind::Press(PointerButton::Primary)
                && !e.is_outside()
                && self.over_clear(Self::local(cx, e)?)
            {
                // Like the reveal button, the clear button acts on press,
                // starts no selection drag and is part of the field's Tab stop.
                self.clear_text(cx)?;
                return Ok(InputOutcome::Handled);
            }
        }
        // The bar under the pointer shows that it can be dragged; leaving the
        // field delivers `Leave`, which clears it.
        if self.bar_drag.is_none() && matches!(e.kind(), PointerKind::Move | PointerKind::Leave) {
            let over = e.kind() == PointerKind::Move && self.over_bar(cx, e)?;
            self.set_bar_hover(cx, over);
        }
        if e.kind() == PointerKind::Press(PointerButton::Secondary) {
            // Right-clicking keeps the caret and any selection exactly as they are,
            // so the menu acts on what the field already shows as selected.
            let local = cx.to_local(e.position());
            return self.open_menu(cx, local);
        }
        if let PointerKind::Scroll(delta) = e.kind() {
            // The range the last arrangement or paint stored with its layout,
            // the one caret reveal clamps to.
            let Some((height, viewport, max_x)) = self.prepared.borrow().as_ref().map(|p| {
                (
                    p.layout.size().height(),
                    p.inner.height(),
                    p.horizontal.max_scroll,
                )
            }) else {
                return Ok(InputOutcome::Ignored);
            };
            let old = self.scroll.get();
            let next = [
                (old[0] + delta.x()).clamp(0.0, max_x),
                (old[1] + delta.y()).clamp(0.0, (height - viewport).max(0.0)),
            ];
            if next == old {
                return Ok(InputOutcome::Ignored);
            }
            self.scroll.set(next);
            self.reveal.set(false);
            cx.invalidate(Invalidation::Paint);
            return Ok(InputOutcome::Handled);
        }
        if e.kind() == PointerKind::Release(PointerButton::Primary) {
            if self.bar_drag.is_some() {
                self.bar_drag_to(cx, Self::local(cx, e)?)?;
                self.bar_drag = None;
                // The drag's emphasis ends; the bar stays emphasized only if
                // the pointer is still over it.
                let over = self.over_bar(cx, e)?;
                self.set_bar_hover(cx, over);
                cx.invalidate(Invalidation::Paint);
            }
            self.dragging = false;
            cx.release_pointer();
            return Ok(InputOutcome::Handled);
        }
        if e.kind() == PointerKind::Move && self.bar_drag.is_some() {
            self.bar_drag_to(cx, Self::local(cx, e)?)?;
            return Ok(InputOutcome::Handled);
        }
        if e.kind() == PointerKind::Press(PointerButton::Primary)
            && !e.is_outside()
            && let Some(bar) = self.bar()?
        {
            let point = Self::local(cx, e)?;
            if bar.track.contains(point) {
                let grab = bar.grab(point);
                cx.capture_pointer()?;
                self.bar_drag = Some(grab);
                // A scroll gesture must not extend a word/select-all click run.
                self.click_series.reset();
                self.clicks = 0;
                self.bar_drag_to(cx, point)?;
                return Ok(InputOutcome::Handled);
            }
        }
        if !matches!(e.kind(), PointerKind::Press(PointerButton::Primary))
            && !(e.kind() == PointerKind::Move && self.dragging)
        {
            return Ok(InputOutcome::Ignored);
        }
        if e.kind() == PointerKind::Press(PointerButton::Primary) {
            self.cancel_composition();
        }
        let layout = self.layout(cx)?;
        let origin = self
            .prepared
            .borrow()
            .as_ref()
            .map_or([0.0; 2], |p| p.origin);
        // Local, then relative to the prepared text's own origin inside the field.
        let local = cx.to_local(e.position()).unwrap_or(e.position());
        let point = local.offset(-origin[0], -origin[1])?;
        if e.kind() == PointerKind::Press(PointerButton::Primary) {
            let consecutive =
                self.click_series
                    .press(cx.now(), e.position(), PointerButton::Primary)
                    > 1;
            self.clicks = if consecutive { self.clicks % 3 + 1 } else { 1 };
            let selected = match self.clicks {
                // Word boundaries of concealed text are secret, so a double
                // click selects everything.
                2 if self.concealed => TextSelection::snapped(&layout, 0, usize::MAX),
                2 => TextSelection::word_at_point(&layout, point),
                3 => TextSelection::snapped(&layout, 0, usize::MAX),
                _ => self.selection.get().at_point(
                    &layout,
                    point,
                    if cx.modifiers().shift {
                        crate::SelectionExtension::Extend
                    } else {
                        crate::SelectionExtension::Collapse
                    },
                ),
            };
            self.selection.set(selected);
            self.dragging = true;
            cx.capture_pointer()?;
        } else if self.clicks != 3 {
            self.selection.set(self.selection.get().at_point(
                &layout,
                point,
                crate::SelectionExtension::Extend,
            ));
        }
        self.changed(cx);
        Ok(InputOutcome::Handled)
    }
}
