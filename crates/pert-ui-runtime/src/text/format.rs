//! Validated typography weight and whole-text formatting values.

use crate::{MetricRole, TextError, TextStyle};

/// A validated OpenType / CSS font weight in `1.0..=1000.0`.
///
/// Common weights are available as associated constants ([`Self::NORMAL`],
/// [`Self::MEDIUM`], [`Self::SEMIBOLD`], [`Self::BOLD`], and so on); arbitrary
/// finite weights in [`Self::MIN`]`..=`[`Self::MAX`] can be constructed with
/// [`Self::new`] or [`TryFrom<f32>`].
///
/// How a weight renders depends on the selected font family:
/// - Variable fonts with a `wght` axis interpolate smoothly across their
///   supported axis range; valid weights outside the font's axis extent (for
///   example `1000.0` on Noto Sans's `100..=900` axis) clamp to the font's
///   supported axis extent during shaping.
/// - Multi-face static families select an available face using CSS-style
///   weight matching.
/// - Single-face static fonts without a `wght` axis render at their native
///   weight; pert-ui does not synthesize faux bold outlines.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{FontWeight, TextError};
///
/// assert_eq!(FontWeight::default(), FontWeight::NORMAL);
/// assert_eq!(FontWeight::BOLD.get(), 700.0);
/// assert_eq!(f32::from(FontWeight::new(550.0)?), 550.0);
/// assert_eq!(FontWeight::new(0.0), Err(TextError::InvalidWeight));
/// assert_eq!(FontWeight::new(1001.0), Err(TextError::InvalidWeight));
/// assert_eq!(FontWeight::new(f32::NAN), Err(TextError::InvalidWeight));
/// # Ok::<(), TextError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct FontWeight(f32);

impl FontWeight {
    /// Smallest valid font weight (`1.0`).
    pub const MIN: Self = Self(1.0);
    /// Largest valid font weight (`1000.0`).
    pub const MAX: Self = Self(1000.0);
    /// Thin weight (`100.0`).
    pub const THIN: Self = Self(100.0);
    /// Extra-light weight (`200.0`).
    pub const EXTRA_LIGHT: Self = Self(200.0);
    /// Light weight (`300.0`).
    pub const LIGHT: Self = Self(300.0);
    /// Normal / regular weight (`400.0`), the [`Default`].
    pub const NORMAL: Self = Self(400.0);
    /// Medium weight (`500.0`).
    pub const MEDIUM: Self = Self(500.0);
    /// Semibold weight (`600.0`).
    pub const SEMIBOLD: Self = Self(600.0);
    /// Bold weight (`700.0`).
    pub const BOLD: Self = Self(700.0);
    /// Extra-bold weight (`800.0`).
    pub const EXTRA_BOLD: Self = Self(800.0);
    /// Black / heavy weight (`900.0`).
    pub const BLACK: Self = Self(900.0);

    /// Validates a finite font weight in [`Self::MIN`]`..=`[`Self::MAX`] (`1.0..=1000.0`).
    ///
    /// # Errors
    /// Returns [`TextError::InvalidWeight`] when `value` is non-finite or
    /// outside `1.0..=1000.0`.
    pub const fn new(value: f32) -> Result<Self, TextError> {
        if !value.is_finite() || value < Self::MIN.0 || value > Self::MAX.0 {
            return Err(TextError::InvalidWeight);
        }
        Ok(Self(value))
    }

    /// Returns the numeric weight in `1.0..=1000.0`.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }
}

impl Default for FontWeight {
    /// Returns [`FontWeight::NORMAL`].
    fn default() -> Self {
        Self::NORMAL
    }
}

// A validated weight is finite and at least `MIN` (1.0), so equality is total
// and `-0.0` / `NaN` are impossible.
impl Eq for FontWeight {}

impl PartialOrd for FontWeight {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FontWeight {
    /// Numeric order over finite positive weights.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl std::hash::Hash for FontWeight {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

impl TryFrom<f32> for FontWeight {
    type Error = TextError;

    /// Returns [`TextError::InvalidWeight`] for non-finite or out-of-range
    /// values, as documented by [`FontWeight::new`].
    fn try_from(value: f32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<FontWeight> for f32 {
    fn from(weight: FontWeight) -> Self {
        weight.0
    }
}

/// Whole-text typography settings combining a semantic [`TextStyle`] with
/// explicit typographic overrides such as [`FontWeight`].
///
/// Every text preparation entry point ([`MeasureContext::text`](crate::MeasureContext::text),
/// [`MeasureContext::rich_text`](crate::MeasureContext::rich_text),
/// [`MeasureContext::fitted_text`](crate::MeasureContext::fitted_text),
/// [`MeasureContext::paragraph`](crate::MeasureContext::paragraph),
/// [`Painter::text`](crate::Painter::text), [`Painter::rich_text`](crate::Painter::rich_text),
/// [`EventContext::text`](crate::EventContext::text) and
/// [`EventContext::paragraph`](crate::EventContext::paragraph)) accepts
/// `impl Into<TextFormat>`, so a bare [`TextStyle`] converts automatically with
/// default [`FontWeight::NORMAL`].
///
/// [`Self::with_style`] replaces the base [`TextStyle`] (its font role and
/// themed size metric) while preserving explicit overrides such as weight.
/// Inline [`TextSpan`](crate::TextSpan) weight overrides take precedence over
/// the surrounding format's weight; inline icons are unaffected by text weight.
///
/// Changing weight can change glyph advances, line wrapping and raster bounds.
/// Applications that need fixed row heights or column widths across weight
/// changes should reserve space through layout constraints rather than
/// assuming equal widths across weights.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{FontWeight, TextFormat, TextStyle};
///
/// let bold_body = TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD);
/// let bold_heading = bold_body.with_style(TextStyle::Heading);
/// assert_eq!(bold_heading.style(), TextStyle::Heading);
/// assert_eq!(bold_heading.weight(), FontWeight::BOLD);
/// assert_eq!(TextFormat::from(TextStyle::Caption).weight(), FontWeight::NORMAL);
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[must_use]
pub struct TextFormat {
    style: TextStyle,
    weight: FontWeight,
}

impl TextFormat {
    /// Creates a format from `style` with [`FontWeight::NORMAL`].
    pub const fn new(style: TextStyle) -> Self {
        Self {
            style,
            weight: FontWeight::NORMAL,
        }
    }

    /// Replaces the base [`TextStyle`] (font role and themed size metric) while
    /// preserving explicit overrides such as [`Self::weight`].
    pub const fn with_style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets the font weight for text prepared with this format.
    pub const fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    /// Returns the base [`TextStyle`].
    #[must_use]
    pub const fn style(self) -> TextStyle {
        self.style
    }

    /// Returns the configured [`FontWeight`].
    pub const fn weight(self) -> FontWeight {
        self.weight
    }

    /// Returns the theme metric that sets this format's base logical font size.
    #[must_use]
    pub const fn metric(self) -> MetricRole {
        self.style.metric()
    }
}

impl From<TextStyle> for TextFormat {
    fn from(style: TextStyle) -> Self {
        Self::new(style)
    }
}
