//! The application's document: rows and intervals by identity, validated
//! edits and the undo history. Nothing here knows about pixels or pointers.
use std::{collections::BTreeSet, fmt, rc::Rc};

/// The strongest a note is played.
pub const LEVEL_MAX: u8 = 127;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RowId(pub u32);
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct IntervalId(pub u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: RowId,
    pub name: String,
    /// Drawn darker, to tell rows apart.
    pub shaded: bool,
}

/// A half-open range of ticks on one row.
#[derive(Clone, Debug, PartialEq)]
pub struct Interval {
    pub id: IntervalId,
    pub row: RowId,
    pub start: i64,
    pub end: i64,
    pub label: String,
    /// How strongly a note is played, from 1 to [`LEVEL_MAX`].
    pub level: u8,
    /// The notes in an interval of the lanes, counted from its start. Those
    /// past its end are kept, but not played.
    pub inner: Option<Rc<Sheet>>,
}

/// What one view shows: rows in display order, and intervals in paint order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub rows: Rc<Vec<Row>>,
    pub intervals: Vec<Interval>,
}

impl Sheet {
    pub fn row_index(&self, id: RowId) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }
    pub fn interval(&self, id: IntervalId) -> Option<&Interval> {
        self.intervals.iter().find(|interval| interval.id == id)
    }
    fn interval_mut(&mut self, id: IntervalId) -> Result<&mut Interval, EditError> {
        let mut intervals = self.intervals.iter_mut();
        let found = intervals.find(|interval| interval.id == id);
        found.ok_or(EditError::UnknownInterval)
    }
}

/// The two kinds of sheet, for what only depends on the kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum View {
    Lanes,
    Pitches,
}

/// One sheet of the document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    Lanes,
    /// The notes inside an interval of the lanes.
    Notes(IntervalId),
}

/// The lanes, whose intervals hold their notes. Cloning shares everything.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub lanes: Rc<Sheet>,
}

impl Document {
    fn sheet(&self, target: Target) -> Option<&Rc<Sheet>> {
        match target {
            Target::Lanes => Some(&self.lanes),
            Target::Notes(id) => self.lanes.interval(id)?.inner.as_ref(),
        }
    }
    fn with_sheet(&self, target: Target, sheet: Sheet) -> Self {
        let lanes = match target {
            Target::Lanes => sheet,
            Target::Notes(id) => {
                let mut lanes = (*self.lanes).clone();
                let sheet = Rc::new(sheet);
                for interval in lanes.intervals.iter_mut().filter(|of| of.id == id) {
                    interval.inner = Some(sheet.clone());
                }
                lanes
            }
        };
        Self {
            lanes: Rc::new(lanes),
        }
    }
}

/// A sheet with the revision of the document it belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub target: Target,
    pub revision: u64,
    pub sheet: Rc<Sheet>,
    /// The lane the notes belong to.
    pub lane: Option<RowId>,
    /// Notes of other intervals at the same time, for orientation only.
    pub ghosts: Rc<Vec<Ghost>>,
}

/// A note of another interval, at its place in this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    pub lane: RowId,
    pub row: RowId,
    pub start: i64,
    pub end: i64,
}

/// Where one interval should be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub id: IntervalId,
    pub row: RowId,
    pub start: i64,
    pub end: i64,
}

/// The outcome of one gesture, made against `revision`.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub target: Target,
    pub revision: u64,
    pub changes: Vec<Change>,
}

/// Why an edit was refused. The document is then unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditError {
    Stale,
    UnknownInterval,
    UnknownRow,
    InvalidRange,
    InvalidLevel,
    Duplicate,
}
impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stale => "the document changed meanwhile",
            Self::UnknownInterval => "the interval no longer exists",
            Self::UnknownRow => "the row no longer exists",
            Self::InvalidRange => "the range is empty or outside the document",
            Self::InvalidLevel => "the velocity is outside its range",
            Self::Duplicate => "the edit names an interval twice",
        })
    }
}
impl std::error::Error for EditError {}

/// How many steps undo keeps.
const HISTORY: usize = 200;

/// The installed document and the ones around it. Every installation gets a
/// new revision, also when undo brings back equal content, so work begun on
/// an earlier document can always tell.
pub struct History {
    revision: u64,
    document: Document,
    /// Ticks run from zero to this one.
    length: i64,
    /// Each with the sheet that the step from there changed.
    undo: Vec<(Target, Document)>,
    redo: Vec<(Target, Document)>,
}

