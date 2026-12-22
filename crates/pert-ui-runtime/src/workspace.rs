//! Restorable workspace state: the captured document, its text encoding and the
//! report a restore produces.
//!
//! The library captures the view arrangement it alone holds, encodes it as a
//! versioned document, and restores it into a mounted tree. It never decides
//! where the document is stored, when it is written, or whether it is written at
//! all: [`Workspace::encode`] returns a string the host stores wherever it likes,
//! and [`Workspace::decode`] accepts one back. See
//! [`Runtime::capture_workspace`](crate::Runtime::capture_workspace) and
//! [`Runtime::restore_workspace`](crate::Runtime::restore_workspace).
//!
//! The document schema is versioned separately from the crate: a document
//! carries [`Workspace::SCHEMA_VERSION`], and a version this build does not
//! support is rejected rather than reinterpreted.

mod error;
mod format;

pub use error::{IgnoredEntry, RestoreRejection, WorkspaceError, WorkspaceReport};
use std::{collections::BTreeMap, fmt};

/// One value inside a [`ViewState`].
///
/// The vocabulary is deliberately small and closed, so that a document can be
/// validated completely on decode. Inside a [`ViewState`] or a decoded document,
/// numbers are always finite; text is bounded by [`Workspace::MAX_STRING_BYTES`]
/// and may not contain control characters; and a map holds scalars only, which
/// keeps the encoding one level deep and the parser small.
///
/// The representation is private, so every value is built through
/// [`Self::flag`], [`Self::integer`], [`Self::number`], [`Self::text`] or
/// [`Self::map`] and holds these rules from the start; the `as_*` accessors
/// read it back.
///
/// # Serialization
///
/// With the `serde` feature a value is tagged by its variant, for example
/// `{ "Number": 0.25 }` or `{ "Map": { "a": { "Integer": 1 } } }`, and reading
/// one applies the same rules as building it: finite numbers, bounded text, no
/// nested map and no repeated map key.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(transparent))]
pub struct WorkspaceValue(Repr);

/// The kinds of [`WorkspaceValue`]; constructing one checks its rules.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
enum Repr {
    /// A boolean, such as whether a floating window is minimized.
    Flag(bool),
    /// A whole number, such as a count or an index into a fixed vocabulary.
    Integer(i64),
    /// A finite logical-pixel extent, ratio or offset.
    Number(f64),
    /// A key or name that identifies something the application named, such as a
    /// tab key or a column key. Never display text.
    Text(String),
    /// Scalars keyed by an application-supplied name, such as a width per table
    /// column. Nested maps are rejected.
    Map(BTreeMap<String, WorkspaceValue>),
}

