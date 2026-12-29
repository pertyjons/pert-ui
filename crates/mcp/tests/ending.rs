//! How sessions, the headless loop and its clock end, also when something goes
//! wrong on the way.
use pert_ui::{Capacity, Viewport, component::*, prelude::*};
use pert_ui_mcp::{
    HostKind, ToolClient, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession, run_headless,
};
use serde_json::{Value, json};
use std::{
    future::Future,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
    time::{Duration, Instant},
};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// A component whose update fails while its signal is set.
struct Fragile(ReadSignal<bool>);
impl Component for Fragile {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        match cx.read(&self.0)? {
            true => Err(ApplicationError::from("the disk is full").into()),
            false => Ok(()),
        }
    }
}

struct Fixture {
    ui: Runtime,
    host: ToolHost,
    broken: Signal<bool>,
    count: Signal<i64>,
}

impl Fixture {
    fn new() -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let (broken, count) = (ui.signal(false), ui.signal(3));
        let page = Column::new([
            Element::new("count", IntegerInput::new(count.clone())).with_label("Count"),
            Element::new("fragile", Fragile(broken.read_only())),
        ]);
        ui.mount_tree(Element::new("page", page))?;
        ui.flush(ui.now())?;
        let options = ToolOptions::new("Test", HostKind::Headless)
            .grants(ToolGrants::new().input(true).images(true))
            .call_timeout(Duration::from_secs(10));
        let host = ToolHost::attach(&mut ui, options)?;
        Ok(Self {
            ui,
            host,
            broken,
            count,
        })
    }

    /// Runs the headless loop while `tool` works from another thread. The
    /// second result is how the loop ended.
    fn run(
        &mut self,
        tool: impl FnOnce(&ToolClient) -> Checked + Send + 'static,
    ) -> (Checked, Result<(), RuntimeError>) {
        let client = self.host.client();
        let thread = std::thread::spawn(move || {
            let _close = CloseOnDrop(client.clone());
            tool(&client)
        });
        let ended = run_headless(&mut self.ui, &self.host);
        let done = thread.join().unwrap_or_else(|_| Err("it panicked".into()));
        (done, ended)
    }
}

struct CloseOnDrop(ToolClient);
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        // It may have closed already.
        let _ = self.0.request_close();
    }
}

fn open(client: &ToolClient) -> Checked<ToolSession> {
    Ok(client.open_session(client.grants())?)
}

fn ask(session: &ToolSession, tool: &str, arguments: Value) -> Result<Value, ToolError> {
    Ok(session.call(tool, arguments).wait()?.structured)
}

