//! The text encoding of a workspace document.

use super::{
    Repr, ViewState, Workspace, WorkspacePath, WorkspaceSettings, WorkspaceValue,
    error::WorkspaceError, is_name_character,
};

impl Workspace {
    /// Encodes the document as text the host stores wherever it likes.
    ///
    /// The encoding is deterministic: the same document always produces the same
    /// bytes. The first line names the format and the schema revision, an
    /// optional `settings` line carries presentation preferences, and one
    /// `entry` line follows per participant. Text is quoted, numbers are written
    /// so that decoding returns the same value, and every line ends with `\n`.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut out = format!("{MAGIC} {}\n", Self::SCHEMA_VERSION);
        let settings = &self.settings;
        if settings.zoom.is_some() || settings.mode.is_some() || settings.density.is_some() {
            out.push_str("settings");
            if let Some(zoom) = settings.zoom {
                out.push_str(&format!(" zoom={:?}", zoom.get()));
            }
            if let Some(mode) = settings.mode {
                out.push_str(&format!(" mode={}", theme_mode_name(mode)));
            }
            if let Some(density) = settings.density {
                out.push_str(&format!(" density={}", density_name(density)));
            }
            out.push('\n');
        }
        for (path, state) in &self.entries {
            out.push_str("entry ");
            write_quoted(&mut out, &path.to_string());
            out.push(' ');
            out.push_str(&state.kind);
            for (name, value) in &state.values {
                out.push(' ');
                out.push_str(name);
                out.push('=');
                write_value(&mut out, value);
            }
            out.push('\n');
        }
        out
    }

    /// Decodes a document, validating the whole of it before returning.
    ///
    /// Every token has exactly the one spelling [`Self::encode`] writes: the
    /// schema version and integers in plain decimal (`1`, not `+1` or `01`),
    /// numbers as Rust's shortest round-trip form (`0.5`, not `0.50` or `.5`),
    /// and text with only the escapes `\"` and `\\`. The line layout is
    /// tolerated where a text transport may change it: `\r\n` line endings,
    /// blank lines, a missing final newline and extra spaces between tokens.
    /// Such a document decodes to the same value, and encoding it again
    /// produces the canonical text.
    ///
    /// # Errors
    /// Returns [`WorkspaceError::TooLarge`] for text longer than
    /// [`Self::MAX_DOCUMENT_BYTES`]; [`WorkspaceError::UnsupportedVersion`] for
    /// another schema revision; [`WorkspaceError::Malformed`] for text outside
    /// the grammar, including an unknown line, setting or escape, a repeated
    /// field or setting, a non-canonical number and a zoom outside its range;
    /// [`WorkspaceError::TooManyEntries`]; [`WorkspaceError::PathTooLong`]; and
    /// the errors of the constructors the document's parts pass through:
    /// [`WorkspaceError::EmptyPath`], [`WorkspaceError::InvalidName`],
    /// [`WorkspaceError::TextTooLong`], [`WorkspaceError::ControlCharacter`],
    /// [`WorkspaceError::NotFinite`], [`WorkspaceError::NestedMap`],
    /// [`WorkspaceError::DuplicateKey`] for a repeated map key and
    /// [`WorkspaceError::DuplicatePath`]. Nothing is applied from a document
    /// that fails here.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Workspace, WorkspaceError};
    /// let newer = "pert-ui-workspace 9\n";
    /// assert_eq!(
    ///     Workspace::decode(newer),
    ///     Err(WorkspaceError::UnsupportedVersion { found: 9, supported: 2 }),
    /// );
    /// ```
    pub fn decode(text: &str) -> Result<Self, WorkspaceError> {
        if text.len() > Self::MAX_DOCUMENT_BYTES {
            return Err(WorkspaceError::TooLarge);
        }
        let mut lines = text
            .lines()
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .filter(|line| !line.trim().is_empty());
        let header = lines.next().ok_or_else(|| malformed("missing header"))?;
        let version = header
            .strip_prefix(MAGIC)
            .and_then(|rest| rest.strip_prefix(' '))
            .ok_or_else(|| malformed("unknown document format"))?;
        let version = version.trim_matches(' ');
        let version: u32 =
            canonical(version).ok_or_else(|| malformed("unreadable schema version"))?;
        if version != Self::SCHEMA_VERSION {
            return Err(WorkspaceError::UnsupportedVersion {
                found: version,
                supported: Self::SCHEMA_VERSION,
            });
        }
        let mut settings = WorkspaceSettings::default();
        let mut entries = Vec::new();
        let mut settings_seen = false;
        for line in lines {
            let mut scanner = Scanner { text: line };
            scanner.skip_spaces();
            match scanner.word()? {
                "settings" => {
                    if settings_seen || !entries.is_empty() {
                        return Err(malformed("misplaced settings line"));
                    }
                    settings_seen = true;
                    settings = decode_settings(&mut scanner)?;
                }
                "entry" => entries.push(decode_entry(&mut scanner)?),
                other => return Err(malformed(&format!("unknown line `{other}`"))),
            }
            if entries.len() > Self::MAX_ENTRIES {
                return Err(WorkspaceError::TooManyEntries);
            }
        }
        Self::new(settings, entries)
    }
}

