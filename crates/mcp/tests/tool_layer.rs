//! The tools as a transport of the application's own uses them: from other
//! threads, with the public tool layer and nothing from the `stdio` feature.
use pert_ui::{Viewport, inspection::InspectValue, prelude::*};
use pert_ui_mcp::{
    HostKind, ToolClient, ToolError, ToolGrants, ToolHost, ToolOptions, ToolOutput, ToolSession,
    run_headless,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::Thread,
    time::Duration,
};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const SECRET: &str = "correct horse";

fn interface() -> Checked<Runtime> {
    let mut ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    let (volume, secret) = (ui.signal(3_i64), ui.signal(SECRET.to_owned()));
    let mut rows = vec![
        Element::new("save", Button::new("Save", |_| Ok(()))),
        Element::new("volume", IntegerInput::new(volume)).with_label("Volume"),
        Element::new("secret", TextField::new(secret).concealed(true)).with_label("Password"),
    ];
    for row in 0..30 {
        rows.push(Element::new(
            format!("row-{row}"),
            Label::new(format!("Row {row}")),
        ));
    }
    let page = ScrollArea::new(Element::new("rows", Column::new(rows)));
    ui.mount_tree(Element::new("page", page))?;
    Ok(ui)
}

/// Runs the interface on this thread and `transport` on another one, until the
/// transport is done and has asked the application to close.
fn with_transport<T: Send + 'static>(
    options: ToolOptions,
    transport: impl FnOnce(&ToolClient) -> Checked<T> + Send + 'static,
) -> Checked<T> {
    let mut ui = interface()?;
    let host = ToolHost::attach(&mut ui, options)?;
    host.set_application(|| {
        let document = InspectValue::Text("Untitled".into());
        BTreeMap::from([("document".to_owned(), document)])
    });
    let client = host.client();
    let thread = std::thread::spawn(move || {
        // Also when the transport panics, or the interface would run for ever.
        let _close = CloseOnDrop(client.clone());
        transport(&client)
    });
    run_headless(&mut ui, &host)?;
    drop(host);
    ui.shutdown();
    thread.join().map_err(|_| "the transport panicked")?
}

struct CloseOnDrop(ToolClient);
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        // It may have closed already.
        let _ = self.0.request_close();
    }
}

fn options() -> ToolOptions {
    ToolOptions::new("Test", HostKind::Headless).grants(ToolGrants::new().images(true))
}

fn read(session: &ToolSession, tool: &str, arguments: Value) -> Result<Value, ToolError> {
    let answer = session.call(tool, arguments).wait()?;
    Ok(answer.structured)
}

/// A dialog that is not open is mounted where its trigger is, which must not
/// read as a dialog in view.
#[test]
fn a_closed_dialog_is_not_in_view() -> Checked {
    let mut ui = interface()?;
    let controller = DialogController::new(&ui);
    let trigger = Element::new("trigger", Label::new("Trigger"));
    let content = Element::new("content", Label::new("Content"));
    let dialog = Dialog::new(controller.clone(), trigger, content);
    ui.mount_tree(Element::new("dialog", dialog))?;
    let show = ui.mailbox(pert_ui::Capacity::new(1)?, move |_, ()| controller.open())?;
    let sender = show.sender();
    let host = ToolHost::attach(&mut ui, options())?;
    let client = host.client();
    let tool = std::thread::spawn(move || -> Checked {
        let _close = CloseOnDrop(client.clone());
        let session = client.open_session(ToolGrants::new())?;
        let dialogs = json!({ "role": "Dialog" });
        assert_eq!(read(&session, "ui_inspect", dialogs.clone())?["matched"], 0);
        let hidden = read(
            &session,
            "ui_inspect",
            json!({ "role": "Dialog", "hidden": true }),
        )?;
        assert_eq!(hidden["components"][0]["placement"], "closed");
        sender.send(()).map_err(|_| "refused")?;
        let shown = read(&session, "ui_inspect", dialogs)?;
        assert_eq!(shown["components"][0]["expanded"], true);
        Ok(())
    });
    run_headless(&mut ui, &host)?;
    tool.join().map_err(|_| "the tool panicked")?
}

