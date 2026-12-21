// A fixed value where `ReadSignal::combine` takes a binding.
use pert_ui::prelude::*;
use pert_ui::FontSource;
fn main() {
    let ui = Runtime::with_fonts(FontSource::none());
    let count = ui.signal(1_u32);
    let _ = ReadSignal::combine((&count, 3_u32), |(n, m)| n + m);
}
