//! Validated geometry and public retained layout callbacks.

mod constraints;
mod context;
mod element;
mod metadata;
mod presence;

pub(crate) use constraints::rect;
pub use constraints::{Constraints, LayoutError, Orientation, SizeLimits};
pub(crate) use context::Placement;
pub use context::{ArrangeContext, MeasureContext};
pub(crate) use element::Reconcile;
pub use element::{EachItem, Element, IntoElement, RowItem};
pub(crate) use metadata::{Addressing, LabelText, Metadata};
pub use presence::Presence;
