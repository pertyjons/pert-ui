use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

use super::*;
use crate::{BoxModelInspection, KeyCode, Modifiers};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NodeData {
    /// A virtualized collection's extent, for `UnboundedCollection`.
    pub(crate) collection: Option<CollectionExtent>,
    /// The height the component was last measured at, by the parent that
    /// laid it out, in window pixels; for `ExceedsFixedHeight`.
    pub(crate) measured_height: Option<f64>,
    /// The width the component was last measured at, in window pixels; for
    /// `ExceedsFixedWidth`.
    pub(crate) measured_width: Option<f64>,
    /// The fixed slot its parent placed it into with
    /// `ArrangeContext::place_fixed_slot`: the fixed axis's extent, in window
    /// pixels; for `ExceedsFixedHeight` and `ExceedsFixedWidth`.
    pub(crate) slot: Option<(crate::Orientation, f64)>,
    pub(crate) window: u64,
    pub(crate) parent: Option<u64>,
    pub(crate) key: String,
    pub(crate) visible: bool,
    pub(crate) focused: bool,
    pub(crate) has_semantics: bool,
    pub(crate) box_model: BoxModelInspection,
    pub(crate) hints: ValidationHints,
}

/// A virtualized collection's rows and extents along its scrolling axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CollectionExtent {
    pub(crate) rows: usize,
    /// The whole content's extent.
    pub(crate) content: f64,
    /// The extent the collection was allocated as its viewport.
    pub(crate) allocated: f64,
    pub(crate) horizontal: bool,
}

/// What a validation refresh changed, so the runtime can request exactly one
/// repaint for an overlay that shows it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Refreshed {
    /// A validation pass ran, so observed geometry may have changed.
    pub(crate) ran: bool,
    /// The pass produced different markers than the previous one.
    pub(crate) markers_changed: bool,
}

/// One component's visible boxes for the box-model overlay.
pub(crate) struct OverlayBox {
    /// Border box intersected with the effective clip.
    pub(crate) border: [f32; 4],
    /// Content box intersected with the effective clip, where valid padding is
    /// reported and leaves a nonempty area.
    pub(crate) content: Option<[f32; 4]>,
}

/// Minimum logical extent on each axis before [`ValidationCode::SmallHitArea`]
/// advises that an interactive target is cramped.
const MIN_HIT_TARGET: f64 = 12.0;

type IssueKey = (ValidationCode, Vec<u64>, String);

#[derive(Default)]
pub(crate) struct Validator {
    nodes: BTreeMap<u64, NodeData>,
    attempts: BTreeMap<u64, ValidationIssue>,
    update_limit: Option<ValidationIssue>,
    report: ValidationReport,
    logged: BTreeSet<IssueKey>,
    /// Native windows whose viewport has area. Only their components' geometry
    /// is validated: a window without area presents nothing, and layout gives
    /// every box in it an empty extent.
    measured: BTreeSet<u64>,
    dirty: bool,
    /// Validation passes run, so tests can tell when a pass happened.
    #[cfg(test)]
    pub(crate) passes: usize,
    /// Every issue line written, including ones a later pass cleared.
    #[cfg(test)]
    pub(crate) logged_lines: usize,
}

