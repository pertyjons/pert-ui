//! Text encoding of saved component state.

use pert_ui_runtime::WorkspaceError;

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
