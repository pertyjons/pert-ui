// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

fn button_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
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
    .leading_icon(Icon::Save)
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
    .key("save")
};
Ok(element)
}

fn button_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .leading_icon(Icon::Save)
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .trailing_icon(Icon::Save)
    .key("save")
};
Ok(element)
}

fn button_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .trailing_icon(Icon::Save)
    .frameless()
    .key("save")
};
Ok(element)
}

fn button_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::new("Save", move |_| presses.update(|count| *count += 1))
    .trailing_icon(Icon::Save)
    .disabled()
    .key("save")
};
Ok(element)
}

fn button_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::icon(Icon::Save, "Save", move |_| presses.update(|count| *count += 1))
    .key("save")
};
Ok(element)
}

fn button_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::icon(Icon::Save, "Save", move |_| presses.update(|count| *count += 1))
    .frameless()
    .key("save")
};
Ok(element)
}

fn button_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let presses = ui.signal(0);
Button::icon(Icon::Save, "Save", move |_| presses.update(|count| *count += 1))
    .disabled()
    .key("save")
};
Ok(element)
}

fn on_off_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Checkbox::new(&sound, "Play sounds")
    .key("sound")
};
Ok(element)
}

fn on_off_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Checkbox::new(&sound, "Play sounds")
    .leading_icon(Icon::VolumeOn)
    .key("sound")
};
Ok(element)
}

fn on_off_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Checkbox::new(&sound, "Play sounds")
    .disabled()
    .key("sound")
};
Ok(element)
}

fn on_off_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Toggle::new(&sound, "Play sounds")
    .key("sound")
};
Ok(element)
}

fn on_off_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Toggle::new(&sound, "Play sounds")
    .leading_icon(Icon::VolumeOn)
    .key("sound")
};
Ok(element)
}

fn on_off_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let sound = ui.signal(true);
Toggle::new(&sound, "Play sounds")
    .disabled()
    .key("sound")
};
Ok(element)
}

fn choice_0(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn choice_1(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn choice_2(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn choice_3(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn choice_4(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn choice_5(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn choice_6(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn choice_7(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn text_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .read_only()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .read_only()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .disabled()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .disabled()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextArea::new(&text)
    .placeholder("Write something")
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextArea::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextArea::new(&text)
    .placeholder("Write something")
    .read_only()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextArea::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .read_only()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextArea::new(&text)
    .placeholder("Write something")
    .disabled()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextArea::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .disabled()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .read_only()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .read_only()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .disabled()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .disabled()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
SearchField::new(&text)
    .placeholder("Write something")
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
SearchField::new(&text)
    .placeholder("Write something")
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_20(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
SearchField::new(&text)
    .placeholder("Write something")
    .read_only()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_21(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
SearchField::new(&text)
    .placeholder("Write something")
    .read_only()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_22(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
SearchField::new(&text)
    .placeholder("Write something")
    .disabled()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

fn text_23(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
SearchField::new(&text)
    .placeholder("Write something")
    .disabled()
    .key("text")
    .with_label("Text")
};
Ok(element)
}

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
    .stepper(true)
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
    .read_only()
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
    .read_only()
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
    .disabled()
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
    .stepper(true)
    .unit("ms")
    .disabled()
    .key("delay")
    .with_label("Delay")
};
Ok(element)
}

fn number_6(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn number_7(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn number_8(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn number_9(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn number_10(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn number_11(ui: &mut Runtime) -> Result<Element, AppError> {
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

fn dial_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .show_value(true)
    .unit("%")
    .key("level")
};
Ok(element)
}

fn dial_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .key("level")
};
Ok(element)
}

fn dial_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .show_value(true)
    .disabled()
    .key("level")
};
Ok(element)
}

fn dial_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .variant(KnobVariant::Orbit)
    .show_value(true)
    .unit("%")
    .key("level")
};
Ok(element)
}

fn dial_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .variant(KnobVariant::Orbit)
    .key("level")
};
Ok(element)
}

fn dial_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .variant(KnobVariant::Orbit)
    .show_value(true)
    .disabled()
    .key("level")
};
Ok(element)
}

fn dial_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .variant(KnobVariant::Diode)
    .show_value(true)
    .unit("%")
    .key("level")
};
Ok(element)
}

fn dial_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .variant(KnobVariant::Diode)
    .key("level")
};
Ok(element)
}

