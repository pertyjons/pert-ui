use super::*;
use crate::live::{Workload, settle};
use pert_ui::prelude::*;

fn queued(ui: &Runtime) -> u64 {
    ui.inspect()
        .sources
        .iter()
        .map(|source| source.fill + source.dropped_total)
        .sum()
}

#[test]
fn the_producer_thread_publishes_only_while_a_run_toggle_is_on() {
    let mut ui = crate::noto_runtime();
    let thread = ProducerHandle::default();
    let (workload, producer) = Workload::with_thread(&ui, false, thread.clone()).unwrap();
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(workload.element().unwrap()).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    workload.spawn(producer, None).unwrap();
    // Parked: a stopped page publishes nothing, however long it waits.
    std::thread::sleep(Duration::from_millis(100));
    assert!(!workload.control.running());
    assert_eq!(queued(&ui), 0, "a stopped page published");

    workload.running.set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    assert!(workload.control.running());
    let start = Instant::now();
    while queued(&ui) == 0 {
        assert!(start.elapsed() < Duration::from_secs(10), "never published");
        std::thread::sleep(Duration::from_millis(5));
    }

    workload.running.set(false).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    assert!(!workload.control.running());
    assert_eq!(thread.join().unwrap(), Some(ProducerEnd::Stopped));
    assert_eq!(thread.join().unwrap(), None, "joined once");
}

#[test]
fn the_producer_stops_at_a_closed_endpoint_on_its_thread_and_when_driven() {
    let ui = crate::noto_runtime();
    let thread = ProducerHandle::default();
    let (workload, producer) = Workload::with_thread(&ui, true, thread.clone()).unwrap();
    let (driven_workload, mut driven) = Workload::new(&ui, false).unwrap();
    // Dropping the runtime and the workloads drops the consumers. Nothing
    // is mounted, so no gate ran and the thread is told to run by hand.
    workload.control.visuals.store(true, Ordering::Release);
    workload.spawn(producer, None).unwrap();
    drop(ui);
    drop(workload);
    drop(driven_workload);
    assert_eq!(
        driven.advance(Duration::from_secs(1)),
        Some(PublishOutcome::Closed)
    );
    assert_eq!(
        driven.advance(Duration::from_secs(2)),
        Some(PublishOutcome::Closed),
        "later calls publish nothing"
    );
    let start = Instant::now();
    while thread.0.borrow().as_ref().is_some_and(|thread| {
        thread
            .handle
            .as_ref()
            .is_some_and(|handle| !handle.is_finished())
    }) {
        assert!(start.elapsed() < Duration::from_secs(10), "never ended");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        thread.join().unwrap(),
        Some(ProducerEnd::Endpoint(PublishOutcome::Closed))
    );
}
