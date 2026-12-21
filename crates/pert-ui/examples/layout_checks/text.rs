//! Whether text fits, wraps, is shortened on purpose or is cut off.
use crate::{Checked, placement::component};
use pert_ui::{TextOverflow, TextStyle, prelude::*, testing::*};

const TEXT: &str = "The output is muted while the recorder is armed";

/// How a label shows its text in a box. Which of these a layout may contain is
/// the application's decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    /// Whole, on one line.
    Fits,
    /// Whole, on several lines.
    Wrapped,
    /// Shortened by the label's own ellipsis; the full text is its name.
    Elided,
    /// Higher than the box.
    CutOff,
}

/// Plain text in a label, as the application describes it.
#[derive(Clone, Copy)]
pub struct Text<'a> {
    pub text: &'a str,
    pub style: TextStyle,
    pub overflow: TextOverflow,
}
impl Text<'_> {
    fn label(&self) -> Label {
        Label::new(self.text)
            .style(self.style)
            .overflow(self.overflow)
    }
    /// Lays the label out alone at `width` and returns the height it asks for,
    /// and whether it shortened its text.
    fn natural(&self, width: f32) -> Checked<(f32, bool)> {
        let mut ui = crate::fixture::noto_runtime();
        ui.set_viewport(Viewport::new(width, 100.0, 1.0)?)?;
        let rows = Column::new([Element::new("label", self.label())]);
        ui.mount_tree(Element::new(
            "scroll",
            ScrollArea::new(Element::new("rows", rows)),
        ))?;
        Driver::new(&mut ui).settle()?;
        let label = component(&ui, &["scroll", "rows", "label"])?;
        let [_, _, _, height] = label.details.box_model.border_box.ok_or("not laid out")?;
        // Text the label refuses, such as too much of it, is not drawn.
        if label.details.properties.contains_key("text_error") {
            return Err("the label could not lay out its text".into());
        }
        let truncated = label.details.properties.get("truncated");
        Ok((height, truncated == Some(&InspectValue::Bool(true))))
    }
    /// How the label shows its text in a box of `size`.
    ///
    /// Inspection of a mounted label reports an ellipsis but not wrapped text
    /// higher than its box, so the label is laid out again on its own. That
    /// covers one paragraph without icons at scale 1 with the default fonts,
    /// density and zoom; an interface that changes those lays it out there.
    pub fn shown(&self, size: [f32; 2]) -> Checked<Shown> {
        if self.text.contains('\n') {
            return Err("text with line breaks is several paragraphs".into());
        }
        let [width, height] = size;
        let (needed, truncated) = self.natural(width)?;
        let (line, _) = self.natural(10_000.0)?;
        Ok(if needed > height + 0.5 {
            Shown::CutOff
        } else if truncated {
            Shown::Elided
        } else if needed > line + 0.5 {
            Shown::Wrapped
        } else {
            Shown::Fits
        })
    }
}

pub fn check() -> Checked {
    let wrapping = Text {
        text: TEXT,
        style: TextStyle::Body,
        overflow: TextOverflow::Wrap,
    };
    let shortened = Text {
        overflow: TextOverflow::Ellipsis,
        ..wrapping
    };
    let cases = [
        ("fits", [600.0, 30.0], wrapping, Shown::Fits),
        ("wraps", [120.0, 120.0], wrapping, Shown::Wrapped),
        ("elided", [120.0, 30.0], shortened, Shown::Elided),
        ("whole", [600.0, 30.0], shortened, Shown::Fits),
        ("too-low", [120.0, 30.0], wrapping, Shown::CutOff),
        ("flat", [600.0, 8.0], shortened, Shown::CutOff),
    ];
    let mut boxes = Vec::new();
    for (key, [width, height], text, _) in &cases {
        let text = Element::new("text", text.label());
        let text = Container::new(text).preferred_size(Size::new(*width, *height)?);
        boxes.push(Element::new(*key, text));
    }
    let mut ui = crate::fixture::noto_runtime();
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    ui.mount_tree(Element::new("texts", Column::new(boxes)))?;
    Driver::new(&mut ui).settle()?;
    for (key, _, text, expected) in cases {
        let label = component(&ui, &["texts", key, "text"])?;
        let [_, _, width, height] = label.details.box_model.border_box.ok_or("not laid out")?;
        assert_eq!(text.shown([width, height])?, expected, "{key}");
        // The whole text stays available whichever part of it is drawn.
        let name = label.details.semantics.and_then(|semantics| semantics.name);
        assert_eq!(name.as_deref(), Some(TEXT));
    }

    let long = "word ".repeat(1_000_000);
    let refused = Text {
        text: &long,
        ..wrapping
    };
    assert!(refused.shown([600.0, 30.0]).is_err());

    // Why the second layout is needed: the cut label looks like the others,
    // and development validation (in builds with debug assertions) is silent.
    let cut = component(&ui, &["texts", "too-low", "text"])?;
    assert_eq!(
        cut.details.validation.clip,
        cut.details.box_model.border_box
    );
    assert!(!cut.details.properties.contains_key("truncated"));
    assert!(ui.validation_report().issues.is_empty());
    Ok(())
}
