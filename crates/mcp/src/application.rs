//! Tools of the application's own, beside those that know only the interface.

use crate::{
    ToolDescription, ToolError, ToolGrants, ToolHost, ToolOutput,
    call::Slot,
    session::SessionShared,
    ticket::Ticket,
    tools::{Arguments, Deadline, no_such_argument},
};
use pert_ui::{ApplicationError, Capacity, Mailbox, Runtime, RuntimeError, SendError, UiSender};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fmt,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
};

type Run = dyn Fn(&mut Runtime, Value) -> Result<Answer, RuntimeError>;

/// What a tool's function gives back on the UI thread.
enum Answer {
    Now(Value),
    Later(ToolWork),
}

/// The rest of a tool's work, to run away from the UI thread. See
/// [`ApplicationTool::with_work`].
#[must_use = "the work is done only when a tool's function returns it"]
pub struct ToolWork(Box<Work>);

type Work = dyn FnOnce(&WorkStatus) -> Result<Value, RuntimeError> + Send;

impl ToolWork {
    /// Work that owns everything it needs and gives the tool's answer.
    pub fn new(
        work: impl FnOnce(&WorkStatus) -> Result<Value, RuntimeError> + Send + 'static,
    ) -> Self {
        Self(Box::new(work))
    }
}

impl fmt::Debug for ToolWork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolWork").finish_non_exhaustive()
    }
}

/// Tells [`ToolWork`] whether anyone still waits for its answer. The end of the
/// [`ToolHost`] or its [`Runtime`] does not wait for work that runs, so work that
/// must not break off in the middle is not for this.
pub struct WorkStatus(Arc<Slot>);

impl WorkStatus {
    /// Whether the client has cancelled the call or its session has closed, as it
    /// also does when the [`ToolHost`] or its [`Runtime`] ends. The answer goes nowhere then, so work that takes long should look now and then,
    /// and end.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.is_settled()
    }
}

impl fmt::Debug for WorkStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkStatus")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

/// An error of an application's own tool with a code of its own, which a program
/// can act on without reading the message.
///
/// Return it from a tool's function or [`ToolWork`]; it converts into the
/// [`RuntimeError`] those return. The client gets the code as `reason`, beside the
/// `code` that is `application` for every error of such a tool, so it cannot be
/// taken for one of [`ToolError::code`]. Keep a code the same once clients know it.
///
/// ```
/// use pert_ui_mcp::{ApplicationTool, ToolFailure};
/// use serde_json::json;
///
/// let open = ApplicationTool::new("mixer_open", "Opens a song by its name.", |_, arguments| {
///     if arguments["name"] != "Waltz" {
///         let message = "there is no such song; `mixer_songs` lists them";
///         return Err(ToolFailure::new("no_such_song", message).into());
///     }
///     Ok(json!({ "opened": "Waltz" }))
/// })
/// .input_schema(json!({
///     "type": "object",
///     "properties": { "name": { "type": "string" } },
///     "required": ["name"]
/// }));
/// # drop(open);
/// ```
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct ToolFailure {
    code: &'static str,
    message: String,
}

impl ToolFailure {
    /// An error with a stable `code` such as `no_such_song`, and a message
    /// that says what to do instead.
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// The code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.code
    }

    /// The message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The code in what a tool's function returned, if it has one.
    pub(crate) fn code_of(error: &RuntimeError) -> Option<&'static str> {
        match error {
            RuntimeError::Application(error) => error.downcast_ref::<Self>().map(Self::code),
            _ => None,
        }
    }
}

impl From<ToolFailure> for ApplicationError {
    fn from(failure: ToolFailure) -> Self {
        Self::new(failure)
    }
}

impl From<ToolFailure> for RuntimeError {
    fn from(failure: ToolFailure) -> Self {
        ApplicationError::from(failure).into()
    }
}

/// What a tool runs, on the UI thread.
#[derive(Clone)]
pub(crate) struct Function(Rc<Run>);

