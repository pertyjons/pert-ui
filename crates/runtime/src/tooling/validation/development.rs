use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

use super::*;

mod checks;
mod log;
mod node;
mod overlap;
mod subject;

use checks::check;
#[cfg(test)]
pub(crate) use log::take_test_log;
use log::with_log;
pub(crate) use node::NodeData;
use node::{Same, set};
use subject::{Rect, Subject};

/// The marker colors of the two severities: red and amber.
const ERROR: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const ADVISORY: [f32; 4] = [0.95, 0.65, 0.05, 1.0];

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
        self.change(id, |node| {
            set(&mut node.window, window) | set(&mut node.parent, parent) | node.forget_geometry()
        });
    }
    /// Lets `edit` change a known node and say whether it did.
    fn change(&mut self, id: u64, edit: impl FnOnce(&mut NodeData) -> bool) {
        if let Some(node) = self.nodes.get_mut(&id) {
            self.dirty |= edit(node);
        }
    }

    pub(crate) fn update(&mut self, id: u64, data: NodeData) {
        if !self.nodes.get(&id).is_some_and(|old| old.same(&data)) {
            self.nodes.insert(id, data);
            self.dirty = true;
        }
    }

    pub(crate) fn unmeasured(&mut self, id: u64) {
        self.change(id, NodeData::forget_geometry);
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
        measured: Option<[f64; 2]>,
        collection: Option<CollectionExtent>,
    ) {
        self.change(id, |node| {
            set(&mut node.box_model.border_box, Some(bounds))
                | set(&mut node.hints.clip, Some(clip))
                | set(&mut node.measured, measured)
                | set(&mut node.collection, collection)
        });
    }
    /// Records a measurement that changed without the node being arranged or
    /// updated again: a parent measured it under new constraints and placed
    /// it where it was.
    pub(crate) fn measured(&mut self, id: u64, measured: Option<[f64; 2]>) {
        self.change(id, |node| set(&mut node.measured, measured));
    }
    /// Records the fixed slot height a parent's committed arrangement gave the
    /// component, or its absence.
    pub(crate) fn slot(&mut self, id: u64, slot: Option<(crate::Orientation, f64)>) {
        self.change(id, |node| set(&mut node.slot, slot));
    }
    /// Replaces the windows whose geometry is validated, before a refresh.
    pub(crate) fn set_measured(&mut self, measured: BTreeSet<u64>) {
        if self.measured != measured {
            self.measured = measured;
            self.dirty = true;
        }
    }
    pub(crate) fn flags(&mut self, id: u64, visible: bool, focused: bool) {
        self.change(id, |node| {
            set(&mut node.visible, visible) | set(&mut node.focused, focused)
        });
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
        self.attempts.clear();
        self.dirty = true;
    }

    pub(crate) fn report(&self, pending: bool) -> ValidationReport {
        let mut report = self.report.clone();
        report.enabled = true;
        report.pending = pending || self.dirty;
        report
    }

    pub(crate) fn refresh(&mut self) -> Refreshed {
        if !self.dirty && self.report.logging_error.is_none() {
            return Refreshed::default();
        }
        with_log(|log| self.refresh_to(log))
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
        let nodes = self.nodes.iter();
        nodes
            .filter(move |(_, node)| measured && node.window == window)
            .filter_map(|(&id, node)| {
                let subject = Subject::new(id, node, true);
                Some(OverlayBox {
                    border: subject.shown?.array(),
                    content: subject.shown_content().map(Rect::array),
                })
            })
    }

    /// Validates what changed, then writes the issues that are not written yet.
    fn refresh_to(&mut self, writer: &mut (impl Write + ?Sized)) -> Refreshed {
        let ran = std::mem::take(&mut self.dirty);
        let mut markers_changed = false;
        if ran {
            #[cfg(test)]
            {
                self.passes += 1;
            }
            let report = self.validate();
            markers_changed = report.markers != self.report.markers;
            self.report = report;
            self.forget_fixed();
        }
        let logged = self.log_new(writer);
        self.report.logging_error = logged.err().map(|error| error.to_string());
        Refreshed {
            ran,
            markers_changed,
        }
    }

    fn validate(&self) -> ValidationReport {
        let subjects = self.subjects();
        let mut issues = check(&subjects);
        issues.extend(self.attempts.values().cloned());
        issues.extend(self.update_limit.iter().cloned());
        issues.sort_by_cached_key(issue_key);
        issues.dedup();
        let mut markers: BTreeMap<u64, ValidationMarker> = BTreeMap::new();
        for issue in &issues {
            for &id in &issue.components {
                let marker = markers.entry(id).or_insert_with(|| ValidationMarker {
                    component: id,
                    bounds: (subjects.0.get(&id))
                        .and_then(|subject| subject.shown)
                        .map(Rect::array),
                    color: ADVISORY,
                    codes: Vec::new(),
                });
                if issue.severity() == ValidationSeverity::Error {
                    marker.color = ERROR;
                }
                if !marker.codes.contains(&issue.code) {
                    marker.codes.push(issue.code);
                }
            }
        }
        ValidationReport {
            enabled: true,
            pending: false,
            issues,
            markers: markers.into_values().collect(),
            logging_error: None,
        }
    }

    /// Lets an issue be written again when it returns, once it is gone. One
    /// withheld only because its window is not measured right now is not gone.
    fn forget_fixed(&mut self) {
        let current: BTreeSet<_> = self.report.issues.iter().map(issue_key).collect();
        let withheld = |id: &u64| {
            let node = self.nodes.get(id);
            node.is_some_and(|node| !self.measured.contains(&node.window))
        };
        self.logged.retain(|key| {
            let (code, components, _) = key;
            current.contains(key)
                || (geometric(*code) && !components.is_empty() && components.iter().all(withheld))
        });
    }

    fn log_new(&mut self, writer: &mut (impl Write + ?Sized)) -> io::Result<()> {
        for issue in &self.report.issues {
            let key = issue_key(issue);
            if self.logged.contains(&key) {
                continue;
            }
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
        Ok(())
    }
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

#[cfg(test)]
mod tests;
