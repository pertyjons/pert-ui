// A one-element tuple where `ReadSignal::combine` takes 2 to 12 bindings.
use pert_ui::prelude::*;
use pert_ui::FontSource;
fn main() {
    let ui = Runtime::with_fonts(FontSource::none());
    let count = ui.signal(1_u32);
    let _ = ReadSignal::combine((&count,), |(n,)| *n);
}
