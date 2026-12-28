use super::{
    overlap::{OVERLAP_PAIRS_SAMPLED, overlap_issues},
    subject::Subjects,
    *,
};
use crate::BoxModelInspection;

/// The nodes in measured windows.
fn subjects(nodes: &BTreeMap<u64, NodeData>) -> Subjects<'_> {
    Subjects::new(nodes, |_| true)
}

fn node() -> NodeData {
    NodeData {
        collection: None,
        measured: None,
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
        let comparisons = overlap_issues(&subjects(&nodes), &mut issues);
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
    overlap_issues(&subjects(&nodes), &mut issues);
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
    overlap_issues(&subjects(&nodes), &mut issues);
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
    overlap_issues(&subjects(&nodes), &mut issues);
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
    row.measured = Some([200.0, 32.0]);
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
    let codes: BTreeSet<_> = check(&subjects(&BTreeMap::from([(1, invalid)])))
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
    let codes: BTreeSet<_> = check(&subjects(&BTreeMap::from([(1, bordered)])))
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
        check(&subjects(&BTreeMap::from([(1, padded)])))[0].code,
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
