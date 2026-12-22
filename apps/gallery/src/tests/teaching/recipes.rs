//! Every workbench's code, compiled as part of these tests. The files below are
//! generated, one for each workbench; see `tests/teaching.rs`.
use pert_ui::{AppError, Element, Runtime};

#[rustfmt::skip]
mod button;
#[rustfmt::skip]
mod choice;
#[rustfmt::skip]
mod dial;
#[rustfmt::skip]
mod flow;
#[rustfmt::skip]
mod label;
#[rustfmt::skip]
mod number;
#[rustfmt::skip]
mod on_off;
#[rustfmt::skip]
mod progress;
#[rustfmt::skip]
mod split;
#[rustfmt::skip]
mod text;

/// Builds what one recipe shows.
pub(super) type Build = fn(&mut Runtime) -> Result<Element, AppError>;

/// The recipes of every workbench, in the workbenches' order.
pub(super) fn all() -> impl Iterator<Item = &'static (&'static str, Build)> {
    [
        button::ALL,
        on_off::ALL,
        choice::ALL,
        text::ALL,
        number::ALL,
        dial::ALL,
        progress::ALL,
        label::ALL,
        flow::ALL,
        split::ALL,
    ]
    .into_iter()
    .flatten()
}
