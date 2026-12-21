//! Mailboxes: owned values from other threads reach a UI-thread handler.
use pert_ui_widgets::testing::HostIntegration;
use pert_ui_widgets::{Capacity, Element, Label, Runtime, RuntimeError, SendError};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

fn capacity(items: usize) -> Capacity {
    Capacity::new(items).unwrap()
}

/// Counts how many values have been dropped, wherever that happens.
struct Tracked(Arc<AtomicUsize>);
impl Drop for Tracked {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn values_from_a_worker_reach_the_handler_in_order_and_mark_the_runtime_due() {
    let mut ui = crate::noto_runtime();
    let received = Rc::new(RefCell::new(Vec::new()));
    let sink = received.clone();
    let mailbox = ui
        .mailbox(capacity(16), move |_, value: u32| {
            sink.borrow_mut().push(value);
            Ok(())
        })
        .unwrap();
    let sender = mailbox.sender();
    assert_eq!(ui.next_deadline(), None);
    std::thread::spawn(move || {
        for value in 0..10 {
            sender.send(value).unwrap();
        }
    })
    .join()
    .unwrap();
    assert_eq!(mailbox.pending(), 10);
    // A headless host without wake delivery sees the pending values as due.
    assert_eq!(ui.next_deadline(), Some(Duration::ZERO));
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(*received.borrow(), (0..10).collect::<Vec<_>>());
    assert_eq!(mailbox.pending(), 0);
    assert_eq!(ui.next_deadline(), None);
}

#[test]
fn the_handler_writes_signals_that_the_same_flush_shows() {
    let mut ui = crate::noto_runtime();
    let result = ui.signal(String::new());
    let target = result.clone();
    let mailbox = ui
        .mailbox(capacity(1), move |_, text: String| target.set(text))
        .unwrap();
    mailbox.sender().send("decoded".to_owned()).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(result.get().unwrap(), "decoded");
}

#[test]
fn a_full_mailbox_returns_the_value_and_accepts_again_after_delivery() {
    let mut ui = crate::noto_runtime();
    let mailbox = ui.mailbox(capacity(2), |_, _: u8| Ok(())).unwrap();
    let sender = mailbox.sender();
    sender.send(1).unwrap();
    sender.send(2).unwrap();
    assert_eq!(sender.send(3), Err(SendError::Full(3)));
    assert_eq!(mailbox.pending(), 2);
    ui.flush(Duration::ZERO).unwrap();
    sender.send(3).unwrap();
    assert_eq!(mailbox.capacity(), 2);
}

#[test]
fn closing_dropping_or_shutting_down_refuses_sends_and_drops_undelivered_values() {
    let mut ui = crate::noto_runtime();
    let dropped = Arc::new(AtomicUsize::new(0));

    let closed = ui.mailbox(capacity(4), |_, _: Tracked| Ok(())).unwrap();
    let sender = closed.sender();
    sender.send(Tracked(dropped.clone())).unwrap();
    closed.close();
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert!(sender.is_closed());
    let refused = sender.send(Tracked(dropped.clone())).unwrap_err();
    assert!(matches!(refused, SendError::Closed(_)));
    drop(refused);
    assert_eq!(dropped.load(Ordering::SeqCst), 2);

    let dropped_mailbox = ui.mailbox(capacity(4), |_, _: Tracked| Ok(())).unwrap();
    let sender = dropped_mailbox.sender();
    sender.send(Tracked(dropped.clone())).unwrap();
    drop(dropped_mailbox);
    assert_eq!(dropped.load(Ordering::SeqCst), 3);
    assert!(sender.is_closed());

    let kept = ui.mailbox(capacity(4), |_, _: Tracked| Ok(())).unwrap();
    let sender = kept.sender();
    sender.send(Tracked(dropped.clone())).unwrap();
    ui.shutdown();
    assert_eq!(dropped.load(Ordering::SeqCst), 4);
    assert!(sender.is_closed());
    assert!(matches!(
        ui.mailbox(capacity(1), |_, _: u8| Ok(())),
        Err(RuntimeError::Closed)
    ));
}

#[test]
fn values_sent_while_a_flush_delivers_wait_for_the_next_flush() {
    let mut ui = crate::noto_runtime();
    let received = Rc::new(RefCell::new(Vec::new()));
    let sink = received.clone();
    let echo = Rc::new(RefCell::new(None));
    let echo_sender = echo.clone();
    let mailbox = ui
        .mailbox(capacity(8), move |_, value: u32| {
            sink.borrow_mut().push(value);
            if let Some(sender) = echo_sender.borrow().as_ref()
                && value < 3
            {
                pert_ui_widgets::UiSender::send(sender, value + 1)
                    .map_err(|_| RuntimeError::Closed)?;
            }
            Ok(())
        })
        .unwrap();
    *echo.borrow_mut() = Some(mailbox.sender());
    mailbox.sender().send(0).unwrap();
    for (flush, expected) in [vec![0], vec![0, 1], vec![0, 1, 2], vec![0, 1, 2, 3]]
        .into_iter()
        .enumerate()
    {
        ui.flush(Duration::from_millis(flush as u64)).unwrap();
        assert_eq!(*received.borrow(), expected);
    }
    assert_eq!(mailbox.pending(), 0);
}

#[test]
fn a_handler_error_fails_the_flush_and_keeps_the_rest_queued() {
    let mut ui = crate::noto_runtime();
    let received = Rc::new(RefCell::new(Vec::new()));
    let sink = received.clone();
    let mailbox = ui
        .mailbox(capacity(8), move |_, value: u32| {
            if value == 1 {
                return Err(RuntimeError::Exhausted);
            }
            sink.borrow_mut().push(value);
            Ok(())
        })
        .unwrap();
    let sender = mailbox.sender();
    for value in 0..4 {
        sender.send(value).unwrap();
    }
    assert!(matches!(
        ui.flush(Duration::ZERO),
        Err(RuntimeError::Exhausted)
    ));
    assert_eq!(*received.borrow(), [0]);
    assert_eq!(mailbox.pending(), 2);
    ui.flush(Duration::from_millis(1)).unwrap();
    assert_eq!(*received.borrow(), [0, 2, 3]);
}

#[test]
fn sends_between_mailboxes_wait_for_the_next_flush_in_either_registration_order() {
    for sender_first in [false, true] {
        let mut ui = crate::noto_runtime();
        let target = Rc::new(RefCell::new(None::<pert_ui_widgets::UiSender<u32>>));
        let forwarding = target.clone();
        let received = Rc::new(RefCell::new(Vec::new()));
        let sink = received.clone();
        let forward = move |_: &mut Runtime, value: u32| {
            forwarding
                .borrow()
                .as_ref()
                .unwrap()
                .send(value)
                .map_err(|_| RuntimeError::Exhausted)
        };
        let record = move |_: &mut Runtime, value: u32| {
            sink.borrow_mut().push(value);
            Ok(())
        };
        let (a, b) = if sender_first {
            (
                ui.mailbox(capacity(4), forward).unwrap(),
                ui.mailbox(capacity(4), record).unwrap(),
            )
        } else {
            let b = ui.mailbox(capacity(4), record).unwrap();
            let a = ui.mailbox(capacity(4), forward).unwrap();
            (a, b)
        };
        *target.borrow_mut() = Some(b.sender());
        a.sender().send(1).unwrap();
        b.sender().send(10).unwrap();
        ui.flush(Duration::ZERO).unwrap();
        assert_eq!(*received.borrow(), [10]);
        assert_eq!(b.pending(), 1);
        assert_eq!(ui.next_deadline(), Some(Duration::ZERO));
        ui.flush(Duration::ZERO).unwrap();
        assert_eq!(*received.borrow(), [10, 1]);
        assert_eq!(b.pending(), 0);
    }
}

#[test]
fn dropping_a_later_mailbox_from_a_handler_closes_its_captured_front() {
    let mut ui = crate::noto_runtime();
    let later = Rc::new(RefCell::new(None::<pert_ui_widgets::Mailbox<u32>>));
    let removing = later.clone();
    let a = ui
        .mailbox(capacity(1), move |_, _: u32| {
            removing.borrow_mut().take();
            Ok(())
        })
        .unwrap();
    let received = Rc::new(RefCell::new(Vec::new()));
    let sink = received.clone();
    let b = ui
        .mailbox(capacity(1), move |_, value: u32| {
            sink.borrow_mut().push(value);
            Ok(())
        })
        .unwrap();
    let sender = b.sender();
    sender.send(10).unwrap();
    *later.borrow_mut() = Some(b);
    a.sender().send(1).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(received.borrow().is_empty());
    assert!(sender.is_closed());
    assert_eq!(sender.send(20), Err(SendError::Closed(20)));
}

#[test]
fn an_accepted_send_wakes_the_host_and_a_refused_one_does_not() {
    let mut ui = crate::noto_runtime();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    ui.set_wake_delivery(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        true
    });
    let mailbox = ui.mailbox(capacity(1), |_, _: u8| Ok(())).unwrap();
    let sender = mailbox.sender();
    sender.send(1).unwrap();
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    // A refused value does not wake.
    assert!(sender.send(2).is_err());
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    ui.flush(Duration::ZERO).unwrap();
    sender.send(3).unwrap();
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
}