/// Wakes the thread that polls a future.
struct Unpark(Thread);
impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// An executor for one future, as an async transport would have.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[test]
fn a_session_finds_a_control_and_sees_it() -> Checked {
    with_transport(options(), |client| {
        let session = client.open_session(ToolGrants::new().images(true))?;
        let info = read(&session, "ui_info", Value::Null)?;
        assert_eq!(info["application"], "Test");
        assert_eq!(info["host"], "headless");
        assert_eq!(info["state"]["document"], "Untitled");
        assert_eq!(info["windows"][0]["main"], true);
        assert_eq!(info["windows"][0]["width"], 400.0);

        let arguments = json!({ "role": "NumberInput", "name": "Volume", "geometry": true });
        let found = read(&session, "ui_inspect", arguments)?;
        assert_eq!(found["matched"], 1);
        let volume = &found["components"][0];
        assert_eq!(volume["value"]["number"], 3.0);
        assert_eq!(volume["placement"], "in_view");
        let same = read(
            &session,
            "ui_inspect",
            json!({ "id": volume["id"], "paths": true }),
        )?;
        assert_eq!(
            (&volume["key"], volume.get("path")),
            (&json!("volume"), None)
        );
        assert_eq!(
            same["components"][0]["path"],
            json!(["page", "rows", "volume"])
        );

        let ToolOutput {
            structured, images, ..
        } = session
            .call("ui_capture", json!({ "id": volume["id"] }))
            .wait()?;
        assert_eq!(structured["component"], volume["id"]);
        assert_eq!(structured["clipped"], false);
        assert_eq!(structured["image"]["bytes"], images[0].len());
        assert!(images[0].starts_with(b"\x89PNG"));
        let width = structured["region"][2].as_f64().ok_or("no width")?;
        assert_eq!(structured["image"]["width"].as_f64(), Some(width.ceil()));

        // The main window, and part of it.
        let window = session.call("ui_capture", json!({})).wait()?.structured;
        assert_eq!(window["image"]["width"], 400);
        let region = json!({ "region": [10, 10, 20, 30] });
        let region = session.call("ui_capture", region).wait()?.structured;
        assert_eq!(region["region"], json!([10.0, 10.0, 20.0, 30.0]));
        assert!(region["observation"].as_u64() > window["observation"].as_u64());
        Ok(())
    })
}

#[test]
fn validation_tells_unavailable_from_clean() -> Checked {
    with_transport(options(), |client| {
        let session = client.open_session(ToolGrants::new())?;
        // The first answer comes with the first flush.
        let check = read(&session, "ui_check", json!({ "advisories": true }))?;
        if cfg!(debug_assertions) {
            assert_eq!(check["status"], "clean", "{check}");
        } else {
            assert_eq!(check["status"], "unavailable");
        }
        assert!(check["advisories"].is_array());
        assert_eq!(check["error_count"], 0);
        Ok(())
    })
}

/// Pages belong to one observation and end when newer ones push it out.
#[test]
fn a_long_answer_comes_in_pages_of_one_observation() -> Checked {
    with_transport(options(), |client| {
        let session = client.open_session(ToolGrants::new())?;
        let rows = json!({ "role": "Label", "name_contains": "row", "limit": 12 });
        let first = read(&session, "ui_inspect", rows.clone())?;
        assert_eq!(first["matched"], 30);
        let mut names = Vec::new();
        let mut page = first.clone();
        loop {
            assert_eq!(page["observation"], first["observation"]);
            let components = page["components"].as_array().ok_or("no components")?;
            names.extend(components.iter().map(|row| row["name"].clone()));
            let Some(cursor) = page.get("next_cursor").cloned() else {
                break;
            };
            page = read(
                &session,
                "ui_inspect",
                json!({ "cursor": cursor, "limit": 12 }),
            )?;
        }
        let expected: Vec<_> = (0..30).map(|row| json!(format!("Row {row}"))).collect();
        assert_eq!(names, expected);

        for _ in 0..8 {
            read(&session, "ui_inspect", rows.clone())?;
        }
        let old = json!({ "cursor": first["next_cursor"] });
        assert_eq!(
            read(&session, "ui_inspect", old),
            Err(ToolError::ExpiredCursor)
        );
        // Another session has no part in this one's pages.
        let latest = read(&session, "ui_inspect", rows)?;
        let other = client.open_session(ToolGrants::new())?;
        let cursor = json!({ "cursor": latest["next_cursor"] });
        assert_eq!(
            read(&other, "ui_inspect", cursor),
            Err(ToolError::ExpiredCursor)
        );
        Ok(())
    })
}

