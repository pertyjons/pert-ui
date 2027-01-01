//! Why a tool could not answer.

use crate::ToolFailure;
use pert_ui::{
    RuntimeError, SendError,
    inspection::{CaptureError, RequestError, WaitError},
};
use serde_json::{Value, json};
use std::time::Duration;

/// Why a step of `ui_input` was not sent, or `ui_hit_test` found no place.
///
/// [`Self::code`] is stable and meant for programs. The numbers are those that
/// `ui_inspect` reports.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum InputRefusal {
    /// The component or window is no longer there. A replacement under the same
    /// key has another number.
    #[error("the component is no longer there; inspect again")]
    Gone,
    /// The component, or the row or part that the pointer would reach, is
    /// disabled.
    #[error("component {id} is disabled")]
    Disabled {
        /// The disabled component.
        id: u64,
    },
    /// The editor can be read but not changed.
    #[error("component {id} is read-only")]
    ReadOnly {
        /// The editor.
        id: u64,
    },
    /// The place the step means is hidden, scrolled away or outside the
    /// component.
    #[error("that place in component {id} is not in view; reveal it or choose another")]
    NotInView {
        /// The component.
        id: u64,
    },
    /// The component is on a page, in a tab or in another place that is not open,
    /// so its number cannot be set. Only the application can show it when its
    /// whole window is hidden.
    #[error("component {id} is hidden; reveal it first, unless its whole window is hidden")]
    Hidden {
        /// The hidden component.
        id: u64,
    },
    /// The component draws no such row, or more than one has the name.
    #[error("component {id} has no such item, or several with that name")]
    NoSuchItem {
        /// The component.
        id: u64,
    },
    /// Another component would get the press: one in front, or a control inside
    /// the target.
    #[error("the pointer would reach component {by} instead")]
    Covered {
        /// The component that would get it.
        by: u64,
    },
    /// An open dialog keeps input from the target.
    #[error("dialog {by} is open and blocks the component")]
    Blocked {
        /// The dialog.
        by: u64,
    },
    /// The press would close an open menu or popover and do nothing else.
    #[error("the press would only close component {by}; close it first, for example with Escape")]
    WouldDismiss {
        /// The menu or popover.
        by: u64,
    },
    /// The focus is not at the component or inside it.
    #[error("component {id} does not have the keyboard focus; click it first")]
    NotFocused {
        /// The component.
        id: u64,
    },
    /// Text was sent without naming a component, and nothing has the focus.
    #[error("nothing has the keyboard focus; click where the text should go first")]
    NothingFocused,
    /// The focused component takes no text now.
    #[error("component {id} takes no text now")]
    NotAnEditor {
        /// The component.
        id: u64,
    },
    /// The component has no number that can be set.
    #[error("component {id} has no number to set; for text, click it and send `text`")]
    NoNumber {
        /// The component.
        id: u64,
    },
    /// Somebody is changing the value: it is dragged, or typed and not confirmed.
    #[error("the value of component {id} is being edited, or cannot be edited now")]
    BeingEdited {
        /// The component.
        id: u64,
    },
    /// The number is outside the range, not a whole step, has more decimals than
    /// the parameter keeps, or is refused by the
    /// application. The value is what it was.
    #[error("component {id} does not take that number; `value` tells its range")]
    NumberRefused {
        /// The component.
        id: u64,
    },
    /// A key or a button is held, by a person, another session or, for a step
    /// that needs it free, by this one.
    #[error("a key or button is already held")]
    InputHeld,
    /// The step continues what the session holds, and it does not hold that.
    #[error("nothing is held that this step could continue; press first")]
    NothingHeld,
    /// Something else ended what the session held, or joined in: the window
    /// lost the focus or was hidden, or a person used the keyboard or the
    /// mouse. The rest was let go of too, without completing anything.
    #[error("what was held was interrupted and let go of; inspect and start again")]
    Interrupted,
    /// The press would join the previous click, and the clock of the interface
    /// stands still: `ui_clock` has paused it, or the application flushes the
    /// runtime with the same time over and over.
    #[error("the press would join the previous click, and the interface's clock stands still; {}", go_on(*wait, *paused))]
    TooSoon {
        /// How far to advance the clock.
        wait: Duration,
        /// Whether `ui_clock` has paused it, so that `ui_clock` can advance it too.
        paused: bool,
    },
    /// The drag would end outside the window it starts in.
    #[error("the drag would end outside its window")]
    OutsideWindow,
    /// A container on the way to the component keeps it hidden, or a dialog
    /// blocks it. Containers that did open stay open.
    #[error("the application keeps component {id} hidden")]
    NotRevealed {
        /// The component.
        id: u64,
    },
    /// The interface did not take the step in time. It never will.
    #[error("the interface did not take the step in time, and it was withdrawn")]
    Expired,
}

/// What makes the clock run again.
fn go_on(wait: Duration, paused: bool) -> String {
    if paused {
        let wait = wait.as_millis();
        format!("call `ui_clock` with `advance_ms` {wait} and try again")
    } else {
        "the application has to flush its runtime with a time that moves on".into()
    }
}

