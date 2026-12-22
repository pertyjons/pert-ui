use super::*;

#[test]
fn loss_only_accounting_does_not_refresh_a_retained_value() {
    let ui = crate::text::fonts::test_runtime();
    let state = State::new(&ui.shared, Delivery::Polled);
    let first = Duration::from_secs(1);
    state.finish(first, true, true);
    let mut revision = state.revision.get().unwrap();
    // A pure dropped-count change can be observed after another drain's
    // read frontier; it changes status without delivering a new sample.
    let mut loss = pert_ui_core::DrainReport::default();
    loss.dropped = 1;
    for second in [2, 3] {
        let now = Duration::from_secs(second);
        state.finish(now, report_changed(&loss), loss.accepted > 0);
        assert_ne!(state.revision.get().unwrap(), revision);
        revision = state.revision.get().unwrap();
        assert_eq!(state.received_at.get(), Some(first));
        assert_eq!(
            state.freshness(now, false, true),
            Freshness::Stale { age: now - first }
        );
    }
}
