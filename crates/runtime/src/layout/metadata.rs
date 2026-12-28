//! What an element says about itself beside its component and children.

use crate::{IconSource, RichText, TextSource};
use std::num::NonZeroU16;

/// The part of a description that a new one replaces without remounting.
pub(crate) struct Metadata {
    pub(crate) exposed_part: Option<String>,
    pub(crate) label: Label,
    /// Whether the element takes part in content search.
    pub(crate) searchable: bool,
    /// Whether pointer hit testing skips the element's body.
    pub(crate) pass_through: bool,
    /// The share of a row's or column's spare main-axis space.
    pub(crate) grow: u16,
    /// The columns an equal-column grid gives the element.
    pub(crate) column_span: NonZeroU16,
}
impl Default for Metadata {
    fn default() -> Self {
        Self {
            exposed_part: None,
            label: Label::default(),
            searchable: true,
            pass_through: false,
            grow: 0,
            column_span: NonZeroU16::MIN,
        }
    }
}

/// The label an element carries for its container.
#[derive(Default)]
pub(crate) struct Label {
    /// The label's text: of a bound one, what its parent's update read last.
    pub(crate) text: LabelText,
    /// The binding of a bound label.
    pub(crate) source: Option<TextSource>,
    /// An icon composed before a bound label when it is read, such as a tab's
    /// leading icon slot.
    pub(crate) leading: Option<IconSource>,
}
impl Label {
    /// Whether `next` is the same label, whose read text a mounted element keeps.
    pub(crate) fn same_as(&self, next: &Self) -> bool {
        match (&self.source, &next.source) {
            (None, None) => self.text == next.text,
            (Some(mine), Some(theirs)) => mine.same_as(theirs) && self.leading == next.leading,
            _ => false,
        }
    }
}

/// A label's text and, when it shows more than that, its styled form.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct LabelText {
    pub(crate) plain: Option<String>,
    pub(crate) rich: Option<RichText>,
}
impl LabelText {
    /// The label `content` gives behind `leading`.
    pub(crate) fn new(content: RichText, leading: Option<IconSource>) -> Self {
        let plain = Some(content.plain_text());
        let content = match leading {
            Some(icon) => content.leading_icon(icon),
            None => content,
        };
        Self {
            plain,
            rich: content.as_plain().is_none().then_some(content),
        }
    }
    /// The text, unless it is blank.
    pub(crate) fn name(&self) -> Option<&String> {
        self.plain.as_ref().filter(|label| !label.trim().is_empty())
    }
}

/// How a mounted element contributes to [`WorkspacePath`](crate::WorkspacePath)
/// addressing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Addressing {
    /// The element's key is its path segment. The default for every description.
    #[default]
    Own,
    /// Contributes nothing and never participates.
    Structural {
        /// Whether the wrapper's key tells apart two components that would
        /// otherwise have one workspace path.
        collision_slot: bool,
    },
    /// Contributes `name` for itself and its descendants.
    Slot(String),
    /// Contributes `name` for itself only.
    Part(String),
}
impl Addressing {
    pub(crate) const fn is_structural(&self) -> bool {
        matches!(self, Self::Structural { .. })
    }
    /// The segment an element of `key` ends its own address with.
    pub(crate) fn segment<'a>(&'a self, key: &'a str) -> Option<&'a str> {
        match self {
            Self::Own => Some(key),
            Self::Slot(name) | Self::Part(name) => Some(name),
            Self::Structural { .. } => None,
        }
    }
    /// The segment the addresses of its descendants contain.
    pub(crate) fn inherited_segment<'a>(&'a self, key: &'a str) -> Option<&'a str> {
        match self {
            Self::Own | Self::Slot(_) => self.segment(key),
            Self::Part(_) | Self::Structural { .. } => None,
        }
    }
}
