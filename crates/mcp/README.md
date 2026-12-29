# pert-ui-mcp

Lets an AI client look at a running pert-ui application and operate it, over the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP). The client finds
components by role or name, reads their values, captures images, reads the
interface's own validation, clicks, drags and types. The application can add
tools of its own, such as one that opens a project.

The crate is optional: an application without it has no MCP code. It is not
published, and its API can still change. The [plan](../../plans/pert-ui-mcp.md)
describes what comes next.

- [Try it with the gallery](#try-it-with-the-gallery)
- [How it works](#how-it-works)
- [The tools](#the-tools)
- [Add it to your application](#add-it-to-your-application)
- [Add tools of your own](#add-tools-of-your-own)
- [What a client may do](#what-a-client-may-do)
- [When a call fails](#when-a-call-fails)
- [Another transport than stdio](#another-transport-than-stdio)

## Try it with the gallery

Build the component gallery with its `mcp` feature:

```sh
cargo build --release -p pert-ui-gallery --features mcp
```

Then tell the MCP client to start one of these commands:

- `target/release/pert-ui-gallery --mcp` opens the gallery in a window.
- `target/release/pert-ui-gallery-mcp` runs without a window, which also works
  where there is no display. `--page KEY` opens a page and `--size 1280x800`
  sets the size.

Many clients read a configuration like this one, with the full path:

```json
{
  "mcpServers": {
    "pert-ui-gallery": {
      "command": "/path/to/pert-ui/target/release/pert-ui-gallery",
      "args": ["--mcp"]
    }
  }
}
```

The client starts the gallery, which closes when the client leaves. Then ask for
something like "open the plot page and read the points of the curve".

## How it works

```text
MCP client ── stdin/stdout ── stdio thread ── one thread per call ── UI thread
                              serve_stdio     ToolSession            ToolHost
```

The client starts the application as a process of its own and talks to it on
standard input and output. No port is opened.

- `ToolHost` belongs to the UI thread. The application attaches it to its
  `Runtime` and says what tools may do. When it is dropped, or the runtime shuts
  down, every session closes.
- `ToolSession` is one client's use of the tools. `serve_stdio` opens one. The
  tools it offers stay the same for as long as it is open.
- Each call waits on a thread of its own while the UI thread answers in one of
  its flushes. The application goes on as usual meanwhile. At most
  `ToolHost::MAX_CALLS` calls run at once.

A typical exchange: `ui_info` tells what the application is, `ui_inspect` finds
a slider and gives its id, `ui_input` drags it by that id and answers with its new
value, and `ui_capture` shows how it looks.

## The tools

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

The gallery adds two of its own:

| Tool | What it does |
|---|---|
| `gallery_pages` | Lists the pages with their keys, titles and what they show. |
| `gallery_open_page` | Opens the page with a key. Only in a session with input. |

### Sending input

Most steps of `ui_input` name their component by the id that `ui_inspect` gave.
Such a step is refused when the component is gone. The pointer needs it in view,
not covered or blocked by a dialog, and not disabled if the step would press it.
Keys and text go to what has the focus, wherever that is, and are refused when the
component they name does not have it. A refused step has pressed and typed
nothing, though the pointer may have moved there. The error `input_stopped` says
instead that a step was cut short, such as a double click whose first click took
the control away. `reveal` brings a component into view first. An id follows its
component into another window. The answer describes the component afterwards.

With `press`, `move` and `release`, or `key_down` and `key_up`, a client can
look at the interface in the middle of a gesture:

```json
{ "steps": [{ "do": "press", "id": 12 }, { "do": "move", "by": [40, 0] }] }
```

Then, after a `ui_capture`:

```json
{ "steps": [{ "do": "release" }] }
```

What the client holds is let go of, without completing anything, when it cancels
or leaves, after a step that fails or stops halfway, and after 30 seconds without
a step. A step that is merely refused keeps the hold. A person who presses a key
or a button takes over: the client's next step is refused as `interrupted`, and
the person presses once more for what they wanted. A person who moves the mouse
over the window moves what is held, so leave the mouse alone meanwhile.

### Seeing what changed

To see what a step led to, inspect first, take the step and then ask `ui_diff`
with the number of the first answer. A field that is `null` in a difference was
missing on that side.

A meter or another live reading can stand still while it is out of view, so
`reveal` it before reading it.

## Add it to your application

Make the crate an optional dependency behind a feature of your own, so that
ordinary builds do without it:

```toml
[features]
mcp = ["dep:pert-ui-mcp"]

[dependencies]
pert-ui-mcp = { path = "../pert-ui/crates/mcp", optional = true }
```

A page in a web browser has no standard input or output, and the `stdio` feature
does not compile for `wasm32`. Leave `mcp` out of web builds, as the web gallery
does.

### In a window

Attach a `ToolHost` once the interface is mounted, and return it from the
initializer of `App`, which keeps it for as long as the application runs. A flag
decides whether this run serves a client:

```rust,no_run
use pert_ui::{App, prelude::*};
use pert_ui_mcp::{HostKind, OnDisconnect, ToolGrants, ToolHost, ToolOptions, serve_stdio};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let with_mcp = std::env::args().any(|argument| argument == "--mcp");
    App::new("Mixer", move |ui| {
        let root = ui.mount_tree(Element::new("title", Label::new("Mixer")))?;
        let host = with_mcp.then(|| offer_tools(ui, &root)).transpose()?;
        Ok(host)
    })
    .run()?;
    Ok(())
}

fn offer_tools(ui: &mut Runtime, root: &WidgetId) -> Result<ToolHost, RuntimeError> {
    let grants = ToolGrants::new().images(true).input(true);
    let options = ToolOptions::new("Mixer", HostKind::Native).grants(grants);
    let host = ToolHost::attach(ui, root, options)?;
    // Add tools of your own here, before the server opens its session.
    serve_stdio(&host.client(), grants, OnDisconnect::CloseApplication)
        .map_err(ApplicationError::new)?;
    Ok(host)
}
```

Call `serve_stdio` once. From then on, standard output carries the protocol:
print to standard error instead, since anything else breaks the connection.
`OnDisconnect::CloseApplication` asks the application to close when the client
leaves, which suits one that the client started. Keep the `StdioServer` it returns
if you want to know why the server ended.

### Without a window

`run_headless` is an event loop for tests, servers and other places without a
display. It draws with the CPU renderer. `ui_clock` and `ui_resize` work only here:

```rust,no_run
use pert_ui::{Viewport, prelude::*};
use pert_ui_mcp::{
    HostKind, OnDisconnect, ToolGrants, ToolHost, ToolOptions, run_headless, serve_stdio,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(1280.0, 800.0, 1.0)?)?;
    let root = ui.mount_tree(Element::new("title", Label::new("Mixer")))?;

    let grants = ToolGrants::new().images(true).input(true);
    let options = ToolOptions::new("Mixer", HostKind::Headless).grants(grants);
    let host = ToolHost::attach(&mut ui, &root, options)?;
    let server = serve_stdio(&host.client(), grants, OnDisconnect::CloseApplication)?;
    run_headless(&mut ui, &host)?;
    // The server ends with the host.
    drop(host);
    server.join()?;
    ui.shutdown();
    Ok(())
}
```

The gallery does both in [`mcp.rs`](../../apps/gallery/src/mcp.rs).

### Telling about the application's state

`ToolHost::set_application` lets `ui_info` report what the interface may not show,
such as the open document or whether it is saved.

## Add tools of your own

The tools above know what the interface shows, not what it is about. Add your own
for what a client could not find out from the interface, or for what takes many
steps there. An `ApplicationTool` has a name, a description and a function:

```rust
use pert_ui::prelude::*;
use pert_ui_mcp::{ApplicationTool, ToolDefinitionError, ToolHost};
use serde_json::json;

fn add_tools(host: &ToolHost, tempo: Signal<u64>) -> Result<(), ToolDefinitionError> {
    let current = tempo.clone();
    let song = ApplicationTool::new(
        "mixer_song",
        "Reports the tempo of the song in beats per minute.",
        move |_, _| Ok(json!({ "bpm": current.get()? })),
    )
    .read_only(true);

    let set_tempo = ApplicationTool::new(
        "mixer_set_tempo",
        "Sets the tempo of the song.",
        move |_, arguments| {
            let bpm = arguments["bpm"].as_u64();
            let bpm = bpm.filter(|bpm| (20..=300).contains(bpm));
            let bpm = bpm.ok_or(ApplicationError::from("`bpm` must be from 20 to 300"))?;
            tempo.set(bpm)?;
            Ok(json!({ "bpm": bpm }))
        },
    )
    .input_schema(json!({
        "type": "object",
        "properties": { "bpm": { "type": "integer", "minimum": 20, "maximum": 300 } },
        "required": ["bpm"],
        "additionalProperties": false,
    }));

    host.add_tool(song)?;
    host.add_tool(set_tempo)
}
```

Call it between `ToolHost::attach` and `serve_stdio`. A session has the tools that
were there when it opened.

**Name and description.** They are all an AI client has to go by. Say what the
tool does, when to use it and what to do next. Start the name with that of the
application, since a client can have tools from several. Names have up to 64 ASCII
letters, digits, `_` and `-`, and may not start with `ui_`.

**The function** runs on the UI thread with the `Runtime`, so it can use signals,
reveal components and open dialogs. The interface stands still until it returns.
For long work, start it on another thread, answer at once, and offer another tool
that tells how far it has come.

**Arguments** arrive as a JSON object. A call without a name that the schema
requires is refused before the function runs, and so is one with an unknown name
when `additionalProperties` is `false`. The function must check the types and
values itself: the schema tells the client what to send, but does not hold it to
that. A tool without a schema takes no arguments.

**The answer** is JSON. Anything but an object is wrapped as `{"result": …}`,
since MCP wants an object.

**Errors** reach the client as text and disturb nothing else. Write what to do
instead, as in "there is no such page; `gallery_pages` lists them".

**Reading or changing.** Only sessions with input get a tool that may change
something, which is what a tool counts as at first. Say `read_only(true)` for one
that leaves everything as it is, and every session gets it.

## What a client may do

`ToolGrants` limits it, and starts from nothing but reading:

| Grant | Gives |
|---|---|
| none | Names, values, geometry and validation, and your tools that only read. |
| `images` | `ui_capture`, which shows whatever the window shows. |
| `input` | `ui_input`, and your tools that change something. Without a window also `ui_clock` and `ui_resize`. |

The application sets the most that anyone may have in `ToolOptions::grants`, and
each session asks for that or less. A tool that a session may not use is not in
its list.

- Input can do whatever a user can, including deleting things, and the application
  cannot tell the two apart. Grant it only to clients you trust.
- Text in a control that conceals it, such as a password, is never reported by the
  tools here. An image or a name can still show what is private, and your own tools
  answer whatever you let them.
- Text from the interface may have been written by anyone. The server tells the
  client to treat it as data and not as instructions, but cannot make it do so.

## When a call fails

The client gets an error with a `code` that stays the same and a `message` to
read. Those that need some thought:

| Code | Meaning |
|---|---|
| `timed_out` | The interface did not answer in time, ten seconds unless `ToolOptions::call_timeout` says otherwise. Nothing was changed. |
| `outcome_unknown` | The work had begun, but did not finish in time. Look at the interface before trying again. |
| `cancelled`, `closed` | The client gave up, or the session ended. Work that had begun may still have been done. |
| `busy`, `input_in_use` | Too many calls at once, or another one is sending input. Try again. |
| `invalid_arguments` | An argument is missing, unknown or of the wrong kind. The message names it. |
| `application` | One of the application's own tools refused. The message is the application's. |

## Another transport than stdio

The crate opens no port. An application that wants to serve the same tools over
HTTP or another transport implements that itself with `ToolClient` and
`ToolSession`, and decides who may connect. With `default-features = false` the
crate leaves out the MCP SDK and Tokio.
[`tests/tool_layer.rs`](tests/tool_layer.rs) uses the tools that way, and the crate
documentation lists the duties of such a transport:

```sh
cargo doc -p pert-ui-mcp --open
```
