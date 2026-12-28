//! Children that a container presents by their labels, such as tabs.

use crate::{ChildInfo, Element, IconSource, LayoutError, RichText};
use std::collections::BTreeSet;

/// Puts `icon` before the element's label.
pub(crate) fn with_leading_icon(element: Element, icon: Option<IconSource>) -> Element {
    if element.label_source().is_some() {
        // A bound label is composed with its icon when it is read.
        return element.with_label_leading(icon);
    }
    let Some(icon) = icon else {
        return element;
    };
    let title = element
        .rich_label()
        .cloned()
        .unwrap_or_else(|| RichText::from(element.label().unwrap_or_default()));
    element.with_rich_label(title.leading_icon(icon))
}

/// Whether every child has a key of its own and a nonblank label.
pub(crate) fn check_labeled(children: &[Element]) -> Result<(), LayoutError> {
    let mut keys = BTreeSet::new();
    for child in children {
        if child.key().trim().is_empty() {
            return Err(LayoutError::BlankKey);
        }
        if !keys.insert(child.key()) {
            return Err(LayoutError::DuplicateKey(child.key().to_owned()));
        }
        // A bound label is checked when the container's update reads it.
        if child.label_source().is_none()
            && child.label().is_none_or(|label| label.trim().is_empty())
        {
            return Err(LayoutError::BlankLabel);
        }
    }
    Ok(())
}

/// How a child is titled: its name in plain text and what is drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Title {
    pub(crate) name: String,
    pub(crate) content: RichText,
}

impl Title {
    /// Reads a mounted child's title.
    pub(crate) fn of(child: &ChildInfo) -> Result<Self, LayoutError> {
        let name = child
            .label()
            .filter(|label| !label.trim().is_empty())
            .ok_or(LayoutError::BlankLabel)?;
        Ok(Self {
            name: name.to_owned(),
            content: child
                .rich_label()
                .cloned()
                .unwrap_or_else(|| RichText::from(name)),
        })
    }
}
