// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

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

pub(super) const ALL: &[(&str, super::Build)] = &[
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