#[test]
fn concurrent_workers_lose_nothing_they_were_told_was_accepted() {
    const WORKERS: u32 = 4;
    const EACH: u32 = 2_000;
    let mut ui = crate::noto_runtime();
    let received = Rc::new(RefCell::new(Vec::new()));
    let sink = received.clone();
    let mailbox = ui
        .mailbox(capacity(64), move |_, value: (u32, u32)| {
            sink.borrow_mut().push(value);
            Ok(())
        })
        .unwrap();
    let workers: Vec<_> = (0..WORKERS)
        .map(|worker| {
            let sender = mailbox.sender();
            std::thread::spawn(move || {
                for index in 0..EACH {
                    let mut value = (worker, index);
                    // A full mailbox hands the value back; retry it.
                    while let Err(error) = sender.send(value) {
                        assert!(matches!(error, SendError::Full(_)));
                        value = error.into_inner();
                        std::thread::yield_now();
                    }
                }
            })
        })
        .collect();
    let mut now = Duration::ZERO;
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while received.borrow().len() < (WORKERS * EACH) as usize {
        assert!(std::time::Instant::now() < deadline, "workers stalled");
        let before = mailbox.pending();
        now += Duration::from_millis(1);
        ui.flush(now).unwrap();
        assert!(before <= mailbox.capacity());
        std::thread::yield_now();
    }
    for worker in workers {
        worker.join().unwrap();
    }
    // Every worker's values arrived exactly once and in its own order.
    for worker in 0..WORKERS {
        let order: Vec<u32> = received
            .borrow()
            .iter()
            .filter(|(from, _)| *from == worker)
            .map(|(_, index)| *index)
            .collect();
        assert_eq!(order, (0..EACH).collect::<Vec<_>>());
    }
}

