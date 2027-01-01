//! What does not fit where it is shown: controls that are cut off for good, and
//! texts that are shortened or larger than their box. It is read from an
//! inspection, so a release build finds it too.

use super::{
    super::inspect::{self, Tree},
    Finding,
};
use pert_ui::{
    ComponentInspection, SemanticAction,
    inspection::{InspectValue, ValidationSeverity},
};

/// The least that counts as cut off, in logical pixels. Fractional layout leaves
/// less.
const PIXEL: f32 = 1.0;
/// The most shortened texts of one component that a message quotes.
const QUOTED: usize = 3;

/// The code of a component that is out of view for good. It comes first in the
/// finding, and then what cuts it off, where that is known.
pub(super) const CUT_OFF: &str = "cut_off";

type Area = [f32; 4];

pub(super) fn findings(all: &[ComponentInspection], tree: &Tree<'_>) -> Vec<Finding> {
    let mut found = Vec::new();
    for record in all.iter().filter(|record| record.visible) {
        found.extend(cut_off(record, tree));
        if in_view(record).is_some_and(has_area) {
            // Rich text that has no room is reported as shortened as well, though
            // it has no ellipsis.
            found.extend(overflowing(record).or_else(|| shortened(record)));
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

/// The part of its bounds that everything around a component leaves in view,
/// which can be empty.
fn in_view(record: &ComponentInspection) -> Option<Area> {
    record.details.validation.clip
}

fn has_area([_, _, width, height]: Area) -> bool {
    width > 0.0 && height > 0.0
}

/// Whether two areas have the same edge at `side`, an index of [`edges`].
fn meet(a: Area, b: Area, side: usize) -> bool {
    (edges(a)[side] - edges(b)[side]).abs() < PIXEL
}

/// A control that is partly or wholly outside what shows it, where
/// nothing scrolls that could bring it into view.
fn cut_off<'a>(record: &'a ComponentInspection, tree: &Tree<'a>) -> Option<Finding> {
    if !record.details.validation.interactive || inspect::closed(record) {
        return None;
    }
    let (whole, seen) = (bounds(record)?, in_view(record)?);
    // A layout hides what it has no room for on purpose with an area that is
    // empty both ways, such as the actions of a narrow tool window.
    let hidden = seen[2] <= 0.0 && seen[3] <= 0.0;
    if hidden || !has_area(whole) {
        return None;
    }
    // Only looked through when something is cut off, which is seldom.
    let scrolling = || around(record, tree).filter(|outer| scrolls(outer));
    // Scrolling moves what is cut at the edge of what scrolls, and not what
    // something inside it has cut already. Where both have the same edge, and
    // for what is wholly out of view, it cannot be told, and is taken to scroll:
    // a client should be able to trust an error.
    let (by, part) = if has_area(seen) {
        // The sides where something is missing, which can be none.
        let sides: Vec<usize> = (0..4).filter(|side| !meet(whole, seen, *side)).collect();
        // A table scrolls sideways and the list in it up and down, so each side
        // is looked for on its own.
        let scrolls_back = |side: &usize| scrolling().any(|outer| moves(outer, seen, *side));
        if sides.iter().all(scrolls_back) {
            return None;
        }
        let by = around(record, tree).find(|outer| {
            bounds(outer).is_some_and(|area| sides.iter().any(|side| meet(area, seen, *side)))
        });
        let part = format!(
            "only {} x {} of its {} x {} pixels are in view",
            seen[2].round(),
            seen[3].round(),
            whole[2].round(),
            whole[3].round()
        );
        (by, part)
    } else {
        if scrolling().next().is_some() {
            return None;
        }
        (None, "none of it is in view".to_owned())
    };
    let place = by.map_or_else(String::new, |by| format!(" at the edge of {}", called(by)));
    Some(Finding {
        code: CUT_OFF.to_owned(),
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

/// Whether scrolling `outer` moves what is cut off at `side` of `seen`.
fn moves(outer: &ComponentInspection, seen: Area, side: usize) -> bool {
    let behind = side == 0 && frozen_edge(outer).is_some_and(|edge| (edge - seen[0]).abs() < PIXEL);
    behind || in_view(outer).is_some_and(|area| meet(area, seen, side))
}

/// Whether there is more in a component than it shows, and a person can scroll
/// to it.
fn scrolls(record: &ComponentInspection) -> bool {
    let semantics = record.details.semantics.as_ref();
    semantics.is_some_and(|semantics| semantics.actions.contains(&SemanticAction::Scroll))
}

/// Where the columns of a table that stay end, and the ones that scroll go in
/// behind them.
fn frozen_edge(table: &ComponentInspection) -> Option<f32> {
    let properties = &table.details.properties;
    let Some(InspectValue::Number(count)) = properties.get("frozen_columns") else {
        return None;
    };
    let Some(InspectValue::List(widths)) = properties.get("column_widths") else {
        return None;
    };
    let width = |width: &InspectValue| match width {
        InspectValue::Number(width) => *width as f32,
        _ => 0.0,
    };
    let frozen: f32 = widths.iter().take(*count as usize).map(width).sum();
    Some(bounds(table)?[0] + frozen * table.view_scale)
}

/// What a component is shown in, from the inside out. What is behind an open
/// dialog or menu, or in another window, neither scrolls it nor cuts it off.
fn around<'a>(
    record: &'a ComponentInspection,
    tree: &Tree<'a>,
) -> impl Iterator<Item = &'a ComponentInspection> {
    let outer = |inner: &&'a ComponentInspection| {
        let on_top = inner.details.properties.contains_key("presentation_layer");
        tree.get(inner.presentation_parent.filter(|_| !on_top)?)
    };
    std::iter::successors(Some(record), outer).skip(1)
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

/// Texts that end in an ellipsis for lack of room, which is often intended. A
/// control with a value beside its label tells of the label on its own.
fn shortened(record: &ComponentInspection) -> Option<Finding> {
    let concealed =
        (record.details.semantics.as_ref()).is_some_and(|semantics| semantics.protected);
    let short = is(record, "truncated") || is(record, "label_truncated");
    if !short || concealed {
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
