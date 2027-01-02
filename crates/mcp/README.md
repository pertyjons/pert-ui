# pert-ui-mcp

Lets an AI client look at a running pert-ui application and operate it, over the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP). The client finds
components by role or name, reads their values, captures images, reads the
interface's own validation, clicks, drags and types. The application can add
tools of its own, such as one that opens a project.

The crate is optional: an application without it has no MCP code. It has the same
version as `pert-ui` and follows its
[compatibility policy](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/api-policies.md#public-compatibility-policy),
so its API can change in a new minor version before 1.0.

It has been used with native windows on Linux only. Its tests, which need no
window, also run on Windows and macOS.

- [Try it with the gallery](#try-it-with-the-gallery)
- [How it works](#how-it-works)
- [The tools](#the-tools)
- [Add it to your application](#add-it-to-your-application)
- [Add tools of your own](#add-tools-of-your-own)
- [What a client may do](#what-a-client-may-do)
- [When a call fails](#when-a-call-fails)
- [Another transport than stdio](#another-transport-than-stdio)

## Try it with the gallery

Build the component gallery with its `mcp` feature, in a checkout of the
[repository](https://github.com/pertyjons/pert-ui):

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
something like "open the Level & trace page and read the points of the plot".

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
- Each call has a thread of its own, which waits while the UI thread does what
  needs the interface, most often in a flush. The application goes on as usual
  meanwhile. Never wait for a call on the UI thread, since it would wait for
  itself. At most `ToolHost::MAX_CALLS` calls, eight, run at once over all
  sessions.

A typical exchange: `ui_info` tells what the application is, `ui_inspect` finds
a slider and gives its id, `ui_input` drags it by that id and answers with its new
value, and `ui_capture` shows how it looks.

## The tools

| Tool | What it does |
|---|---|
| `ui_info` | Reports the application, its windows, the state it exposes, and what the session may do. A window is not `visible` when the application knows that it is hidden; Wayland does not tell when it is minimized or covered. |
| `ui_inspect` | Lists components that match a role, name, key, path, window or parent, with value and state, page by page. |
| `ui_diff` | Compares with an earlier `ui_inspect` answer: what changed, appeared, went away, was replaced or was hidden. |
| `ui_capture` | Returns a PNG image of a component, a region or a window, with the controls framed and numbered if wanted. Only in a session with images. |
| `ui_check` | Reports what validation has found and what does not fit where it is shown, in the whole interface or in one part, and what is new or resolved since an earlier check. A release build has no validation, and says so. |
| `ui_hit_test` | Tells what a press would reach at a place, and so what covers a control. |
| `ui_wait` | Waits until a component is there, has a value, is gone or has come to rest: five seconds unless the client asks for more, at most 50. Then it looks a last time and answers `met: false` if nothing has come. |
| `ui_input` | Clicks, hovers, drags, scrolls, presses keys, types text, sets a slider or number field to an exact number and reveals what is out of view, in up to 20 steps. Can hold a button or a key from one call to the next. Only in a session with input. |
| `ui_clock` | Stops the clock or moves it on, to look at tooltips, animations and timers without waiting. Only without a window, in a session with input. |
| `ui_resize` | Changes the size and scale of the interface. Only without a window, in a session with input. |

The gallery adds two of its own:

| Tool | What it does |
|---|---|
| `gallery_pages` | Lists the pages with their keys, titles and what they show. |
| `gallery_open_page` | Opens the page with a key. Only in a session with input. |

### Finding a tab or a row

A tab, a menu row or a button in a tool-window bar is often drawn by one component,
as an item of it. `ui_inspect` with `{"name_contains": "analy"}` then answers with the
tab bar and `"matching_items": [{"index": 2, "name": "Analyze"}]`, and `ui_input` clicks
it with `{"do": "click", "id": 12, "item": 2}`. `name` finds a component by its own name
only.

`key`, `path`, `id` and `focused` find a component also while it is hidden, for
example in a tab that is not open, and say `"placement": "hidden"`. Without any of
them, what is hidden is left out unless `hidden` is `true`.

### Sending input

Most steps of `ui_input` name their component by the id that `ui_inspect` gave.
Such a step is refused when the component is gone, or disabled unless the step
only hovers or reveals. The pointer needs it in view, and not covered or blocked
by a dialog. `at` and `to` are parts of the component's width and height, from 0 to
1, not pixels.

Keys and text go to what has the focus. A step that names a component with `id` is
refused when that one does not have it. Without `id` they go to the window that
`window` names, or to the main window, so name one of them for an editor in another
window. `text` types
characters and `key` presses a key, so digits for a number field go in `text`,
followed by `Enter`. `set_value` gives a slider, a knob or a number field an exact
number at once, without the focus; `reveal` one whose `placement` is `hidden`
first. A refused step has pressed and typed nothing,
though the pointer may have moved there. The error `input_stopped` says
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
a step unless `ToolOptions::hold_timeout` says otherwise. A step that is merely
refused keeps the hold, but not one that the interface did not take in time, which
is refused as `expired`. A person who presses a key
or a button takes over: the client's next step is refused as `interrupted`, and
the person presses once more for what they wanted. A person who moves the mouse
over the window moves what is held, so leave the mouse alone meanwhile.

### What does not fit

`ui_check` also looks for these, in a release build too:

| Code | Meaning |
|---|---|
| `cut_off` | A control is partly or wholly out of view, and nothing scrolls to the rest. The second component, if there is one, is where it was cut. |
| `text_overflows` | A label's text is larger than its box, so a part of it is cut off or outside. |
| `shortened_text` | A text ends in an ellipsis. This is often intended, so it is listed only with `advisories`. |

A component of your own that scrolls should offer the action `Scroll` in its
semantics while there is more to scroll to, as the built-in ones do. Otherwise what
it has scrolled away counts as cut off. So does what is in a floating window that is
partly outside its layer.

Some things are not judged: what a component draws itself, a label that something
around it cuts off, and content that is too wide for something that only scrolls up
and down. A control that a built-in layout hides for lack of room, such as the actions
of a narrow tool window, is not reported either.

### Seeing what changed

To see what a step led to, inspect first, take the step and then ask `ui_diff`
with the number of the first answer. A field that is `null` in a difference was
missing on that side.

A meter or another live reading can stand still while it is out of view, so
`reveal` it before reading it.

## Add it to your application

```toml
[dependencies]
pert-ui = "0.4"
pert-ui-mcp = "0.4"
# For tools of your own.
serde_json = "1"
# Only for the fonts of the example without a window.
pert-ui-noto = "0.4"
```

Take both from the same place. To Cargo, a `pert-ui` from Git or a checkout is
another package than the one on crates.io, and its `Runtime` does not fit.

### In a window

Attach a `ToolHost` in the initializer of `App` and return it from there, which
keeps it for as long as the application runs. It covers whatever is mounted, also
when the application replaces its interface later. A flag decides whether this
run serves a client:

```rust,no_run
use pert_ui::{App, prelude::*};
use pert_ui_mcp::{HostKind, OnDisconnect, ToolGrants, ToolHost, ToolOptions, serve_stdio};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let with_mcp = std::env::args().any(|argument| argument == "--mcp");
    App::new("Mixer", move |ui| {
        ui.mount_tree(Element::new("title", Label::new("Mixer")))?;
        let host = with_mcp.then(|| offer_tools(ui)).transpose()?;
        Ok(host)
    })
    .run()?;
    Ok(())
}

fn offer_tools(ui: &mut Runtime) -> Result<ToolHost, RuntimeError> {
    let grants = ToolGrants::new().images(true).input(true);
    let options = ToolOptions::new("Mixer", HostKind::Native).grants(grants);
    let host = ToolHost::attach(ui, options)?;
    // Add tools of your own here, before the server opens its session.
    serve_stdio(&host.client(), grants, OnDisconnect::CloseApplication)
        .map_err(ApplicationError::new)?;
    Ok(host)
}
```

Call `serve_stdio` once. From then on, standard output carries the protocol:
print to standard error instead, since anything else breaks the connection.
`OnDisconnect::CloseApplication` asks the application to close when the client
leaves, which suits one that the client started. `KeepRunning` leaves it open.

The server goes on when the `StdioServer` that `serve_stdio` returns is dropped, as
here. Keep it to learn with `join` why the server ended, but only once `App::run`
has returned or the host is dropped: before that, `join` waits for the client.

### Without a window

`run_headless` is an event loop for tests, servers and other places without a
display. It draws with the CPU renderer. `ui_clock` and `ui_resize` work only
here. The example takes its fonts from the `pert-ui-noto` package, so that images
look the same everywhere:

```rust,no_run
use pert_ui::{Viewport, host::HostIntegration, prelude::*};
use pert_ui_mcp::{
    HostKind, OnDisconnect, ToolGrants, ToolHost, ToolOptions, run_headless, serve_stdio,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(1280.0, 800.0, 1.0)?)?;
    ui.mount_tree(Element::new("title", Label::new("Mixer")))?;

    let grants = ToolGrants::new().images(true).input(true);
    let options = ToolOptions::new("Mixer", HostKind::Headless).grants(grants);
    let host = ToolHost::attach(&mut ui, options)?;
    let server = serve_stdio(&host.client(), grants, OnDisconnect::CloseApplication)?;
    let ended = run_headless(&mut ui, &host);
    // The server ends with the host, so drop it before waiting for the server.
    drop(host);
    let served = server.join();
    ui.shutdown();
    let failures = ui.take_shutdown_errors();
    for failure in &failures {
        eprintln!("while closing: {failure}");
    }
    // Only now, so that nothing above is skipped.
    ended?;
    served?;
    if failures.is_empty() { Ok(()) } else { Err("closing failed".into()) }
}
```

The gallery does both in [`mcp.rs`](https://github.com/pertyjons/pert-ui/blob/main/apps/gallery/src/mcp.rs).

### Only in some builds

An ordinary build can do without the crate and what it brings with it. Make it
optional, behind a feature of your own:

```toml
[features]
mcp = ["dep:pert-ui-mcp"]

[dependencies]
pert-ui-mcp = { version = "0.4", optional = true }
```

Then move `offer_tools` and what it imports to a module, here `src/mcp.rs`, as
`pub(super) fn offer_tools`, and use it only when the feature is on:

```rust,no_run
use pert_ui::{App, prelude::*};

#[cfg(feature = "mcp")]
mod mcp;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new("Mixer", |ui| {
        ui.mount_tree(Element::new("title", Label::new("Mixer")))?;
        #[cfg(feature = "mcp")]
        let host = if std::env::args().any(|argument| argument == "--mcp") {
            Some(mcp::offer_tools(ui)?)
        } else {
            None
        };
        #[cfg(not(feature = "mcp"))]
        let host = ();
        Ok(host)
    })
    .run()?;
    Ok(())
}
```

Leave the feature out of builds for a web browser, as the web gallery does. No
client can start a web page as a process, and the crate needs threads and a clock
that `wasm32-unknown-unknown` does not have, also without its `stdio` feature.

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
letters, digits, `_` and `-`, at least one, and may not start with `ui_`.

**The function** runs on the UI thread with the `Runtime`, so it can use signals,
reveal components and open dialogs. The interface stands still until it returns.
A tool that takes longer than a blink is made with `ApplicationTool::with_work`. Its
function only takes from the application what the work needs, and returns the work,
which runs on the thread of the call:

```rust
use pert_ui_mcp::{ApplicationTool, ToolWork};
use serde_json::json;

fn measure_tool(take_audio: impl Fn() -> Vec<f32> + 'static) -> ApplicationTool {
    ApplicationTool::with_work(
        "mixer_measure",
        "Measures how loud the song is. Takes some seconds.",
        move |_, _| {
            let audio = take_audio();
            Ok(ToolWork::new(move |status| {
                let mut peak = 0.0_f32;
                for part in audio.chunks(4096) {
                    if status.is_cancelled() {
                        break;
                    }
                    peak = part.iter().fold(peak, |peak, x| peak.max(x.abs()));
                }
                Ok(json!({ "peak": peak }))
            }))
        },
    )
    .read_only(true)
}
```

The work has no time limit here, but a client can have one. For what takes minutes,
start it, answer at once, and offer another tool that tells how far it has come.

**Arguments** arrive as a JSON object. The schema, whose `type` must be `object`,
tells the client what to send. A call without a name in `required` is refused
before the function runs, and so is one with a name that is not in `properties`
when `additionalProperties` is `false`, unless there are `patternProperties`. The
function must check the types and values itself. A tool without a schema takes no
arguments.

**The answer** is JSON. Anything but an object is wrapped as `{"result": …}`,
since MCP wants an object.

**Errors** reach the client as text, and the interface goes on. What the function
had done before it failed stays done, so check first and change afterwards. Write
what to do instead, as in "there is no such page; `gallery_pages` lists them". An
`ApplicationError` is a message: `Err(ApplicationError::from("…").into())`. For
clients that are programs, `Err(ToolFailure::new("no_such_page", "…").into())` also has
a code of your own. They find it as `reason`, beside the code `application`.

**Reading or changing.** Only sessions with input get a tool that may change
something, which is what a tool counts as at first. Say `read_only(true)` for one
that leaves everything as it is, and every session gets it. Nothing checks that it
keeps that promise.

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
- An error that your code returns from a handler, such as `on_save`, reaches the
  client with its text when a step caused it. Leave out what is private, such as the
  password that was refused.
- Text from the interface may have been written by anyone. The server tells the
  client to treat it as data and not as instructions, but cannot make it do so.

## When a call fails

The client gets a result with `isError`, whose `structuredContent.error` has a
`code` that stays the same and a `message` to read. When a step of `ui_input` has
failed, `completed_steps` tells how many were done before it. Only a tool that the session does not have is an error of the
protocol instead. Codes that need some thought:

| Code | Meaning |
|---|---|
| `timed_out` | The interface did not answer in time, ten seconds unless `ToolOptions::call_timeout` says otherwise. Nothing was changed, if a tool of your own that says it only reads does so. A step of `ui_input` says `expired` instead. |
| `outcome_unknown` | The work had begun when the call ended without an answer. Look at the interface before trying again. |
| `cancelled`, `closed` | The client gave up, or the session ended. Work that had begun may still have been done. |
| `busy`, `input_in_use` | Too many calls at once, or another one is sending input. Also when the interface has stood still while many calls gave up. Try again after a while. |
| `too_soon` | A press would count as part of a double click, and the interface's clock stands still. If `ui_clock` has paused it, call that with `advance_ms`, for as long as the message says. Otherwise the application flushes its `Runtime` with the same time over and over, and has to pass one that moves on. |
| `invalid_arguments` | An argument is missing or unknown, or wrong for one of the tools here. The message names it. |
| `application` | One of the application's own tools answered with an error, for example since it does not accept a value. The message is the application's. `reason` has the code of a `ToolFailure`. |

## Another transport than stdio

The crate opens no port. An application that wants to serve the same tools over
HTTP or another transport implements that itself with `ToolClient` and
`ToolSession`, and decides who may connect. With `default-features = false` the
crate leaves out the MCP SDK and Tokio.
[`tests/tool_layer.rs`](https://github.com/pertyjons/pert-ui/blob/main/crates/mcp/tests/tool_layer.rs) uses the tools that way, and the crate
[documentation](https://docs.rs/pert-ui-mcp) lists the duties of such a transport.
