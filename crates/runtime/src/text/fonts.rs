//! Font sources and stable local identities; registration remains in the text service.
use super::discovery::{DiscoveryFactory, FontDiscovery, FontDiscoveryError};
use super::faces::{HeldBuffers, check_family_faces};
use std::{fmt, rc::Rc, sync::Arc};

// Built-in standard icon roles subset; optional Noto text fonts live in the
// separate `pert-ui-noto` crate.
pub(crate) static MATERIAL_ICONS: &[u8] =
    include_bytes!("../../assets/MaterialIconsOutlined-Builtin.otf");

/// Font source selected once for the lifetime of a [`Runtime`](crate::Runtime) or `App`.
///
/// The choice is fixed when the runtime starts: pass it to
/// [`Runtime::with_fonts`](crate::Runtime::with_fonts) or `App::fonts`.
/// Native `App::new` defaults to operating-system discovery (`pert_ui::system_fonts()`);
/// [`Runtime::with_fonts`](crate::Runtime::with_fonts) takes the source explicitly
/// so `pert-ui-runtime` stays free of operating-system font dependencies.
///
/// Use [`Self::fixed`] or [`Self::fixed_families`] to supply explicit body and
/// monospace fonts with system discovery disabled (for example from the optional
/// `pert-ui-noto` crate), [`Self::with_discovery`] for a lazy discovery backend,
/// or [`Self::none`] when the application registers its own fonts during
/// initialization or renders only icons and explicit-font spans.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{FontData, FontRole, FontSource, Runtime};
/// let source = FontSource::fixed(
///     FontData::from_static(pert_ui_noto::SANS),
///     FontData::from_static(pert_ui_noto::SANS_MONO),
/// )?;
/// let ui = Runtime::with_fonts(source);
/// assert!(ui.fonts().default_font(FontRole::Body).is_ok());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct FontSource(pub(crate) FontSourceKind);

#[derive(Clone)]
pub(crate) enum FontSourceKind {
    Fixed {
        body: Vec<FontData>,
        monospace: Vec<FontData>,
    },
    Empty,
    Discovery(DiscoveryFactory),
}

impl fmt::Debug for FontSourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed { body, monospace } => f
                .debug_struct("Fixed")
                .field("body", body)
                .field("monospace", monospace)
                .finish(),
            Self::Empty => f.write_str("Empty"),
            Self::Discovery(_) => f.write_str("Discovery(..)"),
        }
    }
}

impl FontSource {
    /// Maximum size of a single discovered font face (or extracted collection
    /// face) admitted through [`Self::with_discovery`]: 64 MiB.
    ///
    /// Separate from [`FontData::MAX_BYTES`] (16 MiB, which applies to custom
    /// registrations and [`Self::fixed`]) so large CJK outline faces can be
    /// admitted while bounding memory use.
    pub const MAX_DISCOVERED_FACE_BYTES: usize = 64 * 1024 * 1024;
    /// Maximum total unique pinned bytes admitted through [`Self::with_discovery`]
    /// in one runtime: 256 MiB. Separate from
    /// [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES).
    pub const MAX_DISCOVERED_TOTAL_BYTES: usize = 256 * 1024 * 1024;
    /// Maximum discovered fallback families admitted through
    /// [`Self::with_discovery`] in one runtime: 128. Source role families
    /// (`Body` and `Monospace`) do not count against this fallback cap.
    pub const MAX_DISCOVERED_FAMILIES: usize = 128;
    /// Maximum total discovered faces admitted through [`Self::with_discovery`]
    /// in one runtime: 512.
    pub const MAX_DISCOVERED_FACES: usize = 512;

    /// Uses explicit single-face `body` and `monospace` fonts for default text
    /// roles and text fallback, with system font discovery disabled.
    ///
    /// Both fonts are validated up front as single-face outline OpenType or
    /// TrueType fonts within [`FontData::MAX_BYTES`] each and within
    /// [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES)
    /// alongside the built-in icon font (counting shared [`FontData`] backing
    /// buffers once). [`FontRole::Heading`] inherits `body` unless overridden
    /// through [`FontManager::set_default`](crate::FontManager::set_default).
    ///
    /// # Errors
    /// Returns [`FontError::InvalidData`] if either argument is not a readable
    /// single-face outline font, or [`FontError::TooLarge`] if either exceeds
    /// [`FontData::MAX_BYTES`] or their combined unique size with the built-in
    /// icon font exceeds
    /// [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES).
    pub fn fixed(body: FontData, monospace: FontData) -> Result<Self, FontError> {
        Self::fixed_families([body], [monospace])
    }

