//! A short piece to edit. Identities are given here and never reused.
use crate::{
    model::{Document, Interval, IntervalId, LEVEL_MAX, Row, RowId, Sheet},
    timebase::{BAR, SIXTEENTH},
};
use std::rc::Rc;

/// The lane whose rows are instruments and not pitches.
pub const DRUMS: RowId = RowId(0);
/// The interval that is open at the start.
pub const OPENED: IntervalId = IntervalId(10);

const LOWEST: u32 = 36;
const HIGHEST: u32 = 84;

/// A row's name in a lane: an instrument or a pitch.
pub fn note_name(lane: Option<RowId>, row: RowId) -> String {
    match (lane, row) {
        (Some(DRUMS), RowId(36)) => return "Kick".into(),
        (Some(DRUMS), RowId(38)) => return "Snare".into(),
        (Some(DRUMS), RowId(42)) => return "Hi-hat".into(),
        _ => {}
    }
    let name = match row.0 % 12 {
        0 => "C",
        1 => "C♯",
        2 => "D",
        3 => "D♯",
        4 => "E",
        5 => "F",
        6 => "F♯",
        7 => "G",
        8 => "G♯",
        9 => "A",
        10 => "A♯",
        _ => "B",
    };
    format!("{name}{}", i64::from(row.0 / 12) - 1)
}

/// The root and the notes of the chord in a bar of the piece: C, A minor, F
/// and G. Every lane plays them, so that they sound together.
fn chord(bar: i64) -> (u32, [u32; 4]) {
    match bar.rem_euclid(4) {
        0 => (36, [60, 64, 67, 72]),
        1 => (45, [57, 60, 64, 69]),
        2 => (41, [53, 57, 60, 65]),
        _ => (43, [55, 59, 62, 67]),
    }
}

/// Start and length in sixteenths, key and velocity of a lane's notes in a
/// bar of the piece.
fn bar_notes(lane: RowId, bar: i64) -> Vec<(i64, i64, u32, u8)> {
    let (root, chord) = chord(bar);
    let high = chord.map(|key| key + 12);
    match lane.0 {
        0 => {
            let hats = (0..8).map(|at| (at * 2, 1, 42, if at % 2 == 0 { 84 } else { 52 }));
            let fill = (bar.rem_euclid(4) == 3).then_some([(13, 1, 38, 70), (15, 1, 38, 96)]);
            let beat = [
                (0, 1, 36, 120),
                (4, 1, 38, 108),
                (8, 1, 36, 112),
                (10, 1, 36, 80),
                (12, 1, 38, 112),
            ];
            hats.chain(beat).chain(fill.into_iter().flatten()).collect()
        }
        1 => vec![
            (0, 3, root, 112),
            (4, 1, root, 72),
            (6, 2, root + 7, 92),
            (10, 2, root + 5, 80),
            (12, 3, root, 104),
        ],
        2 => chord[..3].iter().map(|&key| (0, 14, key, 78)).collect(),
        3 => vec![
            (0, 2, high[0], 100),
            (3, 2, high[1], 84),
            (6, 4, high[2], 112),
            (11, 1, high[1], 68),
            (12, 3, high[0], 92),
        ],
        4 => [0, 1, 2, 3, 2, 1, 2, 1]
            .into_iter()
            .zip(0..)
            .map(|(note, step): (usize, i64)| {
                let level = if step % 4 == 0 {
                    108
                } else {
                    74 + 4 * note as u8
                };
                (step * 2, 2, chord[note], level)
            })
            .collect(),
        5 => [chord[0] - 12, chord[2] - 12]
            .map(|key| (0, 16, key, 64))
            .into(),
        6 => vec![
            (1, 3, chord[2], 88),
            (5, 2, chord[3], 100),
            (8, 5, chord[1], 94),
        ],
        // Rises through the bar.
        _ => (0..8)
            .map(|step: u32| (i64::from(step) * 2, 2, 48 + 3 * step, 48 + 10 * step as u8))
            .collect(),
    }
}

pub fn document() -> Document {
    let lane = |id: u32, name: &str| Row {
        id: RowId(id),
        name: name.into(),
        shaded: false,
    };
    let clips = [
        (0, 0, 4, "Beat"),
        (0, 4, 8, "Beat B"),
        (0, 9, 12, "Beat"),
        (1, 2, 6, "Bass line"),
        (1, 6, 8, "Fill"),
        (2, 0, 2, "Intro"),
        (2, 4, 8, "Pads"),
        (3, 1, 3, "Hook"),
        (3, 8, 12, "Solo"),
        (4, 2, 10, "Arpeggio"),
        (4, 12, 20, "Arpeggio B"),
        (5, 4, 12, "Swell"),
        (6, 5, 9, "Verse"),
        (6, 13, 17, "Verse"),
        (7, 8, 9, "Riser"),
        (7, 16, 24, "Outro"),
    ];
    // High pitches first, so that up on the screen is up in pitch.
    let keys: Rc<Vec<Row>> = Rc::new(
        (LOWEST..=HIGHEST)
            .rev()
            .map(|key| Row {
                id: RowId(key),
                name: note_name(None, RowId(key)),
                shaded: matches!(key % 12, 1 | 3 | 6 | 8 | 10),
            })
            .collect(),
    );
    // Notes are numbered across the piece, so that none is mistaken for one
    // of another interval.
    let mut next = 1000;
    let mut notes = |lane: RowId, start: i64, end: i64| {
        let bars = start..end;
        let intervals = bars.flat_map(|bar| {
            let notes = bar_notes(lane, bar);
            notes.into_iter().map(move |note| (bar - start, note))
        });
        let intervals = intervals.map(|(bar, (at, long, key, level))| {
            next += 1;
            let start = bar * BAR + at * SIXTEENTH;
            Interval {
                id: IntervalId(next),
                row: RowId(key),
                start,
                end: start + long * SIXTEENTH,
                label: String::new(),
                level: level.clamp(1, LEVEL_MAX),
                inner: None,
            }
        });
        Rc::new(Sheet {
            rows: keys.clone(),
            intervals: intervals.collect(),
        })
    };
    let intervals = (1..)
        .zip(clips)
        .map(|(id, (row, start, end, label))| Interval {
            id: IntervalId(id),
            row: RowId(row),
            start: start * BAR,
            end: end * BAR,
            label: label.into(),
            level: LEVEL_MAX,
            inner: Some(notes(RowId(row), start, end)),
        })
        .collect();
    Document {
        lanes: Rc::new(Sheet {
            rows: Rc::new(vec![
                lane(0, "Drums"),
                lane(1, "Bass"),
                lane(2, "Chords"),
                lane(3, "Lead"),
                lane(4, "Keys"),
                lane(5, "Strings"),
                lane(6, "Vocals"),
                lane(7, "Effects"),
            ]),
            intervals,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_interval_has_playable_notes_of_its_own() {
        let document = document();
        let mut seen = BTreeSet::new();
        for clip in &document.lanes.intervals {
            let sheet = clip.inner.as_ref().unwrap();
            assert!(seen.insert(clip.id) && !sheet.intervals.is_empty());
            for note in &sheet.intervals {
                assert!(seen.insert(note.id), "{note:?}");
                assert!(sheet.row_index(note.row).is_some(), "{note:?}");
                assert!(note.start >= 0 && note.start < note.end, "{note:?}");
                assert!(note.end <= clip.end - clip.start, "{note:?}");
            }
        }
        assert!(document.lanes.interval(OPENED).is_some());
    }
}
