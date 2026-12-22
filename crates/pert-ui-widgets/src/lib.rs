#![doc = include_str!("../README.md")]
// Doctests allow unused code by default; an example imports exactly what it
// uses, so an unused import fails it.
#![doc(test(attr(deny(unused_imports))))]

/// Implements `Debug` for a description, showing its type name and, for a
/// keyed item description, its key.
///
/// A description's content may be bound to signals, which formatting must not
/// read inside a runtime phase, and its callbacks cannot be formatted, so
/// neither is shown. Nothing bounds the description's type parameter.
macro_rules! description_debug {
    ($name:ident $(<$param:ident>)?) => {
        /// Shows only the type. A description's content, bindings and
        /// callbacks are not formatted; where the description is mounted as an
        /// [`Element`](crate::Element), that element's `Debug` shows its key.
        impl$(<$param>)? ::std::fmt::Debug for $name$(<$param>)? {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    };
    ($name:ident, key = $key:expr) => {
        /// Shows the item's key. Its content, bindings and callbacks are not
        /// formatted.
        impl ::std::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                let key: fn(&Self) -> &str = $key;
                f.debug_struct(stringify!($name))
                    .field("key", &key(self))
                    .finish_non_exhaustive()
            }
        }
    };
}

#[doc(no_inline)]
pub use pert_ui_runtime::*;

mod badged;
pub use badged::Badged;
mod support;
pub(crate) use support::Caption;

