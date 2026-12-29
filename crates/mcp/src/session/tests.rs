use super::*;
use crate::{HostKind, ToolOptions, ticket::Ticket};
use pert_ui::{FontSource, Runtime, RuntimeError, prelude::Container, prelude::Element};
use std::{sync::mpsc::channel, time::Duration};

const LONG: Duration = Duration::from_secs(20);

/// A session, and the ticket of a call with `timeout` that is in it.
struct Fixture {
    _ui: Runtime,
    _host: ToolHost,
    session: ToolSession,
    call: Arc<Slot>,
    ticket: Ticket,
}

impl Fixture {
    fn new(timeout: Duration) -> Result<Self, RuntimeError> {
        let mut ui = Runtime::with_fonts(FontSource::none());
        let part = Element::new("part", Container::new(Element::new("empty", Empty)));
        let root = ui.mount_tree(part)?;
        let host = ToolHost::attach(&mut ui, &root, ToolOptions::new("Test", HostKind::Headless))?;
        let session = host.client().open_session(ToolGrants::new());
        let session = session.map_err(|_| RuntimeError::Closed)?;
        let call = Arc::new(Slot::default());
        let ticket = Ticket::new(&session.shared, &call, Deadline::after(timeout));
        Ok(Self {
            _ui: ui,
            _host: host,
            session,
            call,
            ticket,
        })
    }
}

struct Empty;
impl pert_ui::Component for Empty {
    fn update(&mut self, _: &mut pert_ui::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
}

/// Each on its own, since one of them would hide that another does not work.
#[test]
fn a_request_starts_only_while_its_caller_waits() -> Result<(), RuntimeError> {
    let wanted = Fixture::new(LONG)?;
    assert!(wanted.ticket.start());

    let cancelled = Fixture::new(LONG)?;
    cancelled.call.settle(Err(ToolError::Cancelled));
    assert!(!cancelled.ticket.start());

    let closed = Fixture::new(LONG)?;
    // Not one of the calls that closing would settle.
    closed.session.close();
    assert!(!closed.call.is_settled());
    assert!(!closed.ticket.start());

    let late = Fixture::new(Duration::ZERO)?;
    assert!(!late.ticket.start());
    Ok(())
}

/// A request that is dropped tells by how far it had come what may have
/// happened.
#[test]
fn a_request_without_an_answer_says_whether_it_had_begun() -> Result<(), RuntimeError> {
    let unknown = Err(ToolError::OutcomeUnknown { completed: None });
    let dropped = |timeout, begin: fn(&Ticket)| {
        let fixture = Fixture::new(timeout)?;
        begin(&fixture.ticket);
        let (reply, answer) = channel::<()>();
        drop(reply);
        Ok::<_, RuntimeError>(fixture.ticket.wait(&answer, false))
    };
    assert_eq!(dropped(LONG, |_| ())?, Err(ToolError::Closed));
    assert_eq!(dropped(Duration::ZERO, |_| ())?, Err(ToolError::TimedOut));
    let started = dropped(LONG, |ticket| assert!(ticket.start()))?;
    assert_eq!(started, unknown);
    let finished = dropped(LONG, |ticket| assert!(ticket.start() && ticket.finish()))?;
    assert_eq!(finished, unknown);

    // Breaking off is not being late, also for a tool that only reads.
    let fixture = Fixture::new(LONG)?;
    assert!(fixture.ticket.start());
    let (reply, answer) = channel::<()>();
    drop(reply);
    assert_eq!(fixture.ticket.wait(&answer, true), unknown);
    Ok(())
}

/// A request that has begun, and has little time left.
fn begun() -> Result<Fixture, RuntimeError> {
    loop {
        let fixture = Fixture::new(Duration::from_millis(200))?;
        // On a busy computer the time can be up before this.
        if fixture.ticket.start() {
            return Ok(fixture);
        }
    }
}

#[test]
fn time_that_runs_out_during_a_request_is_told() -> Result<(), RuntimeError> {
    let unknown = ToolError::OutcomeUnknown { completed: None };
    for (harmless, expected) in [(false, unknown), (true, ToolError::TimedOut)] {
        let running = begun()?;
        let (_reply, answer) = channel::<()>();
        assert_eq!(running.ticket.wait(&answer, harmless), Err(expected));
        assert!(!running.ticket.finish());
    }
    // Only the answer is left when the time is up, so it is waited for.
    let finishing = begun()?;
    assert!(finishing.ticket.finish());
    let (reply, answer) = channel();
    let sending = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        reply.send(7)
    });
    assert_eq!(finishing.ticket.wait(&answer, false), Ok(7));
    assert!(sending.join().is_ok_and(|sent| sent.is_ok()));
    Ok(())
}
