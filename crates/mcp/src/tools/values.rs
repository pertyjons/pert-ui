//! Writes inspected values as compact JSON of bounded size.

use pert_ui::inspection::{InspectValue, SemanticItem, SemanticValue};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    fmt::Write as _,
    hash::{DefaultHasher, Hasher as _},
};

/// The most characters of one text.
const TEXT: usize = 1000;
/// The most entries of one list or object, and rows of one component.
const ENTRIES: usize = 100;
/// The most levels of nested properties. A plot's coordinates are on the fifth.
const LEVELS: usize = 8;
/// The most values in all properties of one component: a plot of a dozen series.
const VALUES: usize = 4000;

/// A text, which ends in an ellipsis when it is cut.
pub(super) fn text(text: &str) -> Value {
    match text.char_indices().nth(TEXT) {
        None => text.into(),
        Some((end, _)) => format!("{}…", &text[..end]).into(),
    }
}

/// Whether [`text`] leaves something out.
pub(super) fn is_cut(text: &str) -> bool {
    text.char_indices().nth(TEXT).is_some()
}

/// A number for all of `value`. Within a process, equal values have the same.
pub(super) fn digest(value: &impl std::fmt::Debug) -> u64 {
    struct Hashing(DefaultHasher);
    impl std::fmt::Write for Hashing {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            self.0.write(text.as_bytes());
            Ok(())
        }
    }
    let mut hashing = Hashing(DefaultHasher::new());
    // Only a value's own formatting can fail, and then in the same way again.
    let _ = write!(hashing, "{value:?}");
    hashing.0.finish()
}

/// A number, or the name of one that JSON does not have.
pub(super) fn number(number: f64) -> Value {
    serde_json::Number::from_f64(number).map_or_else(|| number.to_string().into(), Value::Number)
}

/// Logical pixels, to a hundredth.
pub(super) fn pixels(values: [f32; 4]) -> Value {
    let round = |value: f32| number((f64::from(value) * 100.0).round() / 100.0);
    values.map(round).to_vec().into()
}

pub(super) fn milliseconds(time: std::time::Duration) -> Value {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX).into()
}

/// The name of a role, action or validation code.
pub(super) fn name(value: &impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

pub(super) fn semantic(value: &SemanticValue) -> Value {
    match value {
        SemanticValue::Text(value) => text(value),
        SemanticValue::Bool(value) => (*value).into(),
        SemanticValue::Number {
            value,
            minimum,
            maximum,
        } => {
            let mut fields = Map::new();
            fields.insert("number".into(), number(*value));
            for (name, bound) in [("min", minimum), ("max", maximum)] {
                if let Some(bound) = bound {
                    fields.insert(name.into(), number(*bound));
                }
            }
            fields.into()
        }
        SemanticValue::Choice {
            selected,
            count,
            label,
            group,
        } => {
            let mut fields = Map::new();
            fields.insert("selected".into(), json!(selected));
            fields.insert("count".into(), json!(count));
            for (name, value) in [("label", label), ("group", group)] {
                if let Some(value) = value {
                    fields.insert(name.into(), text(value));
                }
            }
            fields.into()
        }
        other => text(&format!("{other:?}")),
    }
}

/// The rows a component draws itself, and how many there are when some are
/// left out.
pub(super) fn items(record: &mut Map<String, Value>, items: &[SemanticItem]) {
    if items.is_empty() {
        return;
    }
    let rows = items.iter().enumerate().take(ENTRIES).map(|(index, item)| {
        let mut row = Map::new();
        row.insert("index".into(), index.into());
        for (name, value) in [
            ("name", &item.name),
            ("group", &item.group),
            ("shortcut", &item.shortcut),
        ] {
            if let Some(value) = value {
                row.insert(name.into(), text(value));
            }
        }
        for (name, value) in [("selected", item.selected), ("disabled", item.disabled)] {
            if value {
                row.insert(name.into(), true.into());
            }
        }
        for (name, value) in [("expanded", item.expanded), ("checked", item.checked)] {
            if let Some(value) = value {
                row.insert(name.into(), value.into());
            }
        }
        if let Some(bounds) = item.bounds {
            row.insert("bounds".into(), pixels(bounds));
        }
        Value::from(row)
    });
    record.insert("items".into(), rows.collect::<Vec<_>>().into());
    if items.len() > ENTRIES {
        record.insert("item_count".into(), items.len().into());
    }
}

/// Values that a component or the application exposes under names. Whatever is
/// beyond [`VALUES`] or [`LEVELS`] becomes an ellipsis.
pub(super) fn properties<'a>(
    values: impl IntoIterator<Item = (&'a String, &'a InspectValue)>,
) -> Value {
    object(values, LEVELS, &mut { VALUES })
}

fn object<'a>(
    values: impl IntoIterator<Item = (&'a String, &'a InspectValue)>,
    levels: usize,
    left: &mut usize,
) -> Value {
    let values = values.into_iter().take(ENTRIES);
    let fields: Map<_, _> = values
        .map(|(name, value)| (name.clone(), property(value, levels, left)))
        .collect();
    fields.into()
}

fn property(value: &InspectValue, levels: usize, left: &mut usize) -> Value {
    if *left == 0 {
        return "…".into();
    }
    *left -= 1;
    match value {
        InspectValue::Bool(value) => (*value).into(),
        InspectValue::Number(value) => number(*value),
        InspectValue::Text(value) => text(value),
        InspectValue::List(_) | InspectValue::Object(_) if levels == 0 => "…".into(),
        InspectValue::List(values) => {
            let values = values.iter().take(ENTRIES);
            let values = values.map(|value| property(value, levels - 1, left));
            values.collect::<Vec<_>>().into()
        }
        InspectValue::Object(values) => object(values, levels - 1, left),
    }
}

#[cfg(test)]
mod tests;
