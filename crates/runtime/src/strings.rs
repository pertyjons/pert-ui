//! The text the library itself shows or names, keyed by a typed role, with
//! English defaults an application can replace.
use std::borrow::Cow;
use std::fmt::Write as _;
use std::rc::Rc;

/// Declares the messages, each for the role of its name, whose text has one
/// placeholder per field.
macro_rules! messages {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident<$life:lifetime> {
            $($(#[$message_meta:meta])* $message:ident {
                $($(#[$field_meta:meta])* $field:ident: $type:ty,)+
            },)+
        }
    ) => {
        $(#[$meta])*
        $vis enum $name<$life> {
            $($(#[$message_meta])* $message {
                $($(#[$field_meta])* $field: $type,)+
            },)+
        }
        impl StringRole {
            /// The placeholders this role's text must contain, each written in braces
            /// (`{place}`); empty for plain text.
            #[must_use]
            pub const fn placeholders(self) -> &'static [&'static str] {
                match self {
                    $(Self::$message => &[$(stringify!($field)),+],)+
                    _ => &[],
                }
            }
        }
        impl $name<'_> {
            /// The role whose template this message fills in.
            #[must_use]
            pub const fn role(&self) -> StringRole {
                match self {
                    $(Self::$message { .. } => StringRole::$message,)+
                }
            }
            /// Writes the argument a placeholder names. A validated template names
            /// no other; for one, this would write nothing.
            fn write_argument(&self, name: &str, out: &mut String) {
                match self {
                    $(Self::$message { $($field),+ } => {
                        $(if name == stringify!($field) {
                            let _ = write!(out, "{}", $field);
                        })+
                    })+
                }
            }
        }
    };
}

crate::tables::roles! {
    /// One string the library itself shows or reports as a name: a context-menu
    /// item, a placeholder, an accessibility name, a status or a message.
    ///
    /// Text the application supplies (labels, titles, item names) never comes from
    /// this table; only the library's own words do. A role whose text contains
    /// placeholders, such as [`Self::BackTo`] with `{place}`, is filled in through
    /// [`UiStrings::format`] with a [`UiMessage`]; [`Self::placeholders`] lists them.
    ///
    /// Developer-facing text is not part of the table: error `Display` messages,
    /// panics, inspection property names and shortcut key names (`Ctrl`, `Page Up`),
    /// which follow platform conventions.
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    #[non_exhaustive]
    pub enum StringRole {
        /// The editor context-menu item that copies the selection.
        TextCopy = "Copy",
        /// The editor context-menu item that cuts the selection.
        TextCut = "Cut",
        /// The editor context-menu item that pastes over the selection.
        TextPaste = "Paste",
        /// The editor context-menu item that pastes before the selection.
        TextPasteBefore = "Paste Before",
        /// The editor context-menu item that pastes after the selection.
        TextPasteAfter = "Paste After",
        /// The context-menu item that selects all text, offered by
        /// `SelectableText`.
        TextSelectAll = "Select All",
        /// The description of a text editor whose draft is not saved yet.
        TextModified = "Unsaved changes",
        /// A choice field's placeholder while nothing is chosen (`Select`,
        /// `MultiSelect`).
        SelectPlaceholder = "Select…",
        /// The accessibility name of the option list a `Select` or `MultiSelect`
        /// opens.
        SelectOptions = "Options",
        /// The accessibility name of the list of items in a menu.
        MenuItems = "Menu",
        /// A search field's placeholder inside a picker or chooser.
        SearchPlaceholder = "Search",
        /// The text a filtered list shows when nothing matches.
        NoMatches = "No matches",
        /// The accessibility name of a `QuickPick` without an application name.
        PickerName = "Quick pick",
        /// The accessibility name of a picker's result list.
        PickerResults = "Results",
        /// The accessibility name of the command palette.
        PaletteName = "Command palette",
        /// The command palette's search placeholder.
        PalettePlaceholder = "Type a command",
        /// The command palette's text when no command matches.
        PaletteNoMatches = "No matching commands",
        /// The accessibility name of the command palette's list.
        PaletteCommands = "Commands",
        /// The marker on a command that is currently disabled.
        CommandDisabled = "Disabled",
        /// The marker on a command whose enabled state could not be read.
        CommandUnavailable = "Unavailable",
        /// The accessibility name of a split pane's divider.
        SplitterName = "Resize panes",
        /// The accessibility name of a history navigator.
        HistoryName = "Navigation history",
        /// The history navigator's back button.
        HistoryBack = "Back",
        /// The history navigator's forward button.
        HistoryForward = "Forward",
        /// The history navigator's list button and the list's title.
        HistoryList = "History",
        /// The accessibility name of the history list.
        HistoryListName = "Visited places",
        /// The history list's search placeholder.
        HistorySearch = "Search history",
        /// The kind label of history entries in a picker.
        HistoryKind = "History",
        /// The detail that marks the current entry in the history list.
        HistoryCurrent = "Current",
        /// The refusal shown for an entry the history dropped while its list was
        /// open.
        HistoryEntryGone = "That place is no longer in the history.",
        /// The accessibility name of a file browser.
        FileBrowserName = "File browser",
        /// The file browser's filter field, placeholder and name.
        FileBrowserFilter = "Filter entries",
        /// The accessibility name of the file browser's folder tree.
        FileBrowserFolders = "Folders",
        /// The accessibility name of the file browser's entry list.
        FileBrowserEntries = "Entries",
        /// The row shown while a folder's listing is requested.
        FileBrowserLoading = "Loading…",
        /// The row shown for a folder without entries.
        FileBrowserEmptyFolder = "This folder is empty",
        /// The row shown when the filter matches no entry.
        FileBrowserNoMatches = "No entries match the filter",
        /// The accessibility name of a breadcrumb.
        BreadcrumbName = "Breadcrumb",
        /// The breadcrumb's button for the segments its overflow hides.
        BreadcrumbOverflow = "Show hidden segments",
        /// The accessibility name of a color picker without an application name.
        ColorPickerName = "Color picker",
        /// The default name of the color a picker edits.
        ColorName = "Color",
        /// The color picker's hexadecimal field label.
        ColorHex = "Hex",
        /// The color picker's saturation and value area.
        ColorArea = "Saturation and value",
        /// The color picker's hue strip.
        ColorHue = "Hue",
        /// The color picker's alpha strip.
        ColorAlpha = "Alpha",
        /// The color picker's red channel field label.
        ColorRed = "R",
        /// The color picker's green channel field label.
        ColorGreen = "G",
        /// The color picker's blue channel field label.
        ColorBlue = "B",
        /// The color picker's alpha channel field label.
        ColorAlphaChannel = "A",
        /// The refusal of hexadecimal text with alpha in a picker without alpha.
        ColorNoAlpha = "This color has no alpha",
        /// A dialog's cancel action when the application names none.
        DialogCancel = "Cancel",
        /// A toast's dismiss action when the application names none.
        ToastDismiss = "Dismiss",
        /// The accessibility name of the stack of toasts a `ToastHost` shows.
        Notifications = "Notifications",
        /// A toolbar's overflow menu button.
        ToolbarMore = "More",
        /// A floating window's minimize-or-restore button.
        WindowMinimize = "Minimize or restore",
        /// A floating window's close button.
        WindowClose = "Close window",
        /// The accessibility name of a collection filter's field and its
        /// placeholder when the application names neither.
        FilterName = "Filter",
        /// The name of the file browser's folder filter field.
        FileBrowserFolderFilter = "Filter folders",
        /// The file browser's button that lists the current folder again.
        FileBrowserRefresh = "Refresh",
        /// The file browser's button that opens the field a path is typed in,
        /// and the field's name.
        FileBrowserTypePath = "Go to path",
        /// A typed path that is neither a folder nor a listed file.
        FileBrowserPathMissing = "No such file or folder",
        /// A typed file the list does not show, such as one of another type.
        FileBrowserPathLeftOut = "This file is not shown here",
        /// The file browser's switch for entries the platform hides.
        FileBrowserShowHidden = "Show hidden files",
        /// The row shown when every entry that could show is hidden.
        FileBrowserOnlyHidden = "Only hidden entries",
        /// The tool window options submenu that holds the items moving a tool
        /// window to another edge, to a stripe group and within its group.
        ToolWindowMove = "Move",
        /// The tool window options item that moves a tool window to the left edge.
        ToolWindowMoveLeft = "Left edge",
        /// The tool window options item that moves a tool window to the right edge.
        ToolWindowMoveRight = "Right edge",
        /// The tool window options item that moves a tool window to the top edge.
        ToolWindowMoveTop = "Top edge",
        /// The tool window options item that moves a tool window to the bottom
        /// edge.
        ToolWindowMoveBottom = "Bottom edge",
        /// The tool window options item that moves a tool window to the start
        /// group of a vertical stripe, at its top.
        ToolWindowGroupTop = "Top of stripe",
        /// The tool window options item that moves a tool window to the end
        /// group of a vertical stripe, at its bottom.
        ToolWindowGroupBottom = "Bottom of stripe",
        /// The tool window options item that moves a tool window to the start
        /// group of a horizontal stripe, at its left end.
        ToolWindowGroupLeft = "Left end of stripe",
        /// The tool window options item that moves a tool window to the end
        /// group of a horizontal stripe, at its right end.
        ToolWindowGroupRight = "Right end of stripe",
        /// The tool window options item that moves a tool window one place
        /// earlier in its group of a vertical stripe.
        ToolWindowReorderUp = "Up",
        /// The tool window options item that moves a tool window one place
        /// later in its group of a vertical stripe.
        ToolWindowReorderDown = "Down",
        /// The tool window options item that moves a tool window one place
        /// earlier in its group of a horizontal stripe.
        ToolWindowReorderLeft = "Left",
        /// The tool window options item that moves a tool window one place
        /// later in its group of a horizontal stripe.
        ToolWindowReorderRight = "Right",
        /// The tool window options item that switches overlay mode.
        ToolWindowOverlay = "Overlay",
        /// The accessibility name of the left edge's tool window stripe.
        ToolWindowStripeLeft = "Left tool windows",
        /// The accessibility name of the right edge's tool window stripe.
        ToolWindowStripeRight = "Right tool windows",
        /// The accessibility name of the top edge's tool window stripe.
        ToolWindowStripeTop = "Top tool windows",
        /// The accessibility name of the bottom edge's tool window stripe.
        ToolWindowStripeBottom = "Bottom tool windows",
        /// The accessibility name of the divider resizing the left edge's tool
        /// windows.
        ToolWindowResizeLeft = "Resize left tool windows",
        /// The accessibility name of the divider resizing the right edge's tool
        /// windows.
        ToolWindowResizeRight = "Resize right tool windows",
        /// The accessibility name of the divider resizing the top edge's tool
        /// windows.
        ToolWindowResizeTop = "Resize top tool windows",
        /// The accessibility name of the divider resizing the bottom edge's tool
        /// windows.
        ToolWindowResizeBottom = "Resize bottom tool windows",
        /// The accessibility name of the divider between the two tool windows
        /// expanded on the left edge.
        ToolWindowSplitLeft = "Divide left tool windows",
        /// The accessibility name of the divider between the two tool windows
        /// expanded on the right edge.
        ToolWindowSplitRight = "Divide right tool windows",
        /// The accessibility name of the divider between the two tool windows
        /// expanded on the top edge.
        ToolWindowSplitTop = "Divide top tool windows",
        /// The accessibility name of the divider between the two tool windows
        /// expanded on the bottom edge.
        ToolWindowSplitBottom = "Divide bottom tool windows",
        /// The default name of a chip's remove button: `{item}` is the chip's text.
        RemoveItem = "Remove {item}",
        /// The back button's tooltip: `{place}` is the previous entry's label.
        BackTo = "Back to {place}",
        /// The forward button's tooltip: `{place}` is the next entry's label.
        ForwardTo = "Forward to {place}",
        /// The refusal of text shorter than a field's minimum length: `{count}`.
        /// The English default uses count-neutral wording without plural selection.
        AtLeastCharacters = "Character count must be at least {count}",
        /// The refusal of text longer than a field's maximum length: `{count}`.
        /// The English default uses count-neutral wording without plural selection.
        AtMostCharacters = "Character count must be at most {count}",
        /// The refusal of text that is not a hexadecimal color: `{reason}`.
        NotHexColor = "Not a hex color: {reason}",
        /// The color area's spoken value: `{saturation}` and `{value}` percent.
        ColorAreaValue = "saturation {saturation} %, value {value} %",
        /// The palette's report that a command ran: `{command}`.
        CommandRan = "“{command}” ran.",
        /// The palette's report that a command is disabled: `{command}`.
        CommandNotAvailable = "“{command}” is not available right now.",
        /// The palette's report that a dialog blocks a command: `{command}`.
        CommandBlocked = "“{command}” is blocked by an open dialog.",
        /// The palette's report that a command does not repeat: `{command}`.
        CommandNoRepeat = "“{command}” does not repeat.",
        /// The palette's report that a command failed: `{command}` and `{reason}`.
        CommandFailed = "“{command}” failed: {reason}",
        /// A file browser row for an entry that could not be read: `{name}` and
        /// `{reason}`.
        EntryFailed = "{name} — {reason}",
        /// The name of a tool window's options menu: `{title}` is its title.
        ToolWindowOptions = "{title} options",
        /// The name of a tool window's hide button: `{title}` is its title.
        ToolWindowHide = "Hide {title}",
        /// The name of the button that lets a tool window fill its layout:
        /// `{title}` is its title.
        ToolWindowMaximize = "Maximize {title}",
        /// The name of the same button while the tool window fills its layout:
        /// `{title}` is its title.
        ToolWindowRestore = "Restore {title}",
        /// The tool window options-menu row that docks a floating or detached
        /// tool window at its edge.
        ToolWindowDock = "Dock",
        /// The tool window options-menu row that floats a tool window over its
        /// layout.
        ToolWindowFloat = "Float",
        /// The tool window options-menu row that opens a tool window in its own
        /// native window.
        ToolWindowOpenWindow = "Open in window",
        /// The refusal of a decimal editor's text that is not a finite number.
        NotANumber = "Enter a number",
        /// The refusal of an integer editor's text that is not a whole number in
        /// the `i64` range.
        NotAWholeNumber = "Enter a whole number",
        /// The refusal of a number outside a numeric editor's bounds: `{min}` and
        /// `{max}`, formatted as the editor shows its values.
        NumberOutOfRange = "Enter a number from {min} to {max}",
        /// The refusal of a number off a parameter's step lattice: `{step}`,
        /// formatted as the editor shows its values.
        NumberOffStep = "Enter a number in steps of {step}",
        /// The file dialog's title and confirm caption when it opens files.
        FileDialogOpen = "Open",
        /// The file dialog's title when it chooses a folder.
        FileDialogChooseFolder = "Choose folder",
        /// The file dialog's confirm caption when it chooses a folder: `{name}`
        /// is the folder it will accept.
        FileDialogChoose = "Choose “{name}”",
        /// The file dialog's title and confirm caption when it saves a file.
        FileDialogSave = "Save",
        /// The name of the file dialog's file-name field.
        FileDialogName = "Name",
        /// The name of the file dialog's file-type selector.
        FileDialogType = "File type",
        /// The heading over the places the application offers in a file dialog.
        FileDialogPlaces = "Places",
        /// The heading over a file dialog's recent folders.
        FileDialogRecent = "Recent",
        /// The file dialog's button that starts creating a folder.
        FileDialogNewFolder = "New folder",
        /// The name of the field for a new folder's name in the file dialog.
        FileDialogFolderName = "Folder name",
        /// The file dialog's confirm caption while a folder is named.
        FileDialogCreate = "Create",
        /// The file dialog's message when the host could not create a folder:
        /// `{reason}` is the host's message.
        FileDialogCreateFailed = "The folder could not be created: {reason}",
        /// The file dialog's question before an existing file is replaced:
        /// `{name}` is the file.
        FileDialogReplaceQuestion = "“{name}” already exists. Replace it?",
        /// The file dialog's confirm caption while it asks about replacing.
        FileDialogReplace = "Replace",
        /// The file dialog's caption for returning from that question.
        FileDialogBack = "Back",
        /// The file dialog's refusal of an entry that is neither a file nor a
        /// folder, or could not be read.
        FileDialogUnusable = "This entry cannot be used",
        /// The file dialog's refusal of a selection that holds something other
        /// than files.
        FileDialogNotAllFiles = "The selection must contain only files",
        /// The file dialog's refusal of text that is not one file name.
        FileDialogInvalidName = "Enter a file name without folder separators",
        /// The file dialog's refusal of a name several entries share.
        FileDialogAmbiguousName = "Several entries have this name",
        /// The file dialog's refusal of a name an existing file has, when its
        /// request does not allow replacing files.
        FileDialogNameTaken = "A file with this name already exists",
        /// The drag preview label for a multi-item list drag: `{count}` is the
        /// number of dragged items.
        DragItemCount = "{count} items",
        /// The title of the file browser's name column.
        FileBrowserNameColumn = "Name",
        /// The title of the file browser's size column.
        FileBrowserSizeColumn = "Size",
        /// The title of the file browser's modified column.
        FileBrowserModifiedColumn = "Modified",
    }
    pub(crate) const STRING_ROLES;
    const ENGLISH: [&'static str];
}

impl StringRole {
    /// Every role, in declaration order.
    pub const ALL: &'static [Self] = &STRING_ROLES;
}

const _: () = {
    let mut index = 0;
    while index < ENGLISH.len() {
        assert!(
            template_matches(
                ENGLISH[index].as_bytes(),
                STRING_ROLES[index].placeholders()
            ),
            "a default string does not match its role's placeholders"
        );
        index += 1;
    }
};

/// Whether `template` uses exactly the `allowed` placeholders, each at least
/// once, with `{{` and `}}` as literal braces and no other brace.
const fn template_matches(template: &[u8], allowed: &[&str]) -> bool {
    let mut seen = [false; 4];
    if allowed.len() > seen.len() {
        return false;
    }
    let mut index = 0;
    while index < template.len() {
        match template[index] {
            b'{' => {
                if index + 1 < template.len() && template[index + 1] == b'{' {
                    index += 2;
                    continue;
                }
                let start = index + 1;
                let mut end = start;
                while end < template.len() && template[end] != b'}' {
                    if template[end] == b'{' {
                        return false;
                    }
                    end += 1;
                }
                if end == template.len() {
                    return false;
                }
                let mut found = false;
                let mut slot = 0;
                while slot < allowed.len() {
                    if bytes_equal(template, start, end, allowed[slot].as_bytes()) {
                        seen[slot] = true;
                        found = true;
                    }
                    slot += 1;
                }
                if !found {
                    return false;
                }
                index = end + 1;
            }
            b'}' => {
                if index + 1 < template.len() && template[index + 1] == b'}' {
                    index += 2;
                    continue;
                }
                return false;
            }
            _ => index += 1,
        }
    }
    let mut slot = 0;
    while slot < allowed.len() {
        if !seen[slot] {
            return false;
        }
        slot += 1;
    }
    true
}

/// Whether `text[start..end]` equals `name`.
const fn bytes_equal(text: &[u8], start: usize, end: usize, name: &[u8]) -> bool {
    if end - start != name.len() {
        return false;
    }
    let mut index = 0;
    while index < name.len() {
        if text[start + index] != name[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// A refused replacement string for [`UiStrings::with_text`].
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum UiStringError {
    /// The text is empty or only whitespace; every role is shown or spoken, so
    /// it needs words.
    #[error("the text for {0:?} is blank")]
    Blank(StringRole),
    /// The text is longer than [`UiStrings::MAX_TEXT_BYTES`] bytes.
    #[error("the text for {0:?} is longer than {max} bytes", max = UiStrings::MAX_TEXT_BYTES)]
    TooLong(StringRole),
    /// The text contains a control character, such as a line break.
    #[error("the text for {0:?} contains a control character")]
    ControlCharacter(StringRole),
    /// The text's placeholders differ from the role's: one is missing, unknown
    /// or unbalanced. [`StringRole::placeholders`] lists the expected ones.
    #[error("the text for {0:?} does not use exactly its placeholders")]
    Placeholders(StringRole),
}

/// The complete table of library strings, one validated text per
/// [`StringRole`], with English defaults.
///
/// Build a replacement from [`Self::english`] with [`Self::with_text`] and install
/// it with [`UiSettings::set_strings`](crate::UiSettings::set_strings); every
/// built-in component that shows one of these strings reads the table in its
/// update, so installing a table invalidates exactly those components and
/// nothing polls. Components that accept a per-instance text, such as
/// `Dialog::cancel_label`, keep the application's text over the table's.
///
/// Clones share the texts and are cheap. The table is UI-thread data like the
/// theme; it is not part of the workspace document.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Runtime, StringRole, UiMessage, UiStrings};
/// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let swedish = UiStrings::english()
///     .with_text(StringRole::TextCopy, "Kopiera")?
///     .with_text(StringRole::BackTo, "Tillbaka till {place}")?;
/// ui.ui_settings().set_strings(swedish.clone())?;
/// assert_eq!(ui.ui_settings().strings()?.text(StringRole::TextCopy), "Kopiera");
/// assert_eq!(
///     swedish.format(UiMessage::BackTo { place: "Färger" }),
///     "Tillbaka till Färger"
/// );
/// // A template must keep its role's placeholders.
/// assert!(UiStrings::english().with_text(StringRole::BackTo, "Tillbaka").is_err());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct UiStrings {
    texts: Rc<[Cow<'static, str>; STRING_ROLES.len()]>,
}

impl PartialEq for UiStrings {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.texts, &other.texts) || self.texts == other.texts
    }
}
impl Eq for UiStrings {}

impl Default for UiStrings {
    fn default() -> Self {
        Self::english()
    }
}

impl UiStrings {
    /// The longest text a role accepts, in UTF-8 bytes, not characters: a
    /// non-ASCII translation reaches it with fewer characters.
    pub const MAX_TEXT_BYTES: usize = 1024;

    /// The built-in English table.
    pub fn english() -> Self {
        Self {
            texts: Rc::new(ENGLISH.map(Cow::Borrowed)),
        }
    }

    /// Returns a table with `role`'s text replaced.
    ///
    /// A role with placeholders takes a template that uses exactly those
    /// placeholders, each at least once and in any order, written in braces;
    /// `{{` and `}}` stand for literal braces.
    ///
    /// # Errors
    /// [`UiStringError::Blank`] for empty or whitespace text,
    /// [`UiStringError::TooLong`] beyond [`Self::MAX_TEXT_BYTES`] bytes,
    /// [`UiStringError::ControlCharacter`] for line breaks and other control
    /// characters, and [`UiStringError::Placeholders`] for a template whose
    /// placeholders differ from [`StringRole::placeholders`]. This consumes the
    /// table on success and on error. Clone it before calling when the original
    /// must remain available after a rejected replacement; clones share storage
    /// until a successful replacement creates a new table.
    pub fn with_text(
        self,
        role: StringRole,
        text: impl Into<String>,
    ) -> Result<Self, UiStringError> {
        let text = text.into();
        if text.trim().is_empty() {
            return Err(UiStringError::Blank(role));
        }
        if text.len() > Self::MAX_TEXT_BYTES {
            return Err(UiStringError::TooLong(role));
        }
        if text.chars().any(char::is_control) {
            return Err(UiStringError::ControlCharacter(role));
        }
        if !template_matches(text.as_bytes(), role.placeholders()) {
            return Err(UiStringError::Placeholders(role));
        }
        let mut texts = (*self.texts).clone();
        texts[role as usize] = Cow::Owned(text);
        Ok(Self {
            texts: Rc::new(texts),
        })
    }

    /// The text for `role`. For a role with placeholders this is the template
    /// itself; use [`Self::format`] to fill it in.
    #[must_use]
    pub fn text(&self, role: StringRole) -> &str {
        &self.texts[role as usize]
    }

    /// Fills in the template of `message`'s role with its arguments.
    #[must_use]
    pub fn format(&self, message: UiMessage<'_>) -> String {
        let mut out = String::new();
        let mut rest = self.text(message.role());
        while let Some(position) = rest.find(['{', '}']) {
            out.push_str(&rest[..position]);
            let tail = &rest[position..];
            if let Some(after) = tail.strip_prefix("{{") {
                out.push('{');
                rest = after;
            } else if let Some(after) = tail.strip_prefix("}}") {
                out.push('}');
                rest = after;
            } else if let Some(close) = tail.find('}') {
                message.write_argument(&tail[1..close], &mut out);
                rest = &tail[close + 1..];
            } else {
                // Validated templates are balanced; keep any remainder as text.
                out.push_str(tail);
                rest = "";
            }
        }
        out.push_str(rest);
        out
    }
}

messages! {
    /// A library message with its typed arguments, filled into the template of
    /// its [`StringRole`] by [`UiStrings::format`].
    #[derive(Clone, Copy, Debug)]
    #[non_exhaustive]
    pub enum UiMessage<'a> {
        /// [`StringRole::RemoveItem`].
        RemoveItem {
            /// The chip's text.
            item: &'a str,
        },
        /// [`StringRole::BackTo`].
        BackTo {
            /// The previous entry's label.
            place: &'a str,
        },
        /// [`StringRole::ForwardTo`].
        ForwardTo {
            /// The next entry's label.
            place: &'a str,
        },
        /// [`StringRole::AtLeastCharacters`].
        AtLeastCharacters {
            /// The minimum length in grapheme clusters.
            count: usize,
        },
        /// [`StringRole::AtMostCharacters`].
        AtMostCharacters {
            /// The maximum length in grapheme clusters.
            count: usize,
        },
        /// [`StringRole::NotHexColor`].
        NotHexColor {
            /// Why the text is not a hexadecimal color.
            reason: &'a str,
        },
        /// [`StringRole::ColorAreaValue`].
        ColorAreaValue {
            /// Saturation in whole percent.
            saturation: u8,
            /// Value (brightness) in whole percent.
            value: u8,
        },
        /// [`StringRole::CommandRan`].
        CommandRan {
            /// The command's name.
            command: &'a str,
        },
        /// [`StringRole::CommandNotAvailable`].
        CommandNotAvailable {
            /// The command's name.
            command: &'a str,
        },
        /// [`StringRole::CommandBlocked`].
        CommandBlocked {
            /// The command's name.
            command: &'a str,
        },
        /// [`StringRole::CommandNoRepeat`].
        CommandNoRepeat {
            /// The command's name.
            command: &'a str,
        },
        /// [`StringRole::CommandFailed`].
        CommandFailed {
            /// The command's name.
            command: &'a str,
            /// Why it failed.
            reason: &'a str,
        },
        /// [`StringRole::EntryFailed`].
        EntryFailed {
            /// The entry's display name.
            name: &'a str,
            /// Why it could not be read.
            reason: &'a str,
        },
        /// [`StringRole::ToolWindowOptions`].
        ToolWindowOptions {
            /// The tool window's title.
            title: &'a str,
        },
        /// [`StringRole::ToolWindowHide`].
        ToolWindowHide {
            /// The tool window's title.
            title: &'a str,
        },
        /// [`StringRole::ToolWindowMaximize`].
        ToolWindowMaximize {
            /// The tool window's title.
            title: &'a str,
        },
        /// [`StringRole::ToolWindowRestore`].
        ToolWindowRestore {
            /// The tool window's title.
            title: &'a str,
        },
        /// [`StringRole::NumberOutOfRange`].
        NumberOutOfRange {
            /// The smallest allowed number, as the editor formats it.
            min: &'a str,
            /// The largest allowed number, as the editor formats it.
            max: &'a str,
        },
        /// [`StringRole::NumberOffStep`].
        NumberOffStep {
            /// The step between allowed numbers, as the editor formats it.
            step: &'a str,
        },
        /// [`StringRole::FileDialogChoose`].
        FileDialogChoose {
            /// The folder's display name.
            name: &'a str,
        },
        /// [`StringRole::FileDialogReplaceQuestion`].
        FileDialogReplaceQuestion {
            /// The file's display name.
            name: &'a str,
        },
        /// [`StringRole::FileDialogCreateFailed`].
        FileDialogCreateFailed {
            /// The host's message.
            reason: &'a str,
        },
        /// [`StringRole::DragItemCount`].
        DragItemCount {
            /// The number of dragged items.
            count: usize,
        },
    }
}

#[cfg(test)]
mod tests;
