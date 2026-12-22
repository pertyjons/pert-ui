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