impl InputRefusal {
    /// A stable identifier of the reason, such as `covered`.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Gone => "gone",
            Self::Disabled { .. } => "disabled",
            Self::ReadOnly { .. } => "read_only",
            Self::NotInView { .. } => "not_in_view",
            Self::Hidden { .. } => "hidden",
            Self::NoSuchItem { .. } => "no_such_item",
            Self::Covered { .. } => "covered",
            Self::Blocked { .. } => "blocked",
            Self::WouldDismiss { .. } => "would_dismiss",
            Self::NotFocused { .. } => "not_focused",
            Self::NothingFocused => "nothing_focused",
            Self::NotAnEditor { .. } => "not_an_editor",
            Self::NoNumber { .. } => "no_number",
            Self::BeingEdited { .. } => "being_edited",
            Self::NumberRefused { .. } => "number_refused",
            Self::InputHeld => "input_held",
            Self::NothingHeld => "nothing_held",
            Self::Interrupted => "interrupted",
            Self::TooSoon { .. } => "too_soon",
            Self::OutsideWindow => "outside_window",
            Self::NotRevealed { .. } => "not_revealed",
            Self::Expired => "expired",
        }
    }
}

/// What had started when a call ended without knowing how it went.
fn began(completed: Option<usize>) -> String {
    completed.map_or_else(|| "it ".into(), |step| format!("step {step} "))
}

/// Why a tool call or a session failed.
///
/// [`Self::code`] is stable and meant for programs, and the message for people
/// and AI clients. The messages of this crate do not repeat the values
/// of texts in the arguments, which may be private, but can name an argument that
/// a tool does not have. [`Self::Application`], [`Self::Runtime`] and
/// [`Self::InputFailed`] pass on an error whose message the application may have
/// written.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ToolError {
    /// No tool has this name, or the session may not use it.
    /// [`ToolSession::tools`](crate::ToolSession::tools) lists the names.
    #[error("there is no such tool in this session")]
    UnknownTool,
    /// The session asks for more than the application granted.
    #[error("the application does not grant this")]
    NotGranted,
    /// An argument is missing, unknown or has a wrong type or range. The text
    /// names the argument.
    #[error("{0}")]
    InvalidArguments(String),
    /// A page of an earlier `ui_inspect` answer is no longer kept.
    #[error("the cursor has expired; inspect again")]
    ExpiredCursor,
    /// The answer to compare with is no longer kept, or its number never was
    /// that of such an answer.
    #[error("no such answer is kept to compare with; look again and compare with that")]
    ExpiredObservation,
    /// The answer to compare with, or the present state, is not complete, so a
    /// comparison could miss changes.
    #[error("there is too much to compare, or it was not complete; use narrower filters")]
    IncompleteObservation,
    /// Too many calls are unanswered, or the interface has not looked for so long
    /// that those which gave up fill its queue. Wait, then try again.
    #[error("too many calls are waiting; wait for one to finish")]
    Busy,
    /// The interface did not answer in time. It may be busy, or its window may
    /// not be able to draw.
    #[error("the interface did not answer in time")]
    TimedOut,
    /// The caller cancelled the call, or its result was already taken.
    #[error("the call was cancelled")]
    Cancelled,
    /// The session, the host or the runtime has closed. No later call can
    /// succeed.
    #[error("the session has closed")]
    Closed,
    /// The interface could not be captured.
    #[error("the capture failed: {0}")]
    Capture(CaptureError),
    /// The image is larger than a reply may be. Capture a component or a region.
    #[error(
        "the image is too large ({width} x {height} pixels, {bytes} bytes); \
         capture a component or a smaller region"
    )]
    ImageTooLarge {
        /// Width in physical pixels.
        width: u32,
        /// Height in physical pixels.
        height: u32,
        /// Size as PNG, or without compression when it was not encoded.
        bytes: usize,
    },
    /// Only an application that [`run_headless`](crate::run_headless) runs can
    /// do this.
    #[error("the application does not run in the way that this needs")]
    Unsupported,
    /// The runtime refused an operation.
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
    /// A tool of the application's own answered with an error. What it had done
    /// by then depends on the tool.
    #[error(transparent)]
    Application(RuntimeError),
    /// The component that `ui_hit_test` was told to aim at cannot be aimed at.
    #[error("{0}")]
    Unreachable(InputRefusal),
    /// Another call is sending input. One does at a time, over all sessions.
    #[error("another call is sending input; wait for it to finish")]
    InputInUse,
    /// A step of `ui_input` was refused and nothing of it was sent, except that
    /// the pointer may have moved to it.
    #[error("step {completed} was refused: {refusal}")]
    InputRefused {
        /// The steps before it, which are done and stay done.
        completed: usize,
        /// Why.
        refusal: InputRefusal,
    },
    /// A step of `ui_input` was given up when some of it was done: a click made
    /// something else appear where the next one of a double click was due, a key
    /// moved the focus away, what a drag was meant for went away, or only some
    /// of the containers around a component could be opened. Keys and buttons
    /// have been let go of, without completing a drag.
    #[error("step {completed} was stopped when some of it was done: {refusal}")]
    InputStopped {
        /// The steps before it, which are done and stay done.
        completed: usize,
        /// What got in the way.
        refusal: InputRefusal,
    },
    /// The application reported an error during a step of `ui_input`. Keys and
    /// buttons have been let go of, without completing a drag.
    #[error("step {completed} failed: {error}")]
    InputFailed {
        /// The steps before it, which are done and stay done.
        completed: usize,
        /// Whether some of the step's input was sent, so that it may have had
        /// an effect.
        sent: bool,
        /// The error, which the application's host gets too.
        error: RuntimeError,
    },
    /// The time was up while the interface was carrying out a step of
    /// `ui_input`, an order of `ui_clock` or `ui_resize`, or a tool of the
    /// application's own, or it broke off without an answer. Inspect before
    /// trying again.
    #[error("{}had started when the call ended without an answer; its outcome is unknown", began(*.completed))]
    OutcomeUnknown {
        /// The steps of `ui_input` before it, which are done and stay done.
        /// `None` for tools without steps, or when it is not known.
        completed: Option<usize>,
    },
    /// The system could not start a thread.
    #[error("could not start a thread: {0}")]
    Thread(String),
}