impl WorkspaceValue {
    /// Creates a boolean, such as whether a floating window is minimized.
    #[must_use]
    pub const fn flag(value: bool) -> Self {
        Self(Repr::Flag(value))
    }
    /// Creates a whole number, such as a count or an index into a fixed
    /// vocabulary.
    #[must_use]
    pub const fn integer(value: i64) -> Self {
        Self(Repr::Integer(value))
    }
    /// Creates a finite number.
    ///
    /// # Errors
    /// Returns [`WorkspaceError::NotFinite`] for an infinite or NaN value, which
    /// is a rejection rather than a clamp: a stored preference value is never
    /// coerced.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{WorkspaceError, WorkspaceValue};
    /// assert!(WorkspaceValue::number(0.25).is_ok());
    /// assert_eq!(WorkspaceValue::number(f64::NAN), Err(WorkspaceError::NotFinite));
    /// ```
    pub fn number(value: f64) -> Result<Self, WorkspaceError> {
        if value.is_finite() {
            Ok(Self(Repr::Number(value)))
        } else {
            Err(WorkspaceError::NotFinite)
        }
    }
    /// Creates a text value.
    ///
    /// # Errors
    /// Returns [`WorkspaceError::ControlCharacter`] for text holding a control
    /// character and [`WorkspaceError::TextTooLong`] for text longer than
    /// [`Workspace::MAX_STRING_BYTES`].
    pub fn text(value: impl Into<String>) -> Result<Self, WorkspaceError> {
        let value = value.into();
        check_text(&value)?;
        Ok(Self(Repr::Text(value)))
    }
    /// Creates a map of scalars.
    ///
    /// # Errors
    /// Rejects a nested map, an invalid or repeated map key and any invalid
    /// scalar. A repeated key is [`WorkspaceError::DuplicateKey`], never a
    /// silent choice between the two values.
    pub fn map(entries: impl IntoIterator<Item = (String, Self)>) -> Result<Self, WorkspaceError> {
        let mut values = BTreeMap::new();
        for (key, value) in entries {
            check_text(&key)?;
            if key.is_empty() {
                return Err(WorkspaceError::InvalidName(key));
            }
            if matches!(value.0, Repr::Map(_)) {
                return Err(WorkspaceError::NestedMap);
            }
            value.validate()?;
            match values.entry(key) {
                std::collections::btree_map::Entry::Occupied(entry) => {
                    return Err(WorkspaceError::DuplicateKey(entry.key().clone()));
                }
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(value);
                }
            }
        }
        Ok(Self(Repr::Map(values)))
    }
    /// The boolean, or `None` for another kind of value.
    #[must_use]
    pub const fn as_flag(&self) -> Option<bool> {
        match &self.0 {
            Repr::Flag(value) => Some(*value),
            _ => None,
        }
    }
    /// The whole number, or `None` for another kind of value.
    #[must_use]
    pub const fn as_integer(&self) -> Option<i64> {
        match &self.0 {
            Repr::Integer(value) => Some(*value),
            _ => None,
        }
    }
    /// The number, or `None` for another kind of value. It is finite for every
    /// value read from a [`ViewState`] or a decoded document; a value built
    /// directly from the variant returns what it holds.
    #[must_use]
    pub const fn as_number(&self) -> Option<f64> {
        match &self.0 {
            Repr::Number(value) => Some(*value),
            _ => None,
        }
    }
    /// The text, or `None` for another kind of value.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match &self.0 {
            Repr::Text(value) => Some(value),
            _ => None,
        }
    }
    /// The map, or `None` for another kind of value.
    #[must_use]
    pub const fn as_map(&self) -> Option<&BTreeMap<String, Self>> {
        match &self.0 {
            Repr::Map(values) => Some(values),
            _ => None,
        }
    }
    fn validate(&self) -> Result<(), WorkspaceError> {
        match &self.0 {
            Repr::Flag(_) | Repr::Integer(_) => Ok(()),
            Repr::Number(value) if !value.is_finite() => Err(WorkspaceError::NotFinite),
            Repr::Number(_) => Ok(()),
            Repr::Text(value) => check_text(value),
            Repr::Map(values) => {
                for (key, value) in values {
                    check_text(key)?;
                    if key.is_empty() {
                        return Err(WorkspaceError::InvalidName(key.clone()));
                    }
                    if matches!(value.0, Repr::Map(_)) {
                        return Err(WorkspaceError::NestedMap);
                    }
                    value.validate()?;
                }
                Ok(())
            }
        }
    }
}

/// The state one participating component captured, and the kind of component it
/// came from.
///
/// The kind is a short stable tag the component owns, such as `tabs` or `split`.
/// It is never a Rust type name: renaming a type must not invalidate saved
/// workspaces, and a tag that no longer matches the component at a path is what
/// turns an application's restructuring into a reported entry instead of a split
/// proportion applied to a tab strip.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{ViewState, WorkspaceValue};
/// let state = ViewState::new("tabs")?.with("selected", WorkspaceValue::text("scope")?)?;
/// assert_eq!(state.kind(), "tabs");
/// assert_eq!(state.text("selected"), Ok("scope"));
/// # Ok::<(), pert_ui::WorkspaceError>(())
/// ```
///
/// # Serialization
///
/// With the `serde` feature a state is `{ kind, values }`, and reading one
/// validates the kind and every name and value as [`ViewState::new`] and
/// [`ViewState::with`] do; a repeated name is an error.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewState {
    kind: String,
    values: BTreeMap<String, WorkspaceValue>,
}

