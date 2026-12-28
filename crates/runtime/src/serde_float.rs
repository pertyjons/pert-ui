//! Explicit encoding of diagnostic floating-point numbers.
//!
//! Diagnostics report what a component actually said, and a component can say
//! `NaN` or infinity; that is what some validation codes exist to catch. Many
//! text encodings have no such number, and `serde_json` would write `null` and
//! read it back as an error. In a human-readable format these helpers write a
//! finite number as a number and a non-finite one as the text `"NaN"`, `"inf"`
//! or `"-inf"`, and accept either form when reading, which needs a
//! self-describing format. A binary format (`Serializer::is_human_readable`
//! false) carries IEEE floats, non-finite ones included, so there the plain
//! number is written and read. Either way a snapshot never loses or invents a
//! value. Used through `#[serde(with = "crate::serde_float")]` on the fields that can
//! carry them; an `Option` field also takes `serde(default)`, so that an omitted
//! field reads as absent like a `null` one.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Float<'a> {
    Number(f64),
    Text(std::borrow::Cow<'a, str>),
}

fn write<S: Serializer>(value: f64, serializer: S) -> Result<S::Ok, S::Error> {
    if !serializer.is_human_readable() || value.is_finite() {
        Float::Number(value).serialize(serializer)
    } else if value.is_nan() {
        Float::Text("NaN".into()).serialize(serializer)
    } else if value > 0.0 {
        Float::Text("inf".into()).serialize(serializer)
    } else {
        Float::Text("-inf".into()).serialize(serializer)
    }
}

fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    if !deserializer.is_human_readable() {
        return f64::deserialize(deserializer);
    }
    match Float::deserialize(deserializer)? {
        Float::Number(value) => Ok(value),
        Float::Text(text) => match &*text {
            "NaN" => Ok(f64::NAN),
            "inf" => Ok(f64::INFINITY),
            "-inf" => Ok(f64::NEG_INFINITY),
            other => Err(D::Error::custom(format!(
                "expected a number or one of \"NaN\", \"inf\" and \"-inf\", found {other:?}"
            ))),
        },
    }
}

/// A value whose floating-point numbers this module encodes.
pub(crate) trait Exact: Sized {
    fn write<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error>;
    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error>;
}

/// For `#[serde(with = "crate::serde_float")]`.
pub(crate) fn serialize<T: Exact, S: Serializer>(
    value: &T,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    value.write(serializer)
}

/// For `#[serde(with = "crate::serde_float")]`.
pub(crate) fn deserialize<'de, T: Exact, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    T::read(deserializer)
}

/// Reads an `f32` that `valid` describes, refusing a number that rounding would
/// carry to infinity, or make valid or invalid: that is a value the input did
/// not carry. The explicit spellings still read as such.
pub(crate) fn narrow<'de, D: Deserializer<'de>>(
    deserializer: D,
    valid: impl Fn(f64) -> bool,
) -> Result<f32, D::Error> {
    let wide = read(deserializer)?;
    let narrow = wide as f32;
    let lost = wide.is_finite() && !narrow.is_finite();
    if lost || valid(wide) != valid(f64::from(narrow)) {
        return Err(D::Error::custom(format!("{wide} does not fit an f32")));
    }
    Ok(narrow)
}

impl Exact for f64 {
    fn write<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        write(*self, serializer)
    }
    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read(deserializer)
    }
}
impl Exact for f32 {
    fn write<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        write(f64::from(*self), serializer)
    }
    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        narrow(deserializer, |_| true)
    }
}

/// An encoded part of a larger value.
struct Part<T>(T);
impl<T: Exact> Serialize for Part<&T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.write(serializer)
    }
}
impl<'de, T: Exact> Deserialize<'de> for Part<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::read(deserializer).map(Self)
    }
}

impl<T: Exact> Exact for Option<T> {
    fn write<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_ref().map(Part).serialize(serializer)
    }
    fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Option::<Part<T>>::deserialize(deserializer)?.map(|part| part.0))
    }
}

macro_rules! arrays {
    ($($length:literal),+) => {$(
        impl<T: Exact> Exact for [T; $length] {
            fn write<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                self.each_ref().map(Part).serialize(serializer)
            }
            fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                Ok(<[Part<T>; $length]>::deserialize(deserializer)?.map(|part| part.0))
            }
        }
    )+};
}
arrays!(2, 4);
