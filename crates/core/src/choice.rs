use std::{fmt, sync::Arc};

use crate::ParameterError;

/// Stable identity of one option in a choice parameter's domain.
///
/// An identity is an owned, nonempty string without leading or trailing Unicode
/// whitespace (`str::trim` semantics); interior whitespace is preserved and the
/// constructor rejects instead of trimming. Equality is case-sensitive string
/// equality without Unicode normalization. Identities are scoped to one
/// parameter's domain and keep their meaning for that parameter's lifetime:
/// reordering or relabeling options keeps values valid, while reusing an
/// identity for a different meaning does not. A semantic replacement needs a new
/// identity. Labels are presentation and never identity.
///
/// Clones share one immutable string, so copying a value into snapshots, events
/// and outcomes does not copy the text. The type is `Send` and `Sync`.
///
/// ```
/// # use pert_ui_core as pert_ui;
/// use pert_ui::{ChoiceId, ParameterError};
/// let id = ChoiceId::new("low pass")?;
/// assert_eq!(id.as_str(), "low pass");
/// assert_eq!(ChoiceId::new(" padded"), Err(ParameterError::MalformedChoiceId));
/// # Ok::<(), ParameterError>(())
/// ```
///
/// # Serialization
///
/// With the `serde` feature an identity is its text, validated by
/// [`ChoiceId::new`] when read.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ChoiceId(Arc<str>);

impl ChoiceId {
    /// Validates and wraps an owned identity string.
    ///
    /// # Errors
    /// Returns [`ParameterError::MalformedChoiceId`] for an empty string or one
    /// with leading or trailing whitespace.
    pub fn new(id: impl Into<String>) -> Result<Self, ParameterError> {
        let id = id.into();
        if id.is_empty() || id.trim() != id {
            return Err(ParameterError::MalformedChoiceId);
        }
        Ok(Self(id.into()))
    }

    /// Returns the identity text verbatim.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ChoiceId {
    /// The identity text, as [`ChoiceId::as_str`] returns it, for APIs that
    /// take `impl AsRef<str>`.
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ChoiceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::str::FromStr for ChoiceId {
    type Err = ParameterError;

    /// Validates like [`ChoiceId::new`].
    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::new(id)
    }
}

impl TryFrom<&str> for ChoiceId {
    type Error = ParameterError;

    /// Validates like [`ChoiceId::new`].
    fn try_from(id: &str) -> Result<Self, Self::Error> {
        Self::new(id)
    }
}

impl TryFrom<String> for ChoiceId {
    type Error = ParameterError;

    /// Validates like [`ChoiceId::new`].
    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::new(id)
    }
}

/// One option of a choice parameter: a stable identity and its display label.
///
/// The label is owned presentation text; it may be empty or equal to another
/// option's label, and it is never used as identity. The option order in a
/// specification is the presentation order and the rank used by normalized
/// positions; it is not an identity either. An option may belong to a
/// [`ChoiceOptionGroup`], whose label a dropdown shows as a heading; the group
/// is presentation too and leaves the order and the identities unchanged.
///
/// ```
/// # use pert_ui_core as pert_ui;
/// use pert_ui::{ChoiceId, ChoiceOption};
/// let option = ChoiceOption::new(ChoiceId::new("lp")?, "Low pass").with_description("Attenuates high frequencies.");
/// assert_eq!(option.description(), Some("Attenuates high frequencies."));
/// assert_eq!(option.id().as_str(), "lp");
/// assert_eq!(option.label(), "Low pass");
/// # Ok::<(), pert_ui::ParameterError>(())
/// ```
///
/// # Serialization
///
/// With the `serde` feature an option has `id`, `label`, an optional
/// `description` and an optional `group`, the label of its group. Absent and
/// empty text are the same: no description, no group; a blank group is
/// written as absent. A binary format without field names reads the fields
/// by position and the bytes name no version, so the supported round trip is
/// reading back what the same pert-ui version wrote, as for
/// [`ParameterSpec`](crate::ParameterSpec#serialization); a read that
/// succeeds does not show which version wrote them.
#[derive(Clone, Debug, Eq, PartialEq)]
#[must_use]
pub struct ChoiceOption {
    id: ChoiceId,
    label: String,
    description: String,
    group: String,
}

// The serde representation; the public type documents it.
#[cfg(feature = "serde")]
mod serde_impls {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

    use super::{ChoiceId, ChoiceOption};

