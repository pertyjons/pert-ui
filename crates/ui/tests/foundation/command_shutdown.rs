//! A command that shuts the runtime down keeps its own error.
use pert_ui::*;

fn runtime() -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0).unwrap())
        .unwrap();
    ui
}

#[test]
fn a_command_that_shuts_down_keeps_its_own_error() {
    let mut ui = runtime();
    ui.mount_tree(Element::new("label", Label::new("Content")))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let command = ui
        .register_command("Quit", CommandScope::Application, vec![], |ui, _| {
            ui.shutdown();
            Err(ApplicationError::from("save failed").into())
        })
        .unwrap();
    let context = ui.command_context(CommandSource::Programmatic);
    let error = ui.invoke_command(&command, context).unwrap_err();
    assert!(
        matches!(&error, RuntimeError::Application(cause) if cause.to_string() == "save failed"),
        "{error:?}"
    );
}

#[test]
fn a_key_command_that_shuts_down_keeps_its_own_error() {
    let mut ui = runtime();
    ui.mount_tree(Element::new("label", Label::new("Content")))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    ui.register_command(
        "Quit",
        CommandScope::Application,
        vec![KeyChord::new(
            CommandKey::Named(KeyCode::F9),
            Modifiers::default(),
        )],
        |ui, _| {
            ui.shutdown();
            Err(ApplicationError::from("save failed").into())
        },
    )
    .unwrap();
    let error = ui
        .command_key_input(CommandKeyInput::new(
            KeyCode::F9,
            KeyAction::Press,
            CommandKey::Named(KeyCode::F9),
        ))
        .unwrap_err();
    assert!(
        matches!(&error, RuntimeError::Application(cause) if cause.to_string() == "save failed"),
        "{error:?}"
    );
}
