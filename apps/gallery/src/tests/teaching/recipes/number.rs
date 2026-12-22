// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

fn number_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .unit("ms")
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .stepper(true)
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .stepper(true)
    .unit("ms")
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .read_only()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .unit("ms")
    .read_only()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .stepper(true)
    .read_only()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .stepper(true)
    .unit("ms")
    .read_only()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .unit("ms")
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .stepper(true)
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2);
IntegerInput::new(&delay)
    .range(0, 10)?
    .step(1)?
    .stepper(true)
    .unit("ms")
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .unit("ms")
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .stepper(true)
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .stepper(true)
    .unit("ms")
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .read_only()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .unit("ms")
    .read_only()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .stepper(true)
    .read_only()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .stepper(true)
    .unit("ms")
    .read_only()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_20(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_21(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .unit("ms")
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_22(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .stepper(true)
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_23(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let delay = ui.signal(2.5);
DecimalInput::new(&delay)
    .range(0.0, 10.0)?
    .step(0.5)?
    .decimal_places(2)?
    .stepper(true)
    .unit("ms")
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

pub(super) const ALL: &[(&str, super::Build)] = &[
("number_0", number_0),
("number_1", number_1),
("number_2", number_2),
("number_3", number_3),
("number_4", number_4),
("number_5", number_5),
("number_6", number_6),
("number_7", number_7),
("number_8", number_8),
("number_9", number_9),
("number_10", number_10),
("number_11", number_11),
("number_12", number_12),
("number_13", number_13),
("number_14", number_14),
("number_15", number_15),
("number_16", number_16),
("number_17", number_17),
("number_18", number_18),
("number_19", number_19),
("number_20", number_20),
("number_21", number_21),
("number_22", number_22),
("number_23", number_23),
];
