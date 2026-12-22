use super::*;

#[test]
fn exhaustion_is_an_error_that_changes_nothing() {
    let tracker = RequestTracker::new();
    let pending = tracker.issue(1).unwrap();
    tracker.advance_generation(u64::MAX - 1);
    let last = tracker.issue(2).unwrap();
    assert_eq!(last.generation(), u64::MAX);
    assert_eq!(tracker.issue(1).unwrap_err(), RuntimeError::Exhausted);
    assert_eq!(tracker.issue(3).unwrap_err(), RuntimeError::Exhausted);
    // The refused issue superseded nothing and added nothing.
    assert_eq!(tracker.status(&pending), TicketStatus::Current);
    assert!(!tracker.is_pending(&3));
}