    /// Uses explicit multi-face `body` and `monospace` families for default
    /// text roles and text fallback, with system font discovery disabled.
    ///
    /// Each family must contain at least one single-face outline OpenType or
    /// TrueType font with distinct `(weight, width, style)` attributes within
    /// that family. Shared [`FontData`] backing buffers are counted once toward
    /// [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES)
    /// alongside the built-in icon font. [`FontRole::Heading`] inherits `body`
    /// unless overridden through
    /// [`FontManager::set_default`](crate::FontManager::set_default).
    ///
    /// # Errors
    /// Returns [`FontError::EmptyFamily`] if either family has no faces,
    /// [`FontError::TooLarge`] if either family has more than
    /// [`FontManager::MAX_CUSTOM_FACES`](crate::FontManager::MAX_CUSTOM_FACES)
    /// faces, any face exceeds [`FontData::MAX_BYTES`], or the combined unique
    /// retained size with the built-in icon font exceeds
    /// [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES),
    /// [`FontError::InvalidData`] if any face is not a readable single-face
    /// outline font, or [`FontError::DuplicateFace`] if two faces in the same
    /// family share equal `(weight, width, style)` attributes.
    pub fn fixed_families(
        body: impl IntoIterator<Item = FontData>,
        monospace: impl IntoIterator<Item = FontData>,
    ) -> Result<Self, FontError> {
        let max_faces = crate::FontManager::MAX_CUSTOM_FACES;
        let body: Vec<FontData> = body.into_iter().take(max_faces + 1).collect();
        let monospace: Vec<FontData> = monospace.into_iter().take(max_faces + 1).collect();
        if body.is_empty() || monospace.is_empty() {
            return Err(FontError::EmptyFamily);
        }
        if body.len() > max_faces || monospace.len() > max_faces {
            return Err(FontError::TooLarge);
        }
        // The icon font is always held.
        let icons = FontData::from_static(MATERIAL_ICONS);
        HeldBuffers::default()
            .adding(
                [&icons].into_iter().chain(&body).chain(&monospace),
                FontData::MAX_BYTES,
                crate::FontManager::MAX_TOTAL_BYTES,
            )
            .ok_or(FontError::TooLarge)?;
        check_family_faces(&body)?;
        check_family_faces(&monospace)?;
        Ok(Self(FontSourceKind::Fixed { body, monospace }))
    }

    /// Starts with no default text fonts (only the built-in icon font) and
    /// system font discovery disabled.
    ///
    /// Icon-only [`RichText`](crate::RichText), [`Painter::icon`](crate::Painter::icon)
    /// and spans with an explicit [`FontId`] or [`FontFamilyId`] work without
    /// default text roles. Preparing text that depends on an unset role returns
    /// [`TextError::NoFont`](crate::TextError::NoFont) until the application
    /// registers a font or family and assigns defaults through
    /// [`FontManager::set_default`](crate::FontManager::set_default).
    /// `App::run` and `App::headless` require both [`FontRole::Body`] and
    /// [`FontRole::Monospace`] to be available after the initializer returns.
    pub fn none() -> Self {
        Self(FontSourceKind::Empty)
    }

    /// Creates a font source backed by a lazy per-runtime [`FontDiscovery`]
    /// session factory.
    ///
    /// Calling this constructor or [`Runtime::with_fonts`](crate::Runtime::with_fonts)
    /// does not invoke `factory`. Each runtime created from this `FontSource`
    /// (including clones) invokes `factory` lazily on its own thread the first
    /// time an unoverridden default text role or non-icon text fallback is
    /// needed, so cloned sources never share mutable discovery state.
    ///
    /// Operating-system adapters such as `pert-ui-system-fonts` (re-exported by
    /// the facade as `pert_ui::system_fonts`) build their source through this
    /// constructor.
    pub fn with_discovery<F>(factory: F) -> Self
    where
        F: Fn() -> Result<Box<dyn FontDiscovery>, FontDiscoveryError> + Send + Sync + 'static,
    {
        Self(FontSourceKind::Discovery(Arc::new(factory)))
    }
}

#[cfg(test)]
pub(crate) fn test_noto_fonts() -> FontSource {
    FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("bundled Noto fonts are valid")
}

