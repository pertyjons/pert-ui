// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

fn on_off_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Checkbox::new(&sound, "Play sounds")
    .disabled()
    .key("sound")
};
Ok(element)
}

fn on_off_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Checkbox::new(&sound, "Play sounds")
    .key("sound")
};
Ok(element)
}

fn on_off_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Checkbox::new(&sound, "Play sounds")
    .leading_icon(Icon::VolumeOn)
    .disabled()
    .key("sound")
};
Ok(element)
}

fn on_off_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Checkbox::new(&sound, "Play sounds")
    .leading_icon(Icon::VolumeOn)
    .key("sound")
};
Ok(element)
}

fn on_off_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Toggle::new(&sound, "Play sounds")
    .disabled()
    .key("sound")
};
Ok(element)
}

fn on_off_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Toggle::new(&sound, "Play sounds")
    .key("sound")
};
Ok(element)
}

fn on_off_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Toggle::new(&sound, "Play sounds")
    .leading_icon(Icon::VolumeOn)
    .disabled()
    .key("sound")
};
Ok(element)
}

fn on_off_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Toggle::new(&sound, "Play sounds")
    .leading_icon(Icon::VolumeOn)
    .key("sound")
};
Ok(element)
}

pub(super) const ALL: &[(&str, super::Build)] = &[
("on_off_0", on_off_0),
("on_off_1", on_off_1),
("on_off_2", on_off_2),
("on_off_3", on_off_3),
("on_off_4", on_off_4),
("on_off_5", on_off_5),
("on_off_6", on_off_6),
("on_off_7", on_off_7),
];
