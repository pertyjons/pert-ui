//! `ui_capture`: an image of a window, a region or a component.

use super::{Arguments, Deadline, arguments::exclusive, header, values};
use crate::{ToolError, ToolOutput, session::SessionShared};
use pert_ui::inspection::{CaptureRequest, CaptureTarget};
use serde_json::{Value, json};

pub(super) const DESCRIPTION: &str = "\
Returns a PNG image of a component (`id` or `path`), of a `region` of a window, \
or of a whole window; without arguments, of the main window. The answer says \
which part is shown: `clipped` is true when some of the target is out of view. \
The image can show a later state than an earlier `ui_inspect` answer.";

/// The most pixels of an image: a window of 3840 x 2160 and some more.
const PIXELS: usize = 10_000_000;
/// The most bytes of an encoded image.
const BYTES: usize = 8 * 1024 * 1024;

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "integer", "minimum": 0, "description": "A component's id." },
            "path": {
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "description": "A component's key path."
            },
            "region": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 4,
                "maxItems": 4,
                "description": "[x, y, width, height] in the window's logical pixels."
            },
            "window": {
                "type": "integer",
                "minimum": 0,
                "description": "A window's id. The main window when missing."
            },
            "overlay": {
                "type": "boolean",
                "description": "Include a development overlay, if one is shown."
            }
        },
        "additionalProperties": false
    })
}

pub(super) fn run(
    session: &SessionShared,
    mut arguments: Arguments,
    deadline: Deadline,
) -> Result<ToolOutput, ToolError> {
    let id = arguments.number("id")?;
    let path = arguments.path("path")?;
    let region = arguments.numbers("region", "[x, y, width, height] in logical pixels")?;
    let window = arguments.number("window")?;
    let overlay = arguments.flag("overlay")?;
    arguments.finish()?;
    exclusive(&[
        ("id", id.is_some()),
        ("path", path.is_some()),
        ("region", region.is_some()),
    ])?;
    exclusive(&[
        ("id", id.is_some()),
        ("path", path.is_some()),
        ("window", window.is_some()),
    ])?;
    let window = window.unwrap_or(session.host.primary_window);
    let target = if let Some(id) = id {
        CaptureTarget::Component(id)
    } else if let Some(path) = path {
        CaptureTarget::Path(path)
    } else if let Some([x, y, width, height]) = region {
        CaptureTarget::Region {
            window,
            x,
            y,
            width,
            height,
        }
    } else {
        CaptureTarget::Window(window)
    };
    let request = CaptureRequest::new(target).include_overlay(overlay);
    let reply = deadline.reply(&session.host.inspection.capture(request)?)?;
    let mut answer = header(session, &reply);
    let capture = reply.value.map_err(ToolError::Capture)?;
    let (width, height) = (capture.image.width(), capture.image.height());
    let too_large = |bytes| ToolError::ImageTooLarge {
        width,
        height,
        bytes,
    };
    let pixels = width as usize * height as usize;
    if pixels > PIXELS {
        return Err(too_large(pixels * 4));
    }
    let png = capture.image.encode_png();
    if png.len() > BYTES {
        return Err(too_large(png.len()));
    }
    answer.insert("runtime_ms".into(), values::milliseconds(capture.at));
    answer.insert("window".into(), capture.window.into());
    if let Some(component) = capture.component {
        answer.insert("component".into(), component.into());
    }
    answer.insert("region".into(), values::pixels(capture.region));
    answer.insert("clipped".into(), capture.clipped.into());
    answer.insert("scale".into(), values::number(capture.scale));
    answer.insert("overlay".into(), capture.overlay.into());
    answer.insert(
        "image".into(),
        json!({ "width": width, "height": height, "bytes": png.len() }),
    );
    Ok(ToolOutput {
        structured: answer.into(),
        images: vec![png],
    })
}