impl ViewState {
    /// The longest kind tag or value name, in bytes.
    pub const MAX_NAME_BYTES: usize = 64;
    /// Creates empty state for a component kind.
    ///
    /// # Errors
    /// Returns [`WorkspaceError::InvalidName`] unless the kind tag is 1 to
    /// [`Self::MAX_NAME_BYTES`] bytes of ASCII letters, digits, `-` or `_`.
    pub fn new(kind: impl Into<String>) -> Result<Self, WorkspaceError> {
        let kind = kind.into();
        check_name(&kind)?;
        Ok(Self {
            kind,
            values: BTreeMap::new(),
        })
    }
    /// Adds a named value, replacing an existing one with the same name.
    ///
    /// # Errors
    /// Returns [`WorkspaceError::InvalidName`] for a name outside the rule of
    /// kinds, and for a value that fails its constructor's checks the error that
    /// constructor returns: [`WorkspaceError::NotFinite`],
    /// [`WorkspaceError::TextTooLong`], [`WorkspaceError::ControlCharacter`],
    /// [`WorkspaceError::InvalidName`] for an empty map key or
    /// [`WorkspaceError::NestedMap`].
    pub fn with(
        mut self,
        name: impl Into<String>,
        value: WorkspaceValue,
    ) -> Result<Self, WorkspaceError> {
        let name = name.into();
        check_name(&name)?;
        value.validate()?;
        self.values.insert(name, value);
        Ok(self)
    }
    /// The component kind this state came from.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }
    /// A named value, or `None` when the document did not carry it.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&WorkspaceValue> {
        self.values.get(name)
    }
    /// Ordered names, for a participant that validates its own fields.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }
    /// Whether any value is present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
    /// Rejects any name outside `expected`, which keeps a participant's fields a
    /// closed set: a document written by a newer build that added a field is
    /// refused by this one instead of being applied in part.
    ///
    /// # Errors
    /// [`RestoreRejection::UnknownValue`] naming the first unexpected name.
    pub fn expect_only(&self, expected: &[&str]) -> Result<(), RestoreRejection> {
        match self
            .values
            .keys()
            .find(|name| !expected.contains(&name.as_str()))
        {
            Some(name) => Err(RestoreRejection::UnknownValue(name.clone())),
            None => Ok(()),
        }
    }
    /// Reads a boolean.
    ///
    /// # Errors
    /// [`RestoreRejection::Value`] when it is missing or another kind of value.
    pub fn flag(&self, name: &str) -> Result<bool, RestoreRejection> {
        self.get(name)
            .and_then(WorkspaceValue::as_flag)
            .ok_or_else(|| RestoreRejection::Value(name.to_owned()))
    }
    /// Reads a whole number.
    ///
    /// # Errors
    /// [`RestoreRejection::Value`] when it is missing or another kind of value.
    pub fn integer(&self, name: &str) -> Result<i64, RestoreRejection> {
        self.get(name)
            .and_then(WorkspaceValue::as_integer)
            .ok_or_else(|| RestoreRejection::Value(name.to_owned()))
    }
    /// Reads a finite number.
    ///
    /// # Errors
    /// [`RestoreRejection::Value`] when it is missing or another kind of value.
    pub fn number(&self, name: &str) -> Result<f64, RestoreRejection> {
        self.get(name)
            .and_then(WorkspaceValue::as_number)
            .ok_or_else(|| RestoreRejection::Value(name.to_owned()))
    }
    /// Reads text.
    ///
    /// # Errors
    /// [`RestoreRejection::Value`] when it is missing or another kind of value.
    pub fn text(&self, name: &str) -> Result<&str, RestoreRejection> {
        self.get(name)
            .and_then(WorkspaceValue::as_text)
            .ok_or_else(|| RestoreRejection::Value(name.to_owned()))
    }
    /// Reads a map of scalars.
    ///
    /// # Errors
    /// [`RestoreRejection::Value`] when it is missing or another kind of value.
    pub fn map(&self, name: &str) -> Result<&BTreeMap<String, WorkspaceValue>, RestoreRejection> {
        self.get(name)
            .and_then(WorkspaceValue::as_map)
            .ok_or_else(|| RestoreRejection::Value(name.to_owned()))
    }
}

