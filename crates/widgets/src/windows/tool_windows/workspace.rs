//! A tool window layout's workspace document. [`save`] writes it. Restoring it
//! takes three steps: [`parse`] reads the document against the layout's tool
//! windows and edges, [`validate`] checks the arrangement it describes as a
//! whole, and [`apply`] writes it. Nothing changes until both checks passed.
use super::model::{Arrangement, GroupSplit, Model, PerEdge, Window};
use super::{EdgeMode, StripeGroup, ToolEdge, ToolWindowChangeKind, ToolWindowMode};
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

/// The fields of a floating frame, in the order of [`Rect::values`].
const FRAME_FIELDS: [&str; 4] = ["float-x", "float-y", "float-width", "float-height"];

/// A floating frame and the document numbers it came from.
type Frame = (Rect, [f64; 4]);

/// What a document asks of one tool window. A field the document leaves out
/// is the tool window's described value, collapsed, and no chosen extent,
/// frame or position.
struct Target {
    arrangement: Arrangement,
    /// The slot of the layout's order the document gives it.
    position: Option<usize>,
    expanded: bool,
    /// The extent and the document number it came from.
    extent: Option<(f32, f64)>,
    frame: Option<Frame>,
}

/// A workspace document read against a layout: one target per tool window,
/// in the layout's order when it was read.
pub(super) struct Document {
    targets: Vec<Target>,
    /// The split of each edge the document names; the others return to their
    /// described default (or equal split when undescribed).
    splits: PerEdge<Option<GroupSplit>>,
    names: Option<bool>,
}

/// The document that restores `model`'s arrangement. `names_bound` is whether
/// the layout's names follow a binding, which a document then leaves out.
pub(super) fn save(model: &Model, names_bound: bool) -> Result<ViewState, WorkspaceError> {
    // One value of every tool window, by its key.
    let every = |value: fn(&Window) -> Result<WorkspaceValue, WorkspaceError>| {
        let entries = model
            .windows
            .iter()
            .map(|window| Ok((window.key.clone(), value(window)?)));
        WorkspaceValue::map(entries.collect::<Result<Vec<_>, WorkspaceError>>()?)
    };
    let mut extents = Vec::new();
    for window in &model.windows {
        if let Some(extent) = window.extent {
            let number = match window.restored {
                Some((value, document)) if value == extent => document,
                _ => f64::from(extent),
            };
            extents.push((window.key.clone(), WorkspaceValue::number(number)?));
        }
    }
    let order = (0..)
        .zip(&model.windows)
        .map(|(position, window)| (window.key.clone(), WorkspaceValue::integer(position)));
    let mut state = ViewState::new("tool-windows")?
        .with("expanded", every(|w| Ok(WorkspaceValue::flag(w.expanded)))?)?
        .with("extents", WorkspaceValue::map(extents)?)?
        .with("edges", every(|w| WorkspaceValue::text(w.edge.name()))?)?
        .with("groups", every(|w| WorkspaceValue::text(w.group.name()))?)?
        .with("order", WorkspaceValue::map(order)?)?
        .with("overlay", every(|w| Ok(WorkspaceValue::flag(w.overlay)))?)?
        .with("modes", every(|w| WorkspaceValue::text(w.mode.name()))?)?;
    for (field, numbers) in FRAME_FIELDS.into_iter().zip(saved_frames(model)?) {
        state = state.with(field, WorkspaceValue::map(numbers)?)?;
    }
    if !names_bound {
        state = state.with("names", WorkspaceValue::flag(model.names))?;
    }
    let splits = saved_splits(model)?;
    if !splits.is_empty() {
        state = state.with("splits", WorkspaceValue::map(splits)?)?;
    }
    Ok(state)
}

/// The entries of a field that holds a map.
type Entries = Vec<(String, WorkspaceValue)>;

/// The floating frames, one list for each of [`FRAME_FIELDS`].
fn saved_frames(model: &Model) -> Result<[Entries; 4], WorkspaceError> {
    let mut frames: [Entries; 4] = Default::default();
    for window in &model.windows {
        let Some(frame) = window.floating else {
            continue;
        };
        let numbers = match window.restored_floating {
            Some((restored, numbers)) if restored == frame => numbers,
            _ => frame.values().map(f64::from),
        };
        for (list, number) in frames.iter_mut().zip(numbers) {
            list.push((window.key.clone(), WorkspaceValue::number(number)?));
        }
    }
    Ok(frames)
}

/// The edges whose split was chosen; a document without the field restores
/// each edge's described default (equal when undescribed).
fn saved_splits(model: &Model) -> Result<Entries, WorkspaceError> {
    let mut splits = Vec::new();
    for edge in ToolEdge::ALL {
        // An edge a re-description emptied keeps its split for when it
        // holds panels again, and writes none a restore would reject.
        if *model.edges.get(edge) == EdgeMode::None {
            continue;
        }
        if let Some(split) = model.split.get(edge) {
            let number = split
                .restored
                .unwrap_or_else(|| f64::from(split.share.get()));
            splits.push((edge.name().to_owned(), WorkspaceValue::number(number)?));
        }
    }
    Ok(splits)
}