    impl Serialize for ChoiceId {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_str(&self.0)
        }
    }

    impl<'de> Deserialize<'de> for ChoiceId {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            Self::new(String::deserialize(deserializer)?).map_err(D::Error::custom)
        }
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct OptionRepr<'a> {
        id: ChoiceId,
        label: std::borrow::Cow<'a, str>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<std::borrow::Cow<'a, str>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<std::borrow::Cow<'a, str>>,
    }

    /// A format without field names needs every field in its place.
    #[derive(Serialize)]
    #[serde(rename = "OptionRepr")]
    struct Positional<'a> {
        id: &'a ChoiceId,
        label: &'a str,
        description: Option<&'a str>,
        group: Option<&'a str>,
    }

    impl Serialize for ChoiceOption {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            if !serializer.is_human_readable() {
                return Positional {
                    id: &self.id,
                    label: &self.label,
                    description: self.description(),
                    group: self.group(),
                }
                .serialize(serializer);
            }
            OptionRepr {
                id: self.id.clone(),
                label: std::borrow::Cow::Borrowed(&self.label),
                description: self.description().map(std::borrow::Cow::Borrowed),
                group: self.group().map(std::borrow::Cow::Borrowed),
            }
            .serialize(serializer)
        }
    }

    impl<'de> Deserialize<'de> for ChoiceOption {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let repr = OptionRepr::deserialize(deserializer)?;
            let mut option = Self::new(repr.id, repr.label.into_owned())
                .with_description(repr.description.unwrap_or_default().into_owned());
            let group = repr.group.unwrap_or_default();
            option.group = if group.trim().is_empty() {
                String::new()
            } else {
                group.into_owned()
            };
            Ok(option)
        }
    }
}

impl ChoiceOption {
    /// Creates an option from a validated identity and any display label.
    pub fn new(id: ChoiceId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            description: String::new(),
            group: String::new(),
        }
    }

    /// Replaces the help for this option in an open selection list. Empty text clears it.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// The option's browsing help, absent by default.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        (!self.description.is_empty()).then_some(self.description.as_str())
    }

    /// Returns the stable identity.
    #[must_use]
    pub fn id(&self) -> &ChoiceId {
        &self.id
    }

    /// Returns the display label verbatim.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The label of the [`ChoiceOptionGroup`] this option was built in, absent
    /// for an option outside a group or in a group whose label is empty or
    /// only whitespace.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        (!self.group.trim().is_empty()).then_some(self.group.as_str())
    }
}

/// Options that a dropdown presents under one heading, such as the outputs of
/// one module.
///
/// A group is a way to build options, not a level of the domain: it yields
/// its options in order, each carrying the group's label
/// ([`ChoiceOption::group`]), and a specification stays one flat list. Values,
/// identities, the presentation order and the rank used by normalized
/// positions are those of the flat list; so a group needs no identity of its
/// own, and two groups may share a label. Flatten the groups into
/// [`ParameterSpec::choices`](crate::ParameterSpec::choices), together with
/// options outside any group.
///
/// A dropdown shows a heading before each run of options whose group differs
/// from the option before it, and a divider where grouped options give way to
/// ungrouped ones, so keep a group's options together. The label is
/// presentation text; a label that is empty or only whitespace is no group.
/// Building an option into a second group replaces its group.
///
/// ```
/// # use pert_ui_core as pert_ui;
/// use pert_ui::{ChoiceId, ChoiceOption, ChoiceOptionGroup, ParameterSpec};
/// let none = ChoiceId::new("none")?;
/// let option = |id: &str, label: &str| Ok::<_, pert_ui::ParameterError>(
///     ChoiceOption::new(ChoiceId::new(id)?, label));
/// let source = ParameterSpec::choices(
///     "From",
///     [ChoiceOption::new(none.clone(), "None")]
///         .into_iter()
///         .chain(ChoiceOptionGroup::new("LFO 1", [option("lfo1-out", "Out")?]))
///         .chain(ChoiceOptionGroup::new(
///             "Envelope 1",
///             [option("env1-out", "Out")?, option("env1-inverted", "Inverted")?],
///         )),
///     none,
/// )?;
/// let groups: Vec<_> = source.options().iter().map(ChoiceOption::group).collect();
/// assert_eq!(groups, [None, Some("LFO 1"), Some("Envelope 1"), Some("Envelope 1")]);
/// # Ok::<(), pert_ui::ParameterError>(())
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
#[must_use]
pub struct ChoiceOptionGroup {
    label: String,
    options: Vec<ChoiceOption>,
}

impl ChoiceOptionGroup {
    /// Collects `options` under the heading `label`, in their order.
    pub fn new(label: impl Into<String>, options: impl IntoIterator<Item = ChoiceOption>) -> Self {
        Self {
            label: label.into(),
            options: options.into_iter().collect(),
        }
    }

    /// The heading text, verbatim.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}

impl IntoIterator for ChoiceOptionGroup {
    type Item = ChoiceOption;
    type IntoIter = std::vec::IntoIter<ChoiceOption>;

    /// Yields the options in order, each carrying this group's label.
    fn into_iter(self) -> Self::IntoIter {
        let Self { label, mut options } = self;
        let canonical = if label.trim().is_empty() {
            ""
        } else {
            label.as_str()
        };
        for option in &mut options {
            option.group.clear();
            option.group.push_str(canonical);
        }
        options.into_iter()
    }
}
