//! Tools of the application's own.
use pert_ui::{ApplicationError, Viewport, prelude::*};
use pert_ui_mcp::{
    ApplicationTool, HostKind, ToolCall, ToolClient, ToolDefinitionError, ToolError, ToolFailure,
    ToolGrants, ToolHost, ToolOptions, ToolSession, ToolWork,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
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
        ui.mount_tree(input)?;
        let grants = ToolGrants::new().input(true);
        let options = ToolOptions::new("Test", HostKind::Headless).grants(grants);
        let host = ToolHost::attach(&mut ui, options.call_timeout(timeout))?;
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

/// The schema is held to as far as names go, so that a misspelled argument is
/// not silently ignored.
#[test]
fn arguments_have_the_names_that_the_schema_says() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    let properties = json!({ "a": { "type": "integer" }, "b": {} });
    let patterns = json!({ "^x-": {} });
    for (name, schema) in [
        ("plain", None),
        ("open", Some(json!({ "type": "object" }))),
        (
            "closed",
            Some(json!({
                "type": "object",
                "properties": properties,
                "required": ["a"],
                "patternProperties": {},
                "additionalProperties": false,
            })),
        ),
        (
            "patterns",
            Some(json!({
                "type": "object",
                "patternProperties": patterns,
                "additionalProperties": false,
            })),
        ),
    ] {
        let echo = ApplicationTool::new(name, "Echoes.", |_, arguments| Ok(arguments));
        let echo = match schema {
            Some(schema) => echo.input_schema(schema),
            None => echo,
        };
        fixture.host.add_tool(echo)?;
    }
    let session = fixture.session()?;
    for (tool, sent) in [
        ("plain", json!({})),
        ("open", json!({ "c": null, "d": [1] })),
        // The function checks the values.
        ("closed", json!({ "a": "text", "b": 1 })),
        ("patterns", json!({ "x-1": 1 })),
    ] {
        assert_eq!(fixture.call(&session, tool, sent.clone())??, sent);
    }
    assert_eq!(fixture.call(&session, "open", Value::Null)??, json!({}));
    for (tool, sent, message) in [
        ("open", json!([1]), "the arguments must be an object"),
        ("plain", json!({ "c": 1 }), "there is no argument `c`"),
        (
            "closed",
            json!({ "a": 1, "c": 1 }),
            "there is no argument `c`",
        ),
        ("closed", json!({ "b": 1 }), "`a` is missing"),
    ] {
        let refused = fixture.call(&session, tool, sent)?;
        let expected = ToolError::InvalidArguments(message.into());
        assert_eq!(refused, Err(expected), "{tool}");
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
    for schema in [
        json!({}),
        json!({ "type": "string" }),
        json!(["object"]),
        json!({ "type": "object", "properties": 7 }),
        json!({ "type": "object", "properties": { "a": 7 } }),
        json!({ "type": "object", "patternProperties": 7, "additionalProperties": false }),
        json!({ "type": "object", "required": "a" }),
        json!({ "type": "object", "required": [1] }),
    ] {
        let tool = answering("schema", json!({})).input_schema(schema);
        let refused = Err(ToolDefinitionError::InvalidSchema("schema".into()));
        assert_eq!(fixture.host.add_tool(tool), refused);
    }
    assert_eq!(names(&fixture.session()?), [&longest, "open-Project_2"]);
    let mut ui = fixture.ui;
    ui.shutdown();
    let late = fixture.host.add_tool(answering("late", json!({})));
    assert_eq!(late, Err(ToolDefinitionError::Closed));
    Ok(())
}

/// What a refused tool holds is the application's, and may use the host when it
/// goes.
#[test]
fn a_refused_tool_may_open_a_session_as_it_goes() -> Checked {
    struct Opens(ToolClient, Rc<Cell<u32>>);
    impl Drop for Opens {
        fn drop(&mut self) {
            if self.0.open_session(ToolGrants::new()).is_ok() {
                self.1.set(self.1.get() + 1);
            }
        }
    }
    let fixture = Fixture::new(LIMIT)?;
    let opened = Rc::new(Cell::new(0));
    let tool = |name: &str| {
        let opens = Opens(fixture.host.client(), opened.clone());
        ApplicationTool::new(name, "Holds something.", move |_, _| {
            let _held = &opens;
            Ok(json!({}))
        })
    };
    fixture.host.add_tool(tool("name"))?;
    assert!(fixture.host.add_tool(tool("name")).is_err());
    assert!(fixture.host.add_tool(tool("not a name")).is_err());
    assert_eq!(opened.get(), 2);
    Ok(())
}

/// Nothing is said of what a tool of the application's own reaches, since the
/// protocol takes that for the careful answer.
#[test]
fn only_the_tools_for_the_interface_are_said_to_stay_in_it() -> Checked {
    let fixture = Fixture::new(LIMIT)?;
    fixture.host.add_tool(answering("own", json!({})))?;
    for tool in fixture.session()?.tools() {
        let told = tool.to_mcp_json();
        let told = told["annotations"].get("openWorldHint");
        let expected = (tool.name != "own").then_some(&Value::Bool(false));
        assert_eq!(told, expected, "{}", tool.name);
    }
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
            std::thread::yield_now();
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

/// What nobody waits for any more is not done behind the client's back. Calls
/// that gave up stay queued until the interface looks, and can fill the queue.
#[test]
fn calls_that_ended_before_their_turn_never_run() -> Checked {
    let mut fixture = Fixture::new(Duration::from_millis(20))?;
    let runs = Rc::new(Cell::new(0));
    fixture.host.add_tool(counting(&runs))?;
    let session = fixture.session()?;
    let mut waited = 0;
    loop {
        match session.call("count", Value::Null).wait() {
            Err(ToolError::TimedOut) => waited += 1,
            other => {
                assert_eq!(other, Err(ToolError::Busy));
                break;
            }
        }
        assert!(waited < 100, "the queue has no end");
    }
    assert!(waited > ToolHost::MAX_CALLS);
    fixture.ui.flush(fixture.ui.now())?;
    assert_eq!(runs.get(), 0);
    // There is room again.
    let next = session.call("count", Value::Null).wait();
    assert_eq!(next, Err(ToolError::TimedOut));
    Ok(())
}

/// The outcome of a call whose tool runs until its caller has given up. `None`
/// when the time was up before the tool had its turn.
fn outlasted(reads: bool) -> Checked<Option<ToolError>> {
    let mut fixture = Fixture::new(Duration::from_millis(300))?;
    let entered = Rc::new(Cell::new(false));
    let (waiting, given_up) = channel::<()>();
    let entering = entered.clone();
    let slow = move |_: &mut Runtime, _: Value| {
        entering.set(true);
        // Ends when the other end is dropped.
        let _ = given_up.recv_timeout(LIMIT);
        Ok(json!({}))
    };
    let tool = ApplicationTool::new("slow", "Is slow.", slow).read_only(reads);
    fixture.host.add_tool(tool)?;
    let session = fixture.session()?;
    let call = session.call("slow", Value::Null);
    let waiter = std::thread::spawn(move || {
        let result = call.wait();
        drop(waiting);
        result
    });
    while !waiter.is_finished() {
        fixture.ui.flush(fixture.ui.now())?;
        std::thread::yield_now();
    }
    let result = waiter.join().map_err(|_| "the waiter panicked")?;
    let error = result.err().ok_or("it answered")?;
    Ok(entered.get().then_some(error))
}

/// A tool that outlasts its call has changed something or not, which only
/// matters if it can change anything.
#[test]
fn a_tool_that_takes_too_long_is_told_from_one_that_never_ran() -> Checked {
    let unknown = ToolError::OutcomeUnknown { completed: None };
    let told = unknown.to_mcp_json();
    let told = &told["structuredContent"]["error"];
    assert_eq!(told["code"], "outcome_unknown");
    assert!(told.get("completed_steps").is_none());
    for (reads, expected) in [(false, unknown), (true, ToolError::TimedOut)] {
        let started = Instant::now();
        let error = loop {
            // On a busy computer it takes more than one try.
            if let Some(error) = outlasted(reads)? {
                break error;
            }
            assert!(started.elapsed() < LIMIT);
        };
        assert_eq!(error, expected);
    }
    Ok(())
}

/// Its caller does not hear how it went, but what began is finished.
#[test]
fn a_tool_whose_session_closes_while_it_runs_is_finished() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    let level = fixture.level.clone();
    let open = Rc::new(RefCell::new(None::<ToolSession>));
    let closing = open.clone();
    let tool = ApplicationTool::new("leave", "Closes its session.", move |_, _| {
        drop(closing.take());
        level.set(8)?;
        Ok(json!({}))
    });
    fixture.host.add_tool(tool)?;
    let session = fixture.session()?;
    let call = session.call("leave", Value::Null);
    open.replace(Some(session));
    assert_eq!(fixture.answer(call)?, Err(ToolError::Closed));
    assert_eq!(fixture.level.get()?, 8);
    Ok(())
}

/// What a tool does to its own host and runtime ends the calls, and nothing
/// waits for itself.
#[test]
fn a_tool_may_end_its_host_or_the_runtime() -> Checked {
    for shut_down in [false, true] {
        let Fixture { mut ui, host, .. } = Fixture::new(LIMIT)?;
        let own = Rc::new(RefCell::new(None::<ToolHost>));
        let ending = own.clone();
        let tool = ApplicationTool::new("end", "Ends.", move |ui, _| {
            if shut_down {
                ui.shutdown();
            } else {
                drop(ending.take());
            }
            Ok(json!({}))
        });
        host.add_tool(tool)?;
        let client = host.client();
        let session = client.open_session(client.grants())?;
        own.replace(Some(host));
        let mut call = session.call("end", Value::Null);
        let started = Instant::now();
        let result = loop {
            // The runtime reports that it has shut down.
            let flushed = ui.flush(ui.now());
            let ended = matches!(flushed, Err(RuntimeError::Closed));
            assert!(flushed.is_ok() || (shut_down && ended), "{flushed:?}");
            if let Some(result) = call.try_result() {
                break result;
            }
            assert!(started.elapsed() < LIMIT);
            std::thread::yield_now();
        };
        assert_eq!(result, Err(ToolError::Closed));
        let next = client.open_session(ToolGrants::new());
        assert_eq!(next.err(), Some(ToolError::Closed));
        // The tool holds what holds the host.
        drop(own.take());
    }
    Ok(())
}

/// The function has the runtime, and the work after it has the thread of the
/// call, for as long as it needs.
#[test]
fn work_is_done_away_from_the_interface() -> Checked {
    let mut fixture = Fixture::new(Duration::from_millis(500))?;
    let level = fixture.level.clone();
    let ui = std::thread::current().id();
    let measure = move |_: &mut Runtime, _| {
        assert_eq!(std::thread::current().id(), ui);
        let level = level.get()?;
        Ok(ToolWork::new(move |status| {
            assert_ne!(std::thread::current().id(), ui);
            // Longer than the interface may take.
            std::thread::sleep(Duration::from_millis(700));
            assert!(!status.is_cancelled());
            Ok(json!(level * 2))
        }))
    };
    let measure = ApplicationTool::with_work("measure", "Measures.", measure);
    fixture.host.add_tool(measure.read_only(true))?;
    let session = fixture.session()?;
    let started = Instant::now();
    let answer = loop {
        // On a busy computer the interface can be too late.
        match fixture.call(&session, "measure", Value::Null)? {
            Err(ToolError::TimedOut) => assert!(started.elapsed() < LIMIT),
            answer => break answer?,
        }
    };
    assert_eq!(answer, json!({ "result": 6 }));
    Ok(())
}

/// The call ends while its work is on the way from the interface.
#[test]
fn work_that_nobody_waits_for_does_not_begin() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    let open = Rc::new(RefCell::new(None::<ToolSession>));
    let closing = open.clone();
    let (dropped, drops) = channel::<()>();
    let dropped = RefCell::new(Some(dropped));
    let tool = ApplicationTool::with_work("leave", "Closes its session.", move |_, _| {
        drop(closing.take());
        let dropped = dropped.take();
        Ok(ToolWork::new(move |_| {
            let dropped = dropped.ok_or_else(|| ApplicationError::from("again"))?;
            dropped.send(()).map_err(ApplicationError::new)?;
            Ok(Value::Null)
        }))
    });
    fixture.host.add_tool(tool)?;
    let session = fixture.session()?;
    let mut call = session.call("leave", Value::Null);
    open.replace(Some(session));
    let started = Instant::now();
    let result = loop {
        fixture.ui.flush(fixture.ui.now())?;
        if let Some(result) = call.try_result() {
            break result;
        }
        assert!(started.elapsed() < LIMIT);
        std::thread::yield_now();
    };
    assert_eq!(result.map(drop), Err(ToolError::Closed));
    // Nothing is sent before the work is dropped.
    assert_eq!(
        drops.recv_timeout(LIMIT),
        Err(RecvTimeoutError::Disconnected)
    );
    Ok(())
}

