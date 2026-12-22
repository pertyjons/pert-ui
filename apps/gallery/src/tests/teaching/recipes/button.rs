// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

fn button_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .frameless()
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .frameless()
    .key("save")
};
Ok(element)
}

fn button_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .key("save")
};
Ok(element)
}

fn button_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .leading_icon(Icon::Save)
    .frameless()
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .leading_icon(Icon::Save)
    .frameless()
    .key("save")
};
Ok(element)
}

fn button_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .leading_icon(Icon::Save)
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .leading_icon(Icon::Save)
    .key("save")
};
Ok(element)
}

fn button_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .trailing_icon(Icon::Save)
    .frameless()
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .trailing_icon(Icon::Save)
    .frameless()
    .key("save")
};
Ok(element)
}

fn button_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .trailing_icon(Icon::Save)
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .trailing_icon(Icon::Save)
    .key("save")
};
Ok(element)
}

fn button_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::icon(Icon::Save, "Save", move |_| presses.update(|count| *count += 1))
    .frameless()
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::icon(Icon::Save, "Save", move |_| presses.update(|count| *count += 1))
    .frameless()
    .key("save")
};
Ok(element)
}

fn button_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::icon(Icon::Save, "Save", move |_| presses.update(|count| *count += 1))
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::icon(Icon::Save, "Save", move |_| presses.update(|count| *count += 1))
    .key("save")
};
Ok(element)
}

pub(super) const ALL: &[(&str, super::Build)] = &[
("button_0", button_0),
("button_1", button_1),
("button_2", button_2),
("button_3", button_3),
("button_4", button_4),
("button_5", button_5),
("button_6", button_6),
("button_7", button_7),
("button_8", button_8),
("button_9", button_9),
("button_10", button_10),
("button_11", button_11),
("button_12", button_12),
("button_13", button_13),
("button_14", button_14),
("button_15", button_15),
];
