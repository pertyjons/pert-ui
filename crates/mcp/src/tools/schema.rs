//! The parts that the tools' input schemas are made of.

use serde_json::{Map, Value, json};

/// The `properties` of an object, by their names.
pub(super) fn properties<const N: usize>(named: [(&str, Value); N]) -> Map<String, Value> {
    let named = named.into_iter();
    named.map(|(name, value)| (name.into(), value)).collect()
}

pub(super) fn flag(description: &str) -> Value {
    json!({ "type": "boolean", "description": description })
}

pub(super) fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

/// The id of a component or a window, or the index of a row.
pub(super) fn id(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

/// The number of an earlier answer.
pub(super) fn observation(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 1, "description": description })
}

/// A whole number from `least` to `most`.
pub(super) fn whole(least: u64, most: impl Into<Value>, description: &str) -> Value {
    json!({
        "type": "integer",
        "minimum": least,
        "maximum": most.into(),
        "description": description
    })
}

pub(super) fn path(description: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "string" },
        "minItems": 1,
        "description": description
    })
}

/// A list of exactly `count` numbers, such as a point.
pub(super) fn numbers(count: usize, description: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "number" },
        "minItems": count,
        "maxItems": count,
        "description": description
    })
}
