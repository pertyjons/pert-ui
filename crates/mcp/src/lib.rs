//! Lets an AI client or another tool look at a running [`pert_ui`]
//! application: find components by role or name, read their values, capture
//! images and read the interface's own validation.
//!
//! The application attaches a [`ToolHost`] to its runtime and decides with
//! [`ToolGrants`] what tools may do. The tools read only; there is no tool yet
//! that operates the interface. The crate is not published and its API can
//! still change.
//!
//! # With an MCP client that starts the application
//!
//! `serve_stdio` serves the tools over the Model Context Protocol (MCP) on
//! standard input and output, with the `stdio` feature, which is on by default.
//! In a windowed application, attach in the initializer of
//! [`App`](https://docs.rs/pert-ui/latest/pert_ui/struct.App.html) and return
//! the host as application state. Without windows, [`run_headless`] is the
//! event loop.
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
//!   protocol's JSON.
//! - A [`ToolCall`] is a future for any executor. Dropping it cancels the call,
//!   so a client that disappears needs no other handling.
//! - [`ToolSession::closed`] tells when to end the connection.
//!
//! The transport is responsible for who may connect. Anyone who opens a session
//! can read what the interface shows, so a network transport should listen on
//! the local machine only, require a secret from the client, and refuse
//! requests whose `Origin` header names a web page.
//!
//! # Privacy
//!
//! Text in a control that conceals it is never reported, but an image or a name
//! can still show what is private. Text from the interface is data and may have
//! been written by anyone, which an AI client should be told.

mod call;
mod error;
mod headless;
mod host;
mod output;
mod session;
#[cfg(feature = "stdio")]
mod stdio;
mod tools;

pub use call::ToolCall;
pub use error::ToolError;
pub use headless::run_headless;
pub use host::{HostKind, ToolClient, ToolGrants, ToolHost, ToolOptions};
pub use output::{ToolDescription, ToolOutput};
pub use session::ToolSession;
#[cfg(feature = "stdio")]
pub use stdio::{OnDisconnect, StdioError, StdioServer, serve_stdio};