/// The address of one participant: the path of addressable segments from the
/// mount root, such as `main/frame/center/editor`.
///
/// Segments come from application keys and from slot names a container
/// declares. Library-internal structure contributes nothing, so a container may
/// be restructured without invalidating saved documents, and neither a child
/// index nor a runtime incarnation is ever part of an address: reordering or
/// recreating a view must not retarget saved state.
///
/// # Serialization
///
/// With the `serde` feature a path is its list of segments, root first, and
/// reading one validates them through [`WorkspacePath::new`].
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct WorkspacePath(Vec<String>);

impl WorkspacePath {
    /// Builds a path from ordered segments.
    ///
    /// # Errors
    /// Returns [`WorkspaceError::EmptyPath`] for an empty path or an empty
    /// segment, [`WorkspaceError::ControlCharacter`] for a segment holding a
    /// control character, [`WorkspaceError::TextTooLong`] for a segment longer
    /// than [`Workspace::MAX_STRING_BYTES`] and [`WorkspaceError::PathTooLong`]
    /// for a path longer than [`Workspace::MAX_PATH_BYTES`] once encoded.
    pub fn new(
        segments: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, WorkspaceError> {
        let segments: Vec<String> = segments.into_iter().map(Into::into).collect();
        if segments.is_empty() {
            return Err(WorkspaceError::EmptyPath);
        }
        for segment in &segments {
            if segment.is_empty() {
                return Err(WorkspaceError::EmptyPath);
            }
            check_text(segment)?;
        }
        let path = Self(segments);
        if path.to_string().len() > Workspace::MAX_PATH_BYTES {
            return Err(WorkspaceError::PathTooLong);
        }
        Ok(path)
    }
    /// Ordered segments, root first.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

impl fmt::Display for WorkspacePath {
    /// Writes segments separated by `/`, escaping `\` and `/` inside a segment.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, segment) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str("/")?;
            }
            for character in segment.chars() {
                match character {
                    '\\' => f.write_str("\\\\")?,
                    '/' => f.write_str("\\/")?,
                    _ => write!(f, "{character}")?,
                }
            }
        }
        Ok(())
    }
}

/// Workspace-wide presentation preferences.
///
/// A host that already persists these applies its own values after restoring;
/// the last write wins, and that ordering is the documented one.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct WorkspaceSettings {
    zoom: Option<crate::UiZoom>,
    mode: Option<crate::ThemeMode>,
    density: Option<crate::Density>,
}

impl WorkspaceSettings {
    /// The captured application zoom, absent when the document carried none.
    #[must_use]
    pub const fn zoom(&self) -> Option<crate::UiZoom> {
        self.zoom
    }
    /// The captured color scheme, absent when the document carried none.
    #[must_use]
    pub const fn theme_mode(&self) -> Option<crate::ThemeMode> {
        self.mode
    }
    /// The captured spacing preset, absent when the document carried none.
    #[must_use]
    pub const fn density(&self) -> Option<crate::Density> {
        self.density
    }
    /// Replaces the zoom, or removes it with `None`.
    #[must_use]
    pub const fn with_zoom(mut self, zoom: Option<crate::UiZoom>) -> Self {
        self.zoom = zoom;
        self
    }
    /// Replaces the color scheme, or removes it with `None`.
    #[must_use]
    pub const fn with_theme_mode(mut self, mode: Option<crate::ThemeMode>) -> Self {
        self.mode = mode;
        self
    }
    /// Replaces the spacing preset, or removes it with `None`.
    #[must_use]
    pub const fn with_density(mut self, density: Option<crate::Density>) -> Self {
        self.density = density;
        self
    }
}