/// A runtime with one mounted root, so hiding it hides every root.
fn with_root() -> Runtime {
    let mut ui = crate::noto_runtime();
    ui.mount_tree(Element::new("root", Label::new("Document")))
        .unwrap();
    ui.flush_windows(Duration::ZERO).unwrap();
    ui
}

fn recorder(ui: &Runtime) -> (pert_ui_widgets::Mailbox<u32>, Rc<RefCell<Vec<u32>>>) {
    let received = Rc::new(RefCell::new(Vec::new()));
    let sink = received.clone();
    let mailbox = ui
        .mailbox(capacity(4), move |_, value: u32| {
            sink.borrow_mut().push(value);
            Ok(())
        })
        .unwrap();
    (mailbox, received)
}

#[test]
fn with_every_root_hidden_a_value_is_delivered_once_and_nothing_stays_due() {
    let mut ui = with_root();
    let (mailbox, received) = recorder(&ui);
    ui.set_window_visible(false).unwrap();
    let sender = mailbox.sender();
    std::thread::spawn(move || sender.send(7))
        .join()
        .unwrap()
        .unwrap();
    let report = ui.flush_windows(Duration::from_millis(1)).unwrap();
    assert_eq!(*received.borrow(), [7]);
    assert_eq!(report.next_deadline, None, "no busy loop while hidden");
    ui.flush_windows(Duration::from_millis(2)).unwrap();
    ui.set_window_visible(true).unwrap();
    ui.flush_windows(Duration::from_millis(3)).unwrap();
    assert_eq!(
        *received.borrow(),
        [7],
        "showing the root delivers nothing again"
    );
}

