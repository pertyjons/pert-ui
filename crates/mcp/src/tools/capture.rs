//! `ui_capture`: an image of a window, a region or a component.

mod marks;

use super::{
    Arguments, Deadline, arguments::exclusive, header, hit_test::ask, input::brief, inspect, values,
};
use crate::{
    ToolError, ToolOutput,
    call::Slot,
    input::{self, reachable},
    session::SessionShared,
};
use pert_ui::{
    FrameImage,
    inspection::{
        Capture, CaptureError, CaptureRequest, CaptureTarget, ComponentInspection, Detail,
        InspectionQuery, InspectionReply, Selector,
    },
};
use serde_json::{Map, Value, json};
use std::sync::Arc;

pub(super) const DESCRIPTION: &str = "\
Returns a PNG image of a component (`id` or `path`), of a `region` of a window, \
or of a whole window; without arguments, of the main window. The answer says \
which part is shown: `clipped` is true when some of the target is out of view. \
The image can show a later state than an earlier `ui_inspect` answer. With \
`marks`, the controls are framed and labelled with their ids, which other tools \
take, and listed in the answer; ask for them to find your way in an image.";

/// The most components that are marked.
const MARKS: usize = 100;
/// How often to try for an image and marks of the same moment.
const ATTEMPTS: usize = 3;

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
            },
            "marks": {
                "type": ["boolean", "array"],
                "items": { "type": "integer", "minimum": 0 },
                "description": "Frame and label components in the image: `true` for every \
                                control that can be pressed there, or a list of ids."
            }
        },
        "additionalProperties": false
    })
}

/// Which components to mark.
#[derive(Debug, PartialEq)]
enum Wanted {
    Controls,
    These(Vec<u64>),
}

fn read_marks(arguments: &mut Arguments) -> Result<Option<Wanted>, ToolError> {
    let read = |value: &Value| match value {
        Value::Bool(marks) => Some(marks.then_some(Wanted::Controls)),
        Value::Array(ids) => {
            let ids: Option<_> = ids.iter().map(Value::as_u64).collect();
            ids.map(|ids| Some(Wanted::These(ids)))
        }
        _ => None,
    };
    let marks = arguments.any("marks", "true, false or a list of ids", read)?;
    Ok(marks.flatten())
}

/// A component that may be marked, where it is in view.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    id: u64,
    bounds: [f32; 4],
    brief: Value,
}

/// The components in `window` that `wanted` means.
fn shown(
    session: &SessionShared,
    window: u64,
    wanted: &Wanted,
    deadline: Deadline,
) -> Result<Vec<Shown>, ToolError> {
    let query = InspectionQuery::components(Selector::Window(window)).detail(Detail::Semantics);
    let reply = deadline.reply(&session.host.inspection.query(query)?)?;
    let wanted = |record: &&ComponentInspection| match wanted {
        Wanted::Controls => input::operable(record),
        Wanted::These(ids) => ids.contains(&record.id),
    };
    let records = reply.value.components.iter().filter(wanted);
    let shown = records.filter(|record| record.visible && !inspect::closed(record));
    let shown = shown.filter_map(|record| {
        let bounds = record.details.box_model.border_box?;
        let bounds = record.details.validation.clip.unwrap_or(bounds);
        (bounds[2] > 0.0 && bounds[3] > 0.0).then(|| Shown {
            id: record.id,
            bounds,
            brief: brief(record),
        })
    });
    Ok(shown.collect())
}

/// The window that `target` is in.
fn window_of(
    session: &SessionShared,
    target: &CaptureTarget,
    deadline: Deadline,
) -> Result<Option<u64>, ToolError> {
    let selector = match target {
        CaptureTarget::Window(window) | CaptureTarget::Region { window, .. } => {
            return Ok(Some(*window));
        }
        CaptureTarget::Component(id) => Selector::id(*id),
        CaptureTarget::Path(path) => Selector::path(path.iter().cloned()),
        _ => return Ok(None),
    };
    let query = InspectionQuery::components(selector);
    let reply = deadline.reply(&session.host.inspection.query(query)?)?;
    let found = reply.value.components.first();
    Ok(found.map(|record| record.window))
}

