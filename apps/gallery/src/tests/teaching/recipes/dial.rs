// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

fn dial_0(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::Knob;
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_1(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::Knob;
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_2(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::Knob;
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_3(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::Knob;
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_4(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::Knob;
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .show_value(true)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_5(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::Knob;
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .show_value(true)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_6(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::Knob;
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .show_value(true)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_7(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::Knob;
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .show_value(true)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_8(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Orbit)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_9(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Orbit)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_10(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Orbit)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_11(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Orbit)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_12(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Orbit)
    .show_value(true)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_13(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Orbit)
    .show_value(true)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_14(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Orbit)
    .show_value(true)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_15(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Orbit)
    .show_value(true)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_16(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Diode)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_17(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Diode)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_18(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Diode)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_19(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Diode)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_20(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Diode)
    .show_value(true)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_21(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Diode)
    .show_value(true)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_22(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Diode)
    .show_value(true)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_23(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
use pert_ui_extras::{Knob, KnobVariant};
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Knob::new(level)
    .diameter(Length::from(112))
    .variant(KnobVariant::Diode)
    .show_value(true)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_24(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_25(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_26(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_27(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_28(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .show_value(true)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_29(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .show_value(true)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_30(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .show_value(true)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_31(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .show_value(true)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_32(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .orientation(Orientation::Vertical)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_33(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .orientation(Orientation::Vertical)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_34(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .orientation(Orientation::Vertical)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_35(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .orientation(Orientation::Vertical)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_36(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .orientation(Orientation::Vertical)
    .show_value(true)
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_37(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .orientation(Orientation::Vertical)
    .show_value(true)
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_38(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .orientation(Orientation::Vertical)
    .show_value(true)
    .unit("%")
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

fn dial_39(ui: &mut Runtime) -> Result<Element, AppError> {
let (element, host) = {
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
let control = Slider::new(level)
    .orientation(Orientation::Vertical)
    .show_value(true)
    .unit("%")
    .disabled()
    .key("level");
// The application keeps the host for as long as the control is used.
(control, host)
};
ui.keep_alive(host);
Ok(element)
}

pub(super) const ALL: &[(&str, super::Build)] = &[
("dial_0", dial_0),
("dial_1", dial_1),
("dial_2", dial_2),
("dial_3", dial_3),
("dial_4", dial_4),
("dial_5", dial_5),
("dial_6", dial_6),
("dial_7", dial_7),
("dial_8", dial_8),
("dial_9", dial_9),
("dial_10", dial_10),
("dial_11", dial_11),
("dial_12", dial_12),
("dial_13", dial_13),
("dial_14", dial_14),
("dial_15", dial_15),
("dial_16", dial_16),
("dial_17", dial_17),
("dial_18", dial_18),
("dial_19", dial_19),
("dial_20", dial_20),
("dial_21", dial_21),
("dial_22", dial_22),
("dial_23", dial_23),
("dial_24", dial_24),
("dial_25", dial_25),
("dial_26", dial_26),
("dial_27", dial_27),
("dial_28", dial_28),
("dial_29", dial_29),
("dial_30", dial_30),
("dial_31", dial_31),
("dial_32", dial_32),
("dial_33", dial_33),
("dial_34", dial_34),
("dial_35", dial_35),
("dial_36", dial_36),
("dial_37", dial_37),
("dial_38", dial_38),
("dial_39", dial_39),
];