impl Validator {
    pub(crate) fn relocate(&mut self, id: u64, window: u64, parent: Option<u64>) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.window = window;
            node.parent = parent;
            node.box_model.border_box = None;
            node.hints.clip = None;
            node.measured_height = None;
            node.measured_width = None;
            self.dirty = true;
        }
    }

    pub(crate) fn update(&mut self, id: u64, data: NodeData) {
        // Compare bitwise so a persistent NaN observation does not force a global
        // validation pass on every live tick. The numeric rule still rejects it.
        let unchanged = self.nodes.get(&id).is_some_and(|old| same_node(old, &data));
        if !unchanged {
            self.nodes.insert(id, data);
            self.dirty = true;
        }
    }

    pub(crate) fn unmeasured(&mut self, id: u64) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.box_model.border_box = None;
            node.hints.clip = None;
            node.measured_height = None;
            node.measured_width = None;
            self.dirty = true;
        }
    }
    /// Commits a node's arranged geometry and the height its parent last
    /// measured it at, with a collection's extents as that arrangement left
    /// them: an arrangement can change its viewport or estimated content
    /// without another update.
    pub(crate) fn geometry(
        &mut self,
        id: u64,
        bounds: [f32; 4],
        clip: [f32; 4],
        measured_height: Option<f64>,
        measured_width: Option<f64>,
        collection: Option<CollectionExtent>,
    ) {
        if let Some(node) = self.nodes.get_mut(&id) {
            if node.box_model.border_box == Some(bounds)
                && node.hints.clip == Some(clip)
                && same_height(node.measured_height, measured_height)
                && same_height(node.measured_width, measured_width)
                && same_collection(node.collection, collection)
            {
                return;
            }
            node.box_model.border_box = Some(bounds);
            node.hints.clip = Some(clip);
            node.measured_height = measured_height;
            node.measured_width = measured_width;
            node.collection = collection;
            self.dirty = true;
        }
    }
    /// Records a measurement that changed without the node being arranged or
    /// updated again: a parent measured it under new constraints and placed
    /// it where it was.
    pub(crate) fn measured(&mut self, id: u64, height: Option<f64>, width: Option<f64>) {
        if let Some(node) = self.nodes.get_mut(&id)
            && (!same_height(node.measured_height, height)
                || !same_height(node.measured_width, width))
        {
            node.measured_height = height;
            node.measured_width = width;
            self.dirty = true;
        }
    }
    /// Records the fixed slot height a parent's committed arrangement gave the
    /// component, or its absence.
    pub(crate) fn slot(&mut self, id: u64, slot: Option<(crate::Orientation, f64)>) {
        if let Some(node) = self.nodes.get_mut(&id)
            && !same_slot(node.slot, slot)
        {
            node.slot = slot;
            self.dirty = true;
        }
    }
    /// Replaces the windows whose geometry is validated, before a refresh.
    pub(crate) fn set_measured(&mut self, measured: BTreeSet<u64>) {
        if self.measured != measured {
            self.measured = measured;
            self.dirty = true;
        }
    }
    /// The nodes as validation sees them: without geometry where their window
    /// is not measured, so no geometry rule applies there.
    fn validated_nodes(&self) -> std::borrow::Cow<'_, BTreeMap<u64, NodeData>> {
        if self
            .nodes
            .values()
            .all(|node| self.measured.contains(&node.window))
        {
            return std::borrow::Cow::Borrowed(&self.nodes);
        }
        let mut nodes = self.nodes.clone();
        for node in nodes.values_mut() {
            if !self.measured.contains(&node.window) {
                node.box_model.border_box = None;
                node.hints.clip = None;
            }
        }
        std::borrow::Cow::Owned(nodes)
    }
    pub(crate) fn flags(&mut self, id: u64, visible: bool, focused: bool) {
        if let Some(node) = self.nodes.get_mut(&id)
            && (node.visible != visible || node.focused != focused)
        {
            node.visible = visible;
            node.focused = focused;
            self.dirty = true;
        }
    }

    pub(crate) fn remove(&mut self, id: u64) {
        self.nodes.remove(&id);
        self.attempts.remove(&id);
        self.dirty = true;
    }

    pub(crate) fn duplicate(&mut self, id: u64, key: &str) {
        self.attempts.insert(id, ValidationIssue { code: ValidationCode::DuplicateKey, components: vec![id],
            message: format!("Component key {key:?} is already mounted as #{id}; give the new component a distinct stable key.") });
        self.dirty = true;
    }

    /// `refreshed` lists the targets whose refresh moves after layout left
    /// new work scheduled at least twice in the failing flush.
    pub(crate) fn update_limit(
        &mut self,
        pending: Vec<(u64, String)>,
        refreshed: Vec<(u64, String, usize)>,
    ) {
        let mut message = format!(
            "Updates did not settle; pending components (not necessarily the cause): {pending:?}. Repair scheduling/focus feedback before retrying."
        );
        for (id, key, count) in &refreshed {
            message.push_str(&format!(
                " The pointer move the runtime repeats after each layout reached {key:?} (#{id}) and left new work scheduled {count} times in this flush: a pointer handler that invalidates layout, or writes state that leads to another layout, although nothing it derives from the event changed makes every layout produce the next move (see PointerEvent::is_refresh)."
            ));
        }
        let mut components: Vec<u64> = pending.iter().map(|(id, _)| *id).collect();
        for (id, _, _) in &refreshed {
            if !components.contains(id) {
                components.push(*id);
            }
        }
        self.update_limit = Some(ValidationIssue {
            code: ValidationCode::UpdateLimit,
            components,
            message,
        });
        self.dirty = true;
    }
    pub(crate) fn clear_update_limit(&mut self) {
        if self.update_limit.take().is_some() {
            self.dirty = true;
        }
    }

    pub(crate) fn mounted(&mut self) {
        // A successful corrected mount ends retained failed-admission markers.
        if !self.attempts.is_empty() {
            self.attempts.clear();
        }
        self.dirty = true;
    }

    pub(crate) fn report(&self, pending: bool) -> ValidationReport {
        let mut report = self.report.clone();
        report.enabled = true;
        report.pending = pending || self.dirty;
        report
    }

    pub(crate) fn refresh(&mut self) -> Refreshed {
        let ran = self.dirty;
        if !ran && self.report.logging_error.is_none() {
            return Refreshed::default();
        }
        let before = self.report.markers.clone();
        with_log(|log| self.refresh_to(log));
        Refreshed {
            ran,
            markers_changed: before != self.report.markers,
        }
    }

    /// Current markers paired with the window of the component they name, where
    /// that component is still known.
    pub(crate) fn markers(&self) -> impl Iterator<Item = (Option<u64>, &ValidationMarker)> {
        self.report.markers.iter().map(|marker| {
            (
                self.nodes.get(&marker.component).map(|node| node.window),
                marker,
            )
        })
    }

    /// Visible boxes of `window`'s measured components, in incarnation order.
    pub(crate) fn boxes(&self, window: u64) -> impl Iterator<Item = OverlayBox> + '_ {
        let measured = self.measured.contains(&window);
        self.nodes
            .values()
            .filter(move |node| measured && node.window == window)
            .filter_map(|node| {
                let border = visible_rect(node)?;
                let content = node
                    .box_model
                    .padding
                    .filter(|padding| padding.iter().all(|side| side.is_finite() && *side >= 0.0))
                    .and_then(|[top, right, bottom, left]| {
                        let outer = Rect::new(node.box_model.border_box?)?;
                        let inner = Rect {
                            x: outer.x + f64::from(left),
                            y: outer.y + f64::from(top),
                            w: outer.w - f64::from(left) - f64::from(right),
                            h: outer.h - f64::from(top) - f64::from(bottom),
                        };
                        (inner.w > 0.0 && inner.h > 0.0).then_some(inner)
                    })
                    .and_then(|inner| inner.intersect(border));
                Some(OverlayBox {
                    border: border.array(),
                    content: content.map(Rect::array),
                })
            })
    }

    fn refresh_to(&mut self, writer: &mut (impl Write + ?Sized)) {
        match self.refresh_to_result(writer) {
            Ok(()) => self.report.logging_error = None,
            Err(error) => self.report.logging_error = Some(error.to_string()),
        }
    }

    fn refresh_to_result(&mut self, writer: &mut (impl Write + ?Sized)) -> io::Result<()> {
        if !self.dirty && self.report.logging_error.is_none() {
            return Ok(());
        }
        if self.dirty {
            #[cfg(test)]
            {
                self.passes += 1;
            }
            let nodes = self.validated_nodes();
            let mut issues = check(&nodes);
            issues.extend(self.attempts.values().cloned());
            issues.extend(self.update_limit.iter().cloned());
            issues.sort_by_key(issue_key);
            issues.dedup();
            let mut markers: BTreeMap<u64, ValidationMarker> = BTreeMap::new();
            for issue in &issues {
                let is_error = issue.severity() == ValidationSeverity::Error;
                for &id in &issue.components {
                    let marker = markers.entry(id).or_insert_with(|| ValidationMarker {
                        component: id,
                        bounds: nodes.get(&id).and_then(visible_rect).map(Rect::array),
                        color: if is_error {
                            [1.0, 0.0, 0.0, 1.0]
                        } else {
                            [0.95, 0.65, 0.05, 1.0]
                        },
                        codes: Vec::new(),
                    });
                    if is_error {
                        marker.color = [1.0, 0.0, 0.0, 1.0];
                    }
                    if !marker.codes.contains(&issue.code) {
                        marker.codes.push(issue.code);
                    }
                }
            }
            drop(nodes);
            self.report = ValidationReport {
                enabled: true,
                pending: false,
                issues,
                markers: markers.into_values().collect(),
                logging_error: None,
            };
            let current: BTreeSet<_> = self.report.issues.iter().map(issue_key).collect();
            // An issue withheld only because its window is not measured right
            // now stays logged, so it is not written again once validated.
            let nodes = &self.nodes;
            let measured = &self.measured;
            self.logged.retain(|key| {
                current.contains(key)
                    || (geometric(key.0)
                        && !key.1.is_empty()
                        && key.1.iter().all(|id| {
                            nodes
                                .get(id)
                                .is_some_and(|node| !measured.contains(&node.window))
                        }))
            });
            self.dirty = false;
        }
        for issue in &self.report.issues {
            let key = issue_key(issue);
            if !self.logged.contains(&key) {
                let level = match issue.severity() {
                    ValidationSeverity::Error => "ERROR",
                    ValidationSeverity::Advisory => "ADVISORY",
                };
                writeln!(
                    writer,
                    "[pert-ui validation {level} {:?}] {}",
                    issue.code, issue.message
                )?;
                #[cfg(test)]
                {
                    self.logged_lines += 1;
                }
                self.logged.insert(key);
            }
        }
        Ok(())
    }
}

