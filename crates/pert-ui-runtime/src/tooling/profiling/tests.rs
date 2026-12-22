use super::*;
#[test]
fn nesting_pause_clear_and_unwinding_are_accounted_without_stale_scopes() {
    let profiler = Profiler::default();
    assert!(
        profiler
            .span(ProfileOperation::Update, Some(1), "off")
            .is_none()
    );
    profiler.enable(true);
    {
        let _parent = profiler.span(ProfileOperation::Flush, None, "");
        let _child = profiler.span(ProfileOperation::Update, Some(1), "child");
    }
    let snapshot = profiler.snapshot();
    let parent = snapshot
        .stats
        .iter()
        .find(|s| s.operation == ProfileOperation::Flush)
        .unwrap();
    let child = snapshot
        .stats
        .iter()
        .find(|s| s.operation == ProfileOperation::Update)
        .unwrap();
    assert_eq!(parent.total, parent.self_time + child.total);
    assert_eq!(child.total, child.self_time);
    let stale = profiler.span(ProfileOperation::Paint, Some(2), "stale");
    profiler.clear();
    drop(stale);
    assert!(profiler.snapshot().stats.is_empty());
    let stale = profiler.span(ProfileOperation::Paint, Some(2), "stale");
    profiler.enable(false);
    profiler.enable(true);
    drop(stale);
    assert!(profiler.snapshot().stats.is_empty());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _scope = profiler.span(ProfileOperation::Application, Some(3), "panic");
        panic!("test unwind");
    }));
    assert!(result.is_err());
    assert_eq!(profiler.snapshot().stats[0].calls, 1);
    assert!(profiler.0.borrow().stack.is_empty());
}
#[test]
fn retained_samples_aggregates_and_labels_are_bounded() {
    let profiler = Profiler::default();
    profiler.enable(true);
    for id in 0..4100 {
        let _scope = profiler.span(ProfileOperation::Update, Some(id), &"å".repeat(200));
    }
    let snapshot = profiler.snapshot();
    assert_eq!(snapshot.stats.len(), 4096);
    assert_eq!(snapshot.recent.len(), 256);
    assert_eq!(snapshot.dropped_scopes, 4);
    assert_eq!(snapshot.dropped_samples, 4096 - 256);
    assert!(snapshot.stats.iter().all(|s| s.key.chars().count() == 128));
    let scopes: Vec<_> = (0..260)
        .map(|_| profiler.span(ProfileOperation::Flush, None, ""))
        .collect();
    assert_eq!(profiler.0.borrow().stack.len(), 256);
    // Guards in real instrumentation use lexical nesting and drop in reverse.
    for scope in scopes.into_iter().rev() {
        drop(scope);
    }
    assert!(profiler.0.borrow().stack.is_empty());
    assert!(profiler.snapshot().dropped_scopes >= 8);
}
