//! `ui_resize`: the size and scale of an application without windows.

use super::{Arguments, Deadline, clock::order, values};
use crate::{ToolError, ToolOutput, call::Slot, headless::Order, session::SessionShared};
use serde_json::{Map, Value, json};
use std::sync::Arc;

pub(super) const DESCRIPTION: &str = "\
Changes the size or the scale of the application's main window, to look at \
layouts for other screens. What is not given stays. `width` and `height` are in \
logical pixels; `scale` is how many image pixels each of them has, such as 1, \
1.25 or 2. The answer has the size and scale that components are laid out in, \
which differ when the user has zoomed. Bounds from earlier answers no longer hold.";

/// The largest side of a window, in logical pixels.
const SIDE: f32 = 10_000.0;
const SCALES: std::ops::RangeInclusive<f32> = 0.25..=8.0;

pub(super) fn schema() -> Value {
    let side = |description: &str| {
        json!({
            "type": "number",
            "minimum": 1,
            "maximum": SIDE,
            "description": description
        })
    };
    json!({
        "type": "object",
        "properties": {
            "width": side("In logical pixels, before the user's zoom."),
            "height": side("In logical pixels, before the user's zoom."),
            "scale": {
                "type": "number",
                "minimum": SCALES.start(),
                "maximum": SCALES.end(),
                "description": "Physical pixels per logical pixel, before the user's zoom."
            }
        },
        "additionalProperties": false,
        "minProperties": 1
    })
}

pub(super) fn run(
    session: &Arc<SessionShared>,
    mut arguments: Arguments,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<ToolOutput, ToolError> {
    let mut within = |name: &str, least: f32, most: f32| {
        let expected = format!("a number from {least} to {most}");
        arguments.any(name, &expected, |value| {
            let value = value.as_f64()?;
            (f64::from(least)..=f64::from(most))
                .contains(&value)
                .then_some(value)
        })
    };
    let width = within("width", 1.0, SIDE)?;
    let height = within("height", 1.0, SIDE)?;
    let scale = within("scale", *SCALES.start(), *SCALES.end())?;
    arguments.finish()?;
    if width.is_none() && height.is_none() && scale.is_none() {
        let message = "give `width`, `height` or `scale`".to_owned();
        return Err(ToolError::InvalidArguments(message));
    }
    let resize = Order::Resize {
        width: width.map(|width| width as f32),
        height: height.map(|height| height as f32),
        scale,
    };
    let obeyed = order(session, resize, deadline, call)?;
    let shown = obeyed.viewport;
    let mut answer = Map::new();
    answer.insert("observation".into(), session.observe().into());
    answer.insert("runtime_ms".into(), values::milliseconds(obeyed.now));
    for (name, value) in [
        ("width", values::single(shown.width())),
        ("height", values::single(shown.height())),
        ("scale", values::number(shown.scale())),
    ] {
        answer.insert(name.into(), value);
    }
    Ok(ToolOutput::new(answer.into()))
}
