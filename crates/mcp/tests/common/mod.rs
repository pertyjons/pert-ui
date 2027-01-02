//! What the integration tests share. Each test binary compiles its own copy and
//! uses only some of it, so what it leaves unused is allowed.
#![allow(dead_code)]

use pert_ui::{
    ApplicationError, Component, FontData, FontSource, ReadSignal, Runtime, RuntimeError, Viewport,
    component::UpdateContext,
};
use pert_ui_mcp::{ToolCall, ToolClient, ToolError, ToolSession};
use serde_json::Value;
use std::time::Duration;

/// A runtime with the Noto fonts and a window of this size in logical pixels.
pub fn runtime(width: f32, height: f32, scale: f64) -> Result<Runtime, RuntimeError> {
    let fonts = FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?;
    let ui = Runtime::with_fonts(fonts);
    ui.set_viewport(Viewport::new(width, height, scale)?)?;
    Ok(ui)
}

/// A session that may do all that the host offers.
pub fn open(client: &ToolClient) -> Result<ToolSession, ToolError> {
    client.open_session(client.grants())
}

/// Calls a tool of an interface that runs on another thread.
pub fn ask(session: &ToolSession, tool: &str, arguments: Value) -> Result<Value, ToolError> {
    Ok(session.call(tool, arguments).wait()?.structured)
}

/// Answers `call` by running `flush` by hand until it has an outcome.
pub fn answer(
    mut call: ToolCall,
    mut flush: impl FnMut() -> Result<(), RuntimeError>,
) -> Result<Result<Value, ToolError>, RuntimeError> {
    loop {
        flush()?;
        if let Some(result) = call.try_result() {
            return Ok(result.map(|output| output.structured));
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// A component whose update fails while its signal is set.
pub struct Fragile(pub ReadSignal<bool>);

impl Component for Fragile {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        match cx.read(&self.0)? {
            true => Err(ApplicationError::from("the disk is full").into()),
            false => Ok(()),
        }
    }
}

/// Ends the headless loop when the thread that works with it is done, also when
/// it has panicked.
pub struct CloseOnDrop(pub ToolClient);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        // It may have closed already.
        let _ = self.0.request_close();
    }
}
