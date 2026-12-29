//! Writes inspected values as compact JSON of bounded size.

use pert_ui::inspection::{InspectValue, SemanticItem, SemanticValue};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    fmt::Write as _,
    hash::{DefaultHasher, Hash as _, Hasher as _},
};

/// The most characters of one text.
const TEXT: usize = 1000;
/// The most entries of one list or object, and rows of one component.
const ENTRIES: usize = 100;
/// The most rows reported because their name was looked for.
const MATCHING: usize = 10;
/// The most bytes of text in them, unless the first one has more.
const MATCHING_BYTES: usize = 4000;
/// The most levels of nested properties. A plot's coordinates are on the fifth.
const LEVELS: usize = 8;
/// The most values in all properties of one component: a plot of a dozen series.
const VALUES: usize = 4000;
/// The most bytes of text in the properties or in the rows of one component.
const BYTES: usize = 40_000;

/// A text, which ends in an ellipsis when it is cut.
pub(super) fn text(text: &str) -> Value {
    match text.char_indices().nth(TEXT) {
        None => text.into(),
        Some((end, _)) => format!("{}…", &text[..end]).into(),
    }
}

/// The bytes of what [`text`] makes of `text` when it is written as JSON.
pub(super) fn size(text: &str) -> usize {
    let (shown, mark) = match text.char_indices().nth(TEXT) {
        None => (text, 0),
        Some((end, _)) => (&text[..end], '…'.len_utf8()),
    };
    whole_size(shown) + mark
}

/// How many bytes text takes in an answer that has all of it.
pub(super) fn whole_size(text: &str) -> usize {
    let written = text.bytes().map(|byte| match byte {
        b'"' | b'\\' | b'\n' | b'\t' | b'\r' => 2,
        0..0x20 => 6,
        _ => 1,
    });
    written.sum()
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

/// A number, or the name of one that JSON does not have. A whole one has no
/// fraction. What is known to have 32 bits goes through [`single`].
pub(super) fn number(number: f64) -> Value {
    /// 2^63, the first that an `i64` does not hold.
    const BEYOND: f64 = 9_223_372_036_854_775_808.0;
    if number.fract() == 0.0 && (-BEYOND..BEYOND).contains(&number) {
        return (number as i64).into();
    }
    serde_json::Number::from_f64(number).map_or_else(|| number.to_string().into(), Value::Number)
}

/// A number of 32 bits, with no more digits than those hold.
pub(super) fn single(value: f32) -> Value {
    number(value.to_string().parse().unwrap_or(f64::from(value)))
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

fn row(index: usize, item: &SemanticItem) -> Map<String, Value> {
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
    row
}

/// A number for all that [`items`] can say about `items`, except where they are.
pub(super) fn digest_rows(items: &[SemanticItem]) -> u64 {
    let told = |item: &SemanticItem| {
        // Whole texts, also those that an answer cuts.
        let texts = [&item.name, &item.group, &item.shortcut].map(Clone::clone);
        let states = (item.selected, item.disabled, item.expanded, item.checked);
        (texts, states)
    };
    digest(&items.iter().map(told).collect::<Vec<_>>())
}

/// The rows whose name was looked for.
#[derive(Default)]
pub(super) struct Matching {
    /// The first of them. Where they are is not told, so that a list can scroll
    /// without another answer.
    rows: Vec<Value>,
    count: usize,
    /// A number for all of them if `rows` leaves something out.
    pub(super) cut: Option<u64>,
}

impl Matching {
    pub(super) fn of<'a>(items: impl Iterator<Item = (usize, &'a SemanticItem)>) -> Self {
        let mut found = Self::default();
        let mut all = DefaultHasher::new();
        let (mut left, mut whole) = (MATCHING_BYTES, true);
        for (index, item) in items {
            let texts = [&item.name, &item.group, &item.shortcut];
            let states = [item.selected, item.disabled];
            (index, texts, states, item.expanded, item.checked).hash(&mut all);
            let texts = || texts.into_iter().flatten().map(String::as_str);
            let bytes: usize = texts().map(size).sum();
            // Once one is left out, so are those after it.
            let fits = found.rows.len() == found.count
                && found.count < MATCHING
                && (found.count == 0 || bytes <= left);
            if fits {
                left = left.saturating_sub(bytes);
                found.rows.push(row(index, item).into());
            }
            whole &= fits && !texts().any(is_cut);
            found.count += 1;
        }
        found.cut = (!whole).then(|| all.finish());
        found
    }

    pub(super) fn report(self, record: &mut Map<String, Value>) {
        if self.count > self.rows.len() {
            record.insert("matching_item_count".into(), self.count.into());
        }
        if self.count > 0 {
            record.insert("matching_items".into(), self.rows.into());
        }
    }
}

