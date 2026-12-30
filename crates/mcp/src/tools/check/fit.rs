//! What does not fit where it is shown: controls that are cut off for good, and
//! texts that are shortened or larger than their box. It is read from an
//! inspection, so a release build finds it too.

use super::{
    super::inspect::{self, Tree},
    Finding,
};
use pert_ui::{
    ComponentInspection, SemanticRole,
    inspection::{InspectValue, ValidationSeverity},
};

/// The least that counts as cut off, in logical pixels. Fractional layout leaves
/// less.
const PIXEL: f32 = 1.0;
/// The most shortened texts of one component that a message quotes.
const QUOTED: usize = 3;

type Area = [f32; 4];

pub(super) fn findings(all: &[ComponentInspection], tree: &Tree<'_>) -> Vec<Finding> {
    let mut found = Vec::new();
    for record in all.iter().filter(|record| record.visible) {
        found.extend(cut_off(record, tree));
        if shown(record).is_some_and(|[_, _, width, height]| width > 0.0 && height > 0.0) {
            found.extend(overflowing(record));
            found.extend(shortened(record));
        }
    }
    found
}

/// The left, top, right and bottom edge of an area.
fn edges([x, y, width, height]: Area) -> Area {
    [x, y, x + width, y + height]
}

fn bounds(record: &ComponentInspection) -> Option<Area> {
    record.details.box_model.border_box
}

/// The part of a component that everything around it leaves in view, which can
/// be empty.
fn shown(record: &ComponentInspection) -> Option<Area> {
    let outer = edges(bounds(record)?);
    let clip = edges(record.details.validation.clip?);
    let (left, top) = (outer[0].max(clip[0]), outer[1].max(clip[1]));
    let (right, bottom) = (outer[2].min(clip[2]), outer[3].min(clip[3]));
    Some([left, top, (right - left).max(0.0), (bottom - top).max(0.0)])
}

/// A control that is partly or wholly outside what shows it, where nothing
/// scrolls that could bring it into view.
fn cut_off(record: &ComponentInspection, tree: &Tree<'_>) -> Option<Finding> {
    if !record.details.validation.interactive || inspect::closed(record) {
        return None;
    }
    let (whole, seen) = (bounds(record)?, shown(record)?);
    let [_, _, width, height] = whole;
    let [_, _, seen_width, seen_height] = seen;
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let in_view = seen_width > 0.0 && seen_height > 0.0;
    let cut_at = edges(seen);
    let full = edges(whole);
    // The sides where something is missing.
    let sides = (0..4).filter(|side| (full[*side] - cut_at[*side]).abs() >= PIXEL);
    let sides: Vec<usize> = sides.collect();
    if in_view && sides.is_empty() {
        return None;
    }
    let meets = |area: Option<Area>, side: usize| {
        area.is_some_and(|area| (edges(area)[side] - cut_at[side]).abs() < PIXEL)
    };
    let around = || tree.around(record.id).filter_map(|id| tree.get(id));
    // Scrolling moves what is cut at the edge of what scrolls, and not what
    // something inside it has cut already. Where both have the same edge, and
    // for what is wholly out of view, it cannot be told, and is taken to scroll:
    // a client should be able to trust an error.
    let reachable = around().filter(|outer| scrolls(outer)).any(|outer| {
        !in_view
            || sides
                .iter()
                .all(|side| meets(outer.details.validation.clip, *side))
    });
    if reachable {
        return None;
    }
    let by = around()
        .find(|outer| sides.iter().any(|side| meets(bounds(outer), *side)))
        .filter(|_| in_view);
    let part = if in_view {
        format!(
            "only {} x {} of its {} x {} pixels are in view",
            seen_width.round(),
            seen_height.round(),
            width.round(),
            height.round()
        )
    } else {
        "none of it is in view".to_owned()
    };
    let place = by.map_or_else(String::new, |by| format!(" at the edge of {}", called(by)));
    Some(Finding {
        code: "cut_off".to_owned(),
        severity: ValidationSeverity::Error,
        components: std::iter::once(record.id)
            .chain(by.map(|by| by.id))
            .collect(),
        message: format!(
            "{} is cut off{place}: {part}, and nothing scrolls to the rest.",
            called(record)
        ),
    })
}

/// Whether a person can move what is in a component.
fn scrolls(record: &ComponentInspection) -> bool {
    let semantics = record.details.semantics.as_ref();
    let moving = |name: &String| {
        let parts = ["scroll", "pan", "zoom"];
        parts.iter().any(|part| {
            let rest = name.strip_prefix(part);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
        })
    };
    semantics.is_some_and(|semantics| semantics.role == SemanticRole::ScrollArea)
        || record.details.properties.keys().any(moving)
}

/// A text that is larger than its box and has no ellipsis to tell so.
fn overflowing(record: &ComponentInspection) -> Option<Finding> {
    is(record, "text_overflows").then(|| Finding {
        code: "text_overflows".to_owned(),
        severity: ValidationSeverity::Error,
        components: vec![record.id],
        message: format!(
            "The text of {} is larger than its box, so a part of it is cut off or outside.",
            called(record)
        ),
    })
}

/// Texts that end in an ellipsis for lack of room, which is often intended.
fn shortened(record: &ComponentInspection) -> Option<Finding> {
    let concealed =
        (record.details.semantics.as_ref()).is_some_and(|semantics| semantics.protected);
    if !is(record, "truncated") || concealed {
        return None;
    }
    let texts: Vec<&str> = match record.details.properties.get("shown") {
        Some(InspectValue::Text(text)) => vec![text],
        Some(InspectValue::List(texts)) => texts.iter().filter_map(plain).collect(),
        _ => Vec::new(),
    };
    let quoted: Vec<_> = texts.iter().take(QUOTED).map(|text| quote(text)).collect();
    let more = match texts.len().saturating_sub(QUOTED) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    Some(Finding {
        code: "shortened_text".to_owned(),
        severity: ValidationSeverity::Advisory,
        components: vec![record.id],
        message: format!(
            "{} has no room for all of its text: {}{more}.",
            called(record),
            if quoted.is_empty() {
                "it is shortened".to_owned()
            } else {
                quoted.join(", ")
            },
        ),
    })
}

fn plain(value: &InspectValue) -> Option<&str> {
    match value {
        InspectValue::Text(text) => Some(text),
        _ => None,
    }
}

fn is(record: &ComponentInspection, property: &str) -> bool {
    record.details.properties.get(property) == Some(&InspectValue::Bool(true))
}

/// What to call a component in a message: its name, or else its key.
fn called(record: &ComponentInspection) -> String {
    let semantics = record.details.semantics.as_ref();
    let name = semantics.and_then(|semantics| semantics.name.as_deref());
    quote(
        name.filter(|name| !name.trim().is_empty())
            .unwrap_or(&record.key),
    )
}

/// The first characters of a text, in quotation marks.
fn quote(text: &str) -> String {
    const LONGEST: usize = 60;
    match text.char_indices().nth(LONGEST) {
        None => format!("{text:?}"),
        Some((end, _)) => format!("{:?}", format!("{}…", &text[..end])),
    }
}
