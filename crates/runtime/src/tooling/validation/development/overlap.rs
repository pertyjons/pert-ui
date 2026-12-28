//! Peers that overlap although neither allows it.

use super::subject::{OVERLAP_TOLERANCE, Rect, Subjects};
use crate::{OverlapPolicy, ValidationCode, ValidationIssue};
use std::collections::{BTreeMap, BTreeSet};

/// At most this many overlapping pairs under one parent are reported one
/// issue per pair; more are summarized in one issue for that parent.
const OVERLAP_PAIRS_LISTED: usize = 8;

/// How many pairs a summary names as examples.
pub(super) const OVERLAP_PAIRS_SAMPLED: usize = 4;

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
pub(super) fn overlap_issues(subjects: &Subjects<'_>, issues: &mut Vec<ValidationIssue>) -> usize {
    // Peers by (window, parent), each with its visible rectangle.
    type Groups = BTreeMap<(u64, Option<u64>), Vec<(u64, Rect)>>;
    let mut groups = Groups::new();
    for subject in subjects.0.values() {
        if subject.node.hints.overlap == OverlapPolicy::Disallow
            && let Some(rect) = subject.shown
        {
            let peers = (subject.node.window, subject.node.parent);
            groups.entry(peers).or_default().push((subject.id, rect));
        }
    }
    let named = |id: u64| match subjects.0.get(&id) {
        Some(subject) => subject.to_string(),
        None => format!("\"\" (#{id})"),
    };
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
                (rect.x, rect.right())
            } else {
                (rect.y, rect.bottom())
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
        let pair = |&(a, b): &(u64, u64)| format!("{} and {}", named(a), named(b));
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
                |parent| format!("under {}", named(parent)),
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
