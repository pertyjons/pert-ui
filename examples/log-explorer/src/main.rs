//! Native entry point for the log explorer example.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    pert_ui_example_log_explorer::run_cli()
}