/// An image, and what to mark in it.
struct Marked {
    reply: InspectionReply<Result<Capture, CaptureError>>,
    shown: Vec<Shown>,
    /// Whether the image shows the components where `shown` has them.
    exact: bool,
}

fn capture(
    session: &SessionShared,
    request: &CaptureRequest,
    wanted: Option<&Wanted>,
    deadline: Deadline,
) -> Result<Marked, ToolError> {
    let take = || deadline.reply(&session.host.inspection.capture(request.clone())?);
    let window = match wanted {
        Some(_) => window_of(session, request.target(), deadline)?,
        None => None,
    };
    let (Some(wanted), Some(window)) = (wanted, window) else {
        return Ok(Marked {
            reply: take()?,
            shown: Vec::new(),
            exact: true,
        });
    };
    let mut before = shown(session, window, wanted, deadline)?;
    let mut attempt = 1;
    loop {
        let reply = take()?;
        let after = shown(session, window, wanted, deadline)?;
        let exact = before == after;
        if exact || attempt == ATTEMPTS {
            return Ok(Marked {
                reply,
                shown: after,
                exact,
            });
        }
        before = after;
        attempt += 1;
    }
}

/// Draws the marks and lists them in the answer.
fn mark(
    session: &SessionShared,
    wanted: &Wanted,
    mut shown: Vec<Shown>,
    capture: &Capture,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<(FrameImage, Map<String, Value>), ToolError> {
    let [left, top, width, height] = capture.region;
    shown.retain(|shown| {
        let [x, y, wide, high] = shown.bounds;
        x < left + width && x + wide > left && y < top + height && y + high > top
    });
    if *wanted == Wanted::Controls {
        let boxes: Vec<_> = shown.iter().map(|shown| (shown.id, shown.bounds)).collect();
        let window = capture.window;
        let reached = ask(session, deadline, call, move |ui| {
            reachable(ui, window, &boxes)
        })?;
        let mut reached = reached.into_iter();
        shown.retain(|_| reached.next() == Some(true));
        // Of a control and the part it consists of, the part, which is later.
        let boxes: Vec<_> = shown.iter().map(|shown| shown.bounds).collect();
        let mut index = 0;
        shown.retain(|shown| {
            index += 1;
            !boxes[index..].contains(&shown.bounds)
        });
    }
    let left_out = shown.len().saturating_sub(MARKS);
    shown.truncate(MARKS);

    let mut canvas = marks::Canvas::new(&capture.image, capture.scale);
    let mut list = Vec::new();
    for shown in &shown {
        let [x, y, width, height] = shown.bounds;
        let place = canvas.place([x - left, y - top, width, height]);
        canvas.frame(place, shown.id);
        let mut entry = shown.brief.clone();
        entry["box"] = place.to_vec().into();
        list.push(entry);
    }
    // Over every frame, so that no number is crossed out.
    canvas.label();
    let image = canvas.finish().map_err(|error| {
        // The size is that of an image, so this does not happen.
        ToolError::Capture(CaptureError::Frame(error))
    })?;
    let mut answer = Map::new();
    answer.insert("marks".into(), list.into());
    if left_out > 0 {
        answer.insert("marks_left_out".into(), left_out.into());
    }
    Ok((image, answer))
}

pub(super) fn run(
    session: &SessionShared,
    mut arguments: Arguments,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<ToolOutput, ToolError> {
    let id = arguments.number("id")?;
    let path = arguments.path("path")?;
    let region = arguments.numbers("region", "[x, y, width, height] in logical pixels")?;
    let window = arguments.number("window")?;
    let overlay = arguments.flag("overlay")?;
    let wanted = read_marks(&mut arguments)?;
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
    let Marked {
        reply,
        shown,
        exact,
    } = capture(session, &request, wanted.as_ref(), deadline)?;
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
    let mut marked = None;
    if let Some(wanted) = &wanted {
        let (image, marks) = mark(session, wanted, shown, &capture, deadline, call)?;
        marked = Some(image);
        answer.extend(marks);
        if !exact {
            // Something moves all the time, so some marks can be beside it.
            answer.insert("marks_can_be_off".into(), true.into());
        }
    }
    let png = marked.as_ref().unwrap_or(&capture.image).encode_png();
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
