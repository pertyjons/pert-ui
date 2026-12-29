//! The gallery as an MCP client starts it: a process of its own that speaks the
//! protocol on its standard input and output. The client here is written from
//! the protocol, without the SDK that the server uses.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

const LIMIT: Duration = Duration::from_secs(60);

struct Client {
    process: Child,
    input: Option<ChildStdin>,
    /// Every line of standard output, which must hold nothing but messages.
    output: Receiver<String>,
    requests: u64,
}

impl Client {
    fn start(arguments: &[&str]) -> Checked<Self> {
        let mut process = Command::new(env!("CARGO_BIN_EXE_pert-ui-gallery-mcp"))
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = process.stdin.take();
        let stdout = process.stdout.take().ok_or("no output")?;
        let (lines, output) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if lines.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            process,
            input,
            output,
            requests: 0,
        })
    }

    fn send(&mut self, message: &Value) -> Checked {
        let input = self.input.as_mut().ok_or("the input is closed")?;
        writeln!(input, "{message}")?;
        Ok(input.flush()?)
    }

    /// Sends a request and returns its whole response.
    fn request(&mut self, method: &str, params: Value) -> Checked<Value> {
        self.requests += 1;
        let id = self.requests;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        loop {
            let message: Value = serde_json::from_str(&self.output.recv_timeout(LIMIT)?)?;
            assert_eq!(message["jsonrpc"], "2.0");
            if message["id"] == id {
                return Ok(message);
            }
        }
    }

    fn initialize(&mut self) -> Checked<Value> {
        let hello = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" },
        });
        let answer = self.request("initialize", hello)?["result"].take();
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        Ok(answer)
    }

    fn try_call(&mut self, tool: &str, arguments: Value) -> Checked<Value> {
        let params = json!({ "name": tool, "arguments": arguments });
        Ok(self.request("tools/call", params)?["result"].take())
    }

    /// Calls a tool that is expected to answer.
    fn call(&mut self, tool: &str, arguments: Value) -> Checked<Value> {
        let result = self.try_call(tool, arguments)?;
        assert_eq!(result["isError"], false, "{result}");
        Ok(result)
    }

    /// The only component that `filters` match.
    fn component(&mut self, filters: Value) -> Checked<Value> {
        let mut found = self.call("ui_inspect", filters)?["structuredContent"].take();
        assert_eq!(found["matched"], 1, "{found}");
        Ok(found["components"][0].take())
    }

    /// Whether the page `key` is in view. Other components may have the same key.
    fn shows(&mut self, key: &Value) -> Checked<bool> {
        let query = json!({ "key": key, "hidden": true, "paths": true });
        let found = self.call("ui_inspect", query)?["structuredContent"].take();
        let found = found["components"].as_array().ok_or("no components")?;
        let end = [json!("category-pages"), key.clone()];
        let mut page = found.iter().filter(|component| {
            let path = component["path"].as_array();
            path.is_some_and(|path| path.ends_with(&end))
        });
        let page = page.next().ok_or("there is no such page")?;
        Ok(page["placement"] == "in_view")
    }

    /// Closes the input, as a client that leaves, and waits for the process.
    fn leave(mut self) -> Checked<ExitStatus> {
        drop(self.input.take());
        let started = Instant::now();
        while started.elapsed() < LIMIT {
            if let Some(status) = self.process.try_wait()? {
                return Ok(status);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Err("the gallery did not end".into())
    }
}

/// A failed test leaves no gallery behind.
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// The bytes of a base64 text.
fn decoded(text: &str) -> Vec<u8> {
    let sextet = |byte: u8| match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let (mut bytes, mut bits, mut count) = (Vec::new(), 0_u32, 0);
    for byte in text.bytes().filter(|byte| *byte != b'=') {
        bits = (bits << 6) | u32::from(sextet(byte));
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    bytes
}

#[test]
fn a_client_starts_the_gallery_looks_at_it_and_leaves() -> Checked {
    let mut client = Client::start(&["--page", "families"])?;
    let hello = client.initialize()?;
    assert_eq!(hello["instructions"], pert_ui_mcp::ToolHost::INSTRUCTIONS);
    assert_eq!(hello["protocolVersion"], "2025-06-18");
    assert_eq!(hello["serverInfo"]["name"], "pert-ui-mcp");

    let tools = client.request("tools/list", json!({}))?["result"]["tools"].take();
    let names: Vec<_> = tools
        .as_array()
        .ok_or("no tools")?
        .iter()
        .map(|tool| tool["name"].clone())
        .collect();
    let expected = [
        "ui_info",
        "ui_inspect",
        "ui_diff",
        "ui_capture",
        "ui_check",
        "ui_hit_test",
        "ui_wait",
        "ui_input",
        "ui_clock",
        "ui_resize",
        "gallery_pages",
        "gallery_open_page",
    ];
    assert_eq!(names, expected);
    assert_eq!(tools[7]["annotations"]["readOnlyHint"], false);
    assert_eq!(tools[10]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[11]["annotations"]["readOnlyHint"], false);
    assert_eq!(tools[11]["inputSchema"]["required"][0], "page");

    let info = client.call("ui_info", json!({}))?["structuredContent"].take();
    assert_eq!(info["host"], "headless");
    assert_eq!(info["windows"][0]["width"], 1280.0);

    let sliders = client.call("ui_inspect", json!({ "role": "Slider", "geometry": true }))?;
    let sliders = &sliders["structuredContent"]["components"];
    let in_view = |slider: &&Value| slider["placement"] == "in_view";
    let slider = sliders
        .as_array()
        .ok_or("no components")?
        .iter()
        .find(in_view);
    let slider = slider.ok_or("no slider is in view")?;
    assert!(slider["value"]["number"].is_number(), "{slider}");

    let capture = client.call("ui_capture", json!({ "id": slider["id"] }))?;
    let about = &capture["structuredContent"];
    assert_eq!(capture["content"][1]["mimeType"], "image/png");
    let png = decoded(capture["content"][1]["data"].as_str().ok_or("no image")?);
    assert_eq!(about["image"]["bytes"], png.len());
    let image = pert_ui::images::decode(&png)?;
    let size = json!([image.width(), image.height()]);
    assert_eq!(
        size,
        json!([about["image"]["width"], about["image"]["height"]])
    );

    let check = client.call("ui_check", json!({}))?["structuredContent"].take();
    let unavailable = check["status"] == "unavailable";
    assert_eq!(unavailable, !cfg!(debug_assertions), "{check}");

    // Tool failures are answers; an unknown tool is a protocol error.
    let gone = json!({ "name": "ui_capture", "arguments": { "id": 999_999 } });
    let gone = client.request("tools/call", gone)?["result"].take();
    assert_eq!(gone["isError"], true);
    assert_eq!(gone["structuredContent"]["error"]["code"], "capture_failed");
    let unknown = json!({ "name": "ui_nothing", "arguments": {} });
    assert!(client.request("tools/call", unknown)?["error"].is_object());

    assert!(client.leave()?.success());
    Ok(())
}

/// Goes to pages with the gallery's own tools instead of through its page list.
#[test]
fn a_client_opens_pages_by_key() -> Checked {
    let mut client = Client::start(&[])?;
    client.initialize()?;
    let info = client.call("ui_info", json!({}))?["structuredContent"].take();
    let tools = info["tools"].as_array().ok_or("no tools")?;
    assert!(tools.contains(&json!("gallery_open_page")), "{info}");

    let pages = client.call("gallery_pages", json!({}))?["structuredContent"]["pages"].take();
    let pages = pages.as_array().ok_or("no pages")?;
    let known = |page: &Value| page["key"] == "gradients" && page["title"] == "Gradients";
    assert!(pages.iter().any(known), "{pages:?}");
    for page in pages {
        let key = &page["key"];
        let opened = client.call("gallery_open_page", json!({ "page": key }))?;
        assert_eq!(&opened["structuredContent"]["page"], key);
        // The page is there for the call that comes next.
        assert!(client.shows(key)?, "{key}");
    }

    for (arguments, code) in [
        (json!({ "page": "nowhere" }), "application"),
        (json!({ "page": 3 }), "application"),
        (json!({}), "invalid_arguments"),
        (
            json!({ "page": "gradients", "tab": 1 }),
            "invalid_arguments",
        ),
    ] {
        let refused = client.try_call("gallery_open_page", arguments)?;
        assert_eq!(refused["isError"], true);
        assert_eq!(refused["structuredContent"]["error"]["code"], code);
        assert!(client.shows(&pages[pages.len() - 1]["key"])?);
    }
    let surplus = client.try_call("gallery_pages", json!({ "page": "plot" }))?;
    let error = &surplus["structuredContent"]["error"];
    assert_eq!(error["code"], "invalid_arguments");

    // A dialog keeps the page behind it where it is.
    client.call("gallery_open_page", json!({ "page": "surfaces" }))?;
    let button = client.component(json!({ "role": "Button", "name": "Open dialog" }))?;
    let click = json!({ "steps": [{ "do": "click", "id": button["id"] }] });
    client.call("ui_input", click)?;
    let refused = client.try_call("gallery_open_page", json!({ "page": "gradients" }))?;
    let error = &refused["structuredContent"]["error"];
    assert_eq!(error["code"], "application", "{refused}");
    assert!(client.shows(&json!("surfaces"))? && !client.shows(&json!("gradients"))?);
    let escape = json!({ "steps": [{ "do": "key", "key": "Escape" }] });
    client.call("ui_input", escape)?;
    client.call("gallery_open_page", json!({ "page": "gradients" }))?;
    assert!(client.shows(&json!("gradients"))?);

    assert!(client.leave()?.success());
    Ok(())
}

/// Finds a slider, drags it, and sees the new value and the new look.
#[test]
fn a_client_drags_a_slider() -> Checked {
    let mut client = Client::start(&["--page", "families"])?;
    client.initialize()?;
    let sliders = client.call("ui_inspect", json!({ "role": "Slider" }))?;
    let slider = sliders["structuredContent"]["components"]
        .as_array()
        .and_then(|sliders| {
            let ready =
                |slider: &&Value| slider["placement"] == "in_view" && slider["disabled"] != true;
            sliders.iter().find(ready)
        })
        .ok_or("no slider is in view")?;
    let id = &slider["id"];
    let before = client.call("ui_capture", json!({ "id": id }))?;
    let mut values = Vec::new();
    for to in [0.05, 0.95] {
        let drag = json!({ "steps": [{ "do": "drag", "id": id, "to": [to, 0.5] }] });
        let answer = client.call("ui_input", drag)?["structuredContent"].take();
        assert_eq!(answer["steps"][0]["handled"], true, "{answer}");
        let value = answer["target"]["value"]["number"].as_f64();
        values.push(value.ok_or("no number")?);
    }
    assert!(values[0] < values[1], "{values:?}");
    let again = client.call("ui_inspect", json!({ "id": id }))?;
    let value = &again["structuredContent"]["components"][0]["value"]["number"];
    assert_eq!(value.as_f64(), values.last().copied());
    let after = client.call("ui_capture", json!({ "id": id }))?;
    assert_ne!(after["content"][1]["data"], before["content"][1]["data"]);

    let gone = json!({ "steps": [{ "do": "click", "id": 999_999 }] });
    let gone = json!({ "name": "ui_input", "arguments": gone });
    let gone = client.request("tools/call", gone)?["result"].take();
    let error = &gone["structuredContent"]["error"];
    assert_eq!(error["code"], "gone");
    assert_eq!(error["completed_steps"], 0);
    assert!(client.leave()?.success());
    Ok(())
}

#[test]
fn the_headless_gallery_does_not_offer_separate_windows() -> Checked {
    let mut client = Client::start(&["--page", "gradients"])?;
    client.initialize()?;
    client.call("gallery_open_page", json!({ "page": "state" }))?;
    assert!(client.shows(&json!("state"))?);
    for name in [
        "Open this view in a window (Primary+D)",
        "Try the protected view",
    ] {
        let button = client.component(json!({ "role": "Button", "name": name }))?;
        assert_eq!(button["disabled"], true, "{button}");
        let click = json!({ "steps": [{ "do": "click", "id": button["id"] }] });
        let refused = client.try_call("ui_input", click)?;
        assert_eq!(
            refused["structuredContent"]["error"]["code"], "disabled",
            "{refused}"
        );
    }
    let header = client.call("ui_inspect", json!({ "key": "detach-page" }))?;
    assert_eq!(header["structuredContent"]["matched"], 0);

    let status = json!({ "key": "detach-status", "properties": true });
    let before = client.component(status.clone())?;
    let input = client.call(
        "ui_input",
        json!({ "steps": [{ "do": "key", "key": "Primary+D" }] }),
    )?;
    assert_eq!(input["structuredContent"]["completed_steps"], 1);
    let after = client.component(status)?;
    assert_eq!(
        after["properties"]["text"]
            .as_str()
            .ok_or("missing status")?,
        before["properties"]["text"]
    );
    assert!(client.leave()?.success());
    Ok(())
}

/// A plot reports the points it draws, with a gap as a gap.
#[test]
fn the_points_of_a_plot_can_be_read() -> Checked {
    let mut client = Client::start(&["--page", "meters"])?;
    client.initialize()?;
    let mut samples = |name: &str| -> Checked<Value> {
        let plot = client.call("ui_inspect", json!({ "name": name, "properties": true }))?;
        let plot = &plot["structuredContent"]["components"][0]["properties"];
        Ok(plot["series"][0]["samples"].clone())
    };
    let north = samples("North temperature")?;
    assert_eq!(north[0].as_array().map(Vec::len), Some(17));
    assert_eq!(north[0][12], json!([6, 7]));
    let south = samples("South temperature")?;
    let runs = [&south[0][6], &south[1][0]];
    assert_eq!(runs, [&json!([3, 7]), &json!([5, 2])]);
    assert!(client.leave()?.success());
    Ok(())
}

/// Live data keeps the interface busy without starving a client, and ends with
/// it.
#[test]
fn a_page_with_live_data_answers_and_ends() -> Checked {
    let mut client = Client::start(&["--page", "meters", "--size", "900x600"])?;
    client.initialize()?;
    let run = client.component(json!({ "role": "Switch", "name": "Run" }))?;
    client.call(
        "ui_input",
        json!({ "steps": [{ "do": "click", "id": run["id"] }] }),
    )?;
    let on = json!({ "id": run["id"], "value": true });
    assert_eq!(
        client.call("ui_wait", on)?["structuredContent"]["met"],
        true
    );
    // Only what is in view is read. It goes on while questions are answered.
    let readings = json!({ "role": "Readout", "name": "Synthetic level" });
    let look = client.call("ui_inspect", readings)?["structuredContent"].take();
    let reveal = json!({ "do": "reveal", "id": look["components"][0]["id"] });
    client.call("ui_input", json!({ "steps": [reveal] }))?;
    let since = &look["observation"];
    let started = Instant::now();
    loop {
        let changed =
            client.call("ui_diff", json!({ "since": since }))?["structuredContent"].take();
        let changes = changed["changes"].as_array().ok_or("no changes")?;
        let value = |change: &Value| change["fields"].get("value").is_some();
        if changes.iter().any(value) {
            break;
        }
        assert!(started.elapsed() < LIMIT, "{changed}");
    }
    // It is still running.
    assert!(client.leave()?.success());
    Ok(())
}

/// A client that leaves without a word, or in the middle of a call, takes the
/// gallery with it.
#[test]
fn a_client_that_disappears_ends_the_gallery() -> Checked {
    let mut client = Client::start(&[])?;
    client.initialize()?;
    let call = json!({ "name": "ui_capture", "arguments": {} });
    client.send(&json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": call }))?;
    assert!(client.leave()?.success());

    // Also while a call waits for what does not happen.
    let mut client = Client::start(&[])?;
    client.initialize()?;
    let arguments = json!({ "name": "never", "timeout_ms": 50_000 });
    let call = json!({ "name": "ui_wait", "arguments": arguments });
    // More than there is room for, in case the question below takes a place.
    for id in 100..116 {
        client
            .send(&json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": call }))?;
    }
    // There is no room for more calls once all of these are waiting.
    let started = Instant::now();
    loop {
        let answer = client.try_call("ui_info", json!({}))?;
        if answer["structuredContent"]["error"]["code"] == "busy" {
            break;
        }
        assert!(started.elapsed() < LIMIT);
    }
    let started = Instant::now();
    assert!(client.leave()?.success());
    assert!(started.elapsed() < Duration::from_secs(30));

    // The exit status tells that no session began.
    assert!(!Client::start(&[])?.leave()?.success());
    Ok(())
}
