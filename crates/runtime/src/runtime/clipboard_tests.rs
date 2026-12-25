use super::*;

struct Memory;
impl crate::Clipboard for Memory {
    fn read_text(&mut self) -> Result<String, crate::ClipboardError> {
        Ok("held".to_owned())
    }
    fn write_text(&mut self, _: &str) -> Result<(), crate::ClipboardError> {
        Ok(())
    }
}

pub(crate) fn for_each_write_phase(
    ui: &mut Runtime,
    mut check: impl FnMut(&mut Runtime, RuntimeError),
) {
    for (phase, error) in [
        (Phase::Update, RuntimeError::WriteDuringUpdate),
        (Phase::Layout, RuntimeError::WriteDuringLayout),
        (Phase::Paint, RuntimeError::WriteDuringPaint),
        (Phase::Inspect, RuntimeError::WriteDuringInspection),
        (Phase::Delivery, RuntimeError::WriteDuringDelivery),
    ] {
        let previous = ui.shared.phase.replace(phase);
        check(ui, error);
        ui.shared.phase.set(previous);
    }
}

#[test]
fn runtime_clipboard_text_is_refused_inside_every_phase_and_from_the_service()
-> Result<(), RuntimeError> {
    let mut ui = crate::text::fonts::test_runtime();
    ui.set_clipboard(Memory)?;
    // Application code holds the runtime only between flushes, so these
    // phases are set directly, as a reentrant path would find them.
    for (phase, error) in [
        (Phase::Update, RuntimeError::WriteDuringUpdate),
        (Phase::Layout, RuntimeError::WriteDuringLayout),
        (Phase::Paint, RuntimeError::WriteDuringPaint),
        (Phase::Inspect, RuntimeError::WriteDuringInspection),
        (Phase::Delivery, RuntimeError::WriteDuringDelivery),
    ] {
        let previous = ui.shared.phase.replace(phase);
        assert_eq!(ui.clipboard_text(), Err(error.clone()));
        assert_eq!(ui.set_clipboard_text("x"), Err(error));
        ui.shared.phase.set(previous);
    }
    // Inside the service, as a reentrant call from it would be.
    {
        let _service = ui.shared.clipboard.borrow_mut();
        assert_eq!(ui.clipboard_text(), Err(RuntimeError::BorrowConflict));
        assert_eq!(
            ui.set_clipboard_text("x"),
            Err(RuntimeError::BorrowConflict)
        );
    }
    assert_eq!(ui.clipboard_text()?, "held");
    Ok(())
}
