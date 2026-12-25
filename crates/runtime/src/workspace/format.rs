//! The text encoding of a workspace document.

use super::{
    Repr, ViewState, Workspace, WorkspacePath, WorkspaceSettings, WorkspaceValue,
    error::WorkspaceError,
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
        let version: u32 = version
            .parse()
            .ok()
            .filter(|parsed: &u32| parsed.to_string() == version)
            .ok_or_else(|| malformed("unreadable schema version"))?;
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
            let mut scanner = Scanner::new(line);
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
    while !scanner.at_end_raw() {
        scanner.require_space()?;
        if scanner.rest().is_empty() {
            break;
        }
        let name = scanner.word_here()?;
        if !seen.insert(name) {
            return Err(malformed("duplicate setting"));
        }
        scanner.expect('=')?;
        match name {
            "zoom" => {
                let factor = canonical_number(scanner.bare_here()?)?;
                settings.zoom = Some(
                    crate::UiZoom::new(factor).map_err(|_| malformed("zoom outside 0.75..=2.0"))?,
                );
            }
            "mode" => {
                settings.mode = Some(match scanner.bare_here()? {
                    "dark" => crate::ThemeMode::Dark,
                    "light" => crate::ThemeMode::Light,
                    other => return Err(malformed(&format!("unknown theme mode `{other}`"))),
                });
            }
            "density" => {
                settings.density = Some(match scanner.bare_here()? {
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
    let path = scanner.quoted_here()?;
    let path = decode_path(&path)?;
    scanner.require_space()?;
    let mut state = ViewState::new(scanner.word_here()?)?;
    while !scanner.at_end_raw() {
        scanner.require_space()?;
        if scanner.rest().is_empty() {
            break;
        }
        let name = scanner.word_here()?.to_owned();
        if state.get(&name).is_some() {
            return Err(malformed("duplicate field"));
        }
        scanner.expect('=')?;
        let value = scanner.value(true)?;
        state = state.with(name, value)?;
    }
    Ok((path, state))
}

/// Reads a number spelled exactly as [`Workspace::encode`] writes it, so that
/// each value has one spelling: `0.5`, not `.5`, `0.50` or `+0.5`.
fn canonical_number(token: &str) -> Result<f64, WorkspaceError> {
    token
        .parse()
        .ok()
        .filter(|number: &f64| format!("{number:?}") == token)
        .ok_or_else(|| malformed(&format!("unreadable number `{token}`")))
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
    fn at_end_raw(&self) -> bool {
        self.rest().is_empty()
    }
    fn require_space(&mut self) -> Result<(), WorkspaceError> {
        if !self.rest().starts_with(' ') {
            return Err(malformed("expected space separator"));
        }
        self.skip_spaces();
        Ok(())
    }
    pub(crate) fn expect(&mut self, character: char) -> Result<(), WorkspaceError> {
        if self.rest().starts_with(character) {
            self.position += character.len_utf8();
            Ok(())
        } else {
            Err(malformed(&format!("expected `{character}`")))
        }
    }
    /// A bare token of `A-Za-z0-9_-`, used for names, kinds and settings values.
    pub(crate) fn word(&mut self) -> Result<&'a str, WorkspaceError> {
        self.skip_spaces();
        self.word_here()
    }
    fn word_here(&mut self) -> Result<&'a str, WorkspaceError> {
        let rest = self.rest();
        let end = rest
            .bytes()
            .position(|byte| !(byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'))
            .unwrap_or(rest.len());
        if end == 0 {
            return Err(malformed("expected a name"));
        }
        self.position += end;
        Ok(&rest[..end])
    }
    /// A bare token up to the next space, starting immediately without skipping spaces.
    fn bare_here(&mut self) -> Result<&'a str, WorkspaceError> {
        let rest = self.rest();
        let end = rest.find(' ').unwrap_or(rest.len());
        if end == 0 {
            return Err(malformed("expected a value"));
        }
        self.position += end;
        Ok(&rest[..end])
    }
    fn quoted_here(&mut self) -> Result<String, WorkspaceError> {
        self.expect('"')?;
        let mut value = String::new();
        loop {
            let rest = self.rest();
            let mut characters = rest.chars();
            let character = characters
                .next()
                .ok_or_else(|| malformed("unterminated text"))?;
            self.position += character.len_utf8();
            match character {
                '"' => return Ok(value),
                '\\' => {
                    let escaped = characters
                        .next()
                        .ok_or_else(|| malformed("unterminated escape"))?;
                    self.position += escaped.len_utf8();
                    match escaped {
                        '"' | '\\' => value.push(escaped),
                        _ => return Err(malformed("unknown escape")),
                    }
                }
                _ => value.push(character),
            }
        }
    }
    fn value(&mut self, maps: bool) -> Result<WorkspaceValue, WorkspaceError> {
        let rest = self.rest();
        if rest.starts_with('"') {
            return WorkspaceValue::text(self.quoted_here()?);
        }
        if rest.starts_with('{') {
            if !maps {
                return Err(WorkspaceError::NestedMap);
            }
            self.expect('{')?;
            let mut entries = Vec::new();
            let mut first = true;
            loop {
                if first || self.rest().starts_with(' ') {
                    self.skip_spaces();
                } else if !self.rest().starts_with('}') {
                    return Err(malformed("expected space separator"));
                }
                if self.rest().starts_with('}') {
                    self.expect('}')?;
                    return WorkspaceValue::map(entries);
                }
                first = false;
                let key = self.quoted_here()?;
                self.expect('=')?;
                entries.push((key, self.value(false)?));
            }
        }
        let token = {
            let end = rest.find([' ', '}']).unwrap_or(rest.len());
            self.position += end;
            &rest[..end]
        };
        match token {
            "true" => Ok(WorkspaceValue::flag(true)),
            "false" => Ok(WorkspaceValue::flag(false)),
            "" => Err(malformed("expected a value")),
            _ if token.contains(['.', 'e', 'E']) => {
                WorkspaceValue::number(canonical_number(token)?)
            }
            _ => {
                let number: i64 = token
                    .parse()
                    .ok()
                    .filter(|number: &i64| number.to_string() == token)
                    .ok_or_else(|| malformed(&format!("unreadable number `{token}`")))?;
                Ok(WorkspaceValue::integer(number))
            }
        }
    }
}
