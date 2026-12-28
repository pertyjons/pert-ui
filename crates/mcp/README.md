# pert-ui-mcp

An optional adapter that lets an AI client or another tool look at a running
pert-ui application and operate it: find components by role or name, read their
values, capture images, read the interface's own validation, click, drag and
type. It speaks the Model Context Protocol (MCP) on standard input and output. It
is not published, and its API can still change. The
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

| Tool | What it does |
|---|---|
| `ui_info` | Reports the application, its windows, the state it exposes, and what the session may do. |
| `ui_inspect` | Lists components that match a role, name, key, path, window or parent, with value and state, page by page. |
| `ui_diff` | Compares with an earlier `ui_inspect` answer: what changed, appeared, went away, was replaced or was hidden. |
| `ui_capture` | Returns a PNG image of a component, a region or a window, with the controls framed and numbered if wanted. Only when the application grants images. |
| `ui_check` | Reports what validation has found, in the whole interface or in one part, and what is new or resolved since an earlier check. A release build has none, and says so. |
| `ui_hit_test` | Tells what a press would reach at a place, and so what covers a control. |
| `ui_wait` | Waits up to 50 seconds until a component is there, has a value, is gone or has come to rest. |
| `ui_input` | Clicks, hovers, drags, scrolls, presses keys, types text and reveals what is out of view, in up to 20 steps. Can hold a button or a key from one call to the next. Only when the application grants input. |
| `ui_clock` | Stops the clock or moves it on, to look at tooltips, animations and timers without waiting. Only without a window, and when the application grants input. |
| `ui_resize` | Changes the size and scale of the interface. Only without a window, and when the application grants input. |

Each step of `ui_input` names its component by the id that `ui_inspect` gave. It
is refused, and nothing is sent, when the component is gone, disabled, out of
view, covered or blocked by a dialog. The answer describes the component
afterwards. Input can do whatever a user can, including deleting things, and the
application cannot tell the two apart, so grant it only to clients you trust.

With `press`, `move` and `release`, or `key_down` and `key_up`, a client can
look at the interface in the middle of a gesture. What it holds is let go of,
without completing anything, when the client cancels or leaves, after an error,
and after 30 seconds without a step. A person who presses a key or a button
takes over. A person who moves the mouse over the window moves what is held, so
leave the mouse alone meanwhile.

To see what a step led to, inspect first, take the step and then ask `ui_diff`
with the number of the first answer.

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