fn value(field: &str) -> RestoreRejection {
    RestoreRejection::Value(field.to_owned())
}

fn out_of_range(field: &str) -> RestoreRejection {
    RestoreRejection::OutOfRange(field.to_owned())
}

/// The entries of `map`, each with the index of the tool window it names.
fn entries<'a>(
    map: Option<&'a BTreeMap<String, WorkspaceValue>>,
    index: &'a BTreeMap<&str, usize>,
) -> impl Iterator<Item = Result<(usize, &'a WorkspaceValue), RestoreRejection>> {
    let entries = map.into_iter().flatten();
    entries.map(|(key, entry)| Ok((known(index, key)?, entry)))
}

/// The map in a field that a document may leave out.
fn optional<'a>(
    state: &'a ViewState,
    field: &str,
) -> Result<Option<&'a BTreeMap<String, WorkspaceValue>>, RestoreRejection> {
    state.get(field).map(|_| state.map(field)).transpose()
}

fn known(index: &BTreeMap<&str, usize>, key: &str) -> Result<usize, RestoreRejection> {
    let known = index.get(key).copied();
    known.ok_or_else(|| RestoreRejection::Unresolved(key.to_owned()))
}

fn number(entry: &WorkspaceValue) -> Option<f64> {
    let integer = || entry.as_integer().map(|integer| integer as f64);
    entry.as_number().or_else(integer)
}

/// The splits a document gives edges that hold panels.
fn splits(
    state: &ViewState,
    model: &Model,
) -> Result<PerEdge<Option<GroupSplit>>, RestoreRejection> {
    let mut splits = PerEdge::default();
    for (name, entry) in optional(state, "splits")?.into_iter().flatten() {
        let edge =
            ToolEdge::from_name(name).ok_or_else(|| RestoreRejection::Unresolved(name.clone()))?;
        let number = entry.as_number().ok_or_else(|| value("splits"))?;
        // The document's own number is checked too, since the conversion can
        // round one into range.
        let share = NormalizedValue::try_from(number as f32)
            .ok()
            .filter(|_| (0.0..=1.0).contains(&number))
            .ok_or_else(|| out_of_range("splits"))?;
        if *model.edges.get(edge) == EdgeMode::None {
            return Err(out_of_range("splits"));
        }
        let restored = Some(number);
        *splits.get_mut(edge) = Some(GroupSplit { share, restored });
    }
    Ok(splits)
}