mod axis_mapping;
pub use axis_mapping::AxisMapping;
mod breadcrumb;
pub use breadcrumb::{Breadcrumb, BreadcrumbSegment};
mod chip;
pub use chip::Chip;
mod choice_controls;
pub use choice_controls::{
    Checkbox, Choice, ChoiceGroup, InlineChoice, RadioGroup, SegmentedControl, Toggle,
};
mod collapsible;
pub use collapsible::{Accordion, Collapsible, ExpandMode, ExpansionChange, Section};
mod collection_filter;
pub use collection_filter::{
    CollectionFilter, FilterCounts, FilterMatcher, FilterOutcome, FilterTarget, HiddenActive,
    ListFilter,
};
mod color_picker;
pub use color_picker::ColorPicker;
mod color_swatch;
pub use color_swatch::ColorSwatch;
mod command_palette;
pub use command_palette::{
    CommandMatcher, CommandPalette, CommandPaletteController, CommandPaletteStatus,
};
mod containers;
pub use containers::{Align, Column, ColumnMinimum, Container, Grid, Justify, Row, Track, Wrap};
mod control_binding;
mod controls;
pub use controls::{Button, Label};
mod described;
pub use described::{Dynamic, Each, Show};
mod dialog;
pub use dialog::{AlertDialog, Dialog, DialogController, DialogOutcome, DialogStatus};
mod field_status;
pub use field_status::{Field, FieldHandle, FieldStatus, FormFields, FormSummary};
mod file_browser;
pub use file_browser::{
    CurrentListing, DirectoryEntry, DirectoryRequest, DirectoryResponse, EntryColumn, EntryKind,
    EntryList, EntrySort, FileBrowser, FileBrowserController, FileBrowserError, LinkTarget,
    ListingDelivery, ListingError, ListingErrorKind, list_directory,
};
mod file_dialog;
pub use file_dialog::{
    FileDialog, FileDialogController, FileDialogError, FileDialogFailure, FileDialogMemory,
    FileDialogMemoryError, FileDialogMode, FileDialogOutcome, FileDialogRequest,
    FileDialogSelection, FileDialogStatus, FileFilter, FileOperation, FileOperationError,
    FileOperationErrorKind, FileOperationRequest, FileOperationResponse, FilePlace,
    OperationDelivery,
};
mod form;
pub use form::Form;
mod geometry_report;
mod history_navigator;
pub use history_navigator::{HistoryButtons, HistoryNavigator};
mod image;
pub use image::{Image, ImageFit};
mod inline_controls;
pub use inline_controls::{InlineReadout, InlineToggle};
mod link;
pub use link::{Link, LinkUnderline};
mod list_drag;
pub use list_drag::{ListDragItems, ListDrop, ListDropPosition};
mod list_selection;
pub use list_selection::{ListSelection, ListSelectionChange, SelectionMode};
mod live_widgets;
pub use live_widgets::{LevelMeter, Trace};
mod manipulation;
pub use manipulation::{EdgeScroll, ResizeHandle, SnapGuides};
mod menu;
pub use menu::{ContextMenu, ContextMenuController, Menu, MenuItem, SubmenuOpening};
mod menu_bar;
pub use menu_bar::MenuBar;
mod multi_select;
pub use multi_select::{MultiSelect, MultiSelectCommit};
mod navigation_history;
pub use navigation_history::{HistoryEntry, HistoryEntryId, HistorySnapshot, NavigationHistory};
mod notifications;
pub use notifications::{Banner, Toast, ToastController, ToastHost, ToastReceipt, ToastStatus};
mod number_format;
pub use number_format::{NumberFormat, NumberLocale, NumberLocaleError};
mod numeric_controls;
pub use numeric_controls::{DragControl, DragFace, DragFaceState, DragValue, InlineSlider, Slider};
mod popover;
pub use popover::{DragTooltip, PartTooltip, Popover, Tooltip};
mod progress;
pub use progress::{ProgressBar, ProgressStatus, Spinner};
mod property_grid;
pub use property_grid::{Property, PropertyGrid};
mod quick_pick;
pub use quick_pick::{
    PickChoice, PickItem, PickMatcher, PickPending, PickStatus, QuickPick, QuickPickController,
};
mod region_layout;
pub use region_layout::{RegionEdge, RegionLayout};
mod resize_grip;
mod rows;
pub use rows::{DataSource, DataTreeError};
mod scrollbar;
pub use scrollbar::{ScrollbarGeometry, ScrollbarGrab, ScrollbarMetrics};
mod select;
pub use select::{InlineSelect, Select};
mod selectable_text;
pub use selectable_text::SelectableText;
mod sort;
pub use sort::SortDirection;
mod split;
pub use split::{SplitAxis, SplitPane, SplitRule, SplitSizing};
mod table;
pub use table::{
    CellEdit, CellEditEnd, CellEditEndReason, EnterAdvance, Table, TableCellPosition,
    TableCellRange, TableColumn, TableController, TableItems, TableSort, TableSource,
};
mod tabs;
pub use tabs::{Tab, Tabs};
mod text_fields;
pub use text_fields::{
    DecimalInput, DraftAlign, DraftEditor, DraftEditorController, DraftSelection, InlineDecimal,
    InlineInteger, InlineText, InputRejection, IntegerInput, SearchField, SearchKey, TextArea,
    TextClipboardMenu, TextField,
};
mod tool_windows;
pub use tool_windows::{
    EdgeMode, Expansion, StripeGroup, ToolEdge, ToolWindow, ToolWindowChange, ToolWindowChangeKind,
    ToolWindowController, ToolWindowLayout, ToolWindowMode,
};
mod toolbar;
pub use toolbar::{ToolGroup, Toolbar, ToolbarOverflow};
mod tree;
pub use tree::{Tree, TreeController, TreeItems, TreeSource};
mod views;
pub use views::{Divider, Group, ScrollArea, ScrollAxes, View};
mod virtual_axis;
pub use virtual_axis::{RevealAlignment, VirtualAxis};
mod virtual_list;
pub use virtual_list::{
    ListController, ListDropMark, ListDropPlacement, ListDropPoint, ListFollow, ListItems,
    ListScroll, ListSource, RowHeight, VirtualList,
};
mod window_titles;
mod windows;
pub use windows::{
    FloatingWindow, WindowCloseAction, WindowController, WindowLayer, WindowPlacement, WindowStatus,
};
mod zoom_view;
pub use zoom_view::{ScaleLimits, WheelGesture, ZoomController, ZoomView};

/// The names an application's first program writes, for
/// `use pert_ui_widgets::prelude::*`.
///
/// Combines [`pert_ui_runtime::prelude`] with every built-in widget and its
/// configuration vocabulary. The `pert-ui` facade re-exports this prelude and
/// adds its native startup types and feature-gated widgets.
pub mod prelude {
    #[doc(no_inline)]
    pub use pert_ui_runtime::prelude::*;

