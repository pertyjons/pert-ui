//! What a tool is and what it answers, independent of the transport.

use base64::Engine as _;
use serde_json::{Value, json};

/// A tool a session offers.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ToolDescription {
    /// The name to call it by.
    pub name: &'static str,
    /// What it does, written for an AI client.
    pub description: &'static str,
    /// JSON Schema of the arguments, an object.
    pub input_schema: Value,
    /// Whether the tool leaves the application's state as it is.
    pub read_only: bool,
}

impl ToolDescription {
    /// This tool as an entry of an MCP `tools/list` response.
    #[must_use]
    pub fn to_mcp_json(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": self.input_schema,
            "annotations": { "readOnlyHint": self.read_only, "openWorldHint": false },
        })
    }
}

/// The answer of a successful call.
///
/// It owns everything, so it can be sent to another thread. A capture is the
/// only answer with images.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ToolOutput {
    /// The answer as a JSON object.
    pub structured: Value,
    /// Images as encoded PNG files, which `structured` describes.
    pub images: Vec<Vec<u8>>,
}

impl ToolOutput {
    pub(crate) fn new(structured: Value) -> Self {
        Self {
            structured,
            images: Vec::new(),
        }
    }

    /// This answer as the `result` of an MCP `tools/call` response: the JSON
    /// object both as text and as structured content, then the images in
    /// base64.
    #[must_use]
    pub fn to_mcp_json(&self) -> Value {
        let mut content = vec![json!({ "type": "text", "text": self.structured.to_string() })];
        content.extend(self.images.iter().map(|png| {
            let data = base64::engine::general_purpose::STANDARD.encode(png);
            json!({ "type": "image", "data": data, "mimeType": "image/png" })
        }));
        json!({
            "content": content,
            "structuredContent": self.structured,
            "isError": false,
        })
    }
}
