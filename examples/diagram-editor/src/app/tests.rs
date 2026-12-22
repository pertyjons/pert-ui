use super::*;

#[test]
fn queued_failure_reaches_the_status_line() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(crate::noto_fonts());
    let command = ui.register_command("Fail", CommandScope::Application, vec![], |_, _| {
        Err(RuntimeError::Exhausted)
    })?;
    let editor = Editor::new(&ui, sample())?;
    let line = CommandStatusLine::new(&editor);
    let receipts = line.receipts.clone();
    let mut report = line.report();
    let button = ui.mount_tree(Element::new("target", Button::new("Target", |_| Ok(()))))?;
    ui.mount_tree(Element::new("line", line))?;
    ui.flush(std::time::Duration::ZERO)?;
    ui.event(&button, |cx| {
        let receipt = cx.invoke_command(&command, cx.command_context(CommandSource::Menu))?;
        assert_eq!(receipt.status(), CommandStatus::Pending);
        report(cx, receipt)
    })??;
    ui.flush(std::time::Duration::ZERO)?;
    assert!(receipts.get()?.is_empty());
    let label = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "text")
        .unwrap();
    assert_eq!(
        label.details.properties.get("text"),
        Some(&pert_ui::InspectValue::Text(format!(
            "Command failed: {}",
            RuntimeError::Exhausted
        )))
    );
    Ok(())
}
