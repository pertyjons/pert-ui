//! OS-free per-runtime font discovery contract.
//!
//! Operating-system font adapters (such as `pert-ui-system-fonts`) and
//! deterministic test mocks implement [`FontDiscovery`] and supply a session
//! factory to [`FontSource::with_discovery`](crate::FontSource::with_discovery).

use crate::{FontData, FontError, FontRole, FontSource, FontStyle, FontWeight};
use std::{fmt, path::PathBuf, sync::Arc};

/// Failure initializing or querying a [`FontDiscovery`] session.
///
/// Distinct from [`TextError::NoFont`](crate::TextError::NoFont), which reports
/// that no suitable font exists in an otherwise working catalog.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum FontDiscoveryError {
    /// Font discovery is disabled or unavailable in this environment (for
    /// example, a test tripwire or unsupported host setup).
    #[error("font discovery unavailable: {0}")]
    Unavailable(String),
    /// Reading a discovered font file failed.
    #[error("{path}: {message}")]
    Io {
        /// Path of the font file that could not be read.
        path: PathBuf,
        /// Operating-system I/O error kind.
        kind: std::io::ErrorKind,
        /// Operating-system diagnostic message.
        message: String,
    },
    /// A discovery backend query or font-collection extraction failed.
    #[error("font discovery failed: {0}")]
    Backend(String),
}

impl FontDiscoveryError {
    /// Wraps a file I/O failure with its path, preserving [`std::io::ErrorKind`]
    /// and the operating-system message.
    #[must_use]
    pub fn io(path: impl Into<PathBuf>, error: &std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

/// One immutable discovered font family (one or more single-face outline
/// OpenType/TrueType fonts) returned by [`FontDiscovery`].
///
/// `id` identifies this family within its owning [`FontDiscovery`] session so
/// returning the same `id` again reuses the already-admitted runtime family
/// without duplicating faces or advancing the fallback generation.
///
/// Multi-face collections (`.ttc`/`.otc`) must be extracted into standalone
/// single-face outline [`FontData`] blobs before constructing this type; each
/// face may be up to [`FontSource::MAX_DISCOVERED_FACE_BYTES`].
#[derive(Clone, Debug)]
#[must_use]
pub struct DiscoveredFamily {
    id: u64,
    faces: Vec<FontData>,
}

impl DiscoveredFamily {
    /// Creates a non-empty discovered family with session-local identity `id`.
    ///
    /// # Errors
    /// Returns [`FontError::EmptyFamily`] if `faces` is empty, or
    /// [`FontError::TooLarge`] if `faces` contains more than
    /// [`FontSource::MAX_DISCOVERED_FACES`] faces.
    pub fn new(id: u64, faces: impl IntoIterator<Item = FontData>) -> Result<Self, FontError> {
        let max = FontSource::MAX_DISCOVERED_FACES;
        let faces: Vec<FontData> = faces.into_iter().take(max + 1).collect();
        if faces.is_empty() {
            return Err(FontError::EmptyFamily);
        }
        if faces.len() > max {
            return Err(FontError::TooLarge);
        }
        Ok(Self { id, faces })
    }

    /// Session-local family identity used to deduplicate repeated admissions
    /// and to list previously rejected candidates in
    /// [`FontDiscoveryRequest::rejected_families`].
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// The single-face outline fonts belonging to this family.
    #[must_use]
    pub fn faces(&self) -> &[FontData] {
        &self.faces
    }

    pub(crate) fn into_parts(self) -> (u64, Vec<FontData>) {
        (self.id, self.faces)
    }
}

/// Fallback lookup request passed to [`FontDiscovery::fallback`].
#[derive(Clone, Debug)]
pub struct FontDiscoveryRequest<'a> {
    text: &'a str,
    weight: FontWeight,
    style: FontStyle,
    rejected_families: &'a [u64],
    candidate_budget: usize,
}

impl<'a> FontDiscoveryRequest<'a> {
    pub(crate) const fn new(
        text: &'a str,
        weight: FontWeight,
        style: FontStyle,
        rejected_families: &'a [u64],
        candidate_budget: usize,
    ) -> Self {
        Self {
            text,
            weight,
            style,
            rejected_families,
            candidate_budget,
        }
    }

    /// The UTF-8 text of the missing or blank cluster, including any combining
    /// marks, variation selectors or joiners.
    #[must_use]
    pub const fn text(&self) -> &'a str {
        self.text
    }

