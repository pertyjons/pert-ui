//! Work a flush queues for itself: settled before the flush returns, and never
//! due where nothing can serve it.
use pert_ui_runtime::testing::HostIntegration;
use pert_ui_runtime::{
    CommandScope, CommandSource, CommandStatus, RuntimeError, TextCommand, TextCommandOutcome,
    component::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;
const TICK: Duration = Duration::from_millis(1);

/// Two rows of 50 pixels that swap places when the signal is set.
struct Rows {
    children: Vec<Element>,
    swapped: ReadSignal<bool>,
    now: bool,
}
impl Component for Rows {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.now = cx.read(&self.swapped)?;
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([100, 100]))
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        let [first, second] = if self.now { [50.0, 0.0] } else { [0.0, 50.0] };
        cx.place(0, Rect::new(0.0, first, 100.0, 50.0)?)?;
        cx.place(1, Rect::new(0.0, second, 100.0, 50.0)?)
    }
}

type Target = Rc<RefCell<Option<WidgetId>>>;

/// Requests a text command for its target when the pointer enters it, and
/// passes a received command on to the target `forwards` times.
struct Hovered {
    target: Target,
    forwards: Rc<Cell<u32>>,
    received: Rc<Cell<u32>>,
}
impl Hovered {
    fn request(&self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        match self.target.borrow().as_ref() {
            Some(target) => cx.request_text_command(target, TextCommand::SelectAll),
            None => Ok(()),
        }
    }
}
impl Component for Hovered {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if hovered {
            assert_eq!(self.request(cx), Ok(()));
        }
    }
    fn text_command(
        &mut self,
        cx: &mut EventContext,
        _: TextCommand,
    ) -> Result<TextCommandOutcome, RuntimeError> {
        self.received.set(self.received.get() + 1);
        if self.forwards.get() > 0 {
            self.forwards.set(self.forwards.get() - 1);
            self.request(cx)?;
        }
        Ok(TextCommandOutcome::Handled)
    }
}

/// A text command requested by the hover a new layout causes, after the flush
/// delivered its earlier ones, belongs to the same flush, as do the commands
/// its delivery requests.
#[test]
fn a_flush_delivers_text_commands_its_own_hover_refresh_requests() -> TestResult {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let swapped = ui.signal(false);
    let (target, received) = (Target::default(), Rc::new(Cell::new(0)));
    let forwards = Rc::new(Cell::new(0));
    let row = |key: &'static str, target: Target| {
        Element::new(
            key,
            Hovered {
                target,
                forwards: forwards.clone(),
                received: received.clone(),
            },
        )
    };
    let rows = ui.mount_tree(Element::new(
        "rows",
        Rows {
            children: vec![
                row("first", Target::default()),
                row("second", target.clone()),
            ],
            swapped: swapped.read_only(),
            now: false,
        },
    ))?;
    ui.flush(Duration::ZERO)?;
    ui.pointer_input(PointerEvent::new(
        Point::new(50.0, 25.0)?,
        PointerKind::Move,
    ))?;
    ui.flush(Duration::ZERO)?;
    *target.borrow_mut() = ui.find(&rows, &["second"])?;
    forwards.set(3);
    swapped.set(true)?;
    let report = ui.flush(TICK)?;
    assert_eq!(received.get(), 4, "the request and three it led to");
    assert_eq!(report.next_deadline, None);
    ui.paint()?;
    Ok(())
}

/// Requests for other components are served by the flush of a shown window, so while
/// every window is hidden they do not keep the application due; they are due
/// again once one is shown.
#[test]
fn hidden_windows_leave_text_commands_undue_until_one_is_shown() -> TestResult {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let received = Rc::new(Cell::new(0));
    let id = ui.mount_tree(Element::new(
        "target",
        Hovered {
            target: Target::default(),
            forwards: Rc::default(),
            received: received.clone(),
        },
    ))?;
    ui.flush(Duration::ZERO)?;
    ui.event(&id, |cx| {
        cx.request_text_command(&id, TextCommand::SelectAll)
    })??;
    HostIntegration::set_window_visible(&mut ui, false)?;
    HostIntegration::flush_windows(&mut ui, TICK)?;
    assert_eq!(HostIntegration::application_deadline(&ui), None);
    assert_eq!(received.get(), 0);
    HostIntegration::set_window_visible(&mut ui, true)?;
    assert_eq!(HostIntegration::application_deadline(&ui), Some(TICK));
    HostIntegration::flush_windows(&mut ui, TICK * 2)?;
    assert_eq!(HostIntegration::application_deadline(&ui), None);
    assert_eq!(received.get(), 1);
    Ok(())
}

/// A command waiting when every window hides finishes in the next
/// `flush_windows`, refused because its window is hidden, so a host that only calls that never spins on it.
#[test]
fn hidden_windows_still_finish_waiting_commands() -> TestResult {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let id = ui.mount_tree(Element::new(
        "target",
        Hovered {
            target: Target::default(),
            forwards: Rc::default(),
            received: Rc::default(),
        },
    ))?;
    let runs = Rc::new(Cell::new(0));
    let count = runs.clone();
    let command = ui.register_command(
        "Count",
        CommandScope::Application,
        Vec::new(),
        move |_, _| {
            count.set(count.get() + 1);
            Ok(())
        },
    )?;
    ui.flush(Duration::ZERO)?;
    let context = ui.command_context(CommandSource::Programmatic);
    let receipt = ui.event(&id, |cx| cx.invoke_command(&command, context))??;
    HostIntegration::set_window_visible(&mut ui, false)?;
    HostIntegration::flush_windows(&mut ui, TICK)?;
    assert_eq!(
        receipt.status(),
        CommandStatus::Finished(Err(RuntimeError::StaleCommandTarget))
    );
    assert_eq!(runs.get(), 0);
    assert_eq!(HostIntegration::application_deadline(&ui), None);
    Ok(())
}

/// Application work that fails while every window is hidden is reported by
/// `flush_windows`, not by the receipt of a command waiting beside it.
#[test]
fn a_waiting_command_does_not_take_the_services_error() -> TestResult {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let id = ui.mount_tree(Element::new(
        "target",
        Hovered {
            target: Target::default(),
            forwards: Rc::default(),
            received: Rc::default(),
        },
    ))?;
    let command =
        ui.register_command("Idle", CommandScope::Application, Vec::new(), |_, _| Ok(()))?;
    ui.flush(Duration::ZERO)?;
    let context = ui.command_context(CommandSource::Programmatic);
    let receipt = ui.event(&id, |cx| cx.invoke_command(&command, context))??;
    let _task = ui.defer(|_| Err(RuntimeError::Exhausted))?;
    HostIntegration::set_window_visible(&mut ui, false)?;
    assert_eq!(
        HostIntegration::flush_windows(&mut ui, TICK).map(|_| ()),
        Err(RuntimeError::Exhausted)
    );
    assert_eq!(receipt.status(), CommandStatus::Pending);
    HostIntegration::flush_windows(&mut ui, TICK)?;
    assert!(matches!(receipt.status(), CommandStatus::Finished(_)));
    Ok(())
}