#[test]
fn the_application_service_rearms_the_wake_for_a_send_after_an_idle_turn() {
    let mut ui = with_root();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    ui.set_wake_delivery(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        true
    });
    let (mailbox, received) = recorder(&ui);
    ui.set_window_visible(false).unwrap();
    let sender = mailbox.sender();
    sender.send(1).unwrap();
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    ui.service_application(Duration::from_millis(1)).unwrap();
    assert_eq!(*received.borrow(), [1]);
    assert_eq!(ui.service_deadline(), None);
    // The host sleeps; the next command must wake it again.
    sender.send(2).unwrap();
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
    ui.service_application(Duration::from_millis(2)).unwrap();
    assert_eq!(*received.borrow(), [1, 2]);
}

#[test]
fn a_shown_root_whose_flush_is_withheld_keeps_the_wake_for_its_flush() {
    let mut ui = with_root();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    ui.set_wake_delivery(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        true
    });
    let (mailbox, received) = recorder(&ui);
    let sender = mailbox.sender();
    sender.send(1).unwrap();
    // The window system withholds the root's redraw, so the host services
    // the application instead of flushing.
    ui.service_application(Duration::from_millis(1)).unwrap();
    assert_eq!(*received.borrow(), [1]);
    assert_eq!(
        ui.next_deadline(),
        Some(Duration::from_millis(1)),
        "the root's live sources still wait for its flush"
    );
    sender.send(2).unwrap();
    assert_eq!(wakes.load(Ordering::SeqCst), 2, "the wake was rearmed");
    ui.flush(Duration::from_millis(2)).unwrap();
    assert_eq!(*received.borrow(), [1, 2]);
    assert_eq!(ui.next_deadline(), None);
}

#[test]
fn a_handler_may_flush_and_values_it_sends_wait_for_the_next_delivery() {
    let mut ui = with_root();
    let received = Rc::new(RefCell::new(Vec::new()));
    let sink = received.clone();
    let own = Rc::new(RefCell::new(None::<pert_ui_widgets::UiSender<u32>>));
    let again = own.clone();
    let mailbox = ui
        .mailbox(capacity(4), move |ui, value: u32| {
            sink.borrow_mut().push(value);
            if value == 1 {
                again.borrow().as_ref().unwrap().send(2).unwrap();
                // A nested flush neither reborrows this handler nor delivers 2.
                ui.flush(ui.now())?;
            }
            Ok(())
        })
        .unwrap();
    *own.borrow_mut() = Some(mailbox.sender());
    mailbox.sender().send(1).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(*received.borrow(), [1]);
    assert_eq!(mailbox.pending(), 1);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(*received.borrow(), [1, 2]);
}

#[test]
fn work_a_handler_defers_while_hidden_keeps_the_service_due_until_it_runs() {
    let mut ui = with_root();
    let ran = Rc::new(RefCell::new(false));
    let marker = ran.clone();
    let mailbox = ui
        .mailbox(capacity(1), move |ui, (): ()| {
            let marker = marker.clone();
            ui.defer(move |_| {
                *marker.borrow_mut() = true;
                Ok(())
            })?;
            Ok(())
        })
        .unwrap();
    ui.set_window_visible(false).unwrap();
    mailbox.sender().send(()).unwrap();
    ui.service_application(Duration::from_millis(1)).unwrap();
    assert!(!*ran.borrow());
    assert_eq!(ui.service_deadline(), Some(Duration::from_millis(1)));
    ui.service_application(Duration::from_millis(1)).unwrap();
    assert!(*ran.borrow());
    assert_eq!(ui.service_deadline(), None);
}

#[test]
fn a_background_result_arrives_while_every_root_is_hidden() {
    let mut ui = with_root();
    ui.set_window_visible(false).unwrap();
    let result = ui.signal(0);
    let target = result.clone();
    ui.spawn(|| 42, move |value| target.set(value)).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut now = Duration::ZERO;
    while result.get().unwrap() == 0 {
        assert!(std::time::Instant::now() < deadline, "the result arrived");
        std::thread::yield_now();
        now += Duration::from_millis(1);
        ui.flush_windows(now).unwrap();
    }
    assert_eq!(result.get().unwrap(), 42);
}