/// A tool that the application adds with [`ToolHost::add_tool`], for what the
/// interface alone does not tell or takes many steps, such as opening a
/// project.
///
/// Its function runs on the UI thread with the [`Runtime`], in a flush, like the
/// handler of a [`Mailbox`]. The interface stands still meanwhile, so a tool that
/// takes long does only what needs the runtime there, and leaves the rest to
/// [`ToolWork`]; see [`Self::with_work`].
///
/// The function never runs for a call that was cancelled or out of time before
/// its turn. Once it runs, nothing interrupts it. If the caller stops waiting
/// before it returns, the call fails with [`ToolError::OutcomeUnknown`], or with
/// [`ToolError::TimedOut`] if the tool is [read-only](Self::read_only). A call that
/// was cancelled, or whose session closed, fails with [`ToolError::Cancelled`] or
/// [`ToolError::Closed`] also when the function has run.
///
/// It gets the arguments as a JSON object. Those that the schema requires are
/// there, and there are no others if it says so; see [`Self::input_schema`]. The
/// function must check their types and values itself: the schema tells a client
/// what to send, but does not hold it to that. An
/// answer that is not a JSON object is wrapped in one, as `result`. An error
/// fails the call with [`ToolError::Application`] and nothing else, and the client
/// reads its message, and gets the code of a [`ToolFailure`]. Neither the answer
/// nor the message is shortened or searched for private text.
///
/// ```
/// use pert_ui::{ApplicationError, prelude::*};
/// use pert_ui_mcp::{ApplicationTool, HostKind, ToolGrants, ToolHost, ToolOptions};
/// use serde_json::json;
///
/// # let mut ui = Runtime::with_fonts(FontSource::fixed(
/// #     FontData::from_static(pert_ui_noto::SANS),
/// #     FontData::from_static(pert_ui_noto::SANS_MONO),
/// # )?);
/// let tempo = ui.signal(120_u64);
/// ui.mount_tree(Element::new("title", Label::new("Mixer")))?;
/// let options = ToolOptions::new("Mixer", HostKind::Headless);
/// let host = ToolHost::attach(&mut ui, options.grants(ToolGrants::new().input(true)))?;
///
/// let set_tempo = ApplicationTool::new(
///     "mixer_set_tempo",
///     "Sets the tempo of the song.",
///     move |_, arguments| {
///         let wanted = arguments["bpm"].as_u64().filter(|bpm| (20..=300).contains(bpm));
///         let bpm = wanted.ok_or(ApplicationError::from("`bpm` must be from 20 to 300"))?;
///         tempo.set(bpm)?;
///         Ok(json!({ "bpm": bpm }))
///     },
/// )
/// .input_schema(json!({
///     "type": "object",
///     "properties": { "bpm": { "type": "integer", "minimum": 20, "maximum": 300 } },
///     "required": ["bpm"],
///     "additionalProperties": false,
/// }));
/// host.add_tool(set_tempo)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use = "a tool does nothing until it is added to a host"]
pub struct ApplicationTool {
    name: String,
    description: String,
    input_schema: Option<Value>,
    read_only: bool,
    run: Rc<Run>,
}

impl ApplicationTool {
    /// The most characters in a name.
    pub const MAX_NAME: usize = 64;

