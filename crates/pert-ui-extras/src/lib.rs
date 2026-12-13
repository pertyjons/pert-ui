//! Optional controls built on the public [`pert_ui`] facade.
//!
//! Add this package directly alongside the facade. The application chooses
//! desktop features. See [`Knob`] for continuous and stepped examples.
mod knob;
pub use knob::{ArcOrigin, Knob, KnobVariant};