const MAGIC: &str = "pert-ui-workspace";

pub(super) fn malformed(reason: &str) -> WorkspaceError {
    WorkspaceError::Malformed(reason.to_owned())
}

const fn theme_mode_name(mode: crate::ThemeMode) -> &'static str {
    match mode {
        crate::ThemeMode::Dark => "dark",
        crate::ThemeMode::Light => "light",
    }
}

const fn density_name(density: crate::Density) -> &'static str {
    match density {
        crate::Density::Compact => "compact",
        crate::Density::Standard => "standard",
        crate::Density::Comfortable => "comfortable",
    }
}

fn write_quoted(out: &mut String, text: &str) {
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

fn write_value(out: &mut String, value: &WorkspaceValue) {
    match &value.0 {
        Repr::Flag(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Repr::Integer(number) => out.push_str(&number.to_string()),
        Repr::Number(number) => out.push_str(&format!("{number:?}")),
        Repr::Text(text) => write_quoted(out, text),
        Repr::Map(values) => {
            out.push('{');
            for (index, (key, value)) in values.iter().enumerate() {
                if index > 0 {
                    out.push(' ');
                }
                write_quoted(out, key);
                out.push('=');
                write_value(out, value);
            }
            out.push('}');
        }
    }
}

fn decode_settings(scanner: &mut Scanner<'_>) -> Result<WorkspaceSettings, WorkspaceError> {
    let mut settings = WorkspaceSettings::default();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(name) = scanner.field()? {
        if !seen.insert(name) {
            return Err(malformed("duplicate setting"));
        }
        scanner.expect('=')?;
        match name {
            "zoom" => {
                let factor = number(scanner.bare()?)?;
                settings.zoom = Some(
                    crate::UiZoom::new(factor).map_err(|_| malformed("zoom outside 0.75..=2.0"))?,
                );
            }
            "mode" => {
                settings.mode = Some(match scanner.bare()? {
                    "dark" => crate::ThemeMode::Dark,
                    "light" => crate::ThemeMode::Light,
                    other => return Err(malformed(&format!("unknown theme mode `{other}`"))),
                });
            }
            "density" => {
                settings.density = Some(match scanner.bare()? {
                    "compact" => crate::Density::Compact,
                    "standard" => crate::Density::Standard,
                    "comfortable" => crate::Density::Comfortable,
                    other => return Err(malformed(&format!("unknown density `{other}`"))),
                });
            }
            other => return Err(malformed(&format!("unknown setting `{other}`"))),
        }
    }
    if seen.is_empty() {
        return Err(malformed("empty settings line"));
    }
    Ok(settings)
}

fn decode_entry(scanner: &mut Scanner<'_>) -> Result<(WorkspacePath, ViewState), WorkspaceError> {
    scanner.require_space()?;
    let path = scanner.quoted()?;
    let path = decode_path(&path)?;
    scanner.require_space()?;
    let mut state = ViewState::new(scanner.word()?)?;
    while let Some(name) = scanner.field()? {
        if state.get(name).is_some() {
            return Err(malformed("duplicate field"));
        }
        scanner.expect('=')?;
        let value = scanner.value()?;
        state = state.with(name, value)?;
    }
    Ok((path, state))
}

/// Reads a number spelled exactly as [`Workspace::encode`] writes it, so that
/// each value has one spelling: `0.5`, not `.5`, `0.50` or `+0.5`.
fn canonical<T: std::str::FromStr + std::fmt::Debug>(token: &str) -> Option<T> {
    let number = token.parse().ok();
    number.filter(|number| format!("{number:?}") == token)
}

fn number<T: std::str::FromStr + std::fmt::Debug>(token: &str) -> Result<T, WorkspaceError> {
    canonical(token).ok_or_else(|| malformed(&format!("unreadable number `{token}`")))
}

fn decode_path(text: &str) -> Result<WorkspacePath, WorkspaceError> {
    if text.len() > Workspace::MAX_PATH_BYTES {
        return Err(WorkspaceError::PathTooLong);
    }
    let mut segments = Vec::new();
    let mut segment = String::new();
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => match characters.next() {
                Some(escaped @ ('\\' | '/')) => segment.push(escaped),
                _ => return Err(malformed("unknown escape in a path")),
            },
            '/' => segments.push(std::mem::take(&mut segment)),
            _ => segment.push(character),
        }
    }
    segments.push(segment);
    WorkspacePath::new(segments)
}

