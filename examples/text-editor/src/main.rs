//! Native entry point for the text editor example.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    pert_ui_example_text_editor::run_cli()
}
