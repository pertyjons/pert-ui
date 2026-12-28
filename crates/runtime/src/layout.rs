//! Validated geometry and public retained layout callbacks.

mod constraints;
mod context;
mod element;
mod presence;

pub(crate) use constraints::rect;
pub use constraints::{Constraints, LayoutError, Orientation, SizeLimits};
pub use context::{ArrangeContext, MeasureContext};
pub(crate) use element::{Addressing, Reconcile};
pub use element::{EachItem, Element, IntoElement, RowItem};
pub use presence::Presence;
