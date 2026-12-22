//! Native entry point for the live mixer example.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    pert_ui_example_live_mixer::run_cli()
}