impl ToolError {
    /// A stable identifier of the kind of failure, such as `timed_out`. Every
    /// error of a tool of the application's own is `application`; a [`ToolFailure`]
    /// also has a [`reason`](Self::reason).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownTool => "unknown_tool",
            Self::NotGranted => "not_granted",
            Self::InvalidArguments(_) => "invalid_arguments",
            Self::ExpiredCursor => "expired_cursor",
            Self::ExpiredObservation => "expired_observation",
            Self::IncompleteObservation => "incomplete_observation",
            Self::Busy => "busy",
            Self::TimedOut => "timed_out",
            Self::Cancelled => "cancelled",
            Self::Closed => "closed",
            Self::Capture(_) => "capture_failed",
            Self::ImageTooLarge { .. } => "image_too_large",
            Self::Unsupported => "unsupported",
            Self::Runtime(_) => "runtime",
            Self::Application(_) => "application",
            Self::InputInUse => "input_in_use",
            Self::Unreachable(refusal) | Self::InputRefused { refusal, .. } => refusal.code(),
            Self::InputStopped { .. } => "input_stopped",
            Self::InputFailed { .. } => "input_failed",
            Self::OutcomeUnknown { .. } => "outcome_unknown",
            Self::Thread(_) => "thread",
        }
    }

    /// The more exact reason of an error whose [`code`](Self::code) does not tell:
    /// the code of a [`ToolFailure`], or of the refusal that stopped `ui_input`.
    #[must_use]
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Application(error) => ToolFailure::code_of(error),
            Self::InputStopped { refusal, .. } => Some(refusal.code()),
            _ => None,
        }
    }

    /// This error as the `result` of an MCP `tools/call` response, with
    /// `isError` set. A client shows such a result to its model, which it need
    /// not do with a protocol error. It has the [`code`](Self::code), the message and,
    /// if there is one, the [`reason`](Self::reason). For a failed step of `ui_input` it also
    /// tells how many steps were completed.
    #[must_use]
    pub fn to_mcp_json(&self) -> Value {
        let mut error = json!({ "code": self.code(), "message": self.to_string() });
        if let Self::InputRefused { completed, .. }
        | Self::InputStopped { completed, .. }
        | Self::InputFailed { completed, .. }
        | Self::OutcomeUnknown {
            completed: Some(completed),
        } = self
        {
            error["completed_steps"] = (*completed).into();
        }
        if let Some(reason) = self.reason() {
            error["reason"] = reason.into();
        }
        if let Self::InputFailed { sent, .. } = self {
            error["sent"] = (*sent).into();
        }
        let error = json!({ "error": error });
        json!({
            "content": [{ "type": "text", "text": error.to_string() }],
            "structuredContent": error,
            "isError": true,
        })
    }
}

/// Why the UI thread was not given a message.
pub(crate) fn not_sent<T>(error: SendError<T>) -> ToolError {
    match error {
        SendError::Full(_) => ToolError::Busy,
        SendError::Closed(_) => ToolError::Closed,
    }
}

impl From<RequestError> for ToolError {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Full => Self::Busy,
            RequestError::CommandsDisabled => Self::NotGranted,
            // `Closed`, and any later reason why no request can be made.
            _ => Self::Closed,
        }
    }
}

impl From<WaitError> for ToolError {
    fn from(error: WaitError) -> Self {
        match error {
            WaitError::Timeout => Self::TimedOut,
            // The service cancels its requests when it closes.
            _ => Self::Closed,
        }
    }
}