#[test]
fn placement_and_hidden_parts_are_told_apart() -> Checked {
    with_transport(options(), |client| {
        let session = client.open_session(ToolGrants::new())?;
        let last = read(&session, "ui_inspect", json!({ "key": "row-29" }))?;
        assert_eq!(last["components"][0]["placement"], "out_of_view");
        let page = read(&session, "ui_inspect", json!({ "path": ["page"] }))?;
        let id = &page["components"][0]["id"];
        let children = json!({ "within": id, "children": true, "structure": true });
        let children = read(&session, "ui_inspect", children)?;
        for child in children["components"].as_array().ok_or("no components")? {
            assert_eq!(&child["parent"], id);
        }
        let none = read(&session, "ui_inspect", json!({ "id": 999_999 }))?;
        assert_eq!(none["matched"], 0);
        Ok(())
    })
}

/// What a session may not do is neither listed nor run.
#[test]
fn grants_limit_what_a_session_sees() -> Checked {
    with_transport(options(), |client| {
        let session = client.open_session(ToolGrants::new())?;
        let names: Vec<_> = session
            .tools()
            .iter()
            .map(|tool| tool.name.clone())
            .collect();
        let reading = [
            "ui_info",
            "ui_inspect",
            "ui_diff",
            "ui_check",
            "ui_hit_test",
            "ui_wait",
        ];
        assert_eq!(names, reading);
        let refused = read(&session, "ui_capture", Value::Null);
        assert_eq!(refused, Err(ToolError::UnknownTool));
        Ok(())
    })?;
    let reading = ToolOptions::new("Test", HostKind::Headless);
    with_transport(reading, |client| {
        let refused = client.open_session(ToolGrants::new().images(true));
        assert!(matches!(refused, Err(ToolError::NotGranted)));
        Ok(())
    })
}

/// Concealed text is in no answer, and errors do not repeat what they refuse.
#[test]
fn private_text_is_not_repeated() -> Checked {
    with_transport(options(), |client| {
        let session = client.open_session(ToolGrants::new())?;
        let everything = json!({
            "hidden": true, "structure": true, "geometry": true, "items": true,
            "properties": true, "limit": 200,
        });
        let everything = read(&session, "ui_inspect", everything)?;
        assert!(everything.get("next_cursor").is_none());
        assert!(!everything.to_string().contains(SECRET));
        assert!(everything.to_string().contains("\"protected\":true"));
        for arguments in [
            json!({ "id": SECRET }),
            json!({ "role": SECRET }),
            json!({ "cursor": SECRET }),
            json!({ "limit": 0 }),
            json!({ "children": true }),
            json!({ "id": 1, "path": ["page"] }),
            json!({ "pth": SECRET }),
            json!([SECRET]),
        ] {
            let error = read(&session, "ui_inspect", arguments).expect_err("it is wrong");
            assert_eq!(error.code(), "invalid_arguments");
            assert!(!error.to_mcp_json().to_string().contains(SECRET), "{error}");
        }
        Ok(())
    })
}