/// Work keeps its place among the calls until it ends, also when it is cancelled.
#[test]
fn cancelled_work_counts_until_it_ends() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    let (began, begins) = channel();
    let released = Arc::new(AtomicBool::new(false));
    let release = released.clone();
    let hold = move |_: &mut Runtime, _| {
        let (began, released) = (began.clone(), released.clone());
        Ok(ToolWork::new(move |_| {
            began.send(()).map_err(ApplicationError::new)?;
            let started = Instant::now();
            while !released.load(Ordering::Acquire) && started.elapsed() < LIMIT {
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(Value::Null)
        }))
    };
    let hold = ApplicationTool::with_work("hold", "Holds on.", hold);
    fixture.host.add_tool(hold)?;
    let session = fixture.session()?;
    let start = |fixture: &mut Fixture| {
        let call = session.call("hold", Value::Null);
        let started = Instant::now();
        while begins.try_recv().is_err() {
            assert!(started.elapsed() < LIMIT);
            fixture.ui.flush(fixture.ui.now())?;
            std::thread::yield_now();
        }
        Checked::Ok(call)
    };
    for _ in 0..ToolHost::MAX_CALLS {
        drop(start(&mut fixture)?);
    }
    let one_more = fixture.call(&session, "hold", Value::Null)?;
    assert_eq!(one_more, Err(ToolError::Busy));
    release.store(true, Ordering::Release);
    let started = Instant::now();
    while fixture.call(&session, "hold", Value::Null)? == Err(ToolError::Busy) {
        assert!(started.elapsed() < LIMIT);
        std::thread::yield_now();
    }
    Ok(())
}

