//! Tools of the application's own, beside those that know only the interface.

use crate::{
    ToolDescription, ToolError, ToolGrants, ToolHost, ToolOutput,
    call::Slot,
    session::SessionShared,
    ticket::Ticket,
    tools::{Arguments, Deadline},
};
use pert_ui::{Capacity, Mailbox, Runtime, RuntimeError, SendError, UiSender};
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

type Run = dyn Fn(&mut Runtime, Value) -> Result<Value, RuntimeError>;

/// A tool that the application adds with [`ToolHost::add_tool`], for what the
/// interface alone does not tell or takes many steps, such as opening a
/// project.
///
/// Its function runs on the UI thread with the [`Runtime`], in a flush, like the
/// handler of a [`Mailbox`]. The interface stands still meanwhile, so start long
/// work elsewhere and let another tool or the interface tell how it goes. The
/// function is not interrupted. It never runs for a call that was cancelled or
/// out of time before its turn. When the time is up while it runs, the call
/// fails with [`ToolError::OutcomeUnknown`], or with [`ToolError::TimedOut`] if
/// the tool is [read-only](Self::read_only).
///
/// It gets the arguments as a JSON object, and must check them itself: the
/// schema tells a client what to send, but nothing holds the client to it. An
/// answer that is not a JSON object is wrapped in one, as `result`. An error
/// fails the call with [`ToolError::Application`] and nothing else, and the client
/// reads its message. Neither the answer nor the message is shortened or
/// searched for private text.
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
/// let root = ui.mount_tree(Element::new("title", Label::new("Mixer")))?;
/// let options = ToolOptions::new("Mixer", HostKind::Headless);
/// let host = ToolHost::attach(&mut ui, &root, options.grants(ToolGrants::new().input(true)))?;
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
        Self {
            name: name.into(),
            description: description.into(),
            input_schema: None,
            read_only: false,
            run: Rc::new(run),
        }
    }

    /// Lets the tool take the arguments that `schema` describes, a JSON Schema
    /// whose `type` is `object`. Without one, a call with arguments is refused.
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
    /// The schema is not a JSON object whose `type` is `object`, which MCP
    /// requires. Its other fields are not checked.
    #[error("the input schema of tool {0:?} must be an object whose `type` is `object`")]
    InvalidSchema(String),
}

/// What the sessions know of a tool.
#[derive(Debug)]
pub(crate) struct Offered {
    description: ToolDescription,
    takes_arguments: bool,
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
    reply: Sender<Result<Value, RuntimeError>>,
}

/// The functions, on the UI thread, by the names of their tools.
pub(crate) struct Registry {
    functions: Rc<RefCell<BTreeMap<String, Rc<Run>>>>,
    _orders: Mailbox<Order>,
}

impl Registry {
    pub(crate) fn open(ui: &Runtime) -> Result<(Self, UiSender<Order>), RuntimeError> {
        let functions = Rc::new(RefCell::new(BTreeMap::<String, Rc<Run>>::new()));
        let known = functions.clone();
        let orders = ui.mailbox(Capacity::new(ToolHost::MAX_CALLS)?, move |ui, order| {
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
                let outcome = function(ui, arguments);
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

    /// Adds `tool` to `offered` as well, which holds the same tools.
    pub(crate) fn add(
        &self,
        tool: ApplicationTool,
        offered: &mut Vec<Arc<Offered>>,
    ) -> Result<(), ToolDefinitionError> {
        let ApplicationTool {
            name,
            description,
            input_schema,
            read_only,
            run,
        } = tool;
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        if name.is_empty() || name.len() > ApplicationTool::MAX_NAME || !name.chars().all(allowed) {
            return Err(ToolDefinitionError::InvalidName(name));
        }
        if name.starts_with("ui_") {
            return Err(ToolDefinitionError::ReservedName(name));
        }
        if offered.iter().any(|other| other.name() == name) {
            return Err(ToolDefinitionError::DuplicateName(name));
        }
        if let Some(schema) = &input_schema
            && schema.get("type").and_then(Value::as_str) != Some("object")
        {
            return Err(ToolDefinitionError::InvalidSchema(name));
        }
        let takes_arguments = input_schema.is_some();
        let nothing =
            || json!({ "type": "object", "properties": {}, "additionalProperties": false });
        self.functions.borrow_mut().insert(name.clone(), run);
        offered.push(Arc::new(Offered {
            description: ToolDescription {
                name,
                description,
                input_schema: input_schema.unwrap_or_else(nothing),
                read_only,
            },
            takes_arguments,
        }));
        Ok(())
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
    let arguments = Arguments::new(arguments)?;
    let arguments = if tool.takes_arguments {
        arguments.into_value()
    } else {
        arguments.finish()?;
        json!({})
    };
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
    let outcome = match ticket.wait(&answer) {
        // It changes nothing, so it does not matter how far it came.
        Err(ToolError::OutcomeUnknown { .. }) if tool.description.read_only => {
            return Err(ToolError::TimedOut);
        }
        outcome => outcome?,
    };
    match outcome.map_err(ToolError::Application)? {
        object @ Value::Object(_) => Ok(ToolOutput::new(object)),
        other => Ok(ToolOutput::new(json!({ "result": other }))),
    }
}
