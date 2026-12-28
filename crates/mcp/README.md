# pert-ui-mcp

An optional adapter that lets an AI client or another tool look at a running
pert-ui application: find components by role or name, read their values, capture
images and read the interface's own validation. It speaks the Model Context
Protocol (MCP) on standard input and output. It cannot operate the interface
yet, is not published, and its API can still change. The
[plan](../../plans/pert-ui-mcp.md) describes what comes next.

## Try it with the gallery

Build the component gallery with its `mcp` feature:

```sh
cargo build --release -p pert-ui-gallery --features mcp
```

Then tell the MCP client to start one of these commands:

- `target/release/pert-ui-gallery-mcp` runs without a window, which also works
  where there is no display. `--page KEY` opens a page and `--size 1280x800`
  sets the size.
- `target/release/pert-ui-gallery --mcp` opens the gallery in a window.

The gallery closes when its client leaves.

| Tool | What it reports |
|---|---|
| `ui_info` | The application, its windows, the state it exposes, and what the session may do. |
| `ui_inspect` | Components that match a role, name, key, path, window or parent, with value and state, page by page. |
| `ui_capture` | A PNG image of a component, a region or a window. Only when the application grants images. |
| `ui_check` | What validation has found. A release build has none, and says so. |

## In your application

Attach a `ToolHost` to the runtime, grant what tools may do, and start
`serve_stdio`. The crate documentation has complete examples:

```sh
cargo doc -p pert-ui-mcp --open
```

The adapter opens no port. An application that wants to serve the same tools
over HTTP or another transport implements that itself with `ToolClient` and
`ToolSession`, and decides who may connect. With `default-features = false` the
crate leaves out the MCP SDK and Tokio.
[`tests/tool_layer.rs`](tests/tool_layer.rs) uses the tools that way.