#[test]
fn work_that_nobody_waits_for_can_end() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    let (began, begins) = channel();
    let (ended, ends) = channel();
    let slow = move |_: &mut Runtime, _| {
        let (began, ended) = (began.clone(), ended.clone());
        Ok(ToolWork::new(move |status| {
            let started = Instant::now();
            began.send(()).map_err(ApplicationError::new)?;
            while !status.is_cancelled() && started.elapsed() < LIMIT {
                std::thread::yield_now();
            }
            ended
                .send(status.is_cancelled())
                .map_err(ApplicationError::new)?;
            Ok(Value::Null)
        }))
    };
    let slow = ApplicationTool::with_work("slow", "Takes long.", slow);
    fixture.host.add_tool(slow)?;
    for end in ["cancel", "close", "shut down"] {
        let session = fixture.session()?;
        let call = session.call("slow", Value::Null);
        let started = Instant::now();
        while begins.try_recv().is_err() {
            assert!(started.elapsed() < LIMIT);
            fixture.ui.flush(fixture.ui.now())?;
            std::thread::yield_now();
        }
        match end {
            "cancel" => drop(call),
            "close" => session.close(),
            _ => fixture.ui.shutdown(),
        }
        assert!(ends.recv_timeout(LIMIT)?);
    }
    Ok(())
}