    /// The characters of [`Self::text`] whose ink a font must provide, in
    /// order: all but white space, control characters and the marks that never
    /// have ink of their own, such as joiners, variation selectors and
    /// bidirectional controls. One glyph can cover several of them, as a
    /// composed letter covers a letter and its accent.
    pub fn required_chars(&self) -> impl Iterator<Item = char> + use<'a> {
        self.text
            .chars()
            .filter(|ch| !super::fallback::is_ignorable_for_ink(*ch))
    }

    /// Effective font weight requested for this cluster.
    pub const fn weight(&self) -> FontWeight {
        self.weight
    }

    /// Effective font style (normal, italic or oblique) requested for this
    /// cluster.
    pub const fn style(&self) -> FontStyle {
        self.style
    }

    /// Session-local [`DiscoveredFamily::id`] values already present or
    /// previously rejected for this cluster; implementations must skip them.
    #[must_use]
    pub const fn rejected_families(&self) -> &'a [u64] {
        self.rejected_families
    }

    /// Remaining candidate-face inspections allowed for this shaping operation.
    /// Implementations should stop examining candidates once this budget is
    /// reached and return [`FallbackDiscovery::budget_exhausted`].
    #[must_use]
    pub const fn candidate_budget(&self) -> usize {
        self.candidate_budget
    }
}

/// Outcome of one [`FontDiscovery::fallback`] query.
///
/// Distinguishes a found family, definitive absence for the session, and an
/// incomplete search cut short by the per-operation candidate budget. The
/// runtime remembers definitive absence ([`Self::not_found`]), and treats a
/// search that is cut short too many times as absence
/// ([`Self::budget_exhausted`]).
#[derive(Clone, Debug)]
#[must_use]
pub struct FallbackDiscovery {
    family: Option<DiscoveredFamily>,
    candidates_checked: usize,
    budget_exhausted: bool,
    unreadable: Vec<FontDiscoveryError>,
}

impl FallbackDiscovery {
    /// A drawable candidate family was found after checking `candidates_checked`
    /// candidate faces.
    pub fn found(family: DiscoveredFamily, candidates_checked: usize) -> Self {
        Self {
            family: Some(family),
            candidates_checked,
            budget_exhausted: false,
            unreadable: Vec::new(),
        }
    }

    /// No suitable drawable candidate exists in this discovery session after
    /// checking `candidates_checked` candidate faces. The runtime may cache
    /// this miss for the remainder of the session.
    pub const fn not_found(candidates_checked: usize) -> Self {
        Self {
            family: None,
            candidates_checked,
            budget_exhausted: false,
            unreadable: Vec::new(),
        }
    }

    /// The search stopped after reaching
    /// [`FontDiscoveryRequest::candidate_budget`] (`candidates_checked` faces
    /// examined) without proving absence. The text shows the glyph it has
    /// meanwhile, a missing-glyph box or a blank one, and the runtime asks again
    /// on a later flush, so the next query must go on where this one stopped. A
    /// character counts as absent when its search has ended this way 256 times.
    /// With more than 4096 missing characters at once, the runtime leaves the
    /// rest until their text is prepared for another reason.
    pub const fn budget_exhausted(candidates_checked: usize) -> Self {
        Self {
            family: None,
            candidates_checked,
            budget_exhausted: true,
            unreadable: Vec::new(),
        }
    }

    /// Adds the failures of candidate fonts this query passed over because
    /// they could not be read. The search goes on without them, and the runtime
    /// lists them in
    /// [`FontManager::unreadable_fallback_fonts`](crate::FontManager::unreadable_fallback_fonts).
    pub fn with_unreadable(
        mut self,
        failures: impl IntoIterator<Item = FontDiscoveryError>,
    ) -> Self {
        self.unreadable.extend(failures);
        self
    }

    /// Failures of the candidate fonts this query passed over.
    #[must_use]
    pub fn unreadable(&self) -> &[FontDiscoveryError] {
        &self.unreadable
    }

    pub(crate) fn take_unreadable(&mut self) -> Vec<FontDiscoveryError> {
        std::mem::take(&mut self.unreadable)
    }

    /// The discovered family, if one was found.
    #[must_use]
    pub fn family(&self) -> Option<&DiscoveredFamily> {
        self.family.as_ref()
    }

    /// Consumes this outcome and returns the discovered family, if one was found.
    #[must_use]
    pub fn into_family(self) -> Option<DiscoveredFamily> {
        self.family
    }

    /// Number of candidate faces examined during this query, debited from the
    /// operation's aggregate candidate budget.
    #[must_use]
    pub const fn candidates_checked(&self) -> usize {
        self.candidates_checked
    }

    /// Whether the search ended because the candidate budget was exhausted
    /// rather than proving no candidate exists.
    #[must_use]
    pub const fn is_budget_exhausted(&self) -> bool {
        self.budget_exhausted
    }
}

