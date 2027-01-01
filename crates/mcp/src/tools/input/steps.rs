//! What a call asks for: the schema of its steps, and how they are read.

use crate::{
    ToolError,
    input::{Action, Aim, Destination, Key, Place, held_keys, modifiers},
    tools::{
        Arguments,
        arguments::{exclusive, required},
        invalid,
        schema::{id, numbers, text, whole},
    },
};
use pert_ui::{Modifiers, PointerButton};
use serde_json::{Value, json};

/// The most steps of one call.
const STEPS: usize = 20;
/// The most presses of a key in one step.
const REPEATS: u64 = 50;
/// The most bytes of text in one step.
const TEXT: usize = 20_000;

const KEY: &str = "a key such as Enter, Tab, Escape, Backspace, ArrowDown, PageUp, F2 or S, with \
     modifiers as in Ctrl+Shift+S; Primary is Ctrl, or Cmd on macOS";
const MODIFIERS: &str = "modifiers such as Ctrl or Ctrl+Shift";
const HELD: &str = "one key, or modifiers such as Shift or Ctrl+Shift";
const PAIR: &str = "[x, y]";

pub(in crate::tools) fn schema() -> Value {
    let pair = |description: &str| numbers(2, description);
    let step = json!({
        "type": "object",
        "properties": {
            "do": {
                "type": "string",
                "enum": [
                    "click", "hover", "drag", "scroll", "key", "text", "set_value", "reveal",
                    "press", "move", "release", "cancel", "key_down", "key_up"
                ]
            },
            "id": id("The component, by its id from `ui_inspect`. For key, key_down and text: the \
                      component that must have the focus, or nothing for what has it in \
                      `window`. For move: where to go, instead of `by`. Otherwise required, \
                      except for release, cancel and key_up."),
            "at": pair("Where in the component, as fractions of its width and height: [0, 0] is \
                        the top left. The middle of what is in view when missing. For click, \
                        hover, scroll, press, move and the start of a drag."),
            "item": id("For click, hover, scroll, drag, press and move: a row that the component draws itself, \
                        by its index in `items`."),
            "item_name": text("The row, by its name. Together with `item` both must fit."),
            "button": {
                "type": "string",
                "enum": ["primary", "secondary", "middle"],
                "description": "For click and press; primary when missing."
            },
            "count": whole(1, REPEATS, "Clicks in quick succession, at most 3: 2 is a double click. \
                                        For a key, how often to press it."),
            "modifiers": text(&format!("For click, drag and scroll: {MODIFIERS}.")),
            "by": pair("For drag, move and scroll: how far, in logical pixels. A positive scroll shows \
                        later content."),
            "to": pair("For drag: where to end, as fractions of the component, or of `to_id`."),
            "to_id": id("For drag: another component to end on, in its middle without `to`."),
            "key": text(&format!("For key: {KEY}. For key_down and key_up: {HELD}.")),
            "window": id("For key, key_down and text without `id`: the window. The main window when missing."),
            "text": text("For text: what to type where the caret is. It goes to what has the focus; \
                 with `id`, only if that is this component."),
            "value": {
                "type": "number",
                "description": "For set_value: the number, in the unit and the range of the \
                                component's `value`. The component needs neither the focus nor \
                                to be scrolled into view, but `reveal` it first when its \
                                `placement` is hidden."
            }
        },
        "required": ["do"],
        "additionalProperties": false
    });
    json!({
        "type": "object",
        "properties": {
            "steps": { "type": "array", "items": step, "minItems": 1, "maxItems": STEPS }
        },
        "required": ["steps"],
        "additionalProperties": false
    })
}

pub(in crate::tools) fn read_aim(step: &mut Arguments) -> Result<Aim, ToolError> {
    let id = required(step.number("id")?, "id")?;
    let at = step.numbers("at", PAIR)?;
    let index = step.number("item")?;
    let name = step.text("item_name")?;
    let item = index.is_some() || name.is_some();
    exclusive(&[("at", at.is_some()), ("item", item)])?;
    let place = match at {
        Some(at) => Place::At(at),
        None if item => Place::Item {
            // An index beyond the address space is beyond every list.
            index: index.map(|index| usize::try_from(index).unwrap_or(usize::MAX)),
            name,
        },
        None => Place::Middle,
    };
    Ok(Aim { id, place })
}

/// What must have the focus for keys and text: a component, or else a window.
fn read_focus(step: &mut Arguments) -> Result<(Option<u64>, Option<u64>), ToolError> {
    let focus = step.number("id")?;
    let window = step.number("window")?;
    exclusive(&[("id", focus.is_some()), ("window", window.is_some())])?;
    Ok((focus, window))
}

fn read_button(step: &mut Arguments) -> Result<PointerButton, ToolError> {
    let button = step.parsed(
        "button",
        "primary, secondary or middle",
        |name| match name {
            "primary" => Some(PointerButton::Primary),
            "secondary" => Some(PointerButton::Secondary),
            "middle" => Some(PointerButton::Middle),
            _ => None,
        },
    )?;
    Ok(button.unwrap_or(PointerButton::Primary))
}