#[test]
fn work_that_fails_says_how() -> Checked {
    let mut fixture = Fixture::new(LIMIT)?;
    let failing = |_: &mut Runtime, arguments: Value| {
        let how = arguments["how"].as_str().unwrap_or_default().to_owned();
        if how == "at once" {
            return Err(ToolFailure::new("test_early", "too early").into());
        }
        Ok(ToolWork::new(move |_| match how.as_str() {
            "with a code" => Err(ToolFailure::new("busy", "too late").into()),
            "with a message" => Err(ApplicationError::from("no").into()),
            _ => panic!("on purpose"),
        }))
    };
    let schema = json!({ "type": "object", "properties": { "how": { "type": "string" } } });
    let failing = ApplicationTool::with_work("fail", "Fails.", failing).input_schema(schema);
    fixture.host.add_tool(failing)?;
    let session = fixture.session()?;
    for (how, reason, message) in [
        ("at once", Some("test_early"), "too early"),
        // Not taken for the error of the crate.
        ("with a code", Some("busy"), "too late"),
        ("with a message", None, "no"),
    ] {
        let error = fixture.call(&session, "fail", json!({ "how": how }))?;
        let error = error.err().ok_or("it did not fail")?;
        assert_eq!((error.code(), error.reason()), ("application", reason));
        let told = &error.to_mcp_json()["structuredContent"]["error"];
        assert_eq!(told["code"], "application");
        assert_eq!(told.get("reason").and_then(Value::as_str), reason);
        assert_eq!(told["message"], message);
    }
    let panicked = fixture.call(&session, "fail", json!({ "how": "by panic" }))?;
    let unknown = ToolError::OutcomeUnknown { completed: None };
    assert_eq!(panicked, Err(unknown));
    Ok(())
}