    // Built-in components outside the thematic modules.
    #[doc(no_inline)]
    pub use crate::{
        Accordion, AlertDialog, Badged, Banner, Breadcrumb, Button, Checkbox, Chip, Collapsible,
        CollectionFilter, ColorPicker, ColorSwatch, Column, Container, ContextMenu, DecimalInput,
        Dialog, Divider, Dynamic, Each, Field, FileBrowser, FileDialog, Form, Grid, Group,
        HistoryButtons, HistoryNavigator, Image, InlineChoice, InlineDecimal, InlineInteger,
        InlineReadout, InlineSelect, InlineText, InlineToggle, IntegerInput, Label, Link, Menu,
        MenuBar, MultiSelect, Popover, ProgressBar, PropertyGrid, QuickPick, RadioGroup, Row,
        ScrollArea, SearchField, SegmentedControl, Select, SelectableText, Show, Spinner, Table,
        Tabs, TextArea, TextField, ToastHost, Toggle, Toolbar, Tooltip, Tree, View, VirtualList,
        Wrap, ZoomView,
    };
    // Vocabulary: layout containers.
    #[doc(no_inline)]
    pub use crate::{Align, ColumnMinimum, Justify, ScrollAxes, Track};
    // Vocabulary: text, labels and editors.
    #[doc(no_inline)]
    pub use crate::{InputRejection, LinkUnderline, NumberFormat, SearchKey};
    // Vocabulary: choice and value controls.
    #[doc(no_inline)]
    pub use crate::{Choice, ChoiceGroup, MultiSelectCommit};
    // Vocabulary: disclosure and tabs.
    #[doc(no_inline)]
    pub use crate::{ExpandMode, ExpansionChange, Section, Tab};
    // Vocabulary: forms.
    #[doc(no_inline)]
    pub use crate::{FieldHandle, FieldStatus, FormFields, FormSummary, Property};
    // Vocabulary: surfaces.
    #[doc(no_inline)]
    pub use crate::{
        ContextMenuController, DialogController, DialogOutcome, DialogStatus, MenuItem, PickChoice,
        PickItem, PickMatcher, PickPending, PickStatus, QuickPickController, Toast,
        ToastController, ToastReceipt, ToastStatus,
    };
    // Vocabulary: collections.
    #[doc(no_inline)]
    pub use crate::{
        CellEdit, CellEditEnd, CellEditEndReason, DataSource, DataTreeError, EnterAdvance,
        FilterCounts, FilterMatcher, FilterOutcome, FilterTarget, HiddenActive, ListController,
        ListDrop, ListDropMark, ListDropPlacement, ListDropPoint, ListDropPosition, ListFilter,
        ListFollow, ListItems, ListScroll, ListSelection, ListSelectionChange, ListSource,
        RevealAlignment, RowHeight, SelectionMode, SortDirection, TableCellPosition,
        TableCellRange, TableColumn, TableController, TableItems, TableSort, TableSource,
        TreeController, TreeItems, TreeSource,
    };
    // Vocabulary: files.
    #[doc(no_inline)]
    pub use crate::{
        CurrentListing, DirectoryEntry, DirectoryRequest, DirectoryResponse, EntryColumn,
        EntryKind, EntrySort, FileBrowserController, FileDialogController, FileDialogError,
        FileDialogMemory, FileDialogMode, FileDialogOutcome, FileDialogRequest, FileDialogStatus,
        FileFilter, FileOperation, FileOperationError, FileOperationErrorKind,
        FileOperationRequest, FileOperationResponse, FilePlace, LinkTarget, ListingDelivery,
        ListingError, ListingErrorKind, OperationDelivery,
    };
    // Vocabulary: navigation.
    #[doc(no_inline)]
    pub use crate::{
        BreadcrumbSegment, HistoryEntry, HistoryEntryId, HistorySnapshot, NavigationHistory,
        ToolGroup, ToolbarOverflow,
    };
    // Vocabulary: media and progress.
    #[doc(no_inline)]
    pub use crate::{ImageFit, ProgressStatus};
    // Vocabulary: zoom.
    #[doc(no_inline)]
    pub use crate::{ScaleLimits, WheelGesture, ZoomController};
}

