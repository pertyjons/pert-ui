//! Font sources and stable local identities; registration remains in the text service.
use std::{fmt, rc::Rc, sync::Arc};

// Material Icons is embedded here; Noto Sans and Noto Sans Mono come from `pert-ui-noto`.
pub(crate) static MATERIAL_ICONS: &[u8] =
    include_bytes!("../../assets/MaterialIconsOutlined-Regular.otf");

/// Validates that `data` is a single-face outline font within [`FontData::MAX_BYTES`].
pub(crate) fn validate_single_face(data: &FontData) -> Result<(), FontError> {
    let bytes = data.0.as_ref().as_ref();
    if bytes.len() > FontData::MAX_BYTES {
        return Err(FontError::TooLarge);
    }
    // A collection needs an explicit face-selection API; never silently select one.
    if bytes.starts_with(b"ttcf") {
        return Err(FontError::InvalidData);
    }
    use swash::TableProvider;
    let face = swash::FontRef::from_index(bytes, 0).ok_or(FontError::InvalidData)?;
    if ![b"glyf", b"CFF ", b"CFF2"]
        .iter()
        .any(|tag| face.table_by_tag(u32::from_be_bytes(**tag)).is_some())
    {
        return Err(FontError::InvalidData);
    }
    Ok(())
}

/// Validates that `fontique` accepts `data` as one family with one face.
fn validate_fontique_face(data: &FontData) -> Result<(), FontError> {
    let mut collection = parley::fontique::Collection::new(parley::fontique::CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    let registered = collection.register_fonts(
        parley::fontique::Blob::new(data.0.clone()),
        Some(parley::fontique::FontInfoOverride {
            family_name: Some("pert-ui-validate"),
            ..Default::default()
        }),
    );
    if registered.len() != 1 || registered[0].1.len() != 1 {
        return Err(FontError::InvalidData);
    }
    Ok(())
}

/// Font source selected once for the lifetime of a [`Runtime`](crate::Runtime) or `App`.
///
/// The choice is fixed when the runtime starts: pass it to
/// [`Runtime::with_fonts`](crate::Runtime::with_fonts) or `App::fonts`.
/// [`FontSource::default`] currently supplies the bundled Noto Sans and Noto Sans
/// Mono variable fonts from `pert-ui-noto`.
///
/// Use [`Self::fixed`] to supply explicit body and monospace fonts with system
/// discovery disabled, or [`Self::none`] when the application registers its own
/// fonts during initialization or renders only icons and explicit-font spans.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{FontData, FontRole, FontSource, Runtime};
/// let source = FontSource::fixed(
///     FontData::bundled(FontRole::Body),
///     FontData::bundled(FontRole::Monospace),
/// )?;
/// let ui = Runtime::with_fonts(source);
/// assert!(ui.fonts().default_font(FontRole::Body).is_ok());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct FontSource(pub(crate) FontSourceKind);

#[derive(Clone, Debug)]
pub(crate) enum FontSourceKind {
    Fixed { body: FontData, monospace: FontData },
    Empty,
}

impl FontSource {
    /// Uses explicit `body` and `monospace` fonts for default text roles and
    /// text fallback, with system font discovery disabled.
    ///
    /// Both fonts are validated up front as single-face outline OpenType or
    /// TrueType fonts within [`FontData::MAX_BYTES`] each and within
    /// [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES)
    /// alongside the built-in icon font. [`FontRole::Heading`] inherits `body`
    /// unless overridden through [`FontManager::set_default`](crate::FontManager::set_default).
    ///
    /// # Errors
    /// Returns [`FontError::InvalidData`] if either argument is not a readable
    /// single-face outline font, or [`FontError::TooLarge`] if either exceeds
    /// [`FontData::MAX_BYTES`] or their combined size with the built-in icon
    /// font exceeds [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES).
    pub fn fixed(body: FontData, monospace: FontData) -> Result<Self, FontError> {
        validate_single_face(&body)?;
        validate_single_face(&monospace)?;
        let total = MATERIAL_ICONS
            .len()
            .checked_add(body.0.as_ref().as_ref().len())
            .and_then(|n| n.checked_add(monospace.0.as_ref().as_ref().len()));
        if total.is_none_or(|n| n > crate::FontManager::MAX_TOTAL_BYTES) {
            return Err(FontError::TooLarge);
        }
        validate_fontique_face(&body)?;
        validate_fontique_face(&monospace)?;
        Ok(Self(FontSourceKind::Fixed { body, monospace }))
    }

    /// Starts with no default text fonts (only the built-in icon font) and
    /// system font discovery disabled.
    ///
    /// Icon-only [`RichText`](crate::RichText), [`Painter::icon`](crate::Painter::icon)
    /// and spans with an explicit [`FontId`] work without default text roles.
    /// Preparing text that depends on an unset role returns
    /// [`TextError::NoFont`](crate::TextError::NoFont) until the application
    /// registers a font and assigns defaults through
    /// [`FontManager::set_default`](crate::FontManager::set_default).
    /// `App::run` and `App::headless` require both [`FontRole::Body`] and
    /// [`FontRole::Monospace`] to be available after the initializer returns.
    pub fn none() -> Self {
        Self(FontSourceKind::Empty)
    }
}

impl Default for FontSource {
    /// The bundled Noto Sans and Noto Sans Mono variable fonts from `pert-ui-noto`.
    fn default() -> Self {
        Self(FontSourceKind::Fixed {
            body: FontData::from_static(pert_ui_noto::SANS),
            monospace: FontData::from_static(pert_ui_noto::SANS_MONO),
        })
    }
}

/// Immutable font bytes. Static sources are borrowed; owned sources share their allocation.
/// Registration accepts single-face OpenType/TrueType fonts, including variable fonts
/// at their default axes. Collections, web fonts and color-only glyphs are unsupported.
/// The application owns file I/O and permission to redistribute its custom fonts.
#[derive(Clone)]
#[must_use]
pub struct FontData(pub(super) Arc<dyn AsRef<[u8]> + Send + Sync>);
impl FontData {
    /// The largest font, in bytes, that
    /// [`FontManager::register`](crate::FontManager::register) admits: 16 MiB.
    /// Larger data is rejected with [`FontError::TooLarge`] before it is parsed.
    pub const MAX_BYTES: usize = 16 * 1024 * 1024;
    /// Borrows embedded bytes without copying them. Validation happens on
    /// registration or in [`FontSource::fixed`].
    pub fn from_static(bytes: &'static [u8]) -> Self {
        Self(Arc::new(bytes))
    }
    /// Returns the library's original body/heading or monospace font bytes.
    /// Useful for deriving an explicit registration independent of mutable defaults.
    /// These unmodified fonts retain their bundled SIL OFL notices.
    pub fn bundled(role: FontRole) -> Self {
        Self::from_static(match role {
            FontRole::Body | FontRole::Heading => pert_ui_noto::SANS,
            FontRole::Monospace => pert_ui_noto::SANS_MONO,
        })
    }
    /// Takes ownership of font bytes. Validation happens on registration or in
    /// [`FontSource::fixed`].
    pub fn from_owned(bytes: Vec<u8>) -> Self {
        Self(Arc::new(bytes))
    }
}
impl From<Vec<u8>> for FontData {
    /// Takes ownership of font bytes, as [`FontData::from_owned`] does.
    fn from(bytes: Vec<u8>) -> Self {
        Self::from_owned(bytes)
    }
}
impl From<&'static [u8]> for FontData {
    /// Borrows embedded bytes without copying them, as
    /// [`FontData::from_static`] does.
    fn from(bytes: &'static [u8]) -> Self {
        Self::from_static(bytes)
    }
}
impl fmt::Debug for FontData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontData")
            .field("bytes", &self.0.as_ref().as_ref().len())
            .finish()
    }
}
/// Stable identity of one immutable registration in one runtime.
/// Clone to reuse it. IDs are UI-thread-only, never reused, and cannot be persisted
/// or used in another runtime. Holding an ID does not retain the runtime or font bytes.
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::FontId;
/// fn needs_send<T: Send>() {}
/// needs_send::<FontId>();
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct FontId {
    pub(super) owner: Rc<()>,
    pub(super) index: usize,
}
impl PartialEq for FontId {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.owner, &other.owner) && self.index == other.index
    }
}
impl Eq for FontId {}
impl std::hash::Hash for FontId {
    /// Hashes the registry's identity and the index, the parts equality
    /// compares.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.owner).hash(state);
        self.index.hash(state);
    }
}