/// Runs `write` with the sink issue lines go to: standard error.
///
/// Direct writes, not `eprint!`, so a failing standard error is recorded in
/// [`ValidationReport::logging_error`] and retried instead of panicking.
#[cfg(not(test))]
fn with_log<R>(write: impl FnOnce(&mut dyn Write) -> R) -> R {
    write(&mut io::stderr().lock())
}

#[cfg(test)]
thread_local! {
    /// This crate's unit tests collect issue lines here instead: libtest
    /// captures only the `print!` family, so direct standard-error writes from
    /// tests that build invalid layouts on purpose would interleave with its
    /// output. Per thread, so each test sees only its own lines.
    static TEST_LOG: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs `write` with this thread's test log in place of standard error.
#[cfg(test)]
fn with_log<R>(write: impl FnOnce(&mut dyn Write) -> R) -> R {
    TEST_LOG.with_borrow_mut(|log| write(log))
}

/// Takes the issue lines this thread's validators wrote so far.
#[cfg(test)]
pub(crate) fn take_test_log() -> String {
    TEST_LOG.with_borrow_mut(|log| String::from_utf8_lossy_owned(std::mem::take(log)))
}

/// Whether `code` judges measured geometry, which is withheld in a window
/// that is not measured.
fn geometric(code: ValidationCode) -> bool {
    matches!(
        code,
        ValidationCode::InvalidBounds
            | ValidationCode::InvalidClip
            | ValidationCode::PaddingExceedsBounds
            | ValidationCode::EmptyHitArea
            | ValidationCode::UnexpectedOverlap
            | ValidationCode::EscapesParent
            | ValidationCode::CollapsedParent
            | ValidationCode::UnboundedCollection
            | ValidationCode::ExceedsFixedHeight
            | ValidationCode::ExceedsFixedWidth
            | ValidationCode::MissingSemanticRole
            | ValidationCode::SmallHitArea
    )
}

fn issue_key(issue: &ValidationIssue) -> IssueKey {
    (issue.code, issue.components.clone(), issue.message.clone())
}

fn same_collection(a: Option<CollectionExtent>, b: Option<CollectionExtent>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.rows == b.rows
                && a.horizontal == b.horizontal
                && a.content.to_bits() == b.content.to_bits()
                && a.allocated.to_bits() == b.allocated.to_bits()
        }
        _ => false,
    }
}

fn same_height(a: Option<f64>, b: Option<f64>) -> bool {
    a.map(f64::to_bits) == b.map(f64::to_bits)
}

fn same_slot(a: Option<(crate::Orientation, f64)>, b: Option<(crate::Orientation, f64)>) -> bool {
    match (a, b) {
        (Some((axis, a)), Some((other, b))) => axis == other && same_height(Some(a), Some(b)),
        (None, None) => true,
        _ => false,
    }
}
fn same_array(a: Option<[f32; 4]>, b: Option<[f32; 4]>) -> bool {
    a.map(|v| v.map(f32::to_bits)) == b.map(|v| v.map(f32::to_bits))
}

// Paint observations only contribute a validity diagnostic to this cache.
// A stable invalid observation can contain NaN, which compares unequal to itself.
fn same_paint(a: Option<&crate::PaintInspection>, b: Option<&crate::PaintInspection>) -> bool {
    a == b || matches!((a,b),(Some(left),Some(right)) if !left.valid() && !right.valid())
}

fn same_border(a: Option<&crate::BorderInspection>, b: Option<&crate::BorderInspection>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a.width.to_bits() == b.width.to_bits() && same_paint(Some(&a.paint), Some(&b.paint))
        }
        (None, None) => true,
        _ => false,
    }
}

fn same_node(a: &NodeData, b: &NodeData) -> bool {
    same_collection(a.collection, b.collection)
        && same_height(a.measured_height, b.measured_height)
        && same_height(a.measured_width, b.measured_width)
        && same_slot(a.slot, b.slot)
        && a.window == b.window
        && a.parent == b.parent
        && a.key == b.key
        && a.visible == b.visible
        && a.focused == b.focused
        && a.has_semantics == b.has_semantics
        && same_array(a.box_model.border_box, b.box_model.border_box)
        && same_array(a.box_model.margin, b.box_model.margin)
        && same_array(a.box_model.padding, b.box_model.padding)
        && same_array(a.box_model.foreground, b.box_model.foreground)
        && same_paint(
            a.box_model.background.as_ref(),
            b.box_model.background.as_ref(),
        )
        && same_border(a.box_model.border.as_ref(), b.box_model.border.as_ref())
        && a.box_model.opacity.map(f32::to_bits) == b.box_model.opacity.map(f32::to_bits)
        && same_array(a.hints.clip, b.hints.clip)
        && a.hints.overlap == b.hints.overlap
        && a.hints.interactive == b.hints.interactive
        && a.hints.shortcuts == b.hints.shortcuts
        && a.hints.fixed_height == b.hints.fixed_height
}

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Rect {
    fn new(value: [f32; 4]) -> Option<Self> {
        if !value.iter().all(|v| v.is_finite()) || value[2] < 0.0 || value[3] < 0.0 {
            return None;
        }
        Some(Self {
            x: value[0].into(),
            y: value[1].into(),
            w: value[2].into(),
            h: value[3].into(),
        })
    }
    fn intersect(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = (self.x + self.w).min(other.x + other.w) - x;
        let h = (self.y + self.h).min(other.y + other.h) - y;
        (w > 0.0 && h > 0.0).then_some(Self { x, y, w, h })
    }
    fn array(self) -> [f32; 4] {
        [self.x as f32, self.y as f32, self.w as f32, self.h as f32]
    }
}

/// How much two peers must share before it counts as an overlap, in logical
/// pixels.
///
/// Neighbours that tile a row or a column touch at a shared edge, and the two
/// sides of that edge are computed from different sums. When the coordinate has
/// no exact `f32` representation — a row at y = 208.8 under a fractional display
/// scale, say — one side can land a single step above the other, and the
/// rectangles then intersect by around 1.5e-5 logical pixels. That is not a
/// layout error, so the check ignores anything that cannot become a pixel: this
/// tolerance is roughly a thousand times the `f32` spacing at those coordinates
/// and at most an eighth of a physical pixel at the highest scale we support.
const OVERLAP_TOLERANCE: f64 = 1.0 / 32.0;

/// How far a child may leave its parent before it is reported, in logical pixels. The reasoning is the
/// one for [`OVERLAP_TOLERANCE`]: sums of fractional coordinates differ by
/// amounts that can never become a pixel.
const GEOMETRY_TOLERANCE: f64 = OVERLAP_TOLERANCE;

/// At most this many overlapping pairs under one parent are reported one
/// issue per pair; more are summarized in one issue for that parent.
const OVERLAP_PAIRS_LISTED: usize = 8;

/// How many pairs a summary names as examples.
const OVERLAP_PAIRS_SAMPLED: usize = 4;

const OVERLAP_ADVICE: &str = "correct their layout, or allow an intentional overlay: report OverlapPolicy::Allow in ComponentDetails::validation, or let the parent stack its children (Component::stacks_children).";

