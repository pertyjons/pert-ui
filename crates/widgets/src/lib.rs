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

mod collections;
mod controls;
mod files;
mod layout;
mod navigation;
mod overlays;
mod shared;
mod text;
mod windows;

pub use controls::badged::Badged;
pub(crate) use shared::caption::Caption;

pub use collections::collection_filter::{CollectionFilter, FilterTarget, ListFilter};
pub use collections::filtering::{FilterCounts, FilterMatcher, FilterOutcome, HiddenActive};
pub use collections::list_drag::{ListDragItems, ListDrop, ListDropPosition};
pub use collections::list_selection::{ListSelection, ListSelectionChange, SelectionMode};
pub use collections::list_source::{ListItems, ListSource};
pub use collections::property_grid::{Property, PropertyGrid};
pub use collections::rows::{DataSource, DataTreeError};
pub use collections::sort::SortDirection;
pub use collections::table::{
    CellEdit, CellEditEnd, CellEditEndReason, EnterAdvance, Table, TableCellPosition,
    TableCellRange, TableColumn, TableController, TableItems, TableSort, TableSource,
};
pub use collections::tree::{Tree, TreeController, TreeItems, TreeSource};
pub use collections::virtual_axis::{RevealAlignment, VirtualAxis};
pub use collections::virtual_list::{
    ListController, ListDropMark, ListDropPlacement, ListDropPoint, ListFollow, ListScroll,
    RowHeight, VirtualList,
};
pub use controls::button::Button;
pub use controls::chip::Chip;
pub use controls::choice::{Choice, ChoiceGroup};
pub use controls::choice_controls::{Checkbox, InlineChoice, RadioGroup, SegmentedControl, Toggle};
pub use controls::color_picker::ColorPicker;
pub use controls::color_swatch::ColorSwatch;
pub use controls::image::{Image, ImageFit};
pub use controls::inline_controls::{InlineReadout, InlineToggle};
pub use controls::label::Label;
pub use controls::link::{Link, LinkUnderline};
pub use controls::live_widgets::{LevelMeter, Trace};
pub use controls::multi_select::{MultiSelect, MultiSelectCommit};
pub use controls::numeric_controls::{
    DragControl, DragFace, DragFaceState, DragValue, InlineSlider, Slider,
};
pub use controls::progress::{ProgressBar, ProgressStatus, Spinner};
pub use controls::select::{InlineSelect, Select};
pub use files::browser::{
    CurrentListing, DirectoryEntry, DirectoryRequest, DirectoryResponse, EntryColumn, EntryKind,
    EntryList, EntrySort, FileBrowser, FileBrowserController, FileBrowserError, LinkTarget,
    ListingDelivery, ListingError, ListingErrorKind, list_directory,
};
pub use files::dialog::{
    FileDialog, FileDialogController, FileDialogError, FileDialogFailure, FileDialogMemory,
    FileDialogMemoryError, FileDialogMode, FileDialogOutcome, FileDialogRequest,
    FileDialogSelection, FileDialogStatus, FileFilter, FileOperation, FileOperationError,
    FileOperationErrorKind, FileOperationRequest, FileOperationResponse, FilePlace,
    OperationDelivery,
};
pub use layout::collapsible::{Accordion, Collapsible, ExpandMode, ExpansionChange, Section};
pub use layout::container::Container;
pub use layout::described::{Dynamic, Each, Show};
pub use layout::flow::{Align, Column, Justify, Row, Wrap};
pub use layout::grid::{ColumnMinimum, Grid, Track};
pub use layout::region_layout::{RegionEdge, RegionLayout};
pub use layout::split::{SplitAxis, SplitPane, SplitRule, SplitSizing};
pub use layout::tabs::{Tab, Tabs};
pub use layout::toolbar::{ToolGroup, Toolbar, ToolbarOverflow};
pub use layout::views::{Divider, Group, ScrollArea, ScrollAxes, View};
pub use layout::zoom_view::{ScaleLimits, WheelGesture, ZoomController, ZoomView};
pub use navigation::breadcrumb::{Breadcrumb, BreadcrumbSegment};
pub use navigation::history::{HistoryEntry, HistoryEntryId, HistorySnapshot, NavigationHistory};
pub use navigation::history_navigator::{HistoryButtons, HistoryNavigator};
pub use overlays::command_palette::{
    CommandMatcher, CommandPalette, CommandPaletteController, CommandPaletteStatus,
};
pub use overlays::dialog::{AlertDialog, Dialog, DialogController, DialogOutcome, DialogStatus};
pub use overlays::menu::{ContextMenu, ContextMenuController, Menu, MenuItem};
pub use overlays::menu_bar::MenuBar;
pub use overlays::notifications::{
    Banner, Toast, ToastController, ToastHost, ToastReceipt, ToastStatus,
};
pub use overlays::option_list::SubmenuOpening;
pub use overlays::popover::{DragTooltip, PartTooltip, Popover, Tooltip};
pub use overlays::quick_pick::{
    PickChoice, PickItem, PickMatcher, PickPending, PickStatus, QuickPick, QuickPickController,
};
pub use shared::axis_mapping::AxisMapping;
pub use shared::manipulation::{EdgeScroll, ResizeHandle, SnapGuides};
pub use shared::number_format::{NumberFormat, NumberLocale, NumberLocaleError};
pub use shared::scale_gradient::ScaleGradient;
pub use shared::scrollbar::{ScrollbarGeometry, ScrollbarGrab, ScrollbarMetrics};
pub use text::field_status::{Field, FieldHandle, FieldStatus, FormFields, FormSummary};
pub use text::form::Form;
pub use text::selectable_text::SelectableText;
pub use text::text_fields::{
    DecimalInput, DraftAlign, DraftEditor, DraftEditorController, DraftSelection, InlineDecimal,
    InlineInteger, InlineText, InputRejection, IntegerInput, SearchField, SearchKey, TextArea,
    TextClipboardMenu, TextField,
};
pub use windows::layer::{
    FloatingWindow, WindowCloseAction, WindowController, WindowLayer, WindowPlacement, WindowStatus,
};
pub use windows::tool_windows::{
    EdgeMode, Expansion, StripeGroup, ToolEdge, ToolWindow, ToolWindowChange, ToolWindowChangeKind,
    ToolWindowController, ToolWindowLayout, ToolWindowMode, ToolWindowOptionIcons,
};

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
        ToolWindowOptionIcons, WindowCloseAction, WindowController, WindowLayer, WindowPlacement,
        WindowStatus,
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
    pub use crate::{LevelMeter, ScaleGradient, Trace};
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
