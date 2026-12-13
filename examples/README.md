# Standalone example applications

Each directory is a separate, unpublished Cargo package in the workspace.
Run these commands from the repository root. Each application chooses its
own features and uses the public libraries.

| Application | Run | Demonstrates |
|---|---|---|
| [Text editor](text-editor/) | `cargo run -p pert-ui-example-text-editor` | Editing a file, background I/O, selection feedback and close confirmation |

The [gallery](../apps/gallery/) showcases individual components. The
[facade examples](../crates/pert-ui/examples/) ship with the library.
