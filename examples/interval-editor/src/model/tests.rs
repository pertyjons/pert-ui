use super::*;

fn history() -> History {
    let row = |id| Row {
        id: RowId(id),
        name: id.to_string(),
        shaded: false,
    };
    let interval = |id, start| Interval {
        id: IntervalId(id),
        row: RowId(1),
        start,
        end: start + 10,
        label: String::new(),
        level: 100,
        inner: None,
    };
    let notes = Rc::new(Sheet {
        rows: Rc::new(vec![row(1), row(2)]),
        intervals: vec![interval(11, 0), interval(12, 20)],
    });
    let mut sheet = Sheet {
        rows: notes.rows.clone(),
        intervals: vec![interval(1, 0), interval(2, 5)],
    };
    sheet.intervals[0].inner = Some(notes.clone());
    sheet.intervals[1].inner = Some(notes);
    let lanes = Rc::new(sheet);
    History::new(Document { lanes }, 100)
}
fn change(id: u32, row: u32, start: i64, end: i64) -> Change {
    Change {
        id: IntervalId(id),
        row: RowId(row),
        start,
        end,
    }
}

#[test]
fn edits_apply_completely_or_not_at_all() {
    let mut history = history();
    let before = history.snapshot(Target::Lanes);
    let good = change(1, 2, 5, 15);
    for (bad, error) in [
        (change(9, 1, 0, 1), EditError::UnknownInterval),
        (change(2, 9, 0, 1), EditError::UnknownRow),
        (change(2, 1, -1, 1), EditError::InvalidRange),
        (change(2, 1, 4, 4), EditError::InvalidRange),
        (change(2, 1, 4, 101), EditError::InvalidRange),
        (change(1, 1, 4, 5), EditError::Duplicate),
    ] {
        let edit = Edit {
            target: Target::Lanes,
            revision: 0,
            changes: vec![good, bad],
        };
        assert_eq!(history.apply(&edit), Err(error));
        assert_eq!(history.snapshot(Target::Lanes), before);
        assert!(!history.can_undo());
    }
}

#[test]
fn undo_and_redo_restore_content_under_a_new_revision() {
    let mut history = history();
    let before = history.snapshot(Target::Lanes);
    let mut edit = Edit {
        target: Target::Lanes,
        revision: 0,
        changes: vec![change(1, 2, 5, 15), change(2, 1, 30, 40)],
    };
    assert_eq!(history.apply(&edit), Ok(true));
    let after = history.snapshot(Target::Lanes);
    assert_eq!(history.apply(&edit), Err(EditError::Stale));
    // The same content again is not a step.
    edit.revision = after.revision;
    assert_eq!(history.apply(&edit), Ok(false));
    assert_eq!(history.undo(), Some(Target::Lanes));
    assert!(!history.can_undo());
    let undone = history.snapshot(Target::Lanes);
    assert_eq!(undone.sheet, before.sheet);
    assert_ne!(undone.revision, before.revision);
    assert_eq!(history.redo(), Some(Target::Lanes));
    assert_eq!(history.redo(), None);
    assert_eq!(history.snapshot(Target::Lanes).sheet, after.sheet);
}

#[test]
fn rows_move_without_retargeting_intervals() {
    let mut history = history();
    assert!(history.move_lane_down(RowId(1)));
    assert!(!history.move_lane_down(RowId(1)));
    let sheet = history.snapshot(Target::Lanes).sheet;
    assert_eq!(sheet.row_index(RowId(1)), Some(1));
    assert!(sheet.intervals.iter().all(|i| i.row == RowId(1)));
}

#[test]
fn notes_belong_to_one_interval_and_share_its_history() {
    let mut history = history();
    let (first, second) = (Target::Notes(IntervalId(1)), Target::Notes(IntervalId(2)));
    let before = history.snapshot(first);
    let edit = Edit {
        target: first,
        revision: 0,
        changes: vec![change(11, 2, 50, 60)],
    };
    assert_eq!(history.apply(&edit), Ok(true));
    assert_eq!(history.snapshot(second).sheet, before.sheet);
    // Notes of another interval are unknown here.
    let other = Edit {
        target: Target::Notes(IntervalId(9)),
        revision: 1,
        ..edit.clone()
    };
    assert_eq!(history.apply(&other), Err(EditError::UnknownInterval));
    let louder = [(IntervalId(11), 120), (IntervalId(12), 1)];
    assert_eq!(history.set_levels(first, 0, &louder), Err(EditError::Stale));
    for level in [0, 128] {
        let wrong = [(IntervalId(11), 120), (IntervalId(12), level)];
        let refused = history.set_levels(first, 1, &wrong);
        assert_eq!(refused, Err(EditError::InvalidLevel));
    }
    assert_eq!(history.set_levels(first, 1, &louder), Ok(true));
    // Moving the interval takes its notes along.
    let moved = Edit {
        target: Target::Lanes,
        revision: 2,
        changes: vec![change(1, 2, 40, 80)],
    };
    assert_eq!(history.apply(&moved), Ok(true));
    let shown = history.snapshot(first);
    assert_eq!(shown.lane, Some(RowId(2)));
    assert_eq!(shown.sheet.interval(IntervalId(11)).unwrap().level, 120);
    let steps = [(); 3].map(|()| history.undo());
    assert_eq!(steps, [Some(Target::Lanes), Some(first), Some(first)]);
    assert_eq!(history.snapshot(first).sheet, before.sheet);
    assert_eq!(history.redo(), Some(first));
}

#[test]
fn ghosts_are_the_notes_heard_at_the_same_time() {
    let history = history();
    // The first is 0 to 10 and the second 5 to 15, on the same lane with
    // notes at 0 to 10 and 20 to 30 of their own time.
    let without = RowId(9);
    let ghost = |start, end| Ghost {
        lane: RowId(1),
        row: RowId(1),
        start,
        end,
    };
    assert_eq!(history.ghosts(IntervalId(1), without), [ghost(5, 10)]);
    assert_eq!(history.ghosts(IntervalId(2), without), [ghost(0, 5)]);
    assert!(history.ghosts(IntervalId(1), RowId(1)).is_empty());
}