/// The names implementing [`Component`] writes, for
/// `use pert_ui_widgets::component::*`.
///
/// Combines [`pert_ui_runtime::component`] with direct manipulation helpers and the embeddable draft
/// editor (`DraftEditor` and its controller, alignment and selection).
pub mod component {
    #[doc(no_inline)]
    pub use crate::{
        DraftAlign, DraftEditor, DraftEditorController, DraftSelection, DragTooltip, EdgeScroll,
        PartTooltip, ResizeHandle, ScrollbarGeometry, ScrollbarGrab, ScrollbarMetrics, SnapGuides,
    };
    #[doc(no_inline)]
    pub use pert_ui_runtime::component::*;
}

/// Authoritative values and parameter-only controls, for
/// `use pert_ui_widgets::parameter::*`.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{parameter::*, prelude::*};
/// use std::time::Duration;
///
/// let amount = ParameterSpec::new("Amount", -100.0, 100.0, 0.0)?;
/// let position = NormalizedValue::try_from(0.75)?;
/// assert_eq!(amount.denormalize(position), 50.0);
/// assert_eq!(amount.normalize(&f32::NAN), Err(ParameterError::NonFinite));
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let (value, host) = ui.parameter(ParameterId::new(1, 42, "amount")?, amount)?;
/// ui.mount_tree(Element::new("amount", Slider::new(value.clone())))?;
/// ui.flush(Duration::ZERO)?;
/// host.write_base(25.0)?;
/// assert_eq!(value.snapshot().get()?.base, 25.0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub mod parameter {
    #[doc(no_inline)]
    pub use crate::{DragControl, DragFace, DragFaceState, DragValue, InlineSlider, Slider};
    #[doc(no_inline)]
    pub use pert_ui_runtime::parameter::*;
}

/// Commands, shortcuts and the command palette, for
/// `use pert_ui_widgets::commands::*`.
pub mod commands {
    #[doc(no_inline)]
    pub use crate::{
        CommandMatcher, CommandPalette, CommandPaletteController, CommandPaletteStatus,
    };
    #[doc(no_inline)]
    pub use pert_ui_runtime::commands::*;
}

/// Windows inside a view and native windows, regions, splits and tool
/// windows, for `use pert_ui_widgets::windowing::*`.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{prelude::*, windowing::*};
/// use std::time::Duration;
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let split = SplitPane::new(
///     SplitAxis::LeftRight,
///     Element::new("navigation", Label::new("Navigation")),
///     Element::new("editor", Label::new("Editor")),
/// )
/// .sizing(SplitSizing::ratio(0.25)?);
/// ui.mount_tree(Element::new("main", split))?;
/// ui.flush(Duration::ZERO)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub mod windowing {
    #[doc(no_inline)]
    pub use crate::{
        EdgeMode, Expansion, FloatingWindow, RegionEdge, RegionLayout, SplitAxis, SplitPane,
        SplitRule, SplitSizing, StripeGroup, ToolEdge, ToolWindow, ToolWindowChange,
        ToolWindowChangeKind, ToolWindowController, ToolWindowLayout, ToolWindowMode,
        WindowCloseAction, WindowController, WindowLayer, WindowPlacement, WindowStatus,
    };
    #[doc(no_inline)]
    pub use pert_ui_runtime::windowing::*;
}

/// Data from other threads and the live widgets, for
/// `use pert_ui_widgets::live::*`.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{live::*, prelude::*};
/// use std::time::Duration;
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let (mut endpoint, consumer) = series_bridge::<f32>(SeriesConfig::new(Capacity::new(64)?));
/// let source = ui.series_source(consumer, Delivery::Polled);
/// let scale = ParameterSpec::new("Level", 0.0, 1.0, 0.0)?;
/// ui.mount_tree(Element::new("meter", LevelMeter::new(source, scale)))?;
/// ui.flush(Duration::ZERO)?;
/// endpoint.publish(0.5, Timestamp::new(1));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub mod live {
    #[doc(no_inline)]
    pub use crate::{LevelMeter, Trace};
    #[doc(no_inline)]
    pub use pert_ui_runtime::live::*;
}

#[cfg(test)]
pub(crate) fn noto_runtime() -> pert_ui_runtime::Runtime {
    pert_ui_runtime::Runtime::with_fonts(
        pert_ui_runtime::FontSource::fixed(
            pert_ui_runtime::FontData::from_static(pert_ui_noto::SANS),
            pert_ui_runtime::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    )
}
