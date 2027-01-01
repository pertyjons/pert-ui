//! Surfaces and arrangement: menus, popups, transients, tool and native
//! windows, splits, tabs, drag and drop and workspaces.
//!
//! Each area links one test binary per feature configuration. Add a new test
//! file as a module of the area it covers rather than as a top-level file in
//! `tests/`, which Cargo would link as a binary of its own.

#[path = "../support/mod.rs"]
mod support;

mod deferral;
mod detach_permissions;
mod drag_and_drop;
mod ended_drag;
mod extent_validation;
mod file_dialog;
mod geometry_callbacks;
mod list_scrollbar;
mod menu_changes;
mod menus;
mod modal_input;
mod modal_queries;
mod modal_windows;
mod multi_window;
mod narrow_window_titles;
mod native_titles;
mod pass_through_owners;
mod pointer_items;
mod popups;
mod press_target;
mod region_pass_through;
mod resize_grips;
mod scroll_axes;
mod splits;
mod tab_notifications;
mod tab_reorder;
mod tab_selection;
mod tabs;
mod toast_items;
mod toasts;
mod tool_stripe;
mod tool_window_boundaries;
mod tool_window_consistency;
mod tool_window_geometry;
mod tool_window_helpers;
mod tool_window_maximize;
mod tool_window_modes;
mod tool_window_moves;
mod tool_window_stacking;
mod tool_windows;
mod tooltip_help;
mod transient_reconcile;
mod transients;
mod views;
mod window_cleanup;
mod window_geometry_callbacks;
mod window_moves;
mod windows;
mod workspace;

mod tab_focus_recipe;

mod menu_pointer_ownership;
mod submenu_hover;
mod workspace_capture;