/// Counts how often it is woken.
#[derive(Default)]
struct Counted(AtomicUsize);
impl Wake for Counted {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// The close is what counts, not what fails beside it. Whoever asked for it is
/// told what was lost.
#[test]
fn a_failing_interface_can_be_closed() -> Checked {
    let failed = |ended: Result<(), RuntimeError>| {
        ended.is_err_and(|error| error.to_string().contains("the disk is full"))
    };
    let mut f = Fixture::new()?;
    f.broken.set(true)?;
    let receipt = f.ui.request_close(&f.ui.primary_window())?;
    assert!(failed(run_headless(&mut f.ui, &f.host)));
    let status = receipt.status();
    assert!(
        matches!(status, PresentationStatus::Failed(_)),
        "{status:?}"
    );

    // In the middle of an order, which has an answer all the same.
    let mut f = Fixture::new()?;
    let broken = f.broken.clone();
    let _interval = f.ui.start_interval(Duration::from_secs(1000), move |ui| {
        broken.set(true)?;
        ui.request_close(&ui.primary_window()).map(drop)
    })?;
    let session = open(&f.host.client())?;
    let tool = std::thread::spawn(move || {
        loop {
            let on = json!({ "paused": true, "advance_ms": 500_000 });
            match ask(&session, "ui_clock", on) {
                // The loop has not begun.
                Err(ToolError::Unsupported) => std::thread::yield_now(),
                Ok(_) => {}
                Err(error) => return error,
            }
        }
    });
    assert!(failed(run_headless(&mut f.ui, &f.host)));
    let error = tool.join().map_err(|_| "it panicked")?;
    assert!(matches!(error, ToolError::Runtime(_)), "{error:?}");
    Ok(())
}

/// As when a window closes.
#[test]
fn closing_saves_what_is_being_edited() -> Checked {
    let mut f = Fixture::new()?;
    let (done, ended) = f.run(|client| {
        let session = open(client)?;
        let field = json!({ "role": "NumberInput", "name": "Count" });
        let field = &ask(&session, "ui_inspect", field)?["components"][0]["id"];
        let steps = json!([
            { "do": "click", "id": field },
            { "do": "key", "key": "Primary+A", "id": field },
            { "do": "text", "id": field, "text": "42" },
        ]);
        ask(&session, "ui_input", json!({ "steps": steps }))?;
        Ok(())
    });
    done?;
    ended?;
    assert_eq!(f.count.get()?, 42);
    Ok(())
}

/// The application's own flush at a later time takes the clock along.
#[test]
fn the_clock_follows_the_application() -> Checked {
    let mut f = Fixture::new()?;
    let jump = f.ui.mailbox(Capacity::new(1)?, |ui, ()| {
        ui.flush(ui.now() + Duration::from_secs(60)).map(drop)
    })?;
    let jump = jump.sender();
    let (done, ended) = f.run(move |client| {
        let session = open(client)?;
        ask(&session, "ui_clock", json!({ "paused": true }))?;
        jump.send(()).map_err(|_| "refused")?;
        let now = || Checked::Ok(ask(&session, "ui_clock", Value::Null)?["runtime_ms"].as_u64());
        let jumped = now()?;
        assert!(jumped >= Some(60_000), "{jumped:?}");
        assert_eq!(now()?, jumped, "it is still stopped");
        let on = ask(&session, "ui_clock", json!({ "advance_ms": 10 }))?;
        assert_eq!(on["advanced_ms"], 10);
        Ok(())
    });
    done?;
    Ok(ended?)
}

/// What is due soon after such a jump is not late by all of it.
#[test]
fn a_timer_after_a_jump_is_in_time() -> Checked {
    let mut f = Fixture::new()?;
    let (tell, due) = std::sync::mpsc::channel();
    let timer = std::rc::Rc::new(std::cell::RefCell::new(None));
    let jump = f.ui.mailbox(Capacity::new(1)?, move |ui, ()| {
        ui.flush(ui.now() + Duration::from_secs(60)).map(drop)?;
        let tell = tell.clone();
        let interval = ui.start_interval(Duration::from_millis(50), move |_| {
            // The test may have what it waited for.
            let _ = tell.send(());
            Ok(())
        })?;
        timer.replace(Some(interval));
        Ok(())
    })?;
    let jump = jump.sender();
    let (done, ended) = f.run(move |_| {
        jump.send(()).map_err(|_| "refused")?;
        // Nothing else wakes the loop meanwhile.
        due.recv_timeout(Duration::from_secs(20))?;
        Ok(())
    });
    done?;
    Ok(ended?)
}

/// The clock stays stopped for the one that still needs it.
#[test]
fn a_clock_runs_when_everybody_who_stopped_it_has_left() -> Checked {
    let mut f = Fixture::new()?;
    let (done, ended) = f.run(|client| {
        let (one, other, looker) = (open(client)?, open(client)?, open(client)?);
        for session in [&one, &other] {
            let stopped = ask(session, "ui_clock", json!({ "paused": true }))?;
            assert_eq!(stopped["paused"], true);
        }
        let paused = || ask(&looker, "ui_clock", Value::Null).map(|clock| clock["paused"].clone());
        other.close();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(paused()?, true);
        // Anybody can let it run.
        let run = ask(&looker, "ui_clock", json!({ "paused": false }))?;
        assert_eq!(run["paused"], false);
        assert_eq!(paused()?, false);
        Ok(())
    });
    done?;
    Ok(ended?)
}

/// An order that was cancelled in time has no part of its effect.
#[test]
fn a_cancelled_order_does_nothing() -> Checked {
    let mut f = Fixture::new()?;
    let (busy, idle) = std::sync::mpsc::channel::<()>();
    let (tell, busy_now) = std::sync::mpsc::channel();
    let block = f.ui.mailbox(Capacity::new(1)?, move |_, ()| {
        // The thread ends as well when the test fails.
        let _ = tell.send(());
        let _ = idle.recv();
        Ok(())
    })?;
    let block = block.sender();
    let (done, ended) = f.run(move |client| {
        let session = open(client)?;
        ask(&session, "ui_info", Value::Null)?;
        block.send(()).map_err(|_| "refused")?;
        busy_now.recv()?;
        let stop = session.call("ui_clock", json!({ "paused": true, "advance_ms": 5000 }));
        // Time for the order to reach the loop, which nothing tells.
        std::thread::sleep(Duration::from_millis(200));
        stop.cancel();
        assert_eq!(stop.wait(), Err(ToolError::Cancelled));
        drop(busy);
        let clock = ask(&session, "ui_clock", Value::Null)?;
        assert_eq!(clock["paused"], false);
        assert!(clock["runtime_ms"].as_u64() < Some(5000), "{clock}");
        Ok(())
    });
    done?;
    Ok(ended?)
}

#[test]
fn a_host_runs_only_its_own_interface() -> Checked {
    let (f, mut other) = (Fixture::new()?, Fixture::new()?);
    // So that a loop that begins all the same ends.
    other.host.client().request_close()?;
    let refused = run_headless(&mut other.ui, &f.host);
    assert_eq!(refused, Err(RuntimeError::ForeignRuntime));
    Ok(())
}

/// Nobody waits for an interface that is gone, also if its host is kept.
#[test]
fn sessions_end_with_the_runtime() -> Checked {
    let mut f = Fixture::new()?;
    let client = f.host.client();
    let session = open(&client)?;
    let wait = session.call("ui_wait", json!({ "name": "Never", "timeout_ms": 50_000 }));
    f.ui.shutdown();
    let started = Instant::now();
    assert_eq!(wait.wait(), Err(ToolError::Closed));
    assert!(started.elapsed() < Duration::from_secs(5));
    let refused = client.open_session(ToolGrants::new());
    assert!(matches!(refused, Err(ToolError::Closed)));
    Ok(())
}

/// A transport can wait for the close beside each request.
#[test]
fn waiting_for_the_close_leaves_nothing_behind() -> Checked {
    let f = Fixture::new()?;
    let session = open(&f.host.client())?;
    let wakes = Arc::new(Counted::default());
    let waker = Waker::from(wakes.clone());
    let mut cx = Context::from_waker(&waker);
    for _ in 0..100 {
        let mut closed = pin!(session.closed());
        assert!(closed.as_mut().poll(&mut cx).is_pending());
    }
    // One of those that were given up would have kept the waker.
    assert_eq!(Arc::strong_count(&wakes), 2);
    let mut closed = pin!(session.closed());
    assert!(closed.as_mut().poll(&mut cx).is_pending());
    assert!(closed.as_mut().poll(&mut cx).is_pending());
    assert!(!session.is_closed());
    session.close();
    assert!(session.is_closed());
    assert_eq!(wakes.0.load(Ordering::Relaxed), 1);
    assert_eq!(closed.as_mut().poll(&mut cx), Poll::Ready(()));
    Ok(())
}

/// A call that is polled wakes its task when it has an outcome, and only then.
#[test]
fn a_pending_call_wakes_its_task() -> Checked {
    let mut f = Fixture::new()?;
    let session = open(&f.host.client())?;
    let wakes = Arc::new(Counted::default());
    let waker = Waker::from(wakes.clone());
    let mut cx = Context::from_waker(&waker);
    let mut answered = pin!(session.call("ui_info", Value::Null));
    let mut cancelled = pin!(session.call("ui_wait", json!({ "name": "Never" })));
    assert!(answered.as_mut().poll(&mut cx).is_pending());
    assert!(cancelled.as_mut().poll(&mut cx).is_pending());
    assert_eq!(wakes.0.load(Ordering::Relaxed), 0);
    cancelled.cancel();
    assert_eq!(wakes.0.load(Ordering::Relaxed), 1);
    assert_eq!(
        cancelled.as_mut().poll(&mut cx),
        Poll::Ready(Err(ToolError::Cancelled))
    );
    let started = Instant::now();
    while wakes.0.load(Ordering::Relaxed) < 2 {
        assert!(started.elapsed() < Duration::from_secs(5));
        f.ui.flush(f.ui.now())?;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(matches!(
        answered.as_mut().poll(&mut cx),
        Poll::Ready(Ok(_))
    ));
    Ok(())
}