fn dial_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Knob::new(level)
    .variant(KnobVariant::Diode)
    .show_value(true)
    .disabled()
    .key("level")
};
Ok(element)
}

fn dial_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Slider::new(level)
    .show_value(true)
    .unit("%")
    .key("level")
};
Ok(element)
}

fn dial_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Slider::new(level)
    .key("level")
};
Ok(element)
}

fn dial_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Slider::new(level)
    .show_value(true)
    .disabled()
    .key("level")
};
Ok(element)
}

fn dial_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Slider::new(level)
    .orientation(Orientation::Vertical)
    .show_value(true)
    .unit("%")
    .key("level")
};
Ok(element)
}

fn dial_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Slider::new(level)
    .orientation(Orientation::Vertical)
    .key("level")
};
Ok(element)
}

fn dial_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
// Keep `host` for as long as the parameter is used.
let (level, host) = ui.parameter(
    ParameterId::new(1, 1, "level")?,
    ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
)?;
Slider::new(level)
    .orientation(Orientation::Vertical)
    .show_value(true)
    .disabled()
    .key("level")
};
Ok(element)
}

fn progress_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Idle);
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Indeterminate);
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(3, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Succeeded);
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(3, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(3, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn label_0(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .key("message")
};
Ok(element)
}

fn label_1(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .style(TextStyle::Heading)
    .key("message")
};
Ok(element)
}

fn label_2(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .style(TextStyle::Caption)
    .key("message")
};
Ok(element)
}

fn label_3(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .style(TextStyle::Monospace)
    .key("message")
};
Ok(element)
}

fn label_4(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .style(TextStyle::Micro)
    .key("message")
};
Ok(element)
}

fn label_5(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .key("message")
};
Ok(element)
}

fn label_6(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .overflow(TextOverflow::Ellipsis)
    .key("message")
};
Ok(element)
}

fn label_7(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .overflow(TextOverflow::MiddleEllipsis)
    .key("message")
};
Ok(element)
}

fn label_8(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Muted)
    .key("message")
};
Ok(element)
}

fn label_9(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Muted)
    .overflow(TextOverflow::Ellipsis)
    .key("message")
};
Ok(element)
}

fn label_10(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Muted)
    .overflow(TextOverflow::MiddleEllipsis)
    .key("message")
};
Ok(element)
}

fn label_11(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Success)
    .key("message")
};
Ok(element)
}

fn label_12(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Success)
    .overflow(TextOverflow::Ellipsis)
    .key("message")
};
Ok(element)
}

fn label_13(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Success)
    .overflow(TextOverflow::MiddleEllipsis)
    .key("message")
};
Ok(element)
}

fn label_14(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Warning)
    .key("message")
};
Ok(element)
}

fn label_15(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Warning)
    .overflow(TextOverflow::Ellipsis)
    .key("message")
};
Ok(element)
}

fn label_16(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Warning)
    .overflow(TextOverflow::MiddleEllipsis)
    .key("message")
};
Ok(element)
}

fn label_17(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Error)
    .key("message")
};
Ok(element)
}

fn label_18(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Error)
    .overflow(TextOverflow::Ellipsis)
    .key("message")
};
Ok(element)
}

fn label_19(ui: &mut Runtime, text: &str) -> Result<Element, AppError> {
let element = {
Label::new(text)
    .color_role(ColorRole::Error)
    .overflow(TextOverflow::MiddleEllipsis)
    .key("message")
};
Ok(element)
}

fn flow_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.justify(Justify::Center)
.key("items")
};
Ok(element)
}

fn flow_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.justify(Justify::End)
.key("items")
};
Ok(element)
}

fn flow_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.justify(Justify::SpaceBetween)
.key("items")
};
Ok(element)
}

fn flow_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.key("items")
};
Ok(element)
}

fn flow_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.key("items")
};
Ok(element)
}

fn flow_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.align(Align::Start)
.key("items")
};
Ok(element)
}

fn flow_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.align(Align::Start)
.key("items")
};
Ok(element)
}

fn flow_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.align(Align::Start)
.key("items")
};
Ok(element)
}

fn flow_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.align(Align::Center)
.key("items")
};
Ok(element)
}

fn flow_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.align(Align::Center)
.key("items")
};
Ok(element)
}

fn flow_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.align(Align::Center)
.key("items")
};
Ok(element)
}

fn flow_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.align(Align::End)
.key("items")
};
Ok(element)
}

