// A plain String passed to set_clipboard.
use pert_ui::host::HostIntegration;
use pert_ui::prelude::*;
use pert_ui::FontSource;
fn main() -> Result<(), RuntimeError> { let mut ui = Runtime::with_fonts(FontSource::none()); ui.set_clipboard(String::new())?; Ok(()) }