/// The rows a component draws itself, and how many there are when some are
/// left out.
pub(super) fn items(record: &mut Map<String, Value>, items: &[SemanticItem]) {
    if items.is_empty() {
        return;
    }
    let mut left = BYTES;
    let shown = items
        .iter()
        .enumerate()
        .take(ENTRIES)
        .take_while(|(_, item)| {
            let texts = [&item.name, &item.group, &item.shortcut];
            let bytes = texts.into_iter().flatten().map(|text| size(text));
            let first = left == BYTES;
            let (after, over) = left.overflowing_sub(bytes.sum());
            left = after;
            first || !over
        });
    let rows = shown.map(|(index, item)| {
        let mut row = self::row(index, item);
        if let Some(bounds) = item.bounds {
            row.insert("bounds".into(), pixels(bounds));
        }
        Value::from(row)
    });
    let rows: Vec<_> = rows.collect();
    let shown = rows.len();
    record.insert("items".into(), rows.into());
    if items.len() > shown {
        record.insert("item_count".into(), items.len().into());
    }
}

/// A number for all of `items` if [`items`] leaves some of them out, or some of
/// their text.
pub(super) fn cut_items(items: &[SemanticItem]) -> Option<u64> {
    let mut left = BYTES;
    let whole = items.len() <= ENTRIES
        && items.iter().all(|item| {
            let mut texts = [&item.name, &item.group, &item.shortcut]
                .into_iter()
                .flatten();
            texts.all(|text| {
                let bytes = left.checked_sub(size(text));
                left = bytes.unwrap_or(0);
                bytes.is_some() && !is_cut(text)
            })
        });
    if whole {
        return None;
    }
    // Places as exact as they are reported.
    let rounded = |item: &SemanticItem| {
        let mut item = item.clone();
        item.bounds = item
            .bounds
            .map(|area| area.map(|side| (side * 100.0).round() / 100.0));
        item
    };
    Some(digest(&items.iter().map(rounded).collect::<Vec<_>>()))
}

/// Values that a component or the application exposes under names. Where they
/// are beyond [`VALUES`], [`BYTES`] or [`LEVELS`], an ellipsis takes their place.
pub(super) fn properties<'a>(
    values: impl IntoIterator<Item = (&'a String, &'a InspectValue)>,
) -> Value {
    let mut room = Room {
        values: VALUES,
        bytes: BYTES,
    };
    object(values, LEVELS, &mut room)
}

/// What there is still room for.
struct Room {
    values: usize,
    bytes: usize,
}

impl Room {
    const fn is_used_up(&self) -> bool {
        self.values == 0 || self.bytes == 0
    }

    fn text(&mut self, value: &str) -> Value {
        self.bytes = self.bytes.saturating_sub(size(value));
        text(value)
    }
}

fn object<'a>(
    values: impl IntoIterator<Item = (&'a String, &'a InspectValue)>,
    levels: usize,
    room: &mut Room,
) -> Value {
    let values: Vec<_> = values.into_iter().collect();
    let mut fields = Map::new();
    // Another ellipsis tells a name that is cut from one that is there already.
    let unique = |mut name: String, fields: &Map<String, Value>| {
        while fields.contains_key(&name) || values.iter().any(|(whole, _)| **whole == name) {
            name.push('…');
        }
        name
    };
    for (name, value) in values.iter().take(ENTRIES) {
        if room.is_used_up() {
            fields.insert(unique("…".into(), &fields), "…".into());
            break;
        }
        room.bytes = room.bytes.saturating_sub(size(name));
        let name = match text(name) {
            Value::String(cut) if cut != **name => unique(cut, &fields),
            _ => (*name).clone(),
        };
        fields.insert(name, property(value, levels, room));
    }
    fields.into()
}

fn property(value: &InspectValue, levels: usize, room: &mut Room) -> Value {
    room.values = room.values.saturating_sub(1);
    match value {
        InspectValue::Bool(value) => (*value).into(),
        InspectValue::Number(value) => number(*value),
        InspectValue::Text(value) => room.text(value),
        InspectValue::List(_) | InspectValue::Object(_) if levels == 0 => "…".into(),
        InspectValue::List(values) => {
            let mut list = Vec::new();
            for value in values.iter().take(ENTRIES) {
                if room.is_used_up() {
                    list.push("…".into());
                    break;
                }
                list.push(property(value, levels - 1, room));
            }
            list.into()
        }
        InspectValue::Object(values) => object(values, levels - 1, room),
    }
}

#[cfg(test)]
mod tests;
