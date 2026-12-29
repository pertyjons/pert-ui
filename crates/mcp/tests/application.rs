//! Tools of the application's own.
use pert_ui::{ApplicationError, Viewport, prelude::*};
use pert_ui_mcp::{
    ApplicationTool, HostKind, ToolCall, ToolClient, ToolDefinitionError, ToolError, ToolGrants,
    ToolHost, ToolOptions, ToolSession,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::channel,
    time::{Duration, Instant},
};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Long enough for a thread to get its turn on a busy computer.
const LIMIT: Duration = Duration::from_secs(20);

struct Fixture {
    ui: Runtime,
    host: ToolHost,
    level: Signal<i64>,
}

impl Fixture {
    fn new(timeout: Duration) -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let level = ui.signal(3_i64);
        let input = Element::new("level", IntegerInput::new(level.clone()));
        let root = ui.mount_tree(input)?;
        let grants = ToolGrants::new().input(true);
        let options = ToolOptions::new("Test", HostKind::Headless).grants(grants);
        let host = ToolHost::attach(&mut ui, &root, options.call_timeout(timeout))?;
        Ok(Self { ui, host, level })
    }

    /// A session that may use everything.
    fn session(&self) -> Result<ToolSession, ToolError> {
        let client: ToolClient = self.host.client();
        client.open_session(client.grants())
    }

    /// Drives the interface until `call` settles.
    fn answer(&mut self, mut call: ToolCall) -> Checked<Result<Value, ToolError>> {
        let started = Instant::now();
        loop {
            self.ui.flush(self.ui.now())?;
            if let Some(result) = call.try_result() {
                return Ok(result.map(|output| output.structured));
            }
            if started.elapsed() > LIMIT {
                return Err("the call did not settle".into());
            }
            std::thread::yield_now();
        }
    }

    fn call(
        &mut self,
        session: &ToolSession,
        tool: &str,
        arguments: Value,
    ) -> Checked<Result<Value, ToolError>> {
        self.answer(session.call(tool, arguments))
    }

    fn set_level(&self) -> ApplicationTool {
        let level = self.level.clone();
        let set = move |_: &mut Runtime, arguments: Value| {
            let wanted = arguments["to"].as_i64();
            let wanted = wanted.ok_or(ApplicationError::from("`to` must be a whole number"))?;
            level.set(wanted)?;
            Ok(json!({ "level": wanted }))
        };
        ApplicationTool::new("set_level", "Sets the level.", set).input_schema(json!({
            "type": "object",
            "properties": { "to": { "type": "integer" } },
        }))
    }
}

fn answering(name: &str, answer: Value) -> ApplicationTool {
    ApplicationTool::new(name, "Answers.", move |_, _| Ok(answer.clone())).read_only(true)
}

fn names(session: &ToolSession) -> Vec<String> {
    let tools = session.tools().into_iter();
    tools
        .map(|tool| tool.name)
        .filter(|name| !name.starts_with("ui_"))
        .collect()
}

#[test]
fn a_tool_changes_the_application_and_the_interface_shows_it() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    fixture.host.add_tool(fixture.set_level())?;
    let session = fixture.session()?;
    let mut told = session.tools().into_iter();
    let told = told.find(|tool| tool.name == "set_level");
    let told = told.ok_or("the tool is not listed")?;
    assert!(!told.read_only);
    assert_eq!(told.input_schema["properties"]["to"]["type"], "integer");

    let answer = fixture.call(&session, "set_level", json!({ "to": 7 }))??;
    assert_eq!(answer, json!({ "level": 7 }));
    let query = json!({ "key": "level" });
    let seen = fixture.call(&session, "ui_inspect", query)??;
    assert_eq!(seen["components"][0]["value"]["number"], 7.0, "{seen}");
    let info = fixture.call(&session, "ui_info", Value::Null)??;
    let tools = info["tools"].as_array().ok_or("no tools")?;
    assert!(tools.contains(&json!("set_level")));
    Ok(())
}

/// MCP wants an object, whatever the application answers.
#[test]
fn an_answer_is_always_an_object() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    for (name, answer) in [
        ("object", json!({ "a": 1 })),
        ("list", json!([1, 2])),
        ("nothing", Value::Null),
    ] {
        fixture.host.add_tool(answering(name, answer))?;
    }
    let session = fixture.session()?;
    let mut told = |name| fixture.call(&session, name, Value::Null);
    assert_eq!(told("object")??, json!({ "a": 1 }));
    assert_eq!(told("list")??, json!({ "result": [1, 2] }));
    assert_eq!(told("nothing")??, json!({ "result": null }));
    Ok(())
}

