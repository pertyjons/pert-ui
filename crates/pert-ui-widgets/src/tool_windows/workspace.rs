//! Restoring a tool window layout from its workspace document, in three
//! steps: [`parse`] reads the document against the layout's tool windows
//! and edges, [`validate`] checks the arrangement it describes as a whole,
//! and [`apply`] writes it. Nothing changes until both checks passed.
use super::model::{GroupSplit, Model, Window};
use super::{EdgeMode, StripeGroup, ToolEdge, ToolWindowChangeKind, ToolWindowMode};
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

/// The fields of a floating frame, in the order of [`Rect::values`].
const FRAME_FIELDS: [&str; 4] = ["float-x", "float-y", "float-width", "float-height"];

/// What a document asks of one tool window. A field the document leaves out
/// is the tool window's described value, collapsed, and no chosen extent,
/// frame or position.
struct Target {
    edge: ToolEdge,
    group: StripeGroup,
    /// The slot of the layout's order the document gives it.
    position: Option<usize>,
    overlay: bool,
    mode: ToolWindowMode,
    expanded: bool,
    /// The extent and the document number it came from.
    extent: Option<(f32, f64)>,
    /// The floating frame and the document numbers it came from.
    frame: Option<(Rect, [f64; 4])>,
}

/// A workspace document read against a layout: one target per tool window,
/// in the layout's order when it was read.
pub(super) struct Document {
    targets: Vec<Target>,
    /// The split of each edge the document names; the others return to their
    /// described default (or equal split when undescribed).
    splits: Vec<(ToolEdge, GroupSplit)>,
    names: Option<bool>,
}

fn value(field: &str) -> RestoreRejection {
    RestoreRejection::Value(field.to_owned())
}

fn out_of_range(field: &str) -> RestoreRejection {
    RestoreRejection::OutOfRange(field.to_owned())
}

