//! `ui_capture`: an image of a window, a region or a component.

mod marks;

use super::{
    Arguments, Deadline,
    arguments::exclusive,
    header,
    hit_test::ask,
    input::brief,
    inspect::{self, Tree},
    values,
};
use crate::{
    ToolError, ToolOutput,
    call::Slot,
    input::{self, components, reaches},
    session::SessionShared,
};
use pert_ui::{
    FrameImage, Runtime, RuntimeError,
    inspection::{
        Capture, CaptureError, CaptureRequest, CaptureTarget, ComponentInspection, InspectionQuery,
        InspectionReply, Selector,
    },
};
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, sync::Arc};

pub(super) const DESCRIPTION: &str = "\
Returns a PNG image of a component (`id` or `path`), of a `region` of a window, \
or of a whole window; without arguments, of the main window. The answer says \
which part is shown: `clipped` is true when some of the target is out of view. \
The image can show a later state than an earlier `ui_inspect` answer. With \
`marks`, the controls are framed and labelled with their ids, which other tools \
take, and listed in the answer; ask for them to find your way in an image.";

/// The most components that are marked.
const MARKS: usize = 100;
/// The most controls in a window that are looked at for marks.
const LOOKED_AT: usize = 1000;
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
                                control that can be pressed there, or a list of ids. \
                                `marks_left_out` and `controls_not_checked` tell how \
                                many more there are or may be; capture a smaller part."
            }
        },
        "additionalProperties": false
    })
}

/// Which components to mark.
#[derive(Clone, Debug, PartialEq)]
enum Wanted {
    Controls,
    These(BTreeSet<u64>),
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

/// What may be marked in a window.
#[derive(Clone, Debug, Default, PartialEq)]
struct Looked {
    shown: Vec<Shown>,
    /// How many more there are that nobody has looked at.
    more: usize,
    /// Pixels of the window's image per logical pixel, across and down.
    scale: [f64; 2],
}

/// Whether two areas have more than an edge in common.
fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    let along = |side: usize| a[side] < b[side] + b[side + 2] && a[side] + a[side + 2] > b[side];
    along(0) && along(1)
}

/// The components in `window` that `wanted` means, all at one moment, and of
/// the controls those in the image of `target`.
fn look(
    ui: &mut Runtime,
    window: u64,
    wanted: &Wanted,
    target: &CaptureTarget,
) -> Result<Looked, input::Stop> {
    let all = match components(ui, window) {
        // It closed. The capture says so.
        Err(input::Stop::Refused(_)) => return Ok(Looked::default()),
        all => all?,
    };
    let viewport = ui.viewport();
    let extent = viewport.frame_extent();
    // As renderers do it. A window without a size has no image.
    let scale = [
        f64::from(extent.width()) / f64::from(viewport.width()),
        f64::from(extent.height()) / f64::from(viewport.height()),
    ];
    let bounds = |record: &ComponentInspection| record.details.box_model.border_box;
    let region = match target {
        CaptureTarget::Region {
            x,
            y,
            width,
            height,
            ..
        } => Some([*x, *y, *width, *height]),
        CaptureTarget::Component(id) => all.iter().find(|record| record.id == *id).and_then(bounds),
        CaptureTarget::Path(path) => {
            let is = |record: &&ComponentInspection| record.path.as_ref() == Some(path);
            all.iter().find(is).and_then(bounds)
        }
        _ => None,
    };
    let is_wanted = |record: &&ComponentInspection| match wanted {
        Wanted::Controls => input::operable(record),
        Wanted::These(ids) => ids.contains(&record.id),
    };
    let records = all.iter().filter(is_wanted);
    let shown = records.filter(|record| record.visible && !inspect::closed(record));
    let mut shown: Vec<_> = shown
        .filter_map(|record| {
            let bounds = record.details.box_model.border_box?;
            let bounds = record.details.validation.clip.unwrap_or(bounds);
            (bounds[2] > 0.0 && bounds[3] > 0.0).then(|| Shown {
                id: record.id,
                bounds,
                brief: brief(record),
            })
        })
        .collect();
    if *wanted != Wanted::Controls {
        return Ok(Looked {
            shown,
            more: 0,
            scale,
        });
    }
    if let Some(region) = region {
        shown.retain(|shown| overlap(shown.bounds, region));
    }
    let more = shown.len().saturating_sub(LOOKED_AT);
    shown.truncate(LOOKED_AT);
    let tree = Tree::new(&all);
    let mut reached = Vec::new();
    for shown in shown {
        let hit = reaches(ui, shown.bounds)?;
        if hit.is_some_and(|hit| hit == shown.id || tree.is_inside(hit, shown.id)) {
            reached.push(shown);
        }
    }
    // Of a control and the part it consists of, the part, which is later.
    let boxes: Vec<_> = reached.iter().map(|shown| shown.bounds).collect();
    let mut index = 0;
    reached.retain(|shown| {
        index += 1;
        !boxes[index..].contains(&shown.bounds)
    });
    Ok(Looked {
        shown: reached,
        more,
        scale,
    })
}