/// The floating frames a document gives tool windows, each with the index of
/// its tool window. A frame needs all four numbers; a tool window the fields
/// leave out gets the default frame.
fn frames(
    state: &ViewState,
    index: &BTreeMap<&str, usize>,
) -> Result<Vec<(usize, Frame)>, RestoreRejection> {
    let given = FRAME_FIELDS.map(|field| state.get(field).is_some());
    if !given.contains(&true) {
        return Ok(Vec::new());
    }
    if given.contains(&false) {
        return Err(value(FRAME_FIELDS[0]));
    }
    let maps = FRAME_FIELDS
        .iter()
        .map(|field| state.map(field))
        .collect::<Result<Vec<_>, _>>()?;
    let mut frames = Vec::new();
    for key in maps[0].keys() {
        let target = known(index, key)?;
        let mut numbers = [0.0f64; 4];
        for ((number, map), field) in numbers.iter_mut().zip(&maps).zip(FRAME_FIELDS) {
            let entry = map.get(key).ok_or_else(|| value(field))?;
            *number = self::number(entry).ok_or_else(|| value(field))?;
            let side = *number as f32;
            let extent = matches!(field, "float-width" | "float-height");
            if !side.is_finite() || extent && side <= 0.0 {
                return Err(out_of_range(field));
            }
        }
        let [x, y, width, height] = numbers.map(|number| number as f32);
        let frame = Rect::new(x, y, width, height).map_err(|_| out_of_range(FRAME_FIELDS[0]))?;
        frames.push((target, (frame, numbers)));
    }
    for map in &maps[1..] {
        if let Some(extra) = map.keys().find(|key| !maps[0].contains_key(*key)) {
            known(index, extra)?;
            return Err(value(FRAME_FIELDS[0]));
        }
    }
    Ok(frames)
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
    let splits = splits(state, model)?;
    let index: BTreeMap<&str, usize> = model
        .windows
        .iter()
        .enumerate()
        .map(|(index, window)| (window.key.as_str(), index))
        .collect();
    let mut targets: Vec<Target> = model
        .windows
        .iter()
        .map(|window| Target {
            arrangement: window.described,
            position: None,
            expanded: false,
            extent: None,
            frame: None,
        })
        .collect();
    for entry in entries(optional(state, "edges")?, &index) {
        let (target, entry) = entry?;
        let edge = entry
            .as_text()
            .and_then(ToolEdge::from_name)
            .ok_or_else(|| value("edges"))?;
        if *model.edges.get(edge) == EdgeMode::None {
            return Err(out_of_range("edges"));
        }
        targets[target].arrangement.edge = edge;
    }
    for entry in entries(optional(state, "groups")?, &index) {
        let (target, entry) = entry?;
        targets[target].arrangement.group = entry
            .as_text()
            .and_then(StripeGroup::from_name)
            .ok_or_else(|| value("groups"))?;
    }
    let mut seen = BTreeSet::new();
    for entry in entries(optional(state, "order")?, &index) {
        let (target, entry) = entry?;
        let position = entry.as_integer().ok_or_else(|| value("order"))?;
        // A position names a slot of this layout's order, once.
        let slot = usize::try_from(position)
            .ok()
            .filter(|slot| *slot < model.windows.len() && seen.insert(*slot))
            .ok_or_else(|| out_of_range("order"))?;
        targets[target].position = Some(slot);
    }
    for entry in entries(optional(state, "overlay")?, &index) {
        let (target, entry) = entry?;
        targets[target].arrangement.overlay = entry.as_flag().ok_or_else(|| value("overlay"))?;
    }
    for entry in entries(optional(state, "modes")?, &index) {
        let (target, entry) = entry?;
        targets[target].arrangement.mode = entry
            .as_text()
            .and_then(ToolWindowMode::from_name)
            .ok_or_else(|| value("modes"))?;
    }
    for (target, frame) in frames(state, &index)? {
        targets[target].frame = Some(frame);
    }
    // These two are required.
    for entry in entries(Some(state.map("expanded")?), &index) {
        let (target, entry) = entry?;
        targets[target].expanded = entry.as_flag().ok_or_else(|| value("expanded"))?;
    }
    for entry in entries(Some(state.map("extents")?), &index) {
        let (target, entry) = entry?;
        let number = number(entry).ok_or_else(|| value("extents"))?;
        let extent = number as f32;
        // The conversion would turn a tiny negative number into -0.0.
        if number < 0.0 || !extent.is_finite() {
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
        let Arrangement {
            edge, group, mode, ..
        } = target.arrangement;
        if mode == ToolWindowMode::Window {
            target.expanded = false;
        }
        if target.expanded && mode == ToolWindowMode::Docked && !groups.insert((edge, group)) {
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
        let next = *splits.get(edge);
        if model.split_share(edge) != next.map(|split| split.share) {
            split_changes.push(edge);
        }
        *model.split.get_mut(edge) = next;
    }
    let mut changes = Vec::new();
    let mut geometry = Vec::new();
    for (window, target) in model.windows.iter_mut().zip(&targets) {
        let (old, was_expanded) = (window.arrangement(), window.expanded);
        let (new, described) = (target.arrangement, window.described);
        let before_geom = (window.extent, window.floating);
        let focused = model.focused_panel.as_deref() == Some(window.key.as_str());
        window.arrange(new, focused);
        window.expanded = target.expanded;
        window.floating = target.frame.map(|(frame, _)| frame);
        window.preview_floating = None;
        window.restored_floating = target.frame;
        window.extent = target.extent.map(|(extent, _)| extent);
        window.preview_extent = None;
        window.restored = target.extent;
        // What differs from the description outlives a re-description, as
        // the user's choices do; what matches it follows the description.
        let place = |arrangement: Arrangement| (arrangement.edge, arrangement.group);
        let mode = |arrangement: Arrangement| (arrangement.overlay, arrangement.mode);
        window.placed = place(new) != place(described);
        window.mode_chosen = mode(new) != mode(described);
        if place(old) != place(new) || moved.contains(&window.key) {
            changes.push((window.key.clone(), ToolWindowChangeKind::Placement));
        }
        if mode(old) != mode(new) {
            changes.push((window.key.clone(), ToolWindowChangeKind::Mode));
        }
        if was_expanded != window.expanded {
            window.focus_entered = false;
            model.return_focus |= !window.expanded && focused;
            changes.push((window.key.clone(), ToolWindowChangeKind::Expansion));
        }
        if before_geom != (window.extent, window.floating) {
            geometry.push(window.key.clone());
        }
    }
    // Preserve deterministic delivery: placement/mode changes, then
    // collapses before expansions, with each class in key order.
    let order = |(key, kind): &(String, ToolWindowChangeKind)| {
        let rank = match kind {
            ToolWindowChangeKind::Placement => 0,
            ToolWindowChangeKind::Mode
            | ToolWindowChangeKind::Geometry
            | ToolWindowChangeKind::Maximization => 1,
            ToolWindowChangeKind::Expansion if model.is_expanded(key) => 3,
            ToolWindowChangeKind::Expansion => 2,
        };
        (rank, key.clone())
    };
    changes.sort_by_key(order);
    // The document describes the whole arrangement, which a maximized tool
    // window would hide.
    model.end_maximized(ChangeOrigin::Restore);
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
