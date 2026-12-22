use super::*;
use std::sync::mpsc;

#[test]
fn a_run_stalls_only_after_its_first_frame_and_past_the_bound() {
    let bound = Duration::from_millis(500);
    assert!(!stalled(NEVER, 10_000, bound), "no frame yet");
    assert!(!stalled(100, 600, bound), "exactly the bound");
    assert!(stalled(100, 601, bound));
    assert!(!stalled(700, 601, bound), "a frame after the reading");
}

#[test]
fn frames_keep_the_watchdog_quiet_and_silence_reports_once() {
    let (stall, stalls) = mpsc::channel();
    let (watchdog, beat) = Watchdog::start(Duration::from_millis(300), move || {
        let _sent = stall.send(());
    })
    .unwrap();
    // Before the first frame nothing is reported, however long it takes.
    assert!(stalls.recv_timeout(Duration::from_millis(450)).is_err());
    // Frames arriving within the bound keep it quiet.
    for _ in 0..6 {
        beat.frame();
        assert!(stalls.recv_timeout(Duration::from_millis(100)).is_err());
    }
    // Silence past the bound is reported, once.
    assert!(stalls.recv_timeout(Duration::from_secs(5)).is_ok());
    assert!(stalls.recv_timeout(Duration::from_millis(450)).is_err());
    watchdog.stop();
}

#[test]
fn a_finished_watch_reports_nothing_although_frames_stop() {
    let (stall, stalls) = mpsc::channel();
    let (watchdog, beat) = Watchdog::start(Duration::from_millis(100), move || {
        let _sent = stall.send(());
    })
    .unwrap();
    beat.frame();
    beat.finish();
    assert!(stalls.recv_timeout(Duration::from_millis(500)).is_err());
    watchdog.stop();
}

#[test]
fn a_stopped_watchdog_reports_nothing() {
    let (stall, stalls) = mpsc::channel();
    let (watchdog, beat) = Watchdog::start(Duration::from_millis(100), move || {
        let _sent = stall.send(());
    })
    .unwrap();
    beat.frame();
    watchdog.stop();
    assert!(stalls.recv_timeout(Duration::from_millis(400)).is_err());
}
