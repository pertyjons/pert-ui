// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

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

pub(super) const ALL: &[(&str, super::Build)] = &[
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
];