impl History {
    pub fn new(document: Document, length: i64) -> Self {
        Self {
            revision: 0,
            document,
            length,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
    /// What to show of a sheet; an interval that is gone has no notes.
    pub fn snapshot(&self, target: Target) -> Snapshot {
        let lane = match target {
            Target::Lanes => None,
            Target::Notes(id) => self.document.lanes.interval(id).map(|of| of.row),
        };
        Snapshot {
            target,
            revision: self.revision,
            sheet: self.document.sheet(target).cloned().unwrap_or_default(),
            lane,
            ghosts: Rc::default(),
        }
    }
    /// The notes of other intervals while this one is played, counted from
    /// its start and cut to it. Rows in `without` have no pitch to compare.
    pub fn ghosts(&self, id: IntervalId, without: RowId) -> Vec<Ghost> {
        let lanes = &self.document.lanes;
        let Some(own) = lanes.interval(id) else {
            return Vec::new();
        };
        let others = lanes
            .intervals
            .iter()
            .filter(|of| of.id != id && of.row != without && own.row != without)
            .filter(|of| of.start < own.end && of.end > own.start);
        others
            .flat_map(|of| {
                let notes = of.inner.iter().flat_map(|sheet| &sheet.intervals);
                notes.filter_map(|note| {
                    let start = (of.start + note.start).max(own.start);
                    let end = (of.start + note.end).min(of.end).min(own.end);
                    (start < end).then_some(Ghost {
                        lane: of.row,
                        row: note.row,
                        start: start - own.start,
                        end: end - own.start,
                    })
                })
            })
            .collect()
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Applies every change of an edit as one undo step, or none of them.
    /// Returns whether the document changed.
    pub fn apply(&mut self, edit: &Edit) -> Result<bool, EditError> {
        let length = self.length;
        self.edit(edit.target, edit.revision, |sheet| {
            let mut seen = BTreeSet::new();
            for change in &edit.changes {
                if !seen.insert(change.id) {
                    return Err(EditError::Duplicate);
                }
                if sheet.row_index(change.row).is_none() {
                    return Err(EditError::UnknownRow);
                }
                if change.start < 0 || change.end <= change.start || change.end > length {
                    return Err(EditError::InvalidRange);
                }
                let interval = sheet.interval_mut(change.id)?;
                (interval.row, interval.start, interval.end) =
                    (change.row, change.start, change.end);
            }
            Ok(())
        })
    }

    /// Sets how strongly notes are played, in the same way.
    pub fn set_levels(
        &mut self,
        target: Target,
        revision: u64,
        levels: &[(IntervalId, u8)],
    ) -> Result<bool, EditError> {
        self.edit(target, revision, |sheet| {
            for &(id, level) in levels {
                if !(1..=LEVEL_MAX).contains(&level) {
                    return Err(EditError::InvalidLevel);
                }
                sheet.interval_mut(id)?.level = level;
            }
            Ok(())
        })
    }

    fn edit(
        &mut self,
        target: Target,
        revision: u64,
        change: impl FnOnce(&mut Sheet) -> Result<(), EditError>,
    ) -> Result<bool, EditError> {
        if revision != self.revision {
            return Err(EditError::Stale);
        }
        let sheet = self.document.sheet(target);
        let mut sheet = (**sheet.ok_or(EditError::UnknownInterval)?).clone();
        change(&mut sheet)?;
        Ok(self.commit(target, sheet))
    }

    /// Moves a lane one step down; the last one stays where it is.
    pub fn move_lane_down(&mut self, row: RowId) -> bool {
        let mut sheet = (*self.document.lanes).clone();
        match sheet.row_index(row) {
            Some(index) if index + 1 < sheet.rows.len() => {
                Rc::make_mut(&mut sheet.rows).swap(index, index + 1);
            }
            _ => return false,
        }
        self.commit(Target::Lanes, sheet)
    }

    /// Takes a step back, and says which sheet it changed.
    pub fn undo(&mut self) -> Option<Target> {
        let (target, previous) = self.undo.pop()?;
        let current = self.install(previous);
        self.redo.push((target, current));
        Some(target)
    }
    pub fn redo(&mut self) -> Option<Target> {
        let (target, next) = self.redo.pop()?;
        let current = self.install(next);
        self.undo.push((target, current));
        Some(target)
    }

    fn commit(&mut self, target: Target, sheet: Sheet) -> bool {
        if self.document.sheet(target).is_none_or(|old| sheet == **old) {
            return false;
        }
        let next = self.document.with_sheet(target, sheet);
        let previous = self.install(next);
        self.undo.push((target, previous));
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }
    fn install(&mut self, document: Document) -> Document {
        self.revision += 1;
        std::mem::replace(&mut self.document, document)
    }
}

#[cfg(test)]
mod tests {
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
}