/// Sessions overlap, an async transport awaits calls, and one that drops a
/// call or a session does not disturb the others.
#[test]
fn an_async_transport_with_overlapping_sessions() -> Checked {
    with_transport(options(), |client| {
        let first = client.open_session(ToolGrants::new().images(true))?;
        let second = client.open_session(ToolGrants::new())?;
        let capture = first.call("ui_capture", Value::Null);
        let info = second.call("ui_info", Value::Null);
        // The connection of the first session is lost during its call.
        let closed = first.closed();
        drop(first);
        block_on(closed);
        assert!(matches!(
            block_on(capture),
            // It may have been answered before the connection was lost.
            Err(ToolError::Closed) | Ok(_)
        ));
        assert_eq!(block_on(info)?.structured["application"], "Test");

        // These have no answer yet when they end.
        let never = json!({ "name": "Never" });
        drop(second.call("ui_wait", never.clone()));
        let cancelled = second.call("ui_wait", never.clone());
        cancelled.cancel();
        assert_eq!(cancelled.wait(), Err(ToolError::Cancelled));
        let lost = second.call("ui_wait", never);
        second.close();
        assert_eq!(block_on(lost), Err(ToolError::Closed));
        let refused = read(&second, "ui_info", Value::Null);
        assert_eq!(refused, Err(ToolError::Closed));
        Ok(())
    })
}

/// While the interface does not answer, calls time out, no more than the limit
/// wait, and none is left when the application ends.
#[test]
fn a_silent_interface_holds_nobody() -> Checked {
    let mut ui = interface()?;
    // The first layout can take longer than the calls below may.
    ui.flush(ui.now())?;
    let options = options().call_timeout(Duration::from_millis(500));
    let host = ToolHost::attach(&mut ui, options)?;
    let session = host.client().open_session(ToolGrants::new())?;
    let calls: Vec<_> = (0..ToolHost::MAX_CALLS)
        .map(|_| session.call("ui_info", Value::Null))
        .collect();
    let refused = session.call("ui_info", Value::Null).wait();
    assert_eq!(refused, Err(ToolError::Busy));
    for call in calls {
        assert_eq!(call.wait(), Err(ToolError::TimedOut));
    }

    // It answers again once it runs.
    let mut call = session.call("ui_info", Value::Null);
    let outcome = loop {
        ui.flush(ui.now())?;
        if let Some(outcome) = call.try_result() {
            break outcome;
        }
        std::thread::yield_now();
    };
    assert!(outcome.is_ok(), "{outcome:?}");

    let waiting = session.call("ui_info", Value::Null);
    let client = host.client();
    drop(host);
    assert_eq!(waiting.wait(), Err(ToolError::Closed));
    block_on(session.closed());
    let refused = client.open_session(ToolGrants::new());
    assert!(matches!(refused, Err(ToolError::Closed)));
    assert_eq!(client.request_close(), Err(ToolError::Closed));
    Ok(())
}

/// A component whose update fails while `broken` is set.
struct Fragile(ReadSignal<bool>);
impl pert_ui::Component for Fragile {
    fn update(&mut self, cx: &mut pert_ui::component::UpdateContext) -> Result<(), RuntimeError> {
        if cx.read(&self.0)? {
            return Err(pert_ui::ApplicationError::from("the disk is full").into());
        }
        Ok(())
    }
}

/// A failing update reaches the tool beside the values, and the caller of the
/// loop when it ends.
#[test]
fn a_failed_flush_is_reported_and_does_not_end_the_loop() -> Checked {
    let mut ui = interface()?;
    let broken = ui.signal(false);
    ui.mount_tree(Element::new("fragile", Fragile(broken.read_only())))?;
    let break_it = ui.mailbox(pert_ui::Capacity::new(1)?, move |_, ()| broken.set(true))?;
    let sender = break_it.sender();
    let host = ToolHost::attach(&mut ui, options())?;
    let client = host.client();
    let tool = std::thread::spawn(move || -> Checked<Value> {
        let _close = CloseOnDrop(client.clone());
        let session = client.open_session(ToolGrants::new())?;
        let before = read(&session, "ui_inspect", json!({ "key": "save" }))?;
        assert!(before.get("flush_error").is_none());
        sender.send(()).map_err(|_| "refused")?;
        let after = read(&session, "ui_inspect", json!({ "key": "save" }))?;
        Ok(after)
    });
    let ended = run_headless(&mut ui, &host);
    assert!(ended.is_err_and(|error| error.to_string().contains("the disk is full")));
    let after = tool.join().map_err(|_| "the tool panicked")??;
    let error = after["flush_error"].as_str().ok_or("no error")?;
    assert!(error.contains("the disk is full"));
    assert_eq!(after["components"][0]["name"], "Save");
    Ok(())
}