/// What is left to read of a line.
struct Scanner<'a> {
    text: &'a str,
}

impl<'a> Scanner<'a> {
    /// Skips spaces, and tells whether there were any.
    fn skip_spaces(&mut self) -> bool {
        let rest = self.text.trim_start_matches(' ');
        let skipped = rest.len() < self.text.len();
        self.text = rest;
        skipped
    }
    fn require_space(&mut self) -> Result<(), WorkspaceError> {
        if self.skip_spaces() {
            Ok(())
        } else {
            Err(malformed("expected space separator"))
        }
    }
    fn expect(&mut self, character: char) -> Result<(), WorkspaceError> {
        self.text = self
            .text
            .strip_prefix(character)
            .ok_or_else(|| malformed(&format!("expected `{character}`")))?;
        Ok(())
    }
    /// The next character inside quotes; `what` it would end otherwise.
    fn character(&mut self, what: &str) -> Result<char, WorkspaceError> {
        let mut characters = self.text.chars();
        let character = characters
            .next()
            .ok_or_else(|| malformed(&format!("unterminated {what}")))?;
        self.text = characters.as_str();
        Ok(character)
    }
    /// A bare token, `what` was expected, of the characters that `inside` admits.
    fn token(
        &mut self,
        what: &str,
        inside: impl Fn(char) -> bool,
    ) -> Result<&'a str, WorkspaceError> {
        let end = self.text.find(|character| !inside(character));
        let (token, rest) = self.text.split_at(end.unwrap_or(self.text.len()));
        if token.is_empty() {
            return Err(malformed(&format!("expected {what}")));
        }
        self.text = rest;
        Ok(token)
    }
    /// A token of `A-Za-z0-9_-`, used for names, kinds and line types.
    fn word(&mut self) -> Result<&'a str, WorkspaceError> {
        self.token("a name", is_name_character)
    }
    /// A token up to the next space.
    fn bare(&mut self) -> Result<&'a str, WorkspaceError> {
        self.token("a value", |character| character != ' ')
    }
    /// The name of the next field, or `None` at the end of the line.
    fn field(&mut self) -> Result<Option<&'a str>, WorkspaceError> {
        if self.text.is_empty() {
            return Ok(None);
        }
        self.require_space()?;
        if self.text.is_empty() {
            return Ok(None);
        }
        self.word().map(Some)
    }
    fn quoted(&mut self) -> Result<String, WorkspaceError> {
        self.expect('"')?;
        let mut value = String::new();
        loop {
            match self.character("text")? {
                '"' => return Ok(value),
                '\\' => match self.character("escape")? {
                    escaped @ ('"' | '\\') => value.push(escaped),
                    _ => return Err(malformed("unknown escape")),
                },
                character => value.push(character),
            }
        }
    }
    fn value(&mut self) -> Result<WorkspaceValue, WorkspaceError> {
        if !self.text.starts_with('{') {
            return self.scalar();
        }
        self.expect('{')?;
        let mut entries = Vec::new();
        loop {
            let spaced = self.skip_spaces();
            if self.text.starts_with('}') {
                self.expect('}')?;
                return WorkspaceValue::map(entries);
            }
            if !spaced && !entries.is_empty() {
                return Err(malformed("expected space separator"));
            }
            let key = self.quoted()?;
            self.expect('=')?;
            entries.push((key, self.scalar()?));
        }
    }
    fn scalar(&mut self) -> Result<WorkspaceValue, WorkspaceError> {
        if self.text.starts_with('"') {
            return WorkspaceValue::text(self.quoted()?);
        }
        if self.text.starts_with('{') {
            return Err(WorkspaceError::NestedMap);
        }
        let token = self.token("a value", |character| !matches!(character, ' ' | '}'))?;
        match token {
            "true" => Ok(WorkspaceValue::flag(true)),
            "false" => Ok(WorkspaceValue::flag(false)),
            _ if token.contains(['.', 'e', 'E']) => WorkspaceValue::number(number(token)?),
            _ => number(token).map(WorkspaceValue::integer),
        }
    }
}
