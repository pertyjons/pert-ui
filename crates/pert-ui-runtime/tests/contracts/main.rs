//! Runtime contracts: diagnostics, parameter delivery and core runtime
//! scheduling, linked as one test binary.

pub(crate) fn noto_runtime() -> pert_ui_runtime::Runtime {
    pert_ui_runtime::Runtime::with_fonts(
        pert_ui_runtime::FontSource::fixed(
            pert_ui_runtime::FontData::from_static(pert_ui_noto::SANS),
            pert_ui_runtime::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    )
}

mod diagnostics;
mod parameter_delivery;
mod pending_work;
mod runtime;
