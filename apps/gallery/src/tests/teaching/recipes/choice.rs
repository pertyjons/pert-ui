// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

fn choice_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square"),
];
SegmentedControl::new(&wave, choices)?
    .disabled()
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square"),
];
SegmentedControl::new(&wave, choices)?
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square").disabled(),
];
SegmentedControl::new(&wave, choices)?
    .disabled()
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square").disabled(),
];
SegmentedControl::new(&wave, choices)?
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square"),
];
RadioGroup::new(&wave, choices)?
    .disabled()
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square"),
];
RadioGroup::new(&wave, choices)?
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square").disabled(),
];
RadioGroup::new(&wave, choices)?
    .disabled()
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square").disabled(),
];
RadioGroup::new(&wave, choices)?
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square"),
];
Select::new(ui, &wave, choices)?
    .disabled()
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square"),
];
Select::new(ui, &wave, choices)?
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square").disabled(),
];
Select::new(ui, &wave, choices)?
    .disabled()
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

fn choice_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let wave = ui.signal("sine");
let choices = [
    Choice::new("sine", "Sine"),
    Choice::new("saw", "Saw"),
    Choice::new("square", "Square").disabled(),
];
Select::new(ui, &wave, choices)?
    .key("wave")
    .with_label("Waveform")
};
Ok(element)
}

pub(super) const ALL: &[(&str, super::Build)] = &[
("choice_0", choice_0),
("choice_1", choice_1),
("choice_2", choice_2),
("choice_3", choice_3),
("choice_4", choice_4),
("choice_5", choice_5),
("choice_6", choice_6),
("choice_7", choice_7),
("choice_8", choice_8),
("choice_9", choice_9),
("choice_10", choice_10),
("choice_11", choice_11),
];