/// Reads `state` against `model`'s tool windows and edges.
///
/// The document describes the whole arrangement: `expanded` and `extents`
/// are required, and a tool window they leave out restores collapsed at its
/// described size. The placement fields came later and are optional; a tool
/// window they leave out returns to its described edge, group, position and
/// mode.
///
/// # Errors
/// Returns the rejection of the first field that is unknown, names a tool
/// window or edge the layout does not have, holds a value of the wrong kind
/// or holds one out of range.
pub(super) fn parse(state: &ViewState, model: &Model) -> Result<Document, RestoreRejection> {
    state.expect_only(&[
        "expanded",
        "extents",
        "names",
        "edges",
        "groups",
        "order",
        "overlay",
        "modes",
        "float-x",
        "float-y",
        "float-width",
        "float-height",
        "splits",
    ])?;
    let mut splits = Vec::new();
    if state.get("splits").is_some() {
        for (name, entry) in state.map("splits")? {
            let edge = ToolEdge::from_name(name)
                .ok_or_else(|| RestoreRejection::Unresolved(name.clone()))?;
            let number = entry.as_number().ok_or_else(|| value("splits"))?;
            let share = NormalizedValue::try_from(number as f32)
                .ok()
                .filter(|_| number.is_finite() && (0.0..=1.0).contains(&number))
                .ok_or_else(|| out_of_range("splits"))?;
            if *model.edges.get(edge) == EdgeMode::None {
                return Err(out_of_range("splits"));
            }
            splits.push((
                edge,
                GroupSplit {
                    share,
                    restored: Some(number),
                },
            ));
        }
    }
    let index: BTreeMap<&str, usize> = model
        .windows
        .iter()
        .enumerate()
        .map(|(index, window)| (window.key.as_str(), index))
        .collect();
    let known = |key: &String| -> Result<usize, RestoreRejection> {
        index
            .get(key.as_str())
            .copied()
            .ok_or_else(|| RestoreRejection::Unresolved(key.clone()))
    };
    let mut targets: Vec<Target> = model
        .windows
        .iter()
        .map(|window| Target {
            edge: window.described_edge,
            group: window.described_group,
            position: None,
            overlay: window.described_overlay,
            mode: window.described_mode,
            expanded: false,
            extent: None,
            frame: None,
        })
        .collect();
    if state.get("edges").is_some() {
        for (key, entry) in state.map("edges")? {
            let target = known(key)?;
            let edge = entry
                .as_text()
                .and_then(ToolEdge::from_name)
                .ok_or_else(|| value("edges"))?;
            if *model.edges.get(edge) == EdgeMode::None {
                return Err(out_of_range("edges"));
            }
            targets[target].edge = edge;
        }
    }
    if state.get("groups").is_some() {
        for (key, entry) in state.map("groups")? {
            let target = known(key)?;
            targets[target].group = entry
                .as_text()
                .and_then(StripeGroup::from_name)
                .ok_or_else(|| value("groups"))?;
        }
    }
    if state.get("order").is_some() {
        let mut seen = BTreeSet::new();
        for (key, entry) in state.map("order")? {
            let target = known(key)?;
            let position = entry.as_integer().ok_or_else(|| value("order"))?;
            // A position names a slot of this layout's order, once.
            let slot = usize::try_from(position)
                .ok()
                .filter(|slot| *slot < model.windows.len() && seen.insert(*slot))
                .ok_or_else(|| out_of_range("order"))?;
            targets[target].position = Some(slot);
        }
    }
    if state.get("overlay").is_some() {
        for (key, entry) in state.map("overlay")? {
            let target = known(key)?;
            targets[target].overlay = entry.as_flag().ok_or_else(|| value("overlay"))?;
        }
    }
    if state.get("modes").is_some() {
        for (key, entry) in state.map("modes")? {
            let target = known(key)?;
            targets[target].mode = entry
                .as_text()
                .and_then(ToolWindowMode::from_name)
                .ok_or_else(|| value("modes"))?;
        }
    }
    // A floating frame needs all four numbers; a tool window the fields
    // leave out gets the default frame.
    let given = FRAME_FIELDS.map(|field| state.get(field).is_some());
    if given.contains(&true) {
        if given.contains(&false) {
            return Err(value(FRAME_FIELDS[0]));
        }
        let maps = FRAME_FIELDS
            .iter()
            .map(|field| state.map(field))
            .collect::<Result<Vec<_>, _>>()?;
        for key in maps[0].keys() {
            let target = known(key)?;
            let mut numbers = [0.0f64; 4];
            for ((number, map), field) in numbers.iter_mut().zip(&maps).zip(FRAME_FIELDS) {
                let entry = map.get(key).ok_or_else(|| value(field))?;
                *number = entry
                    .as_number()
                    .or_else(|| entry.as_integer().map(|integer| integer as f64))
                    .ok_or_else(|| value(field))?;
                let extent = matches!(field, "float-width" | "float-height");
                if !number.is_finite()
                    || !(*number as f32).is_finite()
                    || (extent && (*number <= 0.0 || (*number as f32) <= 0.0))
                {
                    return Err(out_of_range(field));
                }
            }
            let [x, y, width, height] = numbers.map(|number| number as f32);
            let frame = Rect::new(x, y, width, height)
                .ok()
                .filter(|frame| frame.values().iter().all(|side| side.is_finite()))
                .ok_or_else(|| out_of_range(FRAME_FIELDS[0]))?;
            targets[target].frame = Some((frame, numbers));
        }
        for map in &maps[1..] {
            if let Some(extra) = map.keys().find(|key| !maps[0].contains_key(*key)) {
                known(extra)?;
                return Err(value(FRAME_FIELDS[0]));
            }
        }
    }
    for (key, entry) in state.map("expanded")? {
        let target = known(key)?;
        targets[target].expanded = entry.as_flag().ok_or_else(|| value("expanded"))?;
    }
    for (key, entry) in state.map("extents")? {
        let target = known(key)?;
        let number = entry
            .as_number()
            .or_else(|| entry.as_integer().map(|integer| integer as f64))
            .ok_or_else(|| value("extents"))?;
        // Checked before the conversion, which would turn a tiny negative
        // number into -0.0.
        if !number.is_finite() || number < 0.0 {
            return Err(out_of_range("extents"));
        }
        let extent = number as f32;
        if !extent.is_finite() {
            return Err(out_of_range("extents"));
        }
        targets[target].extent = Some((extent, number));
    }
    let names = match state.get("names") {
        Some(_) => Some(state.flag("names")?),
        None => None,
    };
    Ok(Document {
        targets,
        splits,
        names,
    })
}

/// Checks the arrangement `document` describes as a whole, and that the
/// layout can take it now.
///
/// Native windows are not reopened by a restore (detached native windows
/// wait for a later workspace schema): a tool window the document has
/// expanded in its own window is made collapsed, ready to open its window
/// when the user expands it.
///
/// # Errors
/// Returns [`RestoreRejection::Value`] for two docked tool windows expanded
/// in one edge group, which cannot both show, and
/// [`RestoreRejection::Busy`] while the user holds a resize or a floating
/// frame.
pub(super) fn validate(document: &mut Document, model: &Model) -> Result<(), RestoreRejection> {
    let mut groups = BTreeSet::new();
    for target in &mut document.targets {
        if target.mode == ToolWindowMode::Window {
            target.expanded = false;
        }
        if target.expanded
            && target.mode == ToolWindowMode::Docked
            && !groups.insert((target.edge, target.group))
        {
            return Err(value("expanded"));
        }
    }
    if model.any_resizing() || !model.floating_interactions.is_empty() {
        return Err(RestoreRejection::Busy);
    }
    Ok(())
}

