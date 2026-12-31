//! Semantic icons with an overridable exact-font glyph mapping.
use super::fonts::IconGlyph;

crate::tables::roles! {
    /// A library icon role. Defaults use bundled Material Icons Outlined.
    /// Override roles through [`crate::IconManager`]; controls and custom components
    /// resolve the same mapping. Roles express appearance, not application actions.
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    #[non_exhaustive]
    pub enum Icon {
        /// Close or dismiss.
        Close = '\u{e5cd}',
        /// Settings.
        Settings = '\u{e8b8}',
        /// Expand downward.
        ChevronDown = '\u{e5cf}',
        /// Collapse upward.
        ChevronUp = '\u{e5ce}',
        /// Navigate left.
        ChevronLeft = '\u{e5cb}',
        /// Navigate right or open a submenu.
        ChevronRight = '\u{e5cc}',
        /// Check mark.
        Check = '\u{e5ca}',
        /// Save.
        Save = '\u{e161}',
        /// Add.
        Add = '\u{e145}',
        /// Remove.
        Remove = '\u{e15b}',
        /// More actions horizontally.
        MoreHorizontal = '\u{eae1}',
        /// More actions vertically.
        MoreVertical = '\u{e5d4}',
        /// Download.
        Download = '\u{f090}',
        /// Link.
        Link = '\u{e157}',
        /// Information.
        Info = '\u{e88e}',
        /// Warning.
        Warning = '\u{e002}',
        /// Error.
        Error = '\u{e000}',
        /// Power.
        Power = '\u{e8ac}',
        /// Search.
        Search = '\u{e8b6}',
        /// Match letter case in search (Material text fields).
        MatchCase = '\u{e262}',
        /// Match whole words in search (Material ABC).
        WholeWord = '\u{eb94}',
        /// Refresh.
        Refresh = '\u{e5d5}',
        /// Delete.
        Delete = '\u{e872}',
        /// Checked checkbox.
        CheckboxChecked = '\u{e834}',
        /// Unchecked checkbox.
        CheckboxUnchecked = '\u{e835}',
        /// Selected radio option.
        RadioChecked = '\u{e837}',
        /// Unselected radio option.
        RadioUnchecked = '\u{e836}',
        /// Jump to the first item.
        First = '\u{e5dc}',
        /// Step to the preceding item.
        Previous = '\u{e045}',
        /// Step to the following item.
        Next = '\u{e044}',
        /// Jump to the last item.
        Last = '\u{e5dd}',
        /// Start or resume.
        PlayArrow = '\u{e037}',
        /// Pause, keeping the position to resume from.
        Pause = '\u{e034}',
        /// Stop.
        Stop = '\u{e047}',
        /// A filled circle, for example an armed or recording state.
        Record = '\u{e061}',
        /// Repeat or loop.
        Repeat = '\u{e040}',
        /// Undo.
        Undo = '\u{e166}',
        /// Redo.
        Redo = '\u{e15a}',
        /// Edit.
        Edit = '\u{e3c9}',
        /// Adjust settings or levels.
        Tune = '\u{e429}',
        /// A timer or clock.
        Timer = '\u{e425}',
        /// A microphone.
        Microphone = '\u{e029}',
        /// Audible volume.
        VolumeOn = '\u{e050}',
        /// Muted volume.
        VolumeOff = '\u{e04f}',
        /// Open the same content in a separate window.
        OpenInNew = '\u{e89e}',
        /// Let a part of the window fill it: arrows pointing out.
        Maximize = '\u{f1ce}',
        /// Return a maximized part to its place: arrows pointing in.
        Restore = '\u{f1cf}',
        /// A folder or directory.
        Folder = '\u{e2c7}',
        /// A file or document.
        File = '\u{e24d}',
        /// Shown content, such as a revealed password.
        Visibility = '\u{e8f4}',
        /// Hidden content, such as a concealed password.
        VisibilityOff = '\u{e8f5}',
        /// Go back to the previous place, as a browser's back arrow.
        Back = '\u{e5c4}',
        /// Go forward to the next place, as a browser's forward arrow.
        Forward = '\u{e5c8}',
        /// A list of places visited before.
        History = '\u{e889}',
        /// Copy to the clipboard: two overlapping sheets.
        Copy = '\u{f08a}',
        /// Cut to the clipboard: scissors.
        Cut = '\u{f08b}',
        /// Paste from the clipboard: a clipboard.
        Paste = '\u{f098}',
        /// A duplicate of an item: a sheet with a plus on another sheet.
        Duplicate = '\u{e3bb}',
    }
    const ICONS;
    const ICON_CHARACTERS: [char];
}
// Font roles and icons share one `u64` dependency mask; past 64 bits a shift
// would panic in debug builds and alias another role in release builds.
const _: () = assert!(
    // The top bit is `UNFINISHED_SEARCH`.
    super::fonts::FONT_ROLES.len() + ICONS.len() < u64::BITS as usize,
    "font roles and icons no longer fit one u64 dependency mask"
);
impl Icon {
    /// Every icon role, in declaration order, for example to show them all.
    pub const ALL: &'static [Self] = &ICONS;

    /// This icon's bit in a font dependency mask, above the font roles' bits.
    pub(crate) fn mask(self) -> u64 {
        1 << (super::fonts::FONT_ROLES.len() + self as usize)
    }
    pub(crate) fn character(self) -> char {
        ICON_CHARACTERS[self as usize]
    }
}

/// An icon role resolved at presentation time, or a validated custom glyph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconSource {
    /// Follows this runtime's overrides for a library role.
    Standard(Icon),
    /// Uses this exact registered font and character.
    Custom(IconGlyph),
}
impl From<Icon> for IconSource {
    fn from(value: Icon) -> Self {
        Self::Standard(value)
    }
}
impl From<IconGlyph> for IconSource {
    fn from(value: IconGlyph) -> Self {
        Self::Custom(value)
    }
}

#[cfg(test)]
mod tests;
