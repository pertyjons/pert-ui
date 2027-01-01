//! Reads a call's arguments. Errors name the argument and never its value.

use crate::ToolError;
use serde_json::{Map, Value};

/// The arguments that have not been read yet.
pub(crate) struct Arguments(Map<String, Value>);

pub(super) fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::InvalidArguments(message.into())
}

impl Arguments {
    pub(crate) fn new(arguments: Value) -> Result<Self, ToolError> {
        match arguments {
            Value::Object(fields) => Ok(Self(fields)),
            Value::Null => Ok(Self(Map::new())),
            _ => Err(invalid("the arguments must be an object")),
        }
    }

    /// Takes `name` as `read` understands it. `null` stands for a missing one.
    pub(super) fn take<T>(
        &mut self,
        name: &str,
        expected: &str,
        read: impl FnOnce(&Value) -> Option<T>,
    ) -> Result<Option<T>, ToolError> {
        match self.0.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => match read(&value) {
                Some(value) => Ok(Some(value)),
                None => Err(invalid(format!("`{name}` must be {expected}"))),
            },
        }
    }

    /// A flag, `false` when missing.
    pub(super) fn flag(&mut self, name: &str) -> Result<bool, ToolError> {
        Ok(self.choice(name)?.unwrap_or(false))
    }

    pub(super) fn choice(&mut self, name: &str) -> Result<Option<bool>, ToolError> {
        self.take(name, "true or false", Value::as_bool)
    }

    pub(super) fn number(&mut self, name: &str) -> Result<Option<u64>, ToolError> {
        self.take(name, "a whole number of at least 0", Value::as_u64)
    }

    /// The number of an earlier answer.
    pub(super) fn observation(&mut self, name: &str) -> Result<Option<u64>, ToolError> {
        self.take(name, "a whole number of at least 1", |value| {
            value.as_u64().filter(|number| *number > 0)
        })
    }

    /// Whether everything has been read.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn text(&mut self, name: &str) -> Result<Option<String>, ToolError> {
        self.take(name, "a string", |value| value.as_str().map(str::to_owned))
    }

    pub(super) fn path(&mut self, name: &str) -> Result<Option<Vec<String>>, ToolError> {
        self.take(name, "a list of keys", |value| {
            let segments = value.as_array().filter(|segments| !segments.is_empty())?;
            segments
                .iter()
                .map(|segment| segment.as_str().map(str::to_owned))
                .collect()
        })
    }

    /// A list of exactly `N` finite numbers, which `expected` describes.
    pub(super) fn numbers<const N: usize>(
        &mut self,
        name: &str,
        expected: &str,
    ) -> Result<Option<[f32; N]>, ToolError> {
        self.take(name, expected, |value| {
            let numbers = value.as_array()?.iter();
            let numbers: Vec<f32> = numbers
                .map(|number| number.as_f64().map(|number| number as f32))
                .collect::<Option<_>>()?;
            let finite = numbers.iter().all(|number| number.is_finite());
            numbers.try_into().ok().filter(|_| finite)
        })
    }

    pub(super) fn list(&mut self, name: &str) -> Result<Option<Vec<Value>>, ToolError> {
        self.take(name, "a list", |value| value.as_array().cloned())
    }

    /// A string that `read` understands.
    pub(super) fn parsed<T>(
        &mut self,
        name: &str,
        expected: &str,
        read: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Option<T>, ToolError> {
        self.take(name, expected, |value| value.as_str().and_then(read))
    }

    /// Any value that `T` can be read from, such as a named role.
    pub(super) fn named<T: serde::de::DeserializeOwned>(
        &mut self,
        name: &str,
        expected: &str,
    ) -> Result<Option<T>, ToolError> {
        self.take(name, expected, |value| T::deserialize(value).ok())
    }

    /// All of them, for a tool that reads them itself.
    pub(crate) fn into_value(self) -> Value {
        self.0.into()
    }

    /// Refuses arguments that nothing has read.
    pub(super) fn finish(self) -> Result<(), ToolError> {
        match self.0.keys().next() {
            None => Ok(()),
            Some(name) => Err(no_such_argument(name)),
        }
    }
}

pub(crate) fn missing(name: &str) -> ToolError {
    invalid(format!("`{name}` is missing"))
}

/// An argument that was read as `name`, which the tool cannot do without.
pub(super) fn required<T>(value: Option<T>, name: &str) -> Result<T, ToolError> {
    value.ok_or_else(|| missing(name))
}

/// The error for an argument that the tool does not have.
pub(crate) fn no_such_argument(name: &str) -> ToolError {
    let name: String = name.chars().take(40).collect();
    invalid(format!("there is no argument `{name}`"))
}

/// Refuses a call that uses two arguments which exclude each other.
pub(super) fn exclusive(present: &[(&str, bool)]) -> Result<(), ToolError> {
    let mut used = present.iter().filter(|(_, used)| *used);
    match (used.next(), used.next()) {
        (Some((first, _)), Some((second, _))) => {
            Err(invalid(format!("use `{first}` or `{second}`, not both")))
        }
        _ => Ok(()),
    }
}