/// Appends `UnexpectedOverlap` issues for visible peers that disallow overlap
/// and share a window and a parent, and returns how many candidate pairs it
/// compared.
///
/// Peers are grouped by window and parent, and each group is swept along the
/// axis on which their starts spread more: sorted by start, a peer is compared
/// only with the peers that start before it ends on that axis. A disjoint row
/// or column therefore costs O(n log n) comparisons. A two-dimensional
/// arrangement, such as a disjoint grid, or many genuine overlaps can still
/// make the comparisons quadratic in the group's size.
///
/// Up to [`OVERLAP_PAIRS_LISTED`] overlapping pairs under one parent are
/// reported one issue per pair. More are reported as one issue for the
/// parent, whose `components` name every participant (so overlays mark each
/// one) and whose message gives the counts and the first
/// [`OVERLAP_PAIRS_SAMPLED`] pairs.
fn overlap_issues(nodes: &BTreeMap<u64, NodeData>, issues: &mut Vec<ValidationIssue>) -> usize {
    // Peers by (window, parent), each with its visible rectangle.
    type Groups = BTreeMap<(u64, Option<u64>), Vec<(u64, Rect)>>;
    let mut groups = Groups::new();
    for (&id, node) in nodes
        .iter()
        .filter(|(_, node)| node.hints.overlap == OverlapPolicy::Disallow)
    {
        if let Some(rect) = visible_rect(node) {
            groups
                .entry((node.window, node.parent))
                .or_default()
                .push((id, rect));
        }
    }
    let key = |id: u64| nodes.get(&id).map_or("", |node| node.key.as_str());
    let mut comparisons = 0;
    for ((_, parent), mut group) in groups {
        if group.len() < 2 {
            continue;
        }
        let spread = |start: fn(&Rect) -> f64| {
            let (low, high) = group.iter().fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(low, high), (_, rect)| (low.min(start(rect)), high.max(start(rect))),
            );
            high - low
        };
        let horizontal = spread(|rect| rect.x) >= spread(|rect| rect.y);
        let span = |rect: &Rect| {
            if horizontal {
                (rect.x, rect.x + rect.w)
            } else {
                (rect.y, rect.y + rect.h)
            }
        };
        group.sort_by(|(a, first), (b, second)| {
            span(first).0.total_cmp(&span(second).0).then(a.cmp(b))
        });
        let mut listed: Vec<(u64, u64)> = Vec::new();
        let mut pairs = 0_usize;
        let mut members = BTreeSet::new();
        for (index, &(a, first)) in group.iter().enumerate() {
            let end = span(&first).1;
            for &(b, second) in &group[index + 1..] {
                // Later peers start later still, so none shares more than the
                // tolerance with `first` along the sweep axis.
                if span(&second).0 >= end - OVERLAP_TOLERANCE {
                    break;
                }
                comparisons += 1;
                if first.intersect(second).is_some_and(|shared| {
                    shared.w > OVERLAP_TOLERANCE && shared.h > OVERLAP_TOLERANCE
                }) {
                    pairs += 1;
                    members.insert(a);
                    members.insert(b);
                    if listed.len() <= OVERLAP_PAIRS_LISTED {
                        listed.push((a.min(b), a.max(b)));
                    }
                }
            }
        }
        listed.sort_unstable();
        let pair = |&(a, b): &(u64, u64)| format!("{:?} (#{a}) and {:?} (#{b})", key(a), key(b));
        if pairs <= OVERLAP_PAIRS_LISTED {
            for (a, b) in listed {
                issues.push(ValidationIssue {
                    code: ValidationCode::UnexpectedOverlap,
                    components: vec![a, b],
                    message: format!("Components {} overlap; {OVERLAP_ADVICE}", pair(&(a, b))),
                });
            }
        } else {
            let under = parent.map_or_else(
                || "at the window's root".to_owned(),
                |parent| format!("under {:?} (#{parent})", key(parent)),
            );
            let sample: Vec<String> = listed
                .iter()
                .take(OVERLAP_PAIRS_SAMPLED)
                .map(pair)
                .collect();
            issues.push(ValidationIssue {
                code: ValidationCode::UnexpectedOverlap,
                message: format!(
                    "{pairs} pairs of components overlap {under}, among {} components; first pairs: {}; {OVERLAP_ADVICE}",
                    members.len(),
                    sample.join(", "),
                ),
                components: members.into_iter().collect(),
            });
        }
    }
    comparisons
}