    /// A tool that takes no arguments and may change the application.
    ///
    /// `name` has up to [`Self::MAX_NAME`] ASCII letters, digits, `_` and `-`.
    /// Names that start with `ui_` belong to this crate. Start with the name of
    /// the application, since a client can have tools from several.
    /// `description` tells an AI client what the tool does and when to use it.
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        run: impl Fn(&mut Runtime, Value) -> Result<Value, RuntimeError> + 'static,
    ) -> Self {
        let run = move |ui: &mut Runtime, arguments| run(ui, arguments).map(Answer::Now);
        Self::running(name.into(), description.into(), Rc::new(run))
    }

    /// A tool as from [`Self::new`] whose answer takes long to work out.
    ///
    /// `run` is called on the UI thread with the [`Runtime`], takes what the work
    /// needs and returns it as [`ToolWork`]. That runs on the thread of the call,
    /// while the interface goes on. It gives the answer, or an error, as the
    /// function of [`Self::new`] does.
    ///
    /// [`ToolOptions::call_timeout`](crate::ToolOptions::call_timeout) limits only
    /// how long the call waits for the UI thread. The work takes the time it
    /// needs, though a client can give up earlier, and nothing interrupts it: it
    /// looks at [`WorkStatus::is_cancelled`] itself. Work whose call has ended before
    /// it began is dropped. Until it ends it counts as one
    /// of the [`ToolHost::MAX_CALLS`] that run at once. The end of the application does
    /// not wait for it, so what must not break off in the middle is not for this.
    /// Work that panics fails the
    /// call with [`ToolError::OutcomeUnknown`].
    ///
    /// ```
    /// use pert_ui_mcp::{ApplicationTool, ToolWork};
    /// use serde_json::json;
    ///
    /// # fn take_audio(_: &pert_ui::Runtime) -> Vec<f32> { vec![0.5, -0.25] }
    /// let measure = ApplicationTool::with_work(
    ///     "mixer_measure",
    ///     "Measures how loud the song is. Takes some seconds.",
    ///     |ui, _| {
    ///         let audio: Vec<f32> = take_audio(ui);
    ///         Ok(ToolWork::new(move |status| {
    ///             let mut peak = 0.0_f32;
    ///             for part in audio.chunks(4096) {
    ///                 if status.is_cancelled() {
    ///                     break;
    ///                 }
    ///                 peak = part.iter().fold(peak, |peak, x| peak.max(x.abs()));
    ///             }
    ///             Ok(json!({ "peak": peak }))
    ///         }))
    ///     },
    /// )
    /// .read_only(true);
    /// # drop(measure);
    /// ```
    pub fn with_work(
        name: impl Into<String>,
        description: impl Into<String>,
        run: impl Fn(&mut Runtime, Value) -> Result<ToolWork, RuntimeError> + 'static,
    ) -> Self {
        let run = move |ui: &mut Runtime, arguments| run(ui, arguments).map(Answer::Later);
        Self::running(name.into(), description.into(), Rc::new(run))
    }

    fn running(name: String, description: String, run: Rc<Run>) -> Self {
        Self {
            name,
            description,
            input_schema: None,
            read_only: false,
            run,
        }
    }

    /// Lets the tool take the arguments that `schema` describes, a JSON Schema
    /// whose `type` is `object`. Without one, a call with arguments is refused.
    ///
    /// A call without a name in the schema's `required` is refused, and so is one
    /// with a name that is not in `properties` if `additionalProperties` is `false`
    /// and there are no `patternProperties`. The rest of the schema is only told
    /// to the client.
    ///
    /// It can be written by hand or derived from the type that the function reads
    /// its arguments into, here with the `schemars` crate:
    ///
    /// ```
    /// use pert_ui::ApplicationError;
    /// use pert_ui_mcp::ApplicationTool;
    /// use serde_json::json;
    ///
    /// #[derive(serde::Deserialize, schemars::JsonSchema)]
    /// #[serde(deny_unknown_fields)]
    /// struct Tempo {
    ///     /// Beats per minute.
    ///     #[schemars(range(min = 20, max = 300))]
    ///     bpm: u16,
    /// }
    ///
    /// let set_tempo = ApplicationTool::new("mixer_set_tempo", "Sets the tempo.", |_, given| {
    ///     let Tempo { bpm } = serde_json::from_value(given).map_err(ApplicationError::new)?;
    ///     // The range is only told to the client.
    ///     if !(20..=300).contains(&bpm) {
    ///         return Err(ApplicationError::from("`bpm` must be from 20 to 300").into());
    ///     }
    ///     Ok(json!({ "bpm": bpm }))
    /// })
    /// .input_schema(schemars::schema_for!(Tempo).to_value());
    ///
    /// # let mut ui = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none());
    /// # let kind = pert_ui_mcp::HostKind::Headless;
    /// # let options = pert_ui_mcp::ToolOptions::new("Mixer", kind);
    /// # let mut host = pert_ui_mcp::ToolHost::attach(&mut ui, options)?;
    /// host.add_tool(set_tempo)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn input_schema(mut self, schema: Value) -> Self {
        self.input_schema = Some(schema);
        self
    }

    /// Whether the tool leaves everything as it is. Every session may then use
    /// it. Otherwise, as when this is not called, it takes a session with
    /// [`ToolGrants::input`]. Nothing checks that a tool keeps this promise.
    pub const fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Its two halves: what sessions know, and what the UI thread runs.
    pub(crate) fn define(self) -> Result<(Offered, Function), ToolDefinitionError> {
        let Self {
            name,
            description,
            input_schema,
            read_only,
            run,
        } = self;
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        if name.is_empty() || name.len() > Self::MAX_NAME || !name.chars().all(allowed) {
            return Err(ToolDefinitionError::InvalidName(name));
        }
        if name.starts_with("ui_") {
            return Err(ToolDefinitionError::ReservedName(name));
        }
        let nothing =
            || json!({ "type": "object", "properties": {}, "additionalProperties": false });
        let input_schema = input_schema.unwrap_or_else(nothing);
        let Some(shape) = Shape::of(&input_schema) else {
            return Err(ToolDefinitionError::InvalidSchema(name));
        };
        let description = ToolDescription {
            name,
            description,
            input_schema,
            read_only,
            open_world: None,
        };
        Ok((Offered { description, shape }, Function(run)))
    }
}

