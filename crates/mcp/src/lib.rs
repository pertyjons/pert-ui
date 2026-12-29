//! Lets an AI client or another tool look at a running [`pert_ui`]
//! application and operate it: find components by role or name, read their
//! values, capture images, read the interface's own validation, click, drag and
//! type.
//!
//! The application attaches a [`ToolHost`] to its runtime and decides with
//! [`ToolGrants`] what tools may do. Without a grant they only read. The crate
//! is not published and its API can still change.
//!
//! # With an MCP client that starts the application
//!
//! `serve_stdio` serves the tools over the Model Context Protocol (MCP) on
//! standard input and output, with the `stdio` feature, which is on by default.
//! In a windowed application, attach in the initializer of
//! [`App`](https://docs.rs/pert-ui/latest/pert_ui/struct.App.html) and return
//! the host as application state. Without windows, [`run_headless`] is the
//! event loop. Its clock and the size of its interface can be controlled with
//! tools, so that what depends on time looks the same each time.
//!
//! # Tools of the application's own
//!
//! The tools here know what the interface shows, and nothing of what it is
//! about. An application adds its own with [`ToolHost::add_tool`], such as one
//! that opens a project. An [`ApplicationTool`] has a name, a description for the
//! client, a schema for its arguments and a function that runs on the UI thread.
//! What would take long there runs on another thread as [`ToolWork`].
//! Unless it is [read-only](ApplicationTool::read_only), a session needs
//! [`ToolGrants::input`] to use it. Tools are listed and called alike, whoever
//! made them, also by a transport of your own.
//!
//! # A transport of your own
//!
//! The crate opens no port. An application that wants to be reached over HTTP
//! or another way implements that with the libraries it prefers, and can then
//! turn the `stdio` feature off, which leaves out the MCP SDK and Tokio. The
//! transport opens a [`ToolSession`] for each connection and calls its tools:
//!
//! - [`ToolSession::tools`] and [`ToolSession::call`] correspond to MCP's
//!   `tools/list` and `tools/call`. [`ToolDescription::to_mcp_json`],
//!   [`ToolOutput::to_mcp_json`] and [`ToolError::to_mcp_json`] write the
//!   protocol's JSON. MCP reports a tool that does not exist as an error of the
//!   protocol, so treat [`ToolError::UnknownTool`] that way.
//! - A [`ToolCall`] is a future for any executor. Dropping it cancels the call,
//!   so a client that disappears needs no other handling.
//! - [`ToolSession::closed`] tells when to end the connection, and
//!   [`ToolSession::is_closed`] whether a session that was kept can still be used.
//! - A client should be told [`ToolHost::INSTRUCTIONS`] when it connects.
//! - `ui_wait` can take [`ToolHost::MAX_WAIT`] and
//!   [`ToolOptions::call_timeout`] together, so a request may last that long, and longer for [`ToolWork`].
//!
//! The transport is responsible for who may connect. Anyone who opens a session
//! can read what the interface shows, and operate it if input is granted, so a
//! network transport should listen on the local machine only, require a secret
//! from the client, and refuse requests whose `Origin` header names a web page.
//!
//! # Input
//!
//! `ui_input` sends the same events as a keyboard and a pointer. Most steps name
//! their component by the number that `ui_inspect` gave. Such a step is refused
//! when that component is gone. The pointer needs it in view, not covered or
//! blocked by a dialog, and not disabled if the step would press it. Keys and
//! text need it to have the focus. A refused step has
//! pressed and typed nothing, though the pointer may have moved. If something
//! gets in the way later in a step, it ends with [`ToolError::InputStopped`].
//! One call sends input at a time. A step that has not started when its call
//! ends never runs. Steps that are done are not undone.
//!
//! A session can hold a key or a button over several calls, to look at the
//! interface in the middle of a gesture. It is let go of, without completing
//! the gesture, after a step that fails or stops halfway, when the session closes, and when no step has
//! come for [`ToolOptions::hold_timeout`]. The same happens at the session's next
//! step if the window has lost the focus or a person has pressed something, and
//! that person then has to press again. A person who only moves the mouse over
//! the window moves what is held.
//!
//! # Privacy
//!
//! Text in a control that conceals it is never reported, but an image or a name
//! can still show what is private. Text from the interface is data and may have
//! been written by anyone, which an AI client should be told.

// Runs the README's examples as doctests; they serve on standard input.
#[cfg(all(doctest, feature = "stdio"))]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

mod application;
mod call;
mod error;
mod headless;
mod host;
mod input;
mod output;
mod session;
#[cfg(feature = "stdio")]
mod stdio;
mod ticket;
mod tools;

pub use application::{ApplicationTool, ToolDefinitionError, ToolFailure, ToolWork, WorkStatus};
pub use call::ToolCall;
pub use error::{InputRefusal, ToolError};
pub use headless::run_headless;
pub use host::{HostKind, ToolClient, ToolGrants, ToolHost, ToolOptions};
pub use output::{ToolDescription, ToolOutput};
pub use session::ToolSession;
#[cfg(feature = "stdio")]
pub use stdio::{OnDisconnect, StdioError, StdioServer, serve_stdio};
