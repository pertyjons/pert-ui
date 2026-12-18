# Log explorer

An explorer for a log of hundreds of thousands of lines.

```sh
cargo run --release --locked -p pert-ui-example-log-explorer
```

The application generates a log in the system's temporary folder, opens it and
removes it at exit. `-- --lines N` sets its length, by default 50,000. Filter
by text, level and source, sort the tables, follow a live tail, detach the
Errors view into its own window and copy the selected lines with Ctrl+C
(Command+C on macOS).

## How it works

- [main.rs](src/main.rs) lists what the example shows and starts the window.
- [model.rs](src/model.rs) has the log entries, the line parser and the
  generator.
- [app.rs](src/app.rs) builds two bounded tables and a tree over one
  application-owned store, loads batches on a worker and runs the live tail.
  `TableSort::apply` reverses both the column comparison and its line ID
  tie-break when sorting in descending order.
- [session.rs](src/session.rs) drives the application without a window and
  checks that the mounted counts stay bounded. Run
  `cargo run --locked -p pert-ui-example-log-explorer -- --headless`.