impl fmt::Debug for ApplicationTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApplicationTool")
            .field("name", &self.name)
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

/// Why [`ToolHost::add_tool`] refused a tool.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ToolDefinitionError {
    /// The name is empty, too long or has a character that clients may refuse.
    #[error("a tool's name must be 1 to 64 ASCII letters, digits, `_` and `-`: {0:?}")]
    InvalidName(String),
    /// The name starts with `ui_`, as those of this crate's tools do.
    #[error("names that start with `ui_` are reserved: {0:?}")]
    ReservedName(String),
    /// The host has a tool with this name.
    #[error("there already is a tool {0:?}")]
    DuplicateName(String),
    /// The host was dropped or its runtime has shut down, so no session will open.
    #[error("the tool host has closed")]
    Closed,
    /// The schema is not a JSON object whose `type` is `object`, which MCP
    /// requires, or its `properties` does not hold a schema by each name, or its
    /// `required` is not a list of names. Its other fields are not checked.
    #[error(
        "the input schema of tool {0:?} must have the `type` `object`, and usable \
         `properties` and `required`"
    )]
    InvalidSchema(String),
}

/// What a schema says of an arguments object as a whole.
#[derive(Debug, Default)]
struct Shape {
    required: Vec<String>,
    /// The only names there are, unless others may be sent too.
    names: Option<Vec<String>>,
}

impl Shape {
    /// `None` when `schema` is not one that a client could use.
    fn of(schema: &Value) -> Option<Self> {
        if schema.get("type")?.as_str()? != "object" {
            return None;
        }
        let names = match schema.get("properties") {
            None => Vec::new(),
            Some(properties) => {
                let properties = properties.as_object()?;
                let schema = |value: &Value| value.is_object() || value.is_boolean();
                if !properties.values().all(schema) {
                    return None;
                }
                properties.keys().cloned().collect()
            }
        };
        let required = match schema.get("required") {
            None => Vec::new(),
            Some(required) => {
                let names = required.as_array()?.iter();
                names
                    .map(|name| name.as_str().map(str::to_owned))
                    .collect::<Option<_>>()?
            }
        };
        let closed = schema.get("additionalProperties") == Some(&Value::Bool(false))
            && match schema.get("patternProperties") {
                None => true,
                Some(patterns) => patterns.as_object()?.is_empty(),
            };
        Some(Self {
            required,
            names: closed.then_some(names),
        })
    }

