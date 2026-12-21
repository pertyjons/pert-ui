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

fn text_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextArea::new(&text)
    .placeholder("Write something")
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextArea::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextArea::new(&text)
    .placeholder("Write something")
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextArea::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextArea::new(&text)
    .placeholder("Write something")
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextArea::new(&text)
    .placeholder("Write something")
    .max_length(Some(20))
    .counter(true)
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .max_length(Some(20))
    .counter(true)
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_20(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_21(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_22(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_23(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .max_length(Some(20))
    .counter(true)
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_24(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_25(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_26(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_27(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .max_length(Some(20))
    .counter(true)
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_28(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_29(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = TextField::new(&text)
    .placeholder("Write something")
    .concealed(true)
    .revealable(true)
    .clearable(true)
    .max_length(Some(20))
    .counter(true)
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_30(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = SearchField::new(&text)
    .placeholder("Write something")
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_31(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = SearchField::new(&text)
    .placeholder("Write something")
    .read_only()
    .key("text");
Field::new(editor).label("Text").key("field")
};
Ok(element)
}

fn text_32(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = ui.signal(String::new());
let editor = SearchField::new(&text)
    .placeholder("Write something")
    .disabled()
    .key("text");
Field::new(editor).label("Text").key("field")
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
let status = ui.signal(ProgressStatus::of(0, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(1, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(2, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(3, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(4, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(5, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(6, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(7, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(8, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Succeeded);
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(0, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(1, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(2, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(3, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(4, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(5, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(6, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(7, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_20(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(8, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_21(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(0, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_22(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(1, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_23(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(2, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_24(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(3, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_25(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(4, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_26(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(5, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_27(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(6, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_28(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(7, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_29(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(8, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn label_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Muted);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Success);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Success)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Success)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Warning);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Error);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Error)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.color_role(ColorRole::Error)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Muted);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_20(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_21(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Success);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_22(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Success)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_23(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Success)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_24(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Warning);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_25(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_26(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_27(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Error);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_28(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Error)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_29(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Heading)
.color_role(ColorRole::Error)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_30(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_31(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_32(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_33(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Muted);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_34(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_35(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_36(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Success);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_37(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Success)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_38(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Success)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_39(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Warning);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_40(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_41(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_42(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Error);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_43(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Error)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_44(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Caption)
.color_role(ColorRole::Error)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_45(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_46(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_47(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_48(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Muted);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_49(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_50(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_51(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Success);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_52(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Success)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_53(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Success)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_54(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Warning);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_55(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_56(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_57(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Error);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_58(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Error)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_59(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Monospace)
.color_role(ColorRole::Error)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_60(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_61(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_62(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_63(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Muted);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_64(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_65(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Muted)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_66(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Success);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_67(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Success)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_68(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Success)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_69(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Warning);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_70(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_71(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Warning)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_72(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Error);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_73(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Error)
.overflow(TextOverflow::Ellipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn label_74(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let text = Label::new(
    "The quick brown fox jumps over the lazy dog and keeps running.",
)
.style(TextStyle::Micro)
.color_role(ColorRole::Error)
.overflow(TextOverflow::MiddleEllipsis);
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key("message"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key("narrow")
};
Ok(element)
}

fn flow_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
]);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.gap(0);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.gap(24);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
]);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_20(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_21(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_22(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_23(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_24(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_25(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_26(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_27(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_28(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_29(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_30(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_31(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_32(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_33(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_34(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_35(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_36(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_37(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_38(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_39(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_40(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_41(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Row::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_42(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
]);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_43(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.gap(0);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_44(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.gap(24);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_45(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
]);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_46(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_47(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_48(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_49(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_50(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_51(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_52(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_53(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_54(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_55(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_56(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_57(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_58(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_59(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_60(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_61(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_62(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_63(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::Center)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_64(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_65(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_66(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_67(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_68(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_69(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_70(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_71(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_72(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_73(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::End)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_74(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_75(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_76(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_77(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Start);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_78(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_79(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Center);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_80(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_81(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::End);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_82(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_83(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Column::new([
    tile("one", "One"),
    tile("two", "Two").with_grow(1),
    tile("three", "Three"),
])
.justify(Justify::SpaceBetween)
.align(Align::Stretch);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_84(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Wrap::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
    tile("four", "Four"),
    tile("five", "Five"),
    tile("six", "Six"),
    tile("seven", "Seven"),
]);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_85(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Wrap::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
    tile("four", "Four"),
    tile("five", "Five"),
    tile("six", "Six"),
    tile("seven", "Seven"),
])
.gap(0);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn flow_86(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let items = Wrap::new([
    tile("one", "One"),
    tile("two", "Two"),
    tile("three", "Three"),
    tile("four", "Four"),
    tile("five", "Five"),
    tile("six", "Six"),
    tile("seven", "Seven"),
])
.gap(24);
Container::new(items.key("items"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key("area")
};
Ok(element)
}

fn split_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
);
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::ratio(0.3)?);
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::ratio(0.3)?)
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::first(120.into()));
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::first(120.into()))
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::second(120.into()));
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::second(120.into()))
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::CONTENT_FIRST);
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::LeftRight,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::CONTENT_FIRST)
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
);
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::ratio(0.3)?);
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::ratio(0.3)?)
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::first(120.into()));
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::first(120.into()))
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::second(120.into()));
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::second(120.into()))
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::CONTENT_FIRST);
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

fn split_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};
let panes = SplitPane::new(
    SplitAxis::TopBottom,
    tile("first", "First"),
    tile("second", "Second"),
)
.sizing(SplitSizing::CONTENT_FIRST)
.locked();
Container::new(panes.key("panes"))
    .preferred_size(Size::from([480, 220]))
    .key("area")
};
Ok(element)
}

pub(super) type Build = fn(&mut Runtime) -> Result<Element, AppError>;
pub(super) const ALL: &[(&str, Build)] = &[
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
("on_off_0", on_off_0),
("on_off_1", on_off_1),
("on_off_2", on_off_2),
("on_off_3", on_off_3),
("on_off_4", on_off_4),
("on_off_5", on_off_5),
("on_off_6", on_off_6),
("on_off_7", on_off_7),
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
("text_0", text_0),
("text_1", text_1),
("text_2", text_2),
("text_3", text_3),
("text_4", text_4),
("text_5", text_5),
("text_6", text_6),
("text_7", text_7),
("text_8", text_8),
("text_9", text_9),
("text_10", text_10),
("text_11", text_11),
("text_12", text_12),
("text_13", text_13),
("text_14", text_14),
("text_15", text_15),
("text_16", text_16),
("text_17", text_17),
("text_18", text_18),
("text_19", text_19),
("text_20", text_20),
("text_21", text_21),
("text_22", text_22),
("text_23", text_23),
("text_24", text_24),
("text_25", text_25),
("text_26", text_26),
("text_27", text_27),
("text_28", text_28),
("text_29", text_29),
("text_30", text_30),
("text_31", text_31),
("text_32", text_32),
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
("progress_0", progress_0),
("progress_1", progress_1),
("progress_2", progress_2),
("progress_3", progress_3),
("progress_4", progress_4),
("progress_5", progress_5),
("progress_6", progress_6),
("progress_7", progress_7),
("progress_8", progress_8),
("progress_9", progress_9),
("progress_10", progress_10),
("progress_11", progress_11),
("progress_12", progress_12),
("progress_13", progress_13),
("progress_14", progress_14),
("progress_15", progress_15),
("progress_16", progress_16),
("progress_17", progress_17),
("progress_18", progress_18),
("progress_19", progress_19),
("progress_20", progress_20),
("progress_21", progress_21),
("progress_22", progress_22),
("progress_23", progress_23),
("progress_24", progress_24),
("progress_25", progress_25),
("progress_26", progress_26),
("progress_27", progress_27),
("progress_28", progress_28),
("progress_29", progress_29),
("label_0", label_0),
("label_1", label_1),
("label_2", label_2),
("label_3", label_3),
("label_4", label_4),
("label_5", label_5),
("label_6", label_6),
("label_7", label_7),
("label_8", label_8),
("label_9", label_9),
("label_10", label_10),
("label_11", label_11),
("label_12", label_12),
("label_13", label_13),
("label_14", label_14),
("label_15", label_15),
("label_16", label_16),
("label_17", label_17),
("label_18", label_18),
("label_19", label_19),
("label_20", label_20),
("label_21", label_21),
("label_22", label_22),
("label_23", label_23),
("label_24", label_24),
("label_25", label_25),
("label_26", label_26),
("label_27", label_27),
("label_28", label_28),
("label_29", label_29),
("label_30", label_30),
("label_31", label_31),
("label_32", label_32),
("label_33", label_33),
("label_34", label_34),
("label_35", label_35),
("label_36", label_36),
("label_37", label_37),
("label_38", label_38),
("label_39", label_39),
("label_40", label_40),
("label_41", label_41),
("label_42", label_42),
("label_43", label_43),
("label_44", label_44),
("label_45", label_45),
("label_46", label_46),
("label_47", label_47),
("label_48", label_48),
("label_49", label_49),
("label_50", label_50),
("label_51", label_51),
("label_52", label_52),
("label_53", label_53),
("label_54", label_54),
("label_55", label_55),
("label_56", label_56),
("label_57", label_57),
("label_58", label_58),
("label_59", label_59),
("label_60", label_60),
("label_61", label_61),
("label_62", label_62),
("label_63", label_63),
("label_64", label_64),
("label_65", label_65),
("label_66", label_66),
("label_67", label_67),
("label_68", label_68),
("label_69", label_69),
("label_70", label_70),
("label_71", label_71),
("label_72", label_72),
("label_73", label_73),
("label_74", label_74),
("flow_0", flow_0),
("flow_1", flow_1),
("flow_2", flow_2),
("flow_3", flow_3),
("flow_4", flow_4),
("flow_5", flow_5),
("flow_6", flow_6),
("flow_7", flow_7),
("flow_8", flow_8),
("flow_9", flow_9),
("flow_10", flow_10),
("flow_11", flow_11),
("flow_12", flow_12),
("flow_13", flow_13),
("flow_14", flow_14),
("flow_15", flow_15),
("flow_16", flow_16),
("flow_17", flow_17),
("flow_18", flow_18),
("flow_19", flow_19),
("flow_20", flow_20),
("flow_21", flow_21),
("flow_22", flow_22),
("flow_23", flow_23),
("flow_24", flow_24),
("flow_25", flow_25),
("flow_26", flow_26),
("flow_27", flow_27),
("flow_28", flow_28),
("flow_29", flow_29),
("flow_30", flow_30),
("flow_31", flow_31),
("flow_32", flow_32),
("flow_33", flow_33),
("flow_34", flow_34),
("flow_35", flow_35),
("flow_36", flow_36),
("flow_37", flow_37),
("flow_38", flow_38),
("flow_39", flow_39),
("flow_40", flow_40),
("flow_41", flow_41),
("flow_42", flow_42),
("flow_43", flow_43),
("flow_44", flow_44),
("flow_45", flow_45),
("flow_46", flow_46),
("flow_47", flow_47),
("flow_48", flow_48),
("flow_49", flow_49),
("flow_50", flow_50),
("flow_51", flow_51),
("flow_52", flow_52),
("flow_53", flow_53),
("flow_54", flow_54),
("flow_55", flow_55),
("flow_56", flow_56),
("flow_57", flow_57),
("flow_58", flow_58),
("flow_59", flow_59),
("flow_60", flow_60),
("flow_61", flow_61),
("flow_62", flow_62),
("flow_63", flow_63),
("flow_64", flow_64),
("flow_65", flow_65),
("flow_66", flow_66),
("flow_67", flow_67),
("flow_68", flow_68),
("flow_69", flow_69),
("flow_70", flow_70),
("flow_71", flow_71),
("flow_72", flow_72),
("flow_73", flow_73),
("flow_74", flow_74),
("flow_75", flow_75),
("flow_76", flow_76),
("flow_77", flow_77),
("flow_78", flow_78),
("flow_79", flow_79),
("flow_80", flow_80),
("flow_81", flow_81),
("flow_82", flow_82),
("flow_83", flow_83),
("flow_84", flow_84),
("flow_85", flow_85),
("flow_86", flow_86),
("split_0", split_0),
("split_1", split_1),
("split_2", split_2),
("split_3", split_3),
("split_4", split_4),
("split_5", split_5),
("split_6", split_6),
("split_7", split_7),
("split_8", split_8),
("split_9", split_9),
("split_10", split_10),
("split_11", split_11),
("split_12", split_12),
("split_13", split_13),
("split_14", split_14),
("split_15", split_15),
("split_16", split_16),
("split_17", split_17),
("split_18", split_18),
("split_19", split_19),
];