/// A runtime whose tab was detached into a second native window, with the
/// primary window selected: (runtime, primary, detached).
fn two_windows() -> (
    Runtime,
    pert_ui_widgets::NativeWindowId,
    pert_ui_widgets::NativeWindowId,
) {
    use pert_ui_widgets::{NativeWindowOptions, Tab, Tabs, Viewport};
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0).unwrap())
        .unwrap();
    let root = ui
        .mount_tree(Element::new(
            "tabs",
            Tabs::new([Tab::new(
                "view",
                "View",
                Element::new("moved", Label::new("Moved")),
            )]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let view = ui.children(&root).unwrap()[0].clone();
    let primary = ui.primary_window();
    let prepared = ui
        .prepare_detach(&view, NativeWindowOptions::new("View").unwrap())
        .unwrap();
    let detached = ui.commit_detach(prepared).unwrap();
    ui.select_window(&primary).unwrap();
    (ui, primary, detached)
}

#[test]
fn each_handler_call_starts_in_the_window_selected_before_delivery() {
    let (mut ui, primary, detached) = two_windows();
    let entered = Rc::new(RefCell::new(Vec::new()));
    let record = entered.clone();
    let mailbox = ui
        .mailbox(capacity(2), move |ui, (): ()| {
            record.borrow_mut().push(ui.current_window());
            ui.select_window(&detached)?;
            Ok(())
        })
        .unwrap();
    // Both values are in one captured frontier.
    mailbox.sender().send(()).unwrap();
    mailbox.sender().send(()).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(*entered.borrow(), [primary.clone(), primary.clone()]);
    assert_eq!(ui.current_window(), primary);
}

#[test]
fn a_handler_that_advances_the_time_does_not_reverse_it_for_later_roots() {
    let (mut ui, _, _) = two_windows();
    let mailbox = ui
        .mailbox(capacity(1), move |ui, (): ()| {
            let later = ui.now() + Duration::from_millis(1);
            ui.flush(later)?;
            Ok(())
        })
        .unwrap();
    mailbox.sender().send(()).unwrap();
    let now = ui.now() + Duration::from_millis(5);
    ui.flush_windows(now).unwrap();
    assert_eq!(ui.now(), now + Duration::from_millis(1));
}

#[test]
fn a_derived_binding_a_hidden_handler_writes_keeps_nothing_due() {
    let mut ui = with_root();
    let count = ui.signal(0_u32);
    let caption = count.map(|n| format!("{n} items")).unwrap();
    let write = count.clone();
    let _mailbox = {
        let mailbox = ui
            .mailbox(capacity(1), move |_, value: u32| write.set(value))
            .unwrap();
        ui.set_window_visible(false).unwrap();
        mailbox.sender().send(3).unwrap();
        mailbox
    };
    let report = ui.flush_windows(Duration::from_millis(1)).unwrap();
    assert_eq!(caption.get().unwrap(), "3 items");
    assert_eq!(report.next_deadline, None, "no busy loop while hidden");
}

#[test]
fn an_inspection_request_keeps_the_application_service_due() {
    let mut ui = with_root();
    let service = ui.inspection_service(capacity(1)).unwrap();
    ui.flush_windows(Duration::from_millis(1)).unwrap();
    assert_eq!(ui.service_deadline(), None);
    // A request that shares a wake the service consumed is still reported.
    let _pending = service.client().snapshot().unwrap();
    ui.service_application(Duration::from_millis(2)).unwrap();
    assert_eq!(ui.service_deadline(), Some(Duration::from_millis(2)));
}

#[test]
fn a_handler_that_selects_another_window_leaves_the_previous_one_selected() {
    let (mut ui, primary, detached) = two_windows();
    let seen = Rc::new(RefCell::new(None));
    let record = seen.clone();
    let mailbox = ui
        .mailbox(capacity(1), move |ui, (): ()| {
            ui.select_window(&detached)?;
            *record.borrow_mut() = Some(ui.current_window());
            Ok(())
        })
        .unwrap();
    mailbox.sender().send(()).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(seen.borrow().as_ref().is_some_and(|w| *w != primary));
    assert_eq!(ui.current_window(), primary);
}

#[test]
fn flushing_every_root_still_refuses_a_time_before_the_runtimes() {
    let (mut ui, _, _) = two_windows();
    ui.flush_windows(Duration::from_millis(10)).unwrap();
    assert_eq!(
        ui.flush_windows(Duration::from_millis(9)).err(),
        Some(RuntimeError::TimeReversed)
    );
}