#[test]
fn a_session_without_input_only_gets_tools_that_read() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    fixture.host.add_tool(fixture.set_level())?;
    fixture.host.add_tool(answering("look", json!({})))?;
    let reading = fixture.host.client().open_session(ToolGrants::new())?;
    assert_eq!(names(&reading), ["look"]);
    assert_eq!(names(&fixture.session()?), ["set_level", "look"]);
    let refused = fixture.call(&reading, "set_level", json!({ "to": 7 }))?;
    assert_eq!(refused, Err(ToolError::UnknownTool));
    assert_eq!(fixture.level.get()?, 3);
    fixture.call(&reading, "look", json!({}))??;
    Ok(())
}

/// The application's error is the client's to read and does not disturb the
/// interface.
#[test]
fn an_error_reaches_the_client_and_no_one_else() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    fixture.host.add_tool(fixture.set_level())?;
    let session = fixture.session()?;
    // `answer` would return the error of a failed flush.
    let error = fixture.call(&session, "set_level", json!({ "to": "x" }))?;
    let error = error.err().ok_or("it was accepted")?;
    assert!(matches!(error, ToolError::Application(_)), "{error:?}");
    let told = error.to_mcp_json();
    assert_eq!(told["isError"], true);
    let expected = json!({ "code": "application", "message": "`to` must be a whole number" });
    assert_eq!(told["structuredContent"]["error"], expected);
    fixture.call(&session, "set_level", json!({ "to": 4 }))??;
    Ok(())
}

#[test]
fn arguments_are_an_object_and_only_for_tools_that_take_them() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    let echo = ApplicationTool::new("echo", "Echoes.", |_, arguments| Ok(arguments));
    let echo = echo.input_schema(json!({ "type": "object" }));
    fixture.host.add_tool(echo)?;
    let refusing = ApplicationTool::new("plain", "Takes nothing.", |_, arguments| Ok(arguments));
    fixture.host.add_tool(refusing)?;
    let session = fixture.session()?;
    assert_eq!(fixture.call(&session, "echo", Value::Null)??, json!({}));
    let sent = json!({ "a": null, "b": [1] });
    assert_eq!(fixture.call(&session, "echo", sent.clone())??, sent);
    assert_eq!(fixture.call(&session, "plain", json!({}))??, json!({}));
    for (tool, arguments) in [("echo", json!([1])), ("plain", json!({ "a": 1 }))] {
        let refused = fixture.call(&session, tool, arguments)?;
        assert!(matches!(refused, Err(ToolError::InvalidArguments(_))));
    }
    Ok(())
}

#[test]
fn unusable_definitions_are_refused() -> Checked {
    let fixture = Fixture::new(LIMIT)?;
    let add = |name: &str| fixture.host.add_tool(answering(name, json!({})));
    let longest = "n".repeat(ApplicationTool::MAX_NAME);
    add(&longest)?;
    add("open-Project_2")?;
    for name in ["", "two words", "é", "a.b", &format!("{longest}n")] {
        let refused = Err(ToolDefinitionError::InvalidName(name.into()));
        assert_eq!(add(name), refused);
    }
    let reserved = ToolDefinitionError::ReservedName("ui_open".into());
    assert_eq!(add("ui_open"), Err(reserved));
    let twice = ToolDefinitionError::DuplicateName(longest.clone());
    assert_eq!(add(&longest), Err(twice));
    for schema in [json!({}), json!({ "type": "string" }), json!(["object"])] {
        let tool = answering("schema", json!({})).input_schema(schema);
        let refused = Err(ToolDefinitionError::InvalidSchema("schema".into()));
        assert_eq!(fixture.host.add_tool(tool), refused);
    }
    assert_eq!(names(&fixture.session()?), [&longest, "open-Project_2"]);
    Ok(())
}

/// A client asks for the list once, so it does not change under it.
#[test]
fn an_open_session_keeps_its_tools() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    let earlier = fixture.session()?;
    fixture.host.add_tool(answering("late", json!({})))?;
    assert!(names(&earlier).is_empty());
    let refused = fixture.call(&earlier, "late", Value::Null)?;
    assert_eq!(refused, Err(ToolError::UnknownTool));
    let later = fixture.session()?;
    fixture.call(&later, "late", Value::Null)??;
    Ok(())
}