    fn check(&self, arguments: &Value) -> Result<(), ToolError> {
        let sent = |name: &String| arguments.get(name).is_some();
        if let Some(missing) = self.required.iter().find(|name| !sent(name)) {
            let message = format!("`{missing}` is missing");
            return Err(ToolError::InvalidArguments(message));
        }
        if let (Some(names), Some(fields)) = (&self.names, arguments.as_object())
            && let Some(unknown) = fields.keys().find(|name| !names.contains(name))
        {
            return Err(no_such_argument(unknown));
        }
        Ok(())
    }
}

/// What the sessions know of a tool.
#[derive(Debug)]
pub(crate) struct Offered {
    description: ToolDescription,
    shape: Shape,
}

impl Offered {
    pub(crate) fn name(&self) -> &str {
        &self.description.name
    }

    pub(crate) fn description(&self) -> ToolDescription {
        self.description.clone()
    }

    pub(crate) const fn grant(&self) -> ToolGrants {
        ToolGrants::new().input(!self.description.read_only)
    }
}

/// A call on its way to the UI thread.
pub(crate) struct Order {
    tool: Arc<Offered>,
    arguments: Value,
    ticket: Ticket,
    reply: Sender<Result<Answer, RuntimeError>>,
}

/// The functions, on the UI thread, by the names of their tools.
pub(crate) struct Registry {
    functions: Rc<RefCell<BTreeMap<String, Function>>>,
    _orders: Mailbox<Order>,
}

impl Registry {
    pub(crate) fn open(ui: &Runtime) -> Result<(Self, UiSender<Order>), RuntimeError> {
        let functions = Rc::new(RefCell::new(BTreeMap::<String, Function>::new()));
        let known = functions.clone();
        // Calls that gave up leave their orders behind until the next flush.
        let capacity = Capacity::new(ToolHost::MAX_CALLS * 4)?;
        let orders = ui.mailbox(capacity, move |ui, order| {
            let Order {
                tool,
                arguments,
                ticket,
                reply,
            } = order;
            // Not borrowed while it runs, since it may add another tool.
            let function = known.borrow().get(tool.name()).cloned();
            if let Some(function) = function
                && ticket.start()
            {
                let outcome = (function.0)(ui, arguments);
                ticket.finish();
                // Without a receiver, the caller has given up.
                let _ = reply.send(outcome);
            }
            Ok(())
        })?;
        let sender = orders.sender();
        let registry = Self {
            functions,
            _orders: orders,
        };
        Ok((registry, sender))
    }

    pub(crate) fn add(&self, name: String, function: Function) {
        self.functions.borrow_mut().insert(name, function);
    }
}

/// Has the UI thread run `tool`.
pub(crate) fn run(
    tool: &Arc<Offered>,
    session: &Arc<SessionShared>,
    arguments: Value,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<ToolOutput, ToolError> {
    let arguments = Arguments::new(arguments)?.into_value();
    tool.shape.check(&arguments)?;
    let ticket = Ticket::new(session, call, deadline);
    let (reply, answer) = channel();
    let order = Order {
        tool: tool.clone(),
        arguments,
        ticket: ticket.clone(),
        reply,
    };
    session
        .host
        .application
        .send(order)
        .map_err(|error| match error {
            SendError::Full(_) => ToolError::Busy,
            SendError::Closed(_) => ToolError::Closed,
        })?;
    let outcome = ticket.wait(&answer, tool.description.read_only)?;
    let answer = match outcome.map_err(ToolError::Application)? {
        Answer::Now(answer) => answer,
        Answer::Later(_) if call.is_settled() => return Err(ToolError::Cancelled),
        Answer::Later(ToolWork(work)) => {
            work(&WorkStatus(call.clone())).map_err(ToolError::Application)?
        }
    };
    match answer {
        object @ Value::Object(_) => Ok(ToolOutput::new(object)),
        other => Ok(ToolOutput::new(json!({ "result": other }))),
    }
}
