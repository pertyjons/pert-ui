//! Collections and navigation: lists, tables, trees, filters, search, palettes,
//! file browser and history.
//!
//! Each area links one test binary per feature configuration. Add a new test
//! file as a module of the area it covers rather than as a top-level file in
//! `tests/`, which Cargo would link as a binary of its own.

#[path = "../support/mod.rs"]
mod support;

mod collection_filter;
mod collection_redescription;
mod command_palette;
mod commands;
mod content_search;
mod controlled_rows;
mod display_rows;
mod file_browser;
mod filter_hidden_active;
mod find_by_typing;
mod gesture_permissions;
mod history_navigator;
mod inline_text_rows;
mod list_items;
mod list_reorder;
mod multi_select;
mod navigation_history;
mod popup_items;
mod property_grid;
mod quick_pick;
mod reveal;
mod reveal_diagnostics;
mod row_items;
mod selection_notifications;
mod table;
mod table_columns;
mod table_editing;
mod table_items;
mod tree;
mod tree_reorder;
mod typed_path;
mod virtual_collections;
mod virtual_list;

mod row_focus_recipe;

mod multi_select_pointer;
