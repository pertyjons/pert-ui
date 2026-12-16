# Standalone example applications

Each directory is a separate, unpublished Cargo package in the workspace.
Run these commands from the repository root. Each application chooses its
own features and uses the public libraries.

| Application | Run | Demonstrates |
|---|---|---|
| [Text editor](text-editor/) | `cargo run -p pert-ui-example-text-editor` | Editing a file, find and go to line, background I/O, selection feedback and close confirmation |
| [Interval editor](interval-editor/) | `cargo run -p pert-ui-example-interval-editor` | A custom component that moves and resizes intervals on rows, used for an arrangement and for the notes inside its patterns, with playback |

The [gallery](../apps/gallery/) showcases individual components. The
[facade examples](../crates/pert-ui/examples/) ship with the library.