fn flow_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.align(Align::End)
.key("items")
};
Ok(element)
}

fn flow_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.align(Align::End)
.key("items")
};
Ok(element)
}

fn flow_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.align(Align::Stretch)
.key("items")
};
Ok(element)
}

fn flow_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.align(Align::Stretch)
.key("items")
};
Ok(element)
}

fn flow_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Row::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.align(Align::Stretch)
.key("items")
};
Ok(element)
}

fn flow_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_20(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.justify(Justify::Center)
.key("items")
};
Ok(element)
}

fn flow_21(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.justify(Justify::End)
.key("items")
};
Ok(element)
}

fn flow_22(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.justify(Justify::SpaceBetween)
.key("items")
};
Ok(element)
}

fn flow_23(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_24(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.key("items")
};
Ok(element)
}

fn flow_25(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.key("items")
};
Ok(element)
}

fn flow_26(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.align(Align::Start)
.key("items")
};
Ok(element)
}

fn flow_27(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.align(Align::Start)
.key("items")
};
Ok(element)
}

fn flow_28(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.align(Align::Start)
.key("items")
};
Ok(element)
}

fn flow_29(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.align(Align::Center)
.key("items")
};
Ok(element)
}

fn flow_30(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.align(Align::Center)
.key("items")
};
Ok(element)
}

fn flow_31(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.align(Align::Center)
.key("items")
};
Ok(element)
}

fn flow_32(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.align(Align::End)
.key("items")
};
Ok(element)
}

fn flow_33(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.align(Align::End)
.key("items")
};
Ok(element)
}

fn flow_34(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.align(Align::End)
.key("items")
};
Ok(element)
}

fn flow_35(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.align(Align::Stretch)
.key("items")
};
Ok(element)
}

fn flow_36(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(0)
.align(Align::Stretch)
.key("items")
};
Ok(element)
}

fn flow_37(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Column::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two").with_grow(1),
    Label::new("Three").key("three"),
])
.gap(24)
.align(Align::Stretch)
.key("items")
};
Ok(element)
}

fn flow_38(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_39(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_40(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_41(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_42(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_43(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(0)
.key("items")
};
Ok(element)
}

fn flow_44(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(24)
.key("items")
};
Ok(element)
}

fn flow_45(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_46(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(0)
.key("items")
};
Ok(element)
}

fn flow_47(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(24)
.key("items")
};
Ok(element)
}

fn flow_48(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_49(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(0)
.key("items")
};
Ok(element)
}

fn flow_50(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(24)
.key("items")
};
Ok(element)
}

fn flow_51(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_52(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(0)
.key("items")
};
Ok(element)
}

fn flow_53(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(24)
.key("items")
};
Ok(element)
}

fn flow_54(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.key("items")
};
Ok(element)
}

fn flow_55(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(0)
.key("items")
};
Ok(element)
}

fn flow_56(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
Wrap::new([
    Label::new("One").key("one"),
    Label::new("Two").key("two"),
    Label::new("Three").key("three"),
])
.gap(24)
.key("items")
};
Ok(element)
}

fn split_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::LeftRight,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.key("panes")
};
Ok(element)
}

fn split_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::LeftRight,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.sizing(SplitSizing::ratio(0.3)?)
.key("panes")
};
Ok(element)
}

fn split_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::LeftRight,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.sizing(SplitSizing::first(120.into()))
.locked()
.key("panes")
};
Ok(element)
}

fn split_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::LeftRight,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.sizing(SplitSizing::second(120.into()))
.key("panes")
};
Ok(element)
}

fn split_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::LeftRight,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.sizing(SplitSizing::CONTENT_FIRST)
.key("panes")
};
Ok(element)
}

fn split_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::TopBottom,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.key("panes")
};
Ok(element)
}

fn split_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::TopBottom,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.sizing(SplitSizing::ratio(0.3)?)
.key("panes")
};
Ok(element)
}

fn split_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::TopBottom,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.sizing(SplitSizing::first(120.into()))
.locked()
.key("panes")
};
Ok(element)
}

fn split_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::TopBottom,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.sizing(SplitSizing::second(120.into()))
.key("panes")
};
Ok(element)
}

fn split_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
SplitPane::new(
    SplitAxis::TopBottom,
    Label::new("First").key("first"),
    Label::new("Second").key("second"),
)
.sizing(SplitSizing::CONTENT_FIRST)
.key("panes")
};
Ok(element)
}
