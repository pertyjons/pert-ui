//! Core facade contracts: values, permissions, phases, composition, host
//! adapters, inspection, capture and persistence.
//!
//! Each area links one test binary per feature configuration. Add a new test
//! file as a module of the area it covers rather than as a top-level file in
//! `tests/`, which Cargo would link as a binary of its own.

#[path = "../support/mod.rs"]
mod support;

mod application_services;
mod arc_geometry;
mod async_source;
mod callback_conveniences;
mod capture;
mod changing_descriptions;
mod click_counter;
mod combine;
mod command_shutdown;
mod component_module;
mod composite_layout;
mod composition;
mod conformance;
mod coordinates;
mod deferral;
mod described;
mod each_addresses;
mod exposed_parts;
mod failure_sites;
mod fixed_height;
mod fixed_slots;
mod flex_layout;
mod generated_names;
mod grid_columns;
mod hidden_content;
mod host_adapter;
mod inspection_ids;
mod inspection_service;
mod key_repaint;
mod live_widgets;
mod modules;
mod notification_failures;
mod notification_order;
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
mod redescription_conformance;
mod remote_authority;
mod row_stretch;
mod runtime_clipboard;
mod semantic_names;
mod semantics;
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