/// A captured workspace: presentation settings and one entry per participant.
///
/// Entries are ordered by path and every map is ordered by key, so capturing an
/// unchanged workspace twice produces byte-identical text and storing the
/// document in version control produces no spurious differences.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::Workspace;
/// let text = "pert-ui-workspace 2\nentry \"main/split\" split ratio=0.25\n";
/// let workspace = Workspace::decode(text)?;
/// assert_eq!(workspace.len(), 1);
/// assert_eq!(workspace.encode(), text);
/// # Ok::<(), pert_ui::WorkspaceError>(())
/// ```
///
/// # Serialization
///
/// With the `serde` feature the document is also `Serialize`/`Deserialize`, as
/// `{ schema_version, settings, entries }` with each entry `{ path, state }`,
/// for a host that embeds it in its own structured file. Deserialization applies
/// the rules of [`Workspace::decode`]: the schema version, the closed vocabulary,
/// repeated names and map keys, [`Workspace::MAX_ENTRIES`], the path and text
/// limits, duplicate paths and finite numbers, and the canonical text encoding
/// must fit [`Workspace::MAX_DOCUMENT_BYTES`]. The size of the encoded input
/// itself is the caller's to bound before decoding. The text encoding remains
/// the default path.
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct Workspace {
    settings: WorkspaceSettings,
    entries: Vec<(WorkspacePath, ViewState)>,
}

impl Workspace {
    /// The document schema revision this build writes and accepts.
    ///
    /// It is versioned separately from the crate version. A document from
    /// another revision, older or newer, is rejected with
    /// [`WorkspaceError::UnsupportedVersion`] rather than partially applied,
    /// and the host falls back to its default workspace. Revision 2 changed
    /// how an `Each`'s default container addresses its items,
    /// so a revision-1 document is rejected rather than reinterpreted.
    pub const SCHEMA_VERSION: u32 = 2;
    /// The largest number of entries one document may hold.
    pub const MAX_ENTRIES: usize = 4096;
    /// The largest encoded path, in bytes.
    pub const MAX_PATH_BYTES: usize = 512;
    /// The largest text value, map key or path segment, in bytes of UTF-8.
    pub const MAX_STRING_BYTES: usize = 256;
    /// The largest encoded document, in bytes: 1 MiB (1,048,576 bytes).
    pub const MAX_DOCUMENT_BYTES: usize = 1 << 20;

    /// Builds a document from settings and entries, as a capture does.
    ///
    /// # Errors
    /// Returns [`WorkspaceError::TooManyEntries`] for more than
    /// [`Self::MAX_ENTRIES`] entries, [`WorkspaceError::DuplicatePath`] for two
    /// entries at one path, the error of an invalid value as
    /// [`ViewState::with`] names them, and [`WorkspaceError::TooLarge`] for an
    /// encoding longer than [`Self::MAX_DOCUMENT_BYTES`]. A duplicate path
    /// means two components would be addressed identically, which is a
    /// container declaring its slots incorrectly rather than something to
    /// resolve by dropping one of them.
    pub fn new(
        settings: WorkspaceSettings,
        entries: impl IntoIterator<Item = (WorkspacePath, ViewState)>,
    ) -> Result<Self, WorkspaceError> {
        let mut collected: Vec<(WorkspacePath, ViewState)> = entries.into_iter().collect();
        if collected.len() > Self::MAX_ENTRIES {
            return Err(WorkspaceError::TooManyEntries);
        }
        collected.sort_by(|(left, _), (right, _)| left.cmp(right));
        for pair in collected.windows(2) {
            if pair[0].0 == pair[1].0 {
                return Err(WorkspaceError::DuplicatePath(pair[0].0.to_string()));
            }
        }
        for (_, state) in &collected {
            for value in state.values.values() {
                value.validate()?;
            }
        }
        let workspace = Self {
            settings,
            entries: collected,
        };
        if workspace.encode().len() > Self::MAX_DOCUMENT_BYTES {
            return Err(WorkspaceError::TooLarge);
        }
        Ok(workspace)
    }
    /// The captured presentation settings.
    #[must_use]
    pub const fn settings(&self) -> &WorkspaceSettings {
        &self.settings
    }
    /// Replaces the presentation settings, for a host that owns them itself.
    ///
    /// The settings line counts toward [`Self::MAX_DOCUMENT_BYTES`] as
    /// [`Self::new`] checks it, so a document this method accepts still
    /// encodes to text [`Self::decode`] loads. The check encodes the
    /// document once, in time linear in its size.
    ///
    /// # Errors
    /// Returns [`WorkspaceError::TooLarge`] when the document with the new
    /// settings would encode to more than [`Self::MAX_DOCUMENT_BYTES`]; the
    /// previous settings are kept.
    pub fn set_settings(&mut self, settings: WorkspaceSettings) -> Result<(), WorkspaceError> {
        let previous = std::mem::replace(&mut self.settings, settings);
        if self.encode().len() > Self::MAX_DOCUMENT_BYTES {
            self.settings = previous;
            return Err(WorkspaceError::TooLarge);
        }
        Ok(())
    }
    /// Entries in document order.
    pub fn entries(&self) -> impl Iterator<Item = (&WorkspacePath, &ViewState)> {
        self.entries.iter().map(|(path, state)| (path, state))
    }
    /// The number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    /// Whether the document holds no entries. Settings may still be present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn check_text(value: &str) -> Result<(), WorkspaceError> {
    if value.len() > Workspace::MAX_STRING_BYTES {
        return Err(WorkspaceError::TextTooLong);
    }
    if value.chars().any(char::is_control) {
        return Err(WorkspaceError::ControlCharacter);
    }
    Ok(())
}