/// The function has the whole runtime and the host, also in the middle of a call.
#[test]
fn a_tool_may_flush_and_add_another() -> Checked {
    let fixture = Fixture::new(LIMIT)?;
    let level = fixture.level.clone();
    let host = Rc::new(RefCell::new(None::<ToolHost>));
    let own = Rc::downgrade(&host);
    let more = move |ui: &mut Runtime, _: Value| {
        level.set(9)?;
        ui.flush(ui.now())?;
        let own = own.upgrade().ok_or(ApplicationError::from("no host"))?;
        if let Some(host) = &*own.borrow() {
            let added = host.add_tool(answering("another", json!({ "added": true })));
            added.map_err(ApplicationError::new)?;
        }
        Ok(json!({}))
    };
    let tool = ApplicationTool::new("more", "Adds a tool.", more);
    fixture.host.add_tool(tool)?;
    let session = fixture.session()?;
    let client = fixture.host.client();
    let Fixture {
        mut ui,
        host: attached,
        ..
    } = fixture;
    host.replace(Some(attached));
    let mut answer = |session: &ToolSession, tool: &str| -> Checked<Value> {
        let mut call = session.call(tool, Value::Null);
        let started = Instant::now();
        while started.elapsed() < LIMIT {
            ui.flush(ui.now())?;
            if let Some(result) = call.try_result() {
                return Ok(result?.structured);
            }
        }
        Err("the call did not settle".into())
    };
    answer(&session, "more")?;
    let later = client.open_session(ToolGrants::new())?;
    assert_eq!(answer(&later, "another")?, json!({ "added": true }));
    Ok(())
}

fn counting(runs: &Rc<Cell<u32>>) -> ApplicationTool {
    let runs = runs.clone();
    ApplicationTool::new("count", "Counts its calls.", move |_, _| {
        runs.set(runs.get() + 1);
        Ok(json!({}))
    })
}

/// What nobody waits for any more is not done behind the client's back.
#[test]
fn a_call_that_ended_before_its_turn_never_runs() -> Checked {
    let mut fixture = Fixture::new(Duration::from_millis(100))?;
    let runs = Rc::new(Cell::new(0));
    fixture.host.add_tool(counting(&runs))?;
    let session = fixture.session()?;
    let late = session.call("count", Value::Null).wait();
    assert_eq!(late, Err(ToolError::TimedOut));
    fixture.ui.flush(fixture.ui.now())?;
    assert_eq!(runs.get(), 0);

    let cancelled = session.call("count", Value::Null);
    // Its request is on its way to the interface, or never gets there.
    std::thread::sleep(Duration::from_millis(20));
    drop(cancelled);
    fixture.ui.flush(fixture.ui.now())?;
    let closed = session.call("count", Value::Null);
    std::thread::sleep(Duration::from_millis(20));
    session.close();
    fixture.ui.flush(fixture.ui.now())?;
    assert_eq!(closed.wait(), Err(ToolError::Closed));
    assert_eq!(runs.get(), 0);
    Ok(())
}

/// A tool that outlasts its call has changed something or not, which only
/// matters if it can change anything.
#[test]
fn a_tool_that_takes_too_long_is_told_from_one_that_never_ran() -> Checked {
    let mut fixture = Fixture::new(Duration::from_millis(300))?;
    for (name, reads) in [("change", false), ("read", true)] {
        let (told, outcome) = channel::<()>();
        let outcome = RefCell::new(outcome);
        let slow = move |_: &mut Runtime, _: Value| {
            // Until its caller has given up.
            let _ = outcome.borrow_mut().recv_timeout(LIMIT);
            Ok(json!({}))
        };
        let tool = ApplicationTool::new(name, "Is slow.", slow).read_only(reads);
        fixture.host.add_tool(tool)?;
        let session = fixture.session()?;
        let call = session.call(name, Value::Null);
        let waiter = std::thread::spawn(move || {
            let result = call.wait();
            drop(told);
            result
        });
        while !waiter.is_finished() {
            fixture.ui.flush(fixture.ui.now())?;
        }
        let result = waiter.join().map_err(|_| "the waiter panicked")?;
        let expected = if reads {
            ToolError::TimedOut
        } else {
            ToolError::OutcomeUnknown { completed: 0 }
        };
        assert_eq!(result, Err(expected));
    }
    Ok(())
}
