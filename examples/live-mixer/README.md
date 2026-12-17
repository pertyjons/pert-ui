# Live mixer

A mixer panel over a simulated audio engine on its own thread.

```sh
cargo run --release --locked -p pert-ui-example-live-mixer
```

Change gains and mutes while the meters follow the engine. The toolbar shows
when the engine is behind, and **Retry** delivers the edits it did not
receive. Undo and reset also work during a drag, and the layout can be saved
and restored.

## How it works

Everything is in [main.rs](src/main.rs). Commands reach the engine through a
bounded queue that never blocks the UI, levels come back through a
`series_bridge`, and a full or stopped engine faults the parameter, which
keeps its outcome. The engine is an ordinary thread and makes no real-time
claim.

Run the deterministic session without a window with
`cargo run --locked -p pert-ui-example-live-mixer -- --headless`.
