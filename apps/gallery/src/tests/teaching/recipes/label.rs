// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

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

pub(super) const ALL: &[(&str, super::Build)] = &[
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
];