fn check_name(value: &str) -> Result<(), WorkspaceError> {
    let valid = !value.is_empty()
        && value.len() <= ViewState::MAX_NAME_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if valid {
        Ok(())
    } else {
        Err(WorkspaceError::InvalidName(value.to_owned()))
    }
}

#[cfg(test)]
mod tests;

// The serde representation of the document; the public types document it.
#[cfg(feature = "serde")]
mod serde_impls {
    use std::collections::BTreeMap;

    use serde::{
        Deserialize, Deserializer, Serialize, Serializer,
        de::{Error as _, MapAccess, Visitor},
    };

    use super::{
        ViewState, Workspace, WorkspaceError, WorkspacePath, WorkspaceSettings, WorkspaceValue,
    };

    /// A map that refuses a repeated key, as the text decoder does; serde's
    /// own map deserialization would silently keep the last value.
    fn unique_map<'de, D, T>(deserializer: D) -> Result<BTreeMap<String, T>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        struct Unique<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Unique<T> {
            type Value = BTreeMap<String, T>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a map with distinct keys")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut values = BTreeMap::new();
                while let Some((key, value)) = access.next_entry::<String, T>()? {
                    if values.contains_key(&key) {
                        return Err(A::Error::custom(format!("duplicate key {key:?}")));
                    }
                    values.insert(key, value);
                }
                Ok(values)
            }
        }
        deserializer.deserialize_map(Unique(std::marker::PhantomData))
    }

    /// Scalar-only map entry values, preventing recursive stack growth on
    /// hostile serde inputs; a nested `Map` fails immediately at depth 1.
    #[derive(Deserialize)]
    enum UncheckedScalar {
        Flag(bool),
        Integer(i64),
        Number(f64),
        Text(String),
        Map(#[serde(deserialize_with = "reject_nested_map")] ()),
    }

    fn reject_nested_map<'de, D: Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
        let _ = serde::de::IgnoredAny::deserialize(deserializer)?;
        Err(D::Error::custom(WorkspaceError::NestedMap))
    }

    /// The representation without its validation; every value goes through
    /// [`WorkspaceValue::validate`] before it becomes one.
    #[derive(Deserialize)]
    enum Unchecked {
        Flag(bool),
        Integer(i64),
        Number(f64),
        Text(String),
        Map(#[serde(deserialize_with = "unique_map")] BTreeMap<String, UncheckedScalar>),
    }

    impl From<UncheckedScalar> for WorkspaceValue {
        fn from(value: UncheckedScalar) -> Self {
            match value {
                UncheckedScalar::Flag(flag) => Self(super::Repr::Flag(flag)),
                UncheckedScalar::Integer(integer) => Self(super::Repr::Integer(integer)),
                UncheckedScalar::Number(number) => Self(super::Repr::Number(number)),
                UncheckedScalar::Text(text) => Self(super::Repr::Text(text)),
                UncheckedScalar::Map(()) => Self(super::Repr::Map(BTreeMap::new())),
            }
        }
    }

    impl From<Unchecked> for WorkspaceValue {
        fn from(value: Unchecked) -> Self {
            match value {
                Unchecked::Flag(flag) => Self(super::Repr::Flag(flag)),
                Unchecked::Integer(integer) => Self(super::Repr::Integer(integer)),
                Unchecked::Number(number) => Self(super::Repr::Number(number)),
                Unchecked::Text(text) => Self(super::Repr::Text(text)),
                Unchecked::Map(values) => Self(super::Repr::Map(
                    values
                        .into_iter()
                        .map(|(key, value)| (key, Self::from(value)))
                        .collect(),
                )),
            }
        }
    }

    impl<'de> Deserialize<'de> for WorkspaceValue {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let value = Self::from(Unchecked::deserialize(deserializer)?);
            value.validate().map_err(D::Error::custom)?;
            Ok(value)
        }
    }

    impl Serialize for WorkspacePath {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            self.0.serialize(serializer)
        }
    }

    impl<'de> Deserialize<'de> for WorkspacePath {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            Self::new(Vec::<String>::deserialize(deserializer)?).map_err(D::Error::custom)
        }
    }

    #[derive(Serialize)]
    struct StateWrite<'a> {
        kind: &'a str,
        values: &'a BTreeMap<String, WorkspaceValue>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct StateRead {
        kind: String,
        #[serde(deserialize_with = "unique_map")]
        values: BTreeMap<String, WorkspaceValue>,
    }

    impl Serialize for ViewState {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            StateWrite {
                kind: &self.kind,
                values: &self.values,
            }
            .serialize(serializer)
        }
    }

    impl<'de> Deserialize<'de> for ViewState {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let repr = StateRead::deserialize(deserializer)?;
            let mut state = Self::new(repr.kind).map_err(D::Error::custom)?;
            for (name, value) in repr.values {
                state = state.with(name, value).map_err(D::Error::custom)?;
            }
            Ok(state)
        }
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct EntryRepr<'a> {
        path: std::borrow::Cow<'a, WorkspacePath>,
        state: std::borrow::Cow<'a, ViewState>,
    }

    fn current_schema<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
        let found = u32::deserialize(deserializer)?;
        if found != Workspace::SCHEMA_VERSION {
            return Err(D::Error::custom(WorkspaceError::UnsupportedVersion {
                found,
                supported: Workspace::SCHEMA_VERSION,
            }));
        }
        Ok(found)
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct DocumentRepr<'a> {
        #[serde(deserialize_with = "current_schema")]
        schema_version: u32,
        settings: WorkspaceSettings,
        entries: Vec<EntryRepr<'a>>,
    }

    impl Serialize for Workspace {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            DocumentRepr {
                schema_version: Self::SCHEMA_VERSION,
                settings: self.settings,
                entries: self
                    .entries
                    .iter()
                    .map(|(path, state)| EntryRepr {
                        path: std::borrow::Cow::Borrowed(path),
                        state: std::borrow::Cow::Borrowed(state),
                    })
                    .collect(),
            }
            .serialize(serializer)
        }
    }

    impl<'de> Deserialize<'de> for Workspace {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let repr = DocumentRepr::deserialize(deserializer)?;
            if repr.schema_version != Self::SCHEMA_VERSION {
                return Err(D::Error::custom(WorkspaceError::UnsupportedVersion {
                    found: repr.schema_version,
                    supported: Self::SCHEMA_VERSION,
                }));
            }
            Self::new(
                repr.settings,
                repr.entries
                    .into_iter()
                    .map(|entry| (entry.path.into_owned(), entry.state.into_owned())),
            )
            .map_err(D::Error::custom)
        }
    }
}