/// Per-runtime lazy font discovery session supplied through
/// [`FontSource::with_discovery`](crate::FontSource::with_discovery).
///
/// # Contract and invariants
///
/// - **UI-thread-only, no `Send` bound:** The factory passed to
///   [`FontSource::with_discovery`](crate::FontSource::with_discovery) is invoked
///   lazily on the owning runtime's thread at first demand, creating one
///   independent session per runtime. Because methods take `&mut self`,
///   implementations need no internal locking.
/// - **Lazy demand:** Discovery is never constructed or queried at
///   [`Runtime::with_fonts`](crate::Runtime::with_fonts), for icon-only
///   [`RichText`](crate::RichText) or [`Painter::icon`](crate::Painter::icon),
///   for custom font registrations, or for roles already overridden via
///   [`FontManager::set_default`](crate::FontManager::set_default).
/// - **Role calls:** [`Self::role`] is called at most once per distinct role
///   (`Body` or `Monospace`) and never for [`FontRole::Heading`] (which inherits
///   `Body`). Returning `Ok(None)` means the role has no discovered default
///   (resulting in [`TextError::NoFont`](crate::TextError::NoFont) when needed).
/// - **Deterministic fallback ordering:** [`Self::fallback`] must evaluate
///   candidates in deterministic order (for example, platform fallback order
///   with a stable tie-breaker) so bounded searches produce reproducible results
///   across runs. Returning a previously admitted [`DiscoveredFamily::id`]
///   reuses that runtime family without duplicating bytes.
/// - **Drawable single-face blobs:** Every [`FontData`] returned inside a
///   [`DiscoveredFamily`] must be a standalone single-face outline font (with
///   `glyf`, `CFF ` or `CFF2` outlines and without `sbix`, `CBDT` or `CBLC`
///   bitmap tables) up to [`FontSource::MAX_DISCOVERED_FACE_BYTES`]. Families
///   failing validation are rejected cleanly without mutating the runtime.
/// - **Synchronous UI-thread work:** [`Self::role`] and [`Self::fallback`] run
///   synchronously during role queries or text shaping/measurement. Any file
///   reads should be bounded and pinned in memory so shaping and rasterization
///   never reload path-backed files.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::host::{
///     DiscoveredFamily, FallbackDiscovery, FontData, FontDiscovery, FontDiscoveryError,
///     FontDiscoveryRequest, FontRole, FontSource,
/// };
/// use pert_ui::Runtime;
///
/// #[derive(Debug)]
/// struct MockDiscovery;
///
/// impl FontDiscovery for MockDiscovery {
///     fn role(&mut self, role: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
///         let (id, bytes) = match role {
///             FontRole::Body | FontRole::Heading => (1, pert_ui_noto::SANS),
///             FontRole::Monospace => (2, pert_ui_noto::SANS_MONO),
///         };
///         let family = DiscoveredFamily::new(id, [FontData::from_static(bytes)])
///             .map_err(|e| FontDiscoveryError::Backend(e.to_string()))?;
///         Ok(Some(family))
///     }
///
///     fn fallback(
///         &mut self,
///         _request: &FontDiscoveryRequest<'_>,
///     ) -> Result<FallbackDiscovery, FontDiscoveryError> {
///         Ok(FallbackDiscovery::not_found(0))
///     }
/// }
///
/// let source = FontSource::with_discovery(|| Ok(Box::new(MockDiscovery)));
/// let ui = Runtime::with_fonts(source);
/// assert!(ui.fonts().default_font(FontRole::Body).is_ok());
/// ```
pub trait FontDiscovery: fmt::Debug {
    /// Resolves the default font family for `role` (`Body` or `Monospace`).
    ///
    /// Never called for [`FontRole::Heading`], which inherits `Body`. Returning
    /// `Ok(None)` means no suitable drawable font exists for `role`.
    ///
    /// # Errors
    /// Returns [`FontDiscoveryError`] if querying the catalog or reading font
    /// bytes failed.
    fn role(&mut self, role: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError>;

    /// Searches for a drawable fallback family covering `request.text()`.
    ///
    /// Candidates must be inspected in deterministic order, skipping any family
    /// ID in `request.rejected_families()` and checking at most
    /// `request.candidate_budget()` faces. A candidate that cannot be read is
    /// skipped and reported with [`FallbackDiscovery::with_unreadable`], since
    /// one broken font file must not stop the application.
    ///
    /// # Errors
    /// Returns [`FontDiscoveryError`] if querying the catalog failed. The error
    /// fails the flush that needed the font.
    fn fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError>;
}

pub(crate) type DiscoveryFactory =
    Arc<dyn Fn() -> Result<Box<dyn FontDiscovery>, FontDiscoveryError> + Send + Sync>;
