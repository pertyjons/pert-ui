//! Core facade contracts: values, permissions, phases, composition, host
//! adapters, inspection, capture and persistence.
//!
//! Each area links one test binary per feature configuration. Add a new test
//! file as a module of the area it covers rather than as a top-level file in
//! `tests/`, which Cargo would link as a binary of its own.

#[path = "../support/mod.rs"]
mod support;

// `AppError` exists with the `native` feature, as `App` does.
#[cfg(feature = "native")]
mod app_error_conversions;
mod application_services;
mod arc_geometry;
mod async_source;
#[cfg(feature = "serde")]
mod binary_codec;
mod callback_conveniences;
mod capture;
mod click_counter;
mod combine;
mod component_module;
mod composition;
mod coordinates;
mod deferral;
mod described;
mod each_addresses;
mod exposed_parts;
mod failure_sites;
mod fixed_height;
mod fixed_slots;
mod flex_layout;
mod foundation;
mod grid_columns;
mod host_adapter;
mod inspection_ids;
mod inspection_service;
mod key_repaint;
mod live_widgets;
mod modules;
mod owned_children;
mod permission;
mod phase_rules;
mod pointer_refresh;
mod popup_press_focus;
mod prelude;
mod profiling;
mod public_api;
mod readme;
mod receipts;
mod recovery;
mod redescription;
mod remote_authority;
mod row_stretch;
mod runtime_clipboard;
mod semantic_names;
mod semantics;
mod serialization;
mod signal_writes;
mod sink_follow_ups;
mod standard_traits;
mod startup_viewport;
mod state_owner;
mod task_receipts;
mod transforms;
mod unbounded_collections;
mod vector_geometry;
mod vocabulary;
