//! Interaction and rendering contracts for optional components.
pub(crate) fn noto_runtime() -> pert_ui::Runtime {
    pert_ui::Runtime::with_fonts(
        pert_ui::FontSource::fixed(
            pert_ui::FontData::from_static(pert_ui_noto::SANS),
            pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    )
}

mod decimals;
#[cfg(feature = "document")]
mod document;
#[cfg(feature = "document")]
mod document_navigation;
mod fader;
#[cfg(feature = "document")]
mod font;
mod gauge;
mod knob;
mod paint_parts;
#[cfg(feature = "plot")]
mod plot;
#[cfg(feature = "plot")]
mod plot_gutters;
#[cfg(feature = "plot")]
mod plot_inspection;
#[cfg(feature = "plot")]
mod plot_view;
mod range_slider;
mod stepped_knob;
