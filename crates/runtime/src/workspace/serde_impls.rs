//! The serde representation of the document; the public types document it.

use std::collections::BTreeMap;

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{Error as _, IgnoredAny, MapAccess, Visitor},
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

/// A value as it is written. `M` is what a map holds.
#[derive(Deserialize)]
enum Unchecked<M> {
    Flag(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    Map(M),
}
impl<M> Unchecked<M> {
    fn check(
        self,
        map: impl FnOnce(M) -> Result<WorkspaceValue, WorkspaceError>,
    ) -> Result<WorkspaceValue, WorkspaceError> {
        match self {
            Self::Flag(flag) => Ok(WorkspaceValue::flag(flag)),
            Self::Integer(integer) => Ok(WorkspaceValue::integer(integer)),
            Self::Number(number) => WorkspaceValue::number(number),
            Self::Text(text) => WorkspaceValue::text(text),
            Self::Map(entries) => map(entries),
        }
    }
}

/// A value in a map. A map in it is refused, and what it holds is skipped.
struct Scalar(WorkspaceValue);
impl<'de> Deserialize<'de> for Scalar {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Unchecked::<IgnoredAny>::deserialize(deserializer)?
            .check(|_| Err(WorkspaceError::NestedMap))
            .map(Self)
            .map_err(D::Error::custom)
    }
}

#[derive(Deserialize)]
#[serde(transparent)]
struct Scalars(#[serde(deserialize_with = "unique_map")] BTreeMap<String, Scalar>);

impl<'de> Deserialize<'de> for WorkspaceValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Unchecked::<Scalars>::deserialize(deserializer)?
            .check(|Scalars(entries)| {
                Self::map(entries.into_iter().map(|(key, value)| (key, value.0)))
            })
            .map_err(D::Error::custom)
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
        Self::new(
            repr.settings,
            repr.entries
                .into_iter()
                .map(|entry| (entry.path.into_owned(), entry.state.into_owned())),
        )
        .map_err(D::Error::custom)
    }
}
