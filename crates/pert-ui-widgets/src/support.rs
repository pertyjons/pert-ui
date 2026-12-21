//! Internal helpers shared across built-in widgets.
use pert_ui_runtime::{
    IconSource, InputOutcome, KeyCode, Modifiers, PointerButton, PointerKind, ReadSignal, Rect,
    RichText, RuntimeError, TextSource, UpdateContext, WorkspaceError,
};

/// Creates a validated rectangle, converting any geometry error into [`RuntimeError`].
pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> Result<Rect, RuntimeError> {
    Ok(Rect::new(x, y, w, h)?)
}

/// Text-only targets keep the full clearance even with a single outline.
/// This keeps glyphs, wrapping and pointer targets stable across focus states.
pub(crate) fn text_focus_inset(cx: &impl crate::MetricSource) -> f32 {
    let width = cx.metric(crate::MetricRole::FocusWidth);
    if width > 0. {
        width + 2. * crate::Painter::FOCUS_CONTRAST_WIDTH
    } else {
        0.
    }
}

/// Centers an inner extent inside an outer extent, clamped at zero.
pub(crate) fn centered(outer: f32, inner: f32) -> f32 {
    ((outer - inner) / 2.0).max(0.0)
}

/// Whether two optional read bindings refer to the same underlying signal or
/// derived computation.
pub(crate) fn same_optional<T>(a: &Option<ReadSignal<T>>, b: &Option<ReadSignal<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.same_source(b),
        _ => false,
    }
}

/// Unicode hard line-break characters rejected in single-line file names.
pub(crate) const HARD_BREAKS: [char; 7] = [
    '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
];

/// Coarse, normal and fine normalized steps for keyboard-driven value controls.
pub(crate) const VALUE_STEP: f32 = 0.01;
pub(crate) const VALUE_FINE_STEP: f32 = 0.001;
pub(crate) const VALUE_PAGE_STEP: f32 = 0.1;

/// Whether a key event reaching an activatable control belongs to it.
pub(crate) fn key_result(code: KeyCode, armed: bool, modifiers: Modifiers) -> InputOutcome {
    if armed || (code != KeyCode::Escape && modifiers == Modifiers::default()) {
        InputOutcome::Handled
    } else {
        InputOutcome::Ignored
    }
}

/// Whether a navigation key with `modifiers` steps a value control: plain or
/// with Shift, the fine step. Control, Alt and Super chords belong to command
/// bindings.
pub(crate) fn steps_with(modifiers: Modifiers) -> bool {
    !modifiers.control && !modifiers.alt && !modifiers.super_key
}

/// The arrow a divider's resize key acts as, and whether it is the coarse
/// page step.
pub(crate) fn divider_key(code: KeyCode, sideways: bool) -> (KeyCode, bool) {
    match (code, sideways) {
        (KeyCode::PageUp, true) => (KeyCode::ArrowLeft, true),
        (KeyCode::PageDown, true) => (KeyCode::ArrowRight, true),
        (KeyCode::PageUp, false) => (KeyCode::ArrowUp, true),
        (KeyCode::PageDown, false) => (KeyCode::ArrowDown, true),
        _ => (code, false),
    }
}

/// Whether a divider handles its resize key with these modifiers.
pub(crate) fn divider_chord(coarse: bool, modifiers: Modifiers) -> bool {
    steps_with(modifiers) && !(coarse && modifiers.shift)
}

/// Logical pixels one key press moves a divider.
pub(crate) fn divider_step(coarse: bool, modifiers: Modifiers) -> f32 {
    if coarse {
        32.0
    } else if modifiers.shift {
        1.0
    } else {
        8.0
    }
}

/// The index one place after or before `current` in a short closed set of
/// `len` items, wrapping past either end. `len` must not be zero.
pub(crate) fn wrapping_step(current: usize, len: usize, forward: bool) -> usize {
    if forward {
        (current + 1) % len
    } else {
        (current + len - 1) % len
    }
}

/// Whether `modifiers` are Alt alone, the documented reorder chord of lists,
/// trees, tables and tabs.
pub(crate) fn alt_only(modifiers: Modifiers) -> bool {
    modifiers.alt && !modifiers.shift && !modifiers.control && !modifiers.super_key
}

/// Whether `code` is one of the keys [`pert_ui_runtime::ActivationState::keyboard`] handles.
pub(crate) fn activation_key(code: KeyCode) -> bool {
    matches!(code, KeyCode::Enter | KeyCode::Space | KeyCode::Escape)
}

/// Whether a pointer event reaching an enabled activatable control belongs to it.
pub(crate) const fn pointer_result(kind: PointerKind) -> InputOutcome {
    if matches!(
        kind,
        PointerKind::Press(PointerButton::Primary)
            | PointerKind::Release(PointerButton::Primary)
            | PointerKind::Move
            | PointerKind::Leave
    ) {
        InputOutcome::Handled
    } else {
        InputOutcome::Ignored
    }
}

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
        crate::controls::adorned_content(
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

/// Writes `text` wrapped in double quotes, escaping `"` and `\`.
pub(crate) fn write_quoted(out: &mut String, text: &str) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(character),
        }
    }
    out.push('"');
}

/// Line-oriented scanner for persisted key/quoted-string documents.
pub(crate) struct Scanner<'a> {
    text: &'a str,
    position: usize,
}

impl<'a> Scanner<'a> {
    pub(crate) const fn new(text: &'a str) -> Self {
        Self { text, position: 0 }
    }
    fn rest(&self) -> &'a str {
        &self.text[self.position..]
    }
    fn skip_spaces(&mut self) {
        while self.rest().starts_with(' ') {
            self.position += 1;
        }
    }
    pub(crate) fn at_gap(&self) -> bool {
        let rest = self.rest();
        rest.is_empty() || rest.starts_with(' ')
    }
    pub(crate) fn at_end(&mut self) -> bool {
        self.skip_spaces();
        self.rest().is_empty()
    }
    pub(crate) fn expect(&mut self, character: char) -> Result<(), WorkspaceError> {
        if self.rest().starts_with(character) {
            self.position += character.len_utf8();
            Ok(())
        } else {
            Err(WorkspaceError::Malformed(format!("expected `{character}`")))
        }
    }
    pub(crate) fn word(&mut self) -> Result<&'a str, WorkspaceError> {
        self.skip_spaces();
        let rest = self.rest();
        let end = rest
            .bytes()
            .position(|byte| !(byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'))
            .unwrap_or(rest.len());
        if end == 0 {
            return Err(WorkspaceError::Malformed("expected a name".into()));
        }
        self.position += end;
        Ok(&rest[..end])
    }
    pub(crate) fn quoted(&mut self) -> Result<String, WorkspaceError> {
        self.skip_spaces();
        self.expect('"')?;
        let mut value = String::new();
        loop {
            let rest = self.rest();
            let mut characters = rest.chars();
            let character = characters
                .next()
                .ok_or_else(|| WorkspaceError::Malformed("unterminated text".into()))?;
            self.position += character.len_utf8();
            match character {
                '"' => return Ok(value),
                '\\' => {
                    let escaped = characters
                        .next()
                        .ok_or_else(|| WorkspaceError::Malformed("unterminated escape".into()))?;
                    self.position += escaped.len_utf8();
                    match escaped {
                        '"' | '\\' => value.push(escaped),
                        _ => return Err(WorkspaceError::Malformed("unknown escape".into())),
                    }
                }
                _ => value.push(character),
            }
        }
    }
}