/// A length for a message: at most two decimals, without trailing zeros.
fn pixels(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn visible_rect(node: &NodeData) -> Option<Rect> {
    if !node.visible {
        return None;
    }
    let rect = Rect::new(node.box_model.border_box?)?;
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    match node.hints.clip {
        Some(clip) => rect.intersect(Rect::new(clip)?),
        None => Some(rect),
    }
}

fn check(nodes: &BTreeMap<u64, NodeData>) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    for (&id, node) in nodes {
        let mut emit = |code, message: &str| {
            issues.push(ValidationIssue {
                code,
                components: vec![id],
                message: format!("Component {:?} (#{id}): {message}", node.key),
            })
        };
        if node
            .box_model
            .border_box
            .is_some_and(|rect| Rect::new(rect).is_none())
        {
            emit(
                ValidationCode::InvalidBounds,
                "bounds must be finite with nonnegative width/height.",
            );
        }
        if node
            .hints
            .clip
            .is_some_and(|rect| Rect::new(rect).is_none())
        {
            emit(
                ValidationCode::InvalidClip,
                "effective clip must be finite with nonnegative width/height.",
            );
        }
        if node
            .box_model
            .margin
            .is_some_and(|v| v.iter().any(|x| !x.is_finite()))
        {
            emit(
                ValidationCode::InvalidMargin,
                "margin must be finite; finite negative margins are allowed.",
            );
        }
        if let Some(padding) = node.box_model.padding {
            if padding.iter().any(|x| !x.is_finite() || *x < 0.0) {
                emit(
                    ValidationCode::InvalidPadding,
                    "padding must be finite and nonnegative.",
                );
            } else if let Some(rect) = node.box_model.border_box.and_then(Rect::new)
                && (f64::from(padding[0]) + f64::from(padding[2]) > rect.h
                    || f64::from(padding[1]) + f64::from(padding[3]) > rect.w)
            {
                emit(
                    ValidationCode::PaddingExceedsBounds,
                    "padding exceeds the measured box and leaves negative content space.",
                );
            }
        }
        if node
            .box_model
            .border
            .as_ref()
            .is_some_and(|border| !border.width.is_finite() || border.width < 0.0)
        {
            emit(
                ValidationCode::InvalidBorderWidth,
                "border width must be finite and nonnegative.",
            );
        }
        for (name, invalid) in [
            (
                "foreground",
                node.box_model
                    .foreground
                    .is_some_and(|v| v.iter().any(|x| !(0. ..=1.).contains(x))),
            ),
            (
                "background",
                node.box_model
                    .background
                    .as_ref()
                    .is_some_and(|p| !p.valid()),
            ),
            (
                "border",
                node.box_model
                    .border
                    .as_ref()
                    .is_some_and(|b| !b.paint.valid()),
            ),
        ] {
            if invalid {
                emit(
                    ValidationCode::InvalidColor,
                    &format!("{name} must describe a valid paint with finite unit RGBA channels."),
                );
            }
        }
        if node.visible
            && node.hints.interactive
            && node
                .box_model
                .border_box
                .and_then(Rect::new)
                .is_some_and(|rect| rect.w == 0.0 || rect.h == 0.0)
        {
            emit(
                ValidationCode::EmptyHitArea,
                "visible interactive component has zero measured width or height.",
            );
        }
        if node.visible && node.hints.interactive {
            let vis = visible_rect(node);
            if vis.is_some() {
                if !node.has_semantics {
                    emit(
                        ValidationCode::MissingSemanticRole,
                        "visible interactive component reports no Semantics role; report ComponentDetails::semantics so tooling and tests can identify it.",
                    );
                }
                if let Some(rect) = node.box_model.border_box.and_then(Rect::new)
                    && rect.w > 0.0
                    && rect.h > 0.0
                    && (rect.w < MIN_HIT_TARGET || rect.h < MIN_HIT_TARGET)
                {
                    // Keep the message constant (marker bounds carry the size)
                    // so dragging a resize does not log a new line per pixel.
                    emit(
                        ValidationCode::SmallHitArea,
                        "visible interactive component has a hit area smaller than 12 logical pixels on at least one axis.",
                    );
                }
            }
        }
        let bounds = node.box_model.border_box.and_then(Rect::new);
        if node.visible
            && bounds.is_some_and(|rect| rect.w == 0.0 || rect.h == 0.0)
            && nodes
                .values()
                .any(|child| child.parent == Some(id) && visible_rect(child).is_some())
        {
            emit(
                ValidationCode::CollapsedParent,
                "has zero measured width or height but visible children; its layout must reserve their space.",
            );
        }
        if node.hints.overlap == OverlapPolicy::Disallow
            && let Some(parent) = node.parent.and_then(|parent| nodes.get(&parent))
            && parent.window == node.window
            && parent.visible
            && let Some(outer) = parent.box_model.border_box.and_then(Rect::new)
            && outer.w > 0.0
            && outer.h > 0.0
            && let Some(inner) = visible_rect(node)
            && (inner.x < outer.x - GEOMETRY_TOLERANCE
                || inner.y < outer.y - GEOMETRY_TOLERANCE
                || inner.x + inner.w > outer.x + outer.w + GEOMETRY_TOLERANCE
                || inner.y + inner.h > outer.y + outer.h + GEOMETRY_TOLERANCE)
        {
            emit(
                ValidationCode::EscapesParent,
                &format!(
                    "visible bounds leave its parent {:?} without a clip; correct the parent's arrangement, clip its children, or allow an intentional overlay: report OverlapPolicy::Allow in the component's ComponentDetails::validation.",
                    parent.key
                ),
            );
        }
        if let Some(collection) = node.collection
            && collection.rows >= 100
            && collection.allocated > 0.0
            && collection.content <= collection.allocated + GEOMETRY_TOLERANCE
        {
            // Both in window coordinates, so a scaling ancestor cancels out.
            let along = |rect: Rect| {
                if collection.horizontal {
                    rect.w
                } else {
                    rect.h
                }
            };
            let shown = visible_rect(node).map_or(0.0, along);
            let whole = node
                .box_model
                .border_box
                .and_then(Rect::new)
                .map_or(0.0, along);
            if node.visible && whole > 0.0 && shown < whole / 2.0 {
                let owner = node
                    .parent
                    .and_then(|parent| nodes.get(&parent))
                    .map_or(String::new(), |parent| format!(" in {:?}", parent.key));
                emit(
                    ValidationCode::UnboundedCollection,
                    &format!(
                        "this collection{owner} was given its whole content extent ({:.0} px), so it mounts all {} rows and cannot scroll itself, while only {:.0}% of it is visible; give it a bounded extent (a SplitPane pane, Tab::fixed, RegionLayout::fixed, View::fixed or a grown child of a bounded Column, or of a bounded Row for a horizontal collection) instead of a scrolling ancestor; see VirtualList's bounded extent.",
                        collection.allocated,
                        collection.rows,
                        100.0 * shown / whole
                    ),
                );
            }
        }
        for binding in &node.hints.shortcuts {
            if binding.action.trim().is_empty() {
                emit(
                    ValidationCode::InvalidShortcut,
                    "shortcut action description must not be empty.",
                );
            }
        }
        if node.visible
            && let Some(parent_id) = node.parent
            && let Some(parent) = nodes.get(&parent_id)
            && parent.hints.fixed_height
            && parent.window == node.window
            && parent.visible
            && let Some(outer) = parent.box_model.border_box.and_then(Rect::new)
            && outer.w > 0.0
            && outer.h > 0.0
            && let Some(inner) = node.box_model.border_box.and_then(Rect::new)
        {
            // The parent compresses or cuts its children to its height, so
            // the child's own measurement tells what it needed.
            let height = node
                .measured_height
                .filter(|height| height.is_finite())
                .map_or(inner.h, |measured| inner.h.max(measured));
            if inner.y + height > outer.y + outer.h + GEOMETRY_TOLERANCE
                || inner.y < outer.y - GEOMETRY_TOLERANCE
            {
                issues.push(ValidationIssue {
                    code: ValidationCode::ExceedsFixedHeight,
                    components: vec![id, parent_id],
                    message: format!(
                        "Component {:?} (#{id}): measured {} px tall in {:?} (#{parent_id}), which gives its children a fixed {} px height, so it is compressed or cut off; give the parent more height, such as a taller Table row, or use smaller content",
                        node.key,
                        pixels(height),
                        parent.key,
                        pixels(outer.h),
                    ),
                });
            }
        }
        // A parent declared a fixed slot for this component, as a fixed-extent
        // list does for its rows, and measured it across the slot. Geometry
        // checks need committed geometry in a measured window, which
        // `validated_nodes` withholds otherwise.
        if node.visible
            && node.box_model.border_box.is_some()
            && let Some((axis, slot)) = node.slot.filter(|(_, slot)| slot.is_finite())
        {
            let (measured, code, extent, advice) = match axis {
                crate::Orientation::Vertical => (
                    node.measured_height,
                    ValidationCode::ExceedsFixedHeight,
                    "tall",
                    "give the rows more height, such as a larger list row extent",
                ),
                crate::Orientation::Horizontal => (
                    node.measured_width,
                    ValidationCode::ExceedsFixedWidth,
                    "wide",
                    "give the items more width, such as a larger list item extent",
                ),
            };
            if let Some(measured) = measured.filter(|measured| measured.is_finite())
                && measured > slot + GEOMETRY_TOLERANCE
            {
                let parent_id = node.parent;
                let parent = parent_id
                    .and_then(|parent| nodes.get(&parent).map(|node| (parent, node)))
                    .map_or_else(
                        || "its parent".to_owned(),
                        |(parent, node)| format!("{:?} (#{parent})", node.key),
                    );
                issues.push(ValidationIssue {
                    code,
                    components: std::iter::once(id).chain(parent_id).collect(),
                    message: format!(
                        "Component {:?} (#{id}): measured {} px {extent} in a fixed {} px slot of {parent}, so it is cut off; {advice}, or use smaller content",
                        node.key,
                        pixels(measured),
                        pixels(slot),
                    ),
                });
            }
        }
    }
    overlap_issues(nodes, &mut issues);
    type Chord = (u64, KeyCode, bool, bool, bool, bool);
    let mut chords: BTreeMap<Chord, Vec<(u64, &str, &str)>> = BTreeMap::new();
    for (&id, node) in nodes.iter().filter(|(_, node)| node.visible) {
        for binding in node.hints.shortcuts.iter().filter(|binding| {
            binding.enabled && (binding.scope == ShortcutScope::Window || node.focused)
        }) {
            let Modifiers {
                shift,
                control,
                alt,
                super_key,
            } = binding.modifiers;
            let chord = (node.window, binding.key, shift, control, alt, super_key);
            let previous = chords.entry(chord).or_default();
            for &(other, key, action) in previous.iter() {
                let components = if other == id {
                    vec![id]
                } else {
                    vec![other, id]
                };
                issues.push(ValidationIssue { code: ValidationCode::ShortcutConflict, components,
                    message: format!("Shortcut {:?} {:?} is active for both {action:?} on {key:?} (#{other}) and {:?} on {:?} (#{id}); change the binding or its active scope.", binding.key, binding.modifiers, binding.action, node.key) });
            }
            previous.push((id, &node.key, &binding.action));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node() -> NodeData {
        NodeData {
            collection: None,
            measured_height: None,
            measured_width: None,
            slot: None,
            window: 1,
            parent: None,
            key: "control".into(),
            visible: true,
            focused: false,
            has_semantics: true,
            box_model: BoxModelInspection::default(),
            hints: ValidationHints::default(),
        }
    }

    #[test]
    fn unchanged_invalid_data_reuses_validation_and_errors_log_once_until_fixed() {
        let mut validator = Validator::default();
        let mut data = node();
        data.box_model.padding = Some([f32::NAN; 4]);
        let mut log = Vec::new();
        validator.update(1, data.clone());
        validator.refresh_to(&mut log);
        let first_len = log.len();
        assert!(first_len > 0);
        validator.update(1, data.clone());
        validator.refresh_to(&mut log);
        assert_eq!(validator.passes, 1);
        assert_eq!(log.len(), first_len);
        validator.flags(1, true, true);
        validator.refresh_to(&mut log);
        assert_eq!(log.len(), first_len);
        validator.update(1, node());
        validator.refresh_to(&mut log);
        assert!(validator.report(false).markers.is_empty());
        validator.update(1, data);
        validator.refresh_to(&mut log);
        assert_eq!(log.len(), first_len * 2);
    }

    #[test]
    fn refresh_writes_issue_lines_to_the_test_log() {
        let _ = take_test_log();
        let mut validator = Validator::default();
        validator.duplicate(1, "control");
        assert!(validator.refresh().ran);
        let log = take_test_log();
        assert!(
            log.starts_with("[pert-ui validation ERROR DuplicateKey]"),
            "{log}"
        );
        assert_eq!(validator.report(false).logging_error, None);
        // A logged issue is not written again.
        validator.duplicate(1, "control");
        validator.refresh();
        assert_eq!(take_test_log(), "");
    }

    #[test]
    fn failed_logging_remains_observable_and_retries() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("log unavailable"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut validator = Validator::default();
        validator.duplicate(1, "control");
        validator.refresh_to(&mut Broken);
        let report = validator.report(false);
        assert_eq!(report.logging_error.as_deref(), Some("log unavailable"));
        assert!(!report.pending);
        assert_eq!(validator.passes, 1);
        assert_eq!(report.markers.len(), 1);
        let mut log = Vec::new();
        validator.refresh_to(&mut log);
        assert!(!log.is_empty());
        assert!(validator.report(false).logging_error.is_none());
        assert!(!validator.report(false).pending);
        assert_eq!(validator.passes, 1);
    }

    struct UnavailableLog;
    impl Write for UnavailableLog {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("log unavailable"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_log_retry_reuses_the_finished_report_without_a_validation_pass() {
        let _ = take_test_log();
        let mut validator = Validator::default();
        validator.duplicate(1, "control");
        validator.refresh_to(&mut UnavailableLog);
        let before = validator.report(false);
        assert!(!before.pending);
        assert_eq!(validator.passes, 1);
        let refreshed = validator.refresh();
        assert!(!refreshed.ran);
        assert!(!refreshed.markers_changed);
        assert_eq!(validator.passes, 1);
        assert_eq!(validator.report(false).markers, before.markers);
        assert_eq!(validator.report(false).issues, before.issues);
        assert!(validator.report(false).logging_error.is_none());
        assert!(take_test_log().contains("DuplicateKey"));
        assert!(!validator.refresh().ran);
        assert!(take_test_log().is_empty());
    }

    #[test]
    fn partial_log_recovery_retries_only_the_unwritten_issue_without_rechecking() {
        struct OneLine(Vec<u8>);
        impl Write for OneLine {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.0.contains(&b'\n') {
                    return Err(io::Error::other("second line unavailable"));
                }
                self.0.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut validator = Validator::default();
        validator.duplicate(1, "first");
        validator.duplicate(2, "second");
        let mut partial = OneLine(Vec::new());
        validator.refresh_to(&mut partial);
        assert_eq!(validator.passes, 1);
        assert_eq!(validator.logged_lines, 1);
        assert!(!validator.report(false).pending);
        assert!(validator.report(false).logging_error.is_some());
        let mut retry = Vec::new();
        validator.refresh_to(&mut retry);
        let text = String::from_utf8(retry).unwrap();
        assert!(text.contains("second"));
        assert!(!text.contains("first"));
        assert_eq!(validator.passes, 1);
        assert_eq!(validator.logged_lines, 2);
        assert!(validator.report(false).logging_error.is_none());
    }

    #[test]
    fn a_corrected_issue_is_removed_instead_of_retrying_its_old_log() {
        let mut validator = Validator::default();
        validator.duplicate(1, "control");
        validator.refresh_to(&mut UnavailableLog);
        validator.remove(1);
        let mut log = Vec::new();
        validator.refresh_to(&mut log);
        assert!(log.is_empty());
        assert_eq!(validator.passes, 2);
        let report = validator.report(false);
        assert!(report.issues.is_empty());
        assert!(report.markers.is_empty());
        assert!(!report.pending);
        assert!(report.logging_error.is_none());
        validator.duplicate(1, "control");
        validator.refresh_to(&mut log);
        assert_eq!(validator.passes, 3);
        assert!(!log.is_empty());
    }

    #[test]
    fn geometry_is_validated_only_in_a_measured_window() {
        let mut empty = node();
        empty.hints.interactive = true;
        empty.box_model.border_box = Some([0.0, 0.0, 0.0, 20.0]);
        empty.box_model.padding = Some([f32::NAN; 4]);
        let codes = |validator: &Validator| -> Vec<_> {
            validator
                .report(false)
                .issues
                .iter()
                .map(|issue| issue.code)
                .collect()
        };
        let mut validator = Validator::default();
        validator.update(1, empty);
        validator.refresh_to(&mut Vec::new());
        // Padding values are checked anywhere; the empty box is not.
        assert_eq!(codes(&validator), [ValidationCode::InvalidPadding]);
        assert_eq!(validator.boxes(1).count(), 0);
        validator.set_measured(BTreeSet::from([1]));
        validator.refresh_to(&mut Vec::new());
        assert_eq!(
            codes(&validator),
            [ValidationCode::InvalidPadding, ValidationCode::EmptyHitArea]
        );
        validator.set_measured(BTreeSet::new());
        validator.refresh_to(&mut Vec::new());
        assert_eq!(codes(&validator), [ValidationCode::InvalidPadding]);
    }

    #[test]
    fn an_issue_withheld_while_its_window_is_unmeasured_is_not_logged_again() {
        let mut empty = node();
        empty.hints.interactive = true;
        empty.box_model.border_box = Some([0.0, 0.0, 0.0, 20.0]);
        let mut validator = Validator::default();
        validator.update(1, empty);
        validator.set_measured(BTreeSet::from([1]));
        let mut log = Vec::new();
        validator.refresh_to(&mut log);
        assert_eq!(validator.logged_lines, 1);
        validator.set_measured(BTreeSet::new());
        validator.refresh_to(&mut log);
        assert!(validator.report(false).issues.is_empty());
        validator.set_measured(BTreeSet::from([1]));
        validator.refresh_to(&mut log);
        assert_eq!(validator.report(false).issues.len(), 1);
        assert_eq!(
            validator.logged_lines, 1,
            "the unchanged issue is not logged twice"
        );
        // Once validation confirms it fixed, it is logged again if it returns.
        validator.update(1, node());
        validator.refresh_to(&mut log);
        let mut empty = node();
        empty.hints.interactive = true;
        empty.box_model.border_box = Some([0.0, 0.0, 0.0, 20.0]);
        validator.update(1, empty);
        validator.refresh_to(&mut log);
        assert_eq!(validator.logged_lines, 2);
    }

    fn peer(parent: Option<u64>, window: u64, bounds: [f32; 4]) -> NodeData {
        let mut data = node();
        data.parent = parent;
        data.window = window;
        data.box_model.border_box = Some(bounds);
        data
    }

    /// `count` peers under `parent`, each 20 px wide and 10 px further along
    /// than the previous one, so each overlaps only its neighbours: `count - 1`
    /// pairs. Ids start at `first`.
    fn chain(nodes: &mut BTreeMap<u64, NodeData>, first: u64, count: u64, parent: u64) {
        for index in 0..count {
            nodes.insert(
                first + index,
                peer(Some(parent), 1, [index as f32 * 10.0, 0.0, 20.0, 20.0]),
            );
        }
    }

    #[test]
    fn disjoint_rows_and_columns_are_swept_without_pairwise_comparison() {
        for horizontal in [true, false] {
            let mut nodes = BTreeMap::new();
            for index in 0..200_u64 {
                let along = index as f32 * 30.0;
                let bounds = if horizontal {
                    [along, 0.0, 30.0, 24.0]
                } else {
                    [0.0, along, 120.0, 30.0]
                };
                nodes.insert(index + 1, peer(Some(1000), 1, bounds));
            }
            let mut issues = Vec::new();
            let comparisons = overlap_issues(&nodes, &mut issues);
            assert!(issues.is_empty(), "{issues:?}");
            // Pairwise checking would make 19,900 comparisons.
            assert!(
                comparisons < 200,
                "horizontal {horizontal}: {comparisons} comparisons"
            );
        }
    }

    #[test]
    fn up_to_eight_overlapping_pairs_are_listed_and_more_are_summarized() {
        let mut nodes = BTreeMap::new();
        chain(&mut nodes, 1, 9, 100);
        let mut issues = Vec::new();
        overlap_issues(&nodes, &mut issues);
        assert_eq!(issues.len(), 8, "{issues:?}");
        assert!(issues.iter().all(|issue| issue.components.len() == 2));
        assert_eq!(issues[0].components, [1, 2]);

        let mut nodes = BTreeMap::new();
        nodes.insert(100, peer(None, 1, [0.0, 0.0, 400.0, 100.0]));
        if let Some(parent) = nodes.get_mut(&100) {
            parent.key = "toolbar".into();
        }
        chain(&mut nodes, 1, 10, 100);
        let mut issues = Vec::new();
        overlap_issues(&nodes, &mut issues);
        assert_eq!(issues.len(), 1, "{issues:?}");
        let summary = &issues[0];
        assert_eq!(summary.code, ValidationCode::UnexpectedOverlap);
        assert_eq!(summary.components, (1..=10).collect::<Vec<u64>>());
        assert!(
            summary
                .message
                .starts_with("9 pairs of components overlap under \"toolbar\" (#100), among 10 components; first pairs: \"control\" (#1) and \"control\" (#2), "),
            "{}",
            summary.message
        );
        assert_eq!(
            summary.message.matches(" and ").count(),
            OVERLAP_PAIRS_SAMPLED
        );
    }

    #[test]
    fn overlaps_are_summarized_per_parent_and_never_across_windows() {
        let mut nodes = BTreeMap::new();
        chain(&mut nodes, 1, 10, 100);
        chain(&mut nodes, 21, 10, 200);
        // The same geometry in another window overlaps nothing of the first.
        nodes.insert(41, peer(Some(100), 2, [5.0, 0.0, 20.0, 20.0]));
        let mut issues = Vec::new();
        overlap_issues(&nodes, &mut issues);
        let members: Vec<Vec<u64>> = issues
            .iter()
            .map(|issue| issue.components.clone())
            .collect();
        assert_eq!(
            members,
            [(1..=10).collect::<Vec<u64>>(), (21..=30).collect()],
            "one summary per parent, in a deterministic order"
        );
    }

    #[test]
    fn a_summary_marks_every_participant_logs_once_and_returns_after_a_fix() {
        let mut validator = Validator::default();
        validator.set_measured(BTreeSet::from([1]));
        let mut nodes = BTreeMap::new();
        chain(&mut nodes, 1, 10, 100);
        for (&id, data) in &nodes {
            validator.update(id, data.clone());
        }
        let mut log = Vec::new();
        validator.refresh_to(&mut log);
        let report = validator.report(false);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.markers.len(), 10, "every participant is marked");
        assert_eq!(validator.logged_lines, 1);
        validator.refresh_to(&mut log);
        assert_eq!(
            validator.logged_lines, 1,
            "an unchanged summary is not written again"
        );

        // Moving the peers apart clears it; overlapping again reports again.
        for (&id, data) in &nodes {
            let mut apart = data.clone();
            apart.box_model.border_box = Some([id as f32 * 30.0, 0.0, 20.0, 20.0]);
            validator.update(id, apart);
        }
        validator.refresh_to(&mut log);
        assert!(validator.report(false).issues.is_empty());
        for (&id, data) in &nodes {
            validator.update(id, data.clone());
        }
        validator.refresh_to(&mut log);
        assert_eq!(validator.report(false).issues.len(), 1);
        assert_eq!(validator.logged_lines, 2);
    }

    #[test]
    fn a_slot_is_checked_only_with_committed_geometry_in_a_measured_window() {
        let mut row = peer(Some(100), 1, [0.0, 0.0, 200.0, 24.0]);
        row.slot = Some((crate::Orientation::Vertical, 24.0));
        row.measured_height = Some(32.0);
        let mut validator = Validator::default();
        validator.set_measured(BTreeSet::from([1]));
        validator.update(1, row.clone());
        validator.refresh_to(&mut Vec::new());
        assert_eq!(
            validator
                .report(false)
                .issues
                .iter()
                .map(|issue| issue.code)
                .collect::<Vec<_>>(),
            [ValidationCode::ExceedsFixedHeight]
        );
        // Its window loses its measurement: geometry is withheld, and so is
        // the slot report, which returns with the measurement.
        validator.set_measured(BTreeSet::new());
        validator.refresh_to(&mut Vec::new());
        assert!(validator.report(false).issues.is_empty());
        validator.set_measured(BTreeSet::from([1]));
        validator.refresh_to(&mut Vec::new());
        assert_eq!(validator.report(false).issues.len(), 1);
        // Without committed geometry there is nothing to report.
        row.box_model.border_box = None;
        validator.update(1, row);
        validator.refresh_to(&mut Vec::new());
        assert!(validator.report(false).issues.is_empty());
    }

    #[test]
    fn peers_that_only_touch_are_not_overlapping() {
        // Two rows of a grid at a fractional coordinate: the first row's end and
        // the second row's start are the same edge, but f32 rounds them apart.
        let stacked = |y: f32| {
            let mut data = node();
            data.box_model.border_box = Some([24.0, y, 128.0, 48.0]);
            data
        };
        let mut validator = Validator::default();
        validator.set_measured(BTreeSet::from([1]));
        validator.update(1, stacked(208.8));
        validator.update(2, stacked(256.8));
        validator.refresh_to(&mut Vec::new());
        assert!(
            validator.report(false).issues.is_empty(),
            "{:?}",
            validator.report(false).issues,
        );

        // A shared edge that a pixel could show is still an overlap.
        let mut validator = Validator::default();
        validator.set_measured(BTreeSet::from([1]));
        validator.update(1, stacked(208.8));
        validator.update(2, stacked(256.8 - 0.5));
        validator.refresh_to(&mut Vec::new());
        assert_eq!(
            validator
                .report(false)
                .issues
                .iter()
                .map(|issue| issue.code)
                .collect::<Vec<_>>(),
            [ValidationCode::UnexpectedOverlap],
        );
    }

    #[test]
    fn malformed_geometry_and_colors_do_not_cascade_into_overlap() {
        let mut invalid = node();
        invalid.box_model.border_box = Some([0.0, 0.0, f32::NAN, 1.0]);
        invalid.box_model.margin = Some([f32::INFINITY; 4]);
        invalid.box_model.background = Some(crate::PaintInspection::Solid { color: [2.0; 4] });
        invalid.hints.clip = Some([0.0, 0.0, -1.0, 1.0]);
        let codes: BTreeSet<_> = check(&BTreeMap::from([(1, invalid)]))
            .iter()
            .map(|i| i.code)
            .collect();
        assert_eq!(
            codes,
            BTreeSet::from([
                ValidationCode::InvalidBounds,
                ValidationCode::InvalidMargin,
                ValidationCode::InvalidColor,
                ValidationCode::InvalidClip,
            ])
        );
        let mut bordered = node();
        bordered.box_model.border = Some(crate::BorderInspection {
            width: -1.0,
            paint: crate::PaintInspection::Solid {
                color: [f32::NAN, 0., 0., 1.],
            },
        });
        let codes: BTreeSet<_> = check(&BTreeMap::from([(1, bordered)]))
            .iter()
            .map(|i| i.code)
            .collect();
        assert_eq!(
            codes,
            BTreeSet::from([
                ValidationCode::InvalidColor,
                ValidationCode::InvalidBorderWidth,
            ])
        );
        let mut padded = node();
        padded.box_model.border_box = Some([0.0, 0.0, 10.0, 10.0]);
        padded.box_model.padding = Some([6.0; 4]);
        assert_eq!(
            check(&BTreeMap::from([(1, padded)]))[0].code,
            ValidationCode::PaddingExceedsBounds
        );
    }

    #[test]
    fn advisory_checks_report_amber_markers_and_separate_from_errors() {
        let mut validator = Validator::default();
        let mut unnamed = node();
        unnamed.hints.interactive = true;
        unnamed.has_semantics = false;
        unnamed.box_model.border_box = Some([0.0, 0.0, 8.0, 20.0]);
        validator.update(1, unnamed);
        validator.set_measured(BTreeSet::from([1]));
        let mut log = Vec::new();
        validator.refresh_to(&mut log);
        let report = validator.report(false);
        assert!(!report.has_errors());
        assert_eq!(report.errors().count(), 0);
        let advisories: BTreeSet<_> = report.advisories().map(|i| i.code).collect();
        assert_eq!(
            advisories,
            BTreeSet::from([
                ValidationCode::MissingSemanticRole,
                ValidationCode::SmallHitArea,
            ])
        );
        assert_eq!(report.markers.len(), 1);
        assert_eq!(report.markers[0].color, [0.95, 0.65, 0.05, 1.0]);
        let log_text = String::from_utf8(log).unwrap();
        assert!(log_text.contains("[pert-ui validation ADVISORY MissingSemanticRole]"));
        assert!(log_text.contains("[pert-ui validation ADVISORY SmallHitArea]"));
        assert!(!log_text.contains("[pert-ui validation ERROR"));

        // Resizing a small interactive node between two narrow sizes must not
        // spam another SmallHitArea log line.
        let mut resized = node();
        resized.hints.interactive = true;
        resized.has_semantics = false;
        resized.box_model.border_box = Some([0.0, 0.0, 6.0, 20.0]);
        validator.update(1, resized);
        let mut log2 = Vec::new();
        validator.refresh_to(&mut log2);
        assert!(log2.is_empty(), "resizing a small hit area must not re-log");

        // Adding an Error upgrades the shared marker to red.
        let mut mixed = node();
        mixed.hints.interactive = true;
        mixed.has_semantics = false;
        mixed.box_model.border_box = Some([0.0, 0.0, 8.0, 20.0]);
        mixed.box_model.padding = Some([f32::NAN; 4]);
        validator.update(1, mixed);
        validator.refresh_to(&mut Vec::new());
        let report = validator.report(false);
        assert!(report.has_errors());
        assert_eq!(report.markers[0].color, [1.0, 0.0, 0.0, 1.0]);
    }
}
