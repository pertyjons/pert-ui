//! What the integration tests share. Each test binary compiles its own copy and
//! uses only some of it, so what it leaves unused is allowed.
#![allow(dead_code)]

use pert_ui::{FontData, FontSource, Runtime, RuntimeError, Viewport};
use pert_ui_mcp::ToolClient;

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

/// Ends the headless loop when the thread that works with it is done, also when
/// it has panicked.
pub struct CloseOnDrop(pub ToolClient);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        // It may have closed already.
        let _ = self.0.request_close();
    }
}
