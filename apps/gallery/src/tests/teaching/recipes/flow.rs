// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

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

pub(super) const ALL: &[(&str, super::Build)] = &[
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
];