fn read_modifiers(step: &mut Arguments) -> Result<Modifiers, ToolError> {
    let held = step.parsed("modifiers", MODIFIERS, modifiers)?;
    Ok(held.unwrap_or_default())
}

fn read_count(step: &mut Arguments, most: u64) -> Result<u8, ToolError> {
    match step.number("count")? {
        None => Ok(1),
        Some(count) if (1..=most).contains(&count) => Ok(u8::try_from(count).unwrap_or(u8::MAX)),
        Some(_) => Err(invalid(format!("`count` must be from 1 to {most}"))),
    }
}

/// What `value` must be.
const EXACT: &str = "a number that a 64-bit float holds exactly";

/// A number, unless it is a whole one that would become another.
fn exact(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    let whole = value.as_i64().map(i128::from);
    let whole = whole.or_else(|| value.as_u64().map(i128::from));
    whole
        .is_none_or(|whole| number as i128 == whole)
        .then_some(number)
}

fn read_step(step: Value) -> Result<Action, ToolError> {
    let mut step = Arguments::new(step)?;
    let kind = required(step.text("do")?, "do")?;
    let action = match kind.as_str() {
        "click" => Action::Click {
            aim: read_aim(&mut step)?,
            button: read_button(&mut step)?,
            count: read_count(&mut step, 3)?,
            modifiers: read_modifiers(&mut step)?,
        },
        "hover" => Action::Hover(read_aim(&mut step)?),
        "scroll" => Action::Scroll {
            aim: read_aim(&mut step)?,
            by: required(step.numbers("by", PAIR)?, "by")?,
            modifiers: read_modifiers(&mut step)?,
        },
        "drag" => {
            let aim = read_aim(&mut step)?;
            let by = step.numbers("by", PAIR)?;
            let to = step.numbers("to", PAIR)?;
            let to_id = step.number("to_id")?;
            exclusive(&[("by", by.is_some()), ("to", to.is_some())])?;
            exclusive(&[("by", by.is_some()), ("to_id", to_id.is_some())])?;
            let to = match (by, to, to_id) {
                (Some(by), ..) => Destination::By(by),
                (None, None, None) => {
                    return Err(invalid("a drag needs `by`, `to` or `to_id`"));
                }
                (None, to, id) => Destination::Place(Aim {
                    id: id.unwrap_or(aim.id),
                    place: to.map_or(Place::Middle, Place::At),
                }),
            };
            let modifiers = read_modifiers(&mut step)?;
            Action::Drag { aim, to, modifiers }
        }
        "key" => {
            let (focus, window) = read_focus(&mut step)?;
            Action::Key {
                key: required(step.parsed("key", KEY, Key::read)?, "key")?,
                count: read_count(&mut step, REPEATS)?,
                focus,
                window,
            }
        }
        "text" => {
            let text = required(step.text("text")?, "text")?;
            if text.len() > TEXT {
                return Err(invalid(format!("`text` must be at most {TEXT} bytes")));
            }
            let (focus, window) = read_focus(&mut step)?;
            Action::Text {
                text,
                focus,
                window,
            }
        }
        "set_value" => Action::SetValue {
            id: required(step.number("id")?, "id")?,
            number: required(step.take("value", EXACT, exact)?, "value")?,
        },
        "reveal" => Action::Reveal(required(step.number("id")?, "id")?),
        "press" => Action::Press {
            aim: read_aim(&mut step)?,
            button: read_button(&mut step)?,
        },
        "move" => match step.numbers("by", PAIR)? {
            Some(by) => Action::Move(Destination::By(by)),
            None => Action::Move(Destination::Place(read_aim(&mut step)?)),
        },
        "release" => Action::Release,
        "cancel" => Action::Cancel,
        "key_down" => {
            let (focus, window) = read_focus(&mut step)?;
            Action::KeyDown {
                keys: required(step.parsed("key", HELD, held_keys)?, "key")?,
                focus,
                window,
            }
        }
        "key_up" => Action::KeyUp(required(step.parsed("key", HELD, held_keys)?, "key")?),
        _ => {
            return Err(invalid(
                "`do` must be click, hover, drag, scroll, key, text, set_value, reveal, \
                 press, move, \
                 release, cancel, key_down or key_up",
            ));
        }
    };
    step.finish()?;
    Ok(action)
}

/// Every step is read before the first is sent.
pub(super) fn read_steps(mut arguments: Arguments) -> Result<Vec<Action>, ToolError> {
    let steps = required(arguments.list("steps")?, "steps")?;
    arguments.finish()?;
    if steps.is_empty() || steps.len() > STEPS {
        return Err(invalid(format!(
            "`steps` must have from 1 to {STEPS} steps"
        )));
    }
    let steps = steps.into_iter().enumerate().map(|(index, step)| {
        read_step(step).map_err(|error| match error {
            ToolError::InvalidArguments(message) => invalid(format!("step {index}: {message}")),
            error => error,
        })
    });
    steps.collect()
}

#[cfg(test)]
mod tests;