#[cfg(test)]
pub(crate) fn test_runtime() -> crate::Runtime {
    crate::Runtime::with_fonts(test_noto_fonts())
}

/// Immutable font bytes. Static sources are borrowed; owned sources share their allocation.
/// Public custom registration accepts single-face OpenType/TrueType fonts up to
/// [`FontData::MAX_BYTES`] (including variable fonts whose `wght` axis responds
/// to [`FontWeight`](crate::FontWeight); other variation axes remain at their
/// defaults). Discovered faces returned through
/// [`FontDiscovery`](crate::FontDiscovery) may be up to
/// [`FontSource::MAX_DISCOVERED_FACE_BYTES`]. Collections, web fonts and
/// bitmap/color-only glyphs are unsupported. The application owns file I/O and
/// permission to redistribute its custom fonts.
#[derive(Clone)]
#[must_use]
pub struct FontData(pub(super) Arc<dyn AsRef<[u8]> + Send + Sync>);
impl FontData {
    /// The largest font face, in bytes, that
    /// [`FontManager::register`](crate::FontManager::register),
    /// [`FontManager::register_family`](crate::FontManager::register_family),
    /// [`FontSource::fixed`] or [`FontSource::fixed_families`] admits: 16 MiB.
    /// Larger data is rejected with [`FontError::TooLarge`] before it is parsed.
    pub const MAX_BYTES: usize = 16 * 1024 * 1024;
    /// Borrows embedded bytes without copying them. Validation happens on
    /// registration or in [`FontSource::fixed`] / [`FontSource::fixed_families`].
    pub fn from_static(bytes: &'static [u8]) -> Self {
        Self(Arc::new(bytes))
    }
    /// Takes ownership of font bytes. Validation happens on registration or in
    /// [`FontSource::fixed`] / [`FontSource::fixed_families`].
    pub fn from_owned(bytes: Vec<u8>) -> Self {
        Self(Arc::new(bytes))
    }
    /// Returns the immutable raw font bytes held by this handle.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_ref().as_ref()
    }
    pub(crate) fn bytes(&self) -> &[u8] {
        self.as_bytes()
    }
    /// Stable identity of the underlying byte buffer while retained by a registry.
    /// Cloned `FontData` values and repeated `FontData::from_static` calls over
    /// the same static slice share a key so their retained bytes are counted once.
    pub(crate) fn blob_key(&self) -> (usize, usize) {
        let bytes = self.bytes();
        (bytes.as_ptr() as usize, bytes.len())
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
            .field("bytes", &self.bytes().len())
            .finish()
    }
}
/// Stable identity of one exact immutable font face in one runtime.
///
/// Created by [`FontManager::register`](crate::FontManager::register). Use it
/// with [`FontManager::icon_glyph`](crate::FontManager::icon_glyph) for exact
/// character validation without fallback, or with
/// [`TextSpan::font`](crate::TextSpan::font) when a span must stay on one exact
/// face (only its own variation axes apply; it never jumps to a sibling face).
/// Convert it into a single-face [`FontFamilyId`] with `From` (or pass it
/// directly to [`FontManager::set_default`](crate::FontManager::set_default)).
///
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
    pub(super) family: usize,
}
impl PartialEq for FontId {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.owner, &other.owner) && self.index == other.index
    }
}
impl Eq for FontId {}
impl std::hash::Hash for FontId {
    /// Hashes the registry's identity and the face index, the parts equality
    /// compares.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.owner).hash(state);
        self.index.hash(state);
    }
}

/// Stable identity of one immutable font family (one or more faces) in one runtime.
///
/// Created by [`FontManager::register_family`](crate::FontManager::register_family),
/// returned by [`FontManager::default_font`](crate::FontManager::default_font) and
/// [`MeasureContext::font`](crate::MeasureContext::font), or converted from a
/// single-face [`FontId`] via `From`. Use it with
/// [`FontManager::set_default`](crate::FontManager::set_default) and
/// [`TextSpan::font_family`](crate::TextSpan::font_family) so shaping can select
/// across all faces belonging to the family.
///
/// Family membership is fixed at registration and never modified afterwards.
/// Clone to reuse it. IDs are UI-thread-only, never reused, and cannot be persisted
/// or used in another runtime. Holding an ID does not retain the runtime or font bytes.
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::FontFamilyId;
/// fn needs_send<T: Send>() {}
/// needs_send::<FontFamilyId>();
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct FontFamilyId {
    pub(super) owner: Rc<()>,
    pub(super) index: usize,
}
impl PartialEq for FontFamilyId {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.owner, &other.owner) && self.index == other.index
    }
}
impl Eq for FontFamilyId {}
impl std::hash::Hash for FontFamilyId {
    /// Hashes the registry's identity and the family index, the parts equality
    /// compares.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.owner).hash(state);
        self.index.hash(state);
    }
}
impl From<FontId> for FontFamilyId {
    /// Wraps a single-face [`FontId`] as its corresponding single-face family.
    fn from(font: FontId) -> Self {
        Self {
            owner: font.owner,
            index: font.family,
        }
    }
}

