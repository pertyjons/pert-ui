use super::*;
use std::sync::atomic::{AtomicU8, Ordering};

/// Settles a call in the order that `outcomes` tells, `true` for the tool's
/// answer. Returns what the tool heard of it, and the caller's outcome.
fn settled(outcomes: [bool; 2]) -> (u8, Outcome) {
    let slot = Arc::new(Slot::default());
    let heard = Arc::new(AtomicU8::new(0));
    let told = heard.clone();
    slot.at_end(move |answered| {
        told.fetch_add(if answered { 1 } else { 10 }, Ordering::Relaxed);
    });
    for answers in outcomes {
        if answers {
            slot.finish(Ok(ToolOutput::new(true.into())));
        } else {
            slot.settle(Err(ToolError::Cancelled));
        }
    }
    (heard.load(Ordering::Relaxed), ToolCall::new(slot).wait())
}

/// Whoever comes first decides, and the tool hears of it once.
#[test]
fn a_tool_knows_whether_its_answer_arrived() {
    let (heard, outcome) = settled([true, false]);
    assert!(heard == 1 && outcome.is_ok());
    let (heard, outcome) = settled([false, true]);
    assert_eq!((heard, outcome), (10, Err(ToolError::Cancelled)));
}

#[test]
fn nothing_starts_for_a_call_that_is_over() {
    let slot = Slot::default();
    assert!(slot.while_waiting(|| true));
    slot.settle(Err(ToolError::Closed));
    assert!(!slot.while_waiting(|| true));
}
