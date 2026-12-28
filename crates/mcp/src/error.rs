//! Why a tool could not answer.

use pert_ui::{
    RuntimeError,
    inspection::{CaptureError, RequestError, WaitError},
};
use serde_json::{Value, json};

/// Why a tool call or a session failed.
///
/// [`Self::code`] is stable and meant for programs, and the message for people
/// and AI clients. Neither repeats argument values, which may be private.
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
    /// Too many calls are unanswered. Wait for one, then try again.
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
    /// The runtime refused an operation.
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
    /// The system could not start a thread.
    #[error("could not start a thread: {0}")]
    Thread(String),
}

impl ToolError {
    /// A stable identifier of the kind of failure, such as `timed_out`.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownTool => "unknown_tool",
            Self::NotGranted => "not_granted",
            Self::InvalidArguments(_) => "invalid_arguments",
            Self::ExpiredCursor => "expired_cursor",
            Self::Busy => "busy",
            Self::TimedOut => "timed_out",
            Self::Cancelled => "cancelled",
            Self::Closed => "closed",
            Self::Capture(_) => "capture_failed",
            Self::ImageTooLarge { .. } => "image_too_large",
            Self::Runtime(_) => "runtime",
            Self::Thread(_) => "thread",
        }
    }

    /// This error as the `result` of an MCP `tools/call` response, with
    /// `isError` set. A client shows such a result to its model, which it need
    /// not do with a protocol error.
    #[must_use]
    pub fn to_mcp_json(&self) -> Value {
        let error = json!({ "error": { "code": self.code(), "message": self.to_string() } });
        json!({
            "content": [{ "type": "text", "text": error.to_string() }],
            "structuredContent": error,
            "isError": true,
        })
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