/// The window that `target` is in, and what went wrong in that flush.
fn window_of(
    session: &SessionShared,
    target: &CaptureTarget,
    deadline: Deadline,
) -> Result<(Option<u64>, Option<RuntimeError>), ToolError> {
    let selector = match target {
        CaptureTarget::Window(window) | CaptureTarget::Region { window, .. } => {
            return Ok((Some(*window), None));
        }
        CaptureTarget::Component(id) => Selector::id(*id),
        CaptureTarget::Path(path) => Selector::path(path.iter().cloned()),
        _ => return Ok((None, None)),
    };
    let query = InspectionQuery::components(selector);
    let reply = deadline.reply(&session.host.inspection.query(query)?)?;
    let found = reply.value.components.first();
    Ok((found.map(|record| record.window), reply.flush_error))
}

/// An image, and what to mark in it.
struct Marked {
    reply: InspectionReply<Result<Capture, CaptureError>>,
    looked: Looked,
    /// Whether the image shows the components where `looked` has them.
    exact: bool,
}

fn capture(
    session: &SessionShared,
    request: &CaptureRequest,
    wanted: Option<&Wanted>,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<Marked, ToolError> {
    let take = || deadline.reply(&session.host.inspection.capture(request.clone())?);
    let Some(wanted) = wanted else {
        return Ok(Marked {
            reply: take()?,
            looked: Looked::default(),
            exact: true,
        });
    };
    let look = |window| {
        let (wanted, target) = (wanted.clone(), request.target().clone());
        ask(session, deadline, call, move |ui| {
            look(ui, window, &wanted, &target)
        })
    };
    // An error shows once, and the image may come after that.
    let (window, mut flush_error) = window_of(session, request.target(), deadline)?;
    let mut before = match window {
        Some(window) => Some((window, look(window)?)),
        None => None,
    };
    let mut attempt = 1;
    loop {
        if call.is_settled() {
            return Err(ToolError::Cancelled);
        }
        let mut reply = take()?;
        flush_error = flush_error.or(reply.flush_error.take());
        reply.flush_error.clone_from(&flush_error);
        let Ok(image) = &reply.value else {
            return Ok(Marked {
                reply,
                looked: Looked::default(),
                exact: true,
            });
        };
        // A component can have moved to another window.
        let window = image.window;
        let after = (window, look(window)?);
        let exact = before.as_ref() == Some(&after);
        if exact || attempt == ATTEMPTS {
            return Ok(Marked {
                reply,
                looked: after.1,
                exact,
            });
        }
        before = Some(after);
        attempt += 1;
    }
}

/// Draws the marks and lists them in the answer.
fn mark(
    looked: Looked,
    capture: &Capture,
) -> Result<(Option<FrameImage>, Map<String, Value>), ToolError> {
    let Looked {
        mut shown,
        more,
        scale,
    } = looked;
    let [left, top, ..] = capture.region;
    shown.retain(|shown| overlap(shown.bounds, capture.region));
    let left_out = shown.len().saturating_sub(MARKS);
    shown.truncate(MARKS);

    let mut answer = Map::new();
    if left_out > 0 {
        answer.insert("marks_left_out".into(), left_out.into());
    }
    if more > 0 {
        answer.insert("controls_not_checked".into(), more.into());
    }
    if shown.is_empty() {
        answer.insert("marks".into(), json!([]));
        return Ok((None, answer));
    }
    let mut canvas = marks::Canvas::new(&capture.image, scale, [left, top]);
    let mut list = Vec::new();
    for shown in &shown {
        let place = canvas.place(shown.bounds);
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
    answer.insert("marks".into(), list.into());
    Ok((Some(image), answer))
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
        looked,
        exact,
    } = capture(session, &request, wanted.as_ref(), deadline, call)?;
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
    if call.is_settled() {
        // The rest takes time, and nobody waits for it.
        return Err(ToolError::Cancelled);
    }
    let mut marked = None;
    if wanted.is_some() {
        let (image, marks) = mark(looked, &capture)?;
        marked = image;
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