/// Default font selection, separate from the size chosen by [`crate::TextStyle`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FontRole {
    /// Body and caption text; initially bundled Noto Sans.
    Body,
    /// Heading text; inherits Body unless explicitly overridden.
    Heading,
    /// Monospace text and captions; initially bundled Noto Sans Mono.
    Monospace,
}
crate::tables::variant_list! {
    pub(crate) const FONT_ROLES: FontRole = [Body, Heading, Monospace];
}
impl FontRole {
    /// This role's bit in a font dependency mask. Font roles take the low bits
    /// and [`crate::Icon`] roles the bits above them in the same `u64`.
    pub(crate) fn mask(self) -> u64 {
        1 << self as usize
    }
}

/// Registration or icon validation failure. Invalid changes preserve prior defaults.
///
/// [`Self::UnknownIcon`] carries the name it rejects, so the error is `Clone`
/// but not `Copy`.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum FontError {
    /// Bytes are not a readable single-face outline font.
    #[error("invalid or unsupported font data")]
    InvalidData,
    /// Registration exceeds [`FontData::MAX_BYTES`] per font,
    /// [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES) in total or
    /// [`FontManager::MAX_CUSTOM_FONTS`](crate::FontManager::MAX_CUSTOM_FONTS) custom
    /// fonts.
    #[error("font registration exceeds its resource limit")]
    TooLarge,
    /// The font or glyph belongs to another runtime.
    #[error("font belongs to another runtime")]
    ForeignFont,
    /// The scalar held here has no glyph, is whitespace or is a control
    /// character.
    #[error("icon character {0:?} is missing from its font")]
    MissingGlyph(char),
    /// No bundled Material Icons Outlined entry has the name held here.
    #[error("no Material icon is named `{0}`")]
    UnknownIcon(String),
    /// A replacement set lists the same semantic icon more than once.
    #[error("duplicate icon override")]
    DuplicateIcon,
}

/// A validated character in one exact font, with no fallback to another font.
/// Created by [`crate::FontManager::icon_glyph`]. Font data stays owned by its runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct IconGlyph {
    pub(super) font: FontId,
    pub(super) character: char,
}
