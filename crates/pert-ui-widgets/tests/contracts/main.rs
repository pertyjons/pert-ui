//! Widget and runtime integration contracts: drawing, validation, debug
//! overlays, input, live sources, mailboxes, error chains and the test driver,
//! linked as one test binary.

pub(crate) fn noto_runtime() -> pert_ui_widgets::Runtime {
    pert_ui_widgets::Runtime::with_fonts(
        pert_ui_widgets::FontSource::fixed(
            pert_ui_widgets::FontData::from_static(pert_ui_noto::SANS),
            pert_ui_widgets::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    )
}

mod debug_overlay;
mod drawing;
mod errors;
mod input_contracts;
mod live_sources;
mod mailbox;
mod testing;
mod validation;