crate::tables::roles! {
    /// Default font family selection, separate from the size chosen by [`crate::TextStyle`].
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum FontRole {
        /// Body and caption text; supplied by the runtime's [`FontSource`]
        /// (operating-system discovery by default under `App::new`, or fixed fonts).
        Body,
        /// Heading text; inherits Body unless explicitly overridden.
        Heading,
        /// Monospace text and captions; supplied by the runtime's [`FontSource`]
        /// (operating-system discovery by default under `App::new`, or fixed fonts).
        Monospace,
    }
    pub(crate) const FONT_ROLES;
}
impl FontRole {
    /// This role's bit in a font dependency mask. Font roles take the low bits
    /// and [`crate::Icon`] roles the bits above them in the same `u64`.
    pub(crate) fn mask(self) -> u64 {
        1 << self as usize
    }
}

/// Registration or icon validation failure. Invalid changes preserve prior defaults
/// and leave the font registry untouched.
///
/// [`Self::UnknownIcon`] carries the name it rejects, so the error is `Clone`
/// but not `Copy`.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum FontError {
    /// Bytes are not a readable single-face outline font.
    #[error("invalid or unsupported font data")]
    InvalidData,
    /// A font family registration contains no faces.
    #[error("font family needs at least one face")]
    EmptyFamily,
    /// Two faces in the same family share equal `(weight, width, style)`
    /// attributes. The positions are zero-based indices into the supplied faces
    /// in their given order.
    #[error("family faces {first} and {second} have identical style attributes")]
    DuplicateFace {
        /// The earlier face's position in the family.
        first: usize,
        /// The later face's position, which repeats the earlier face's
        /// `(weight, width, style)` attributes.
        second: usize,
    },
    /// Registration exceeds [`FontData::MAX_BYTES`] per face,
    /// [`FontManager::MAX_TOTAL_BYTES`](crate::FontManager::MAX_TOTAL_BYTES) in total
    /// unique retained bytes,
    /// [`FontManager::MAX_CUSTOM_FAMILIES`](crate::FontManager::MAX_CUSTOM_FAMILIES)
    /// custom families,
    /// [`FontManager::MAX_CUSTOM_FACES`](crate::FontManager::MAX_CUSTOM_FACES) custom
    /// faces, a single family passed to [`FontSource::fixed_families`] with more
    /// than [`FontManager::MAX_CUSTOM_FACES`](crate::FontManager::MAX_CUSTOM_FACES)
    /// faces (an independent per-family input cap; initial source faces do not count
    /// against the runtime's custom-registration family and face budgets), or a
    /// [`DiscoveredFamily`](crate::DiscoveredFamily) with more than
    /// [`FontSource::MAX_DISCOVERED_FACES`] faces.
    #[error("font registration exceeds its resource limit")]
    TooLarge,
    /// The font, family or glyph belongs to another runtime.
    #[error("font belongs to another runtime")]
    ForeignFont,
    /// The scalar held here has no glyph, is whitespace or is a control
    /// character.
    #[error("icon character {0:?} is missing from its font")]
    MissingGlyph(char),
    /// No entry in the icon catalog has the name held here.
    #[error("no icon is named `{0}`")]
    UnknownIcon(String),
    /// A replacement set lists the same semantic icon more than once.
    #[error("duplicate icon override")]
    DuplicateIcon,
    /// Initializing or querying a [`FontDiscovery`](crate::FontDiscovery)
    /// session failed.
    #[error(transparent)]
    Discovery(#[from] FontDiscoveryError),
}

/// A validated character in one exact font, with no fallback to another font.
/// Created by [`crate::FontManager::icon_glyph`]. Font data stays owned by its runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct IconGlyph {
    pub(super) font: FontId,
    pub(super) character: char,
}