/// Writes a parsed and validated `document` to `model` in one pass, so
/// docking one tool window does not collapse a sibling the document keeps
/// expanded, and records what changed under [`ChangeOrigin::Restore`].
/// `names_bound` is whether the layout's names follow a binding, which a
/// restore then leaves alone.
pub(super) fn apply(document: Document, model: &mut Model, names_bound: bool) {
    let Document {
        targets,
        splits,
        names,
    } = document;
    // Order: each tool window the document positions takes that slot; the
    // others fill the remaining slots in described order.
    let before: Vec<String> = model.windows.iter().map(|w| w.key.clone()).collect();
    let mut slots: Vec<Option<(Window, Target)>> = (0..model.windows.len()).map(|_| None).collect();
    let mut rest = Vec::new();
    for (window, target) in std::mem::take(&mut model.windows).into_iter().zip(targets) {
        match target.position {
            // Parsed in range and unique.
            Some(slot) => slots[slot] = Some((window, target)),
            None => rest.push((window, target)),
        }
    }
    rest.sort_by_key(|(window, _)| window.described_index);
    let mut rest = rest.into_iter();
    let (windows, targets): (Vec<Window>, Vec<Target>) = slots
        .into_iter()
        .filter_map(|slot| slot.or_else(|| rest.next()))
        .unzip();
    model.windows = windows;
    let moved: Vec<String> = model
        .windows
        .iter()
        .enumerate()
        .filter(|(index, window)| before.get(*index) != Some(&window.key))
        .map(|(_, window)| window.key.clone())
        .collect();
    model.reordered = model
        .windows
        .windows(2)
        .any(|pair| pair[0].described_index > pair[1].described_index);
    // The splits first, so every change below reports the split its edge
    // has after the restore.
    let mut split_changes = Vec::new();
    for edge in ToolEdge::ALL {
        let next = splits
            .iter()
            .find(|(named, _)| *named == edge)
            .map(|(_, split)| *split);
        if model.split_share(edge) != next.map(|split| split.share) {
            split_changes.push(edge);
        }
        *model.split.get_mut(edge) = next;
    }
    let mut changes = Vec::new();
    let mut geometry = Vec::new();
    let mut return_focus = false;
    let focused = model.focused_panel.clone();
    for (window, target) in model.windows.iter_mut().zip(&targets) {
        let old = (
            window.edge,
            window.group,
            window.overlay,
            window.mode,
            window.expanded,
        );
        let before_geom = (window.extent, window.floating);
        window.edge = target.edge;
        window.group = target.group;
        window.overlay = target.overlay;
        window.mode = target.mode;
        window.expanded = target.expanded;
        window.floating = target.frame.map(|(frame, _)| frame);
        window.preview_floating = None;
        window.restored_floating = target.frame;
        window.extent = target.extent.map(|(extent, _)| extent);
        window.preview_extent = None;
        window.restored = target.extent;
        // What differs from the description outlives a re-description, as
        // the user's choices do; what matches it follows the description.
        window.placed =
            (window.edge, window.group) != (window.described_edge, window.described_group);
        window.mode_chosen =
            window.overlay != window.described_overlay || window.mode != window.described_mode;
        if (old.0, old.1) != (window.edge, window.group) || moved.contains(&window.key) {
            changes.push((window.key.clone(), ToolWindowChangeKind::Placement));
        }
        if old.2 != window.overlay || old.3 != window.mode {
            changes.push((window.key.clone(), ToolWindowChangeKind::Mode));
        }
        if old.4 != window.expanded {
            window.focus_entered = false;
            return_focus |= !window.expanded && focused.as_deref() == Some(window.key.as_str());
            changes.push((window.key.clone(), ToolWindowChangeKind::Expansion));
        }
        if before_geom != (window.extent, window.floating) {
            geometry.push(window.key.clone());
        }
    }
    model.return_focus |= return_focus;
    // Preserve deterministic delivery: placement/mode changes, then
    // collapses before expansions, with each class in key order.
    let order = |(key, kind): &(String, ToolWindowChangeKind)| {
        let rank = match kind {
            ToolWindowChangeKind::Placement => 0,
            ToolWindowChangeKind::Mode | ToolWindowChangeKind::Geometry => 1,
            ToolWindowChangeKind::Expansion => {
                if model.is_expanded(key) {
                    3
                } else {
                    2
                }
            }
        };
        (rank, key.clone())
    };
    changes.sort_by_key(order);
    for (key, kind) in changes {
        model.record(&key, kind, ChangeOrigin::Restore);
    }
    for key in geometry {
        model.record(&key, ToolWindowChangeKind::Geometry, ChangeOrigin::Restore);
    }
    if let Some(names) = names
        && !names_bound
    {
        model.names = names;
    }
    // A changed split is reported on the tool windows expanded on its edge
    // now, docked or overlaid; with none there, by nothing.
    for edge in split_changes {
        model.record_split(edge, ChangeOrigin::Restore);
    }
    model.request();
}
