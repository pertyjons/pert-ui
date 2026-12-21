// An Each whose build returns a String; the message names the two kinds of item.
use pert_ui::prelude::*;
use pert_ui::FontSource;
fn main() {
    let ui = Runtime::with_fonts(FontSource::none());
    let tasks = ui.signal(vec!["write".to_owned()]);
    let _ = Each::new(&tasks, Clone::clone, |_, task| task.clone());
}
