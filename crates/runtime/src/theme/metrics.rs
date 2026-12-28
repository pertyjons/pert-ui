//! Metric roles, their density defaults and spacing.

/// Explicit color scheme. Dark is the default; OS preference detection is not implicit.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum ThemeMode {
    /// Dark backgrounds with light foregrounds.
    #[default]
    Dark,
    /// Light backgrounds with dark foregrounds.
    Light,
}

crate::tables::roles! {
    /// Independent spacing preset. Standard is the default, in both color modes.
    ///
    /// With the `serde` feature it implements `Serialize` and `Deserialize`.
    #[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
    #[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
    pub enum Density {
        /// Dense desktop controls with unchanged text size.
        Compact,
        /// Balanced desktop spacing.
        #[default]
        Standard,
        /// Larger controls and more space, with unchanged text size.
        Comfortable,
    }
    pub(crate) const DENSITIES;
}

/// One value per mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PerMode<T> {
    pub(crate) dark: T,
    pub(crate) light: T,
}
impl<T> PerMode<T> {
    pub(crate) const fn get(&self, mode: ThemeMode) -> &T {
        match mode {
            ThemeMode::Dark => &self.dark,
            ThemeMode::Light => &self.light,
        }
    }
    pub(crate) const fn get_mut(&mut self, mode: ThemeMode) -> &mut T {
        match mode {
            ThemeMode::Dark => &mut self.dark,
            ThemeMode::Light => &mut self.light,
        }
    }
}

/// One value per density, selected by an exhaustive match.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PerDensity<T> {
    compact: T,
    standard: T,
    comfortable: T,
}
impl<T> PerDensity<T> {
    pub(crate) const fn get(&self, density: Density) -> &T {
        match density {
            Density::Compact => &self.compact,
            Density::Standard => &self.standard,
            Density::Comfortable => &self.comfortable,
        }
    }
    pub(crate) const fn get_mut(&mut self, density: Density) -> &mut T {
        match density {
            Density::Compact => &mut self.compact,
            Density::Standard => &mut self.standard,
            Density::Comfortable => &mut self.comfortable,
        }
    }
}

crate::tables::roles! {
    /// Semantic theme measurement in logical pixels, before DPI and user zoom.
    /// Read through `MeasureContext::metric` for layout or `Painter::metric` for paint.
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    #[non_exhaustive]
    pub enum MetricRole {
        /// Gap between layout children.
        ItemGap = length(4.0, 8.0, 12.0),
        /// Gap between related sections.
        SectionGap = length(8.0, 12.0, 16.0),
        /// Space inside a group border.
        GroupPadding = length(8.0, 12.0, 16.0),
        /// Opt-in padding at an outer content boundary.
        ContentMargin = length(8.0, 12.0, 20.0),
        /// Horizontal control padding on each side.
        ControlPaddingX = length(8.0, 12.0, 16.0),
        /// Vertical control padding on each side.
        ControlPaddingY = length(4.0, 6.0, 10.0),
        /// Minimum control height; text may require more.
        ControlHeight = length(28.0, 32.0, 40.0),
        /// Minimum action button width.
        ControlWidth = length(56.0, 64.0, 72.0),
        /// Minimum tab strip height; text may require more.
        TabHeight = length(30.0, 36.0, 44.0),
        /// Gap between an icon and its label.
        IconGap = length(4.0, 6.0, 8.0),
        /// Default square icon extent.
        IconSize = length(16.0, 16.0, 20.0),
        /// Space between tab silhouettes.
        TabGap = length(2.0, 2.0, 4.0),
        /// Divider allocation and hit width, retained while locked.
        ResizeWidth = length(6.0, 8.0, 12.0),
        /// Panel, separator, editable-field and disabled framed-button stroke width.
        /// Zero omits a stroke; inward strokes reaching half the smaller extent
        /// fill their shape. This metric does not change a button's layout.
        /// Lines that tell something, such as a slider's track, the ring of a
        /// radio button, the underline of a link and the marks of a meter, follow it but stay at least
        /// one logical pixel thick.
        BorderWidth = length(1.0, 1.0, 1.0),
        /// Keyboard focus stroke width.
        FocusWidth = length(2.0, 2.0, 2.0),
        /// Rounded group, button, field and upper tab corner radius.
        CornerRadius = length(4.0, 4.0, 4.0),
        /// Pointer lane of an overlay scrollbar along the trailing edge, and the space
        /// one bar reserves where two cross. Wider than the visible thumb, so the bar
        /// stays reachable without enlarging what is drawn.
        ScrollbarLane = length(6.0, 8.0, 12.0),
        /// Visible overlay scrollbar thumb thickness across its axis.
        ScrollbarThumb = length(3.0, 4.0, 6.0),
        /// Shortest overlay scrollbar thumb along its axis, so long content keeps a
        /// grabbable target; a shorter track still limits it.
        ScrollbarMinimumThumb = length(10.0, 12.0, 16.0),
        /// Thickness of a progress bar's track and fill.
        ProgressHeight = length(4.0, 6.0, 8.0),
        /// Thickness of a level meter across its axis, and the preferred height of a
        /// trace in multiples of it.
        MeterThickness = length(8.0, 12.0, 16.0),
        /// Preferred side of a color picker's square saturation/value area.
        ColorAreaSize = length(160.0, 192.0, 224.0),
        /// Thickness of a color picker's hue and alpha strips across their axis.
        ColorStripThickness = length(12.0, 16.0, 20.0),
        /// Space between tooltip help text and its outline, on every side.
        TooltipPadding = length(3.0, 4.0, 6.0),
        /// Distance between tooltip help and the bounds of its anchor.
        TooltipGap = length(4.0, 6.0, 8.0),
        /// Width at which tooltip help text wraps, or the window width when that
        /// is narrower. Help is never narrower than its padding and outline, even
        /// when this is smaller.
        TooltipMaxWidth = positive(240.0, 280.0, 320.0),
        /// Body text size, independent of density.
        BodySize = positive(14.0, 14.0, 14.0),
        /// Heading text size, independent of density.
        HeadingSize = positive(18.0, 18.0, 18.0),
        /// Small panel text size, 10 logical pixels in every default density.
        MicroSize = positive(10.0, 10.0, 10.0),
        /// Caption text size, independent of density.
        CaptionSize = positive(12.0, 12.0, 12.0),
        /// Monospace text size, independent of density.
        MonospaceSize = positive(14.0, 14.0, 14.0),
    }
    pub(crate) const METRIC_ROLES;
    const METRIC_DEFAULTS: [BuiltIn];
}

const METRIC_ROLE_COUNT: usize = METRIC_ROLES.len();
pub(crate) const DENSITY_MASK: u64 = 1 << METRIC_ROLE_COUNT;
// The density subscription reserves one additional bit.
// Metric dependencies are `u64` masks with one bit per role; past 64 roles the
// shift would panic in debug builds and alias another role in release builds.
const _: () = assert!(
    METRIC_ROLE_COUNT < u64::BITS as usize,
    "metric roles no longer fit one u64 dependency mask"
);
impl MetricRole {
    /// All supported roles for palette or metrics editors, in declaration order.
    pub const ALL: &'static [Self] = &METRIC_ROLES;

    /// This role's bit in a metric dependency mask.
    pub(crate) const fn mask(self) -> u64 {
        1 << self as usize
    }
}

/// What a metric is without an override, and whether it may be zero.
struct BuiltIn {
    values: PerDensity<f32>,
    positive: bool,
}
const fn length(compact: f32, standard: f32, comfortable: f32) -> BuiltIn {
    BuiltIn {
        values: PerDensity {
            compact,
            standard,
            comfortable,
        },
        positive: false,
    }
}
/// A text size, or an extent that text is broken within.
const fn positive(compact: f32, standard: f32, comfortable: f32) -> BuiltIn {
    BuiltIn {
        positive: true,
        ..length(compact, standard, comfortable)
    }
}
pub(crate) const BUILT_IN_METRICS: PerDensity<ThemeMetrics> = PerDensity {
    compact: ThemeMetrics::build_for_density(Density::Compact),
    standard: ThemeMetrics::build_for_density(Density::Standard),
    comfortable: ThemeMetrics::build_for_density(Density::Comfortable),
};
/// Owned, validated measurements for one density, independent of color mode.
/// Copies are detached; install with [`ThemeManager::set_metrics`](crate::ThemeManager::set_metrics). Default is
/// Standard. All values are finite and nonnegative; text sizes must be positive.
/// Large valid measurements can cause layout overflow. Text sizes have no upper
/// limit: text whose size times the effective scale exceeds
/// [`TextError::MAX_FONT_PIXELS`](crate::TextError::MAX_FONT_PIXELS) physical
/// pixels is rasterized at that size and stretched, so it is softer but never
/// rejected for its size alone; the limits named by [`crate::TextLimit`] still
/// apply.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct ThemeMetrics {
    values: [f32; METRIC_ROLE_COUNT],
}
impl Default for ThemeMetrics {
    fn default() -> Self {
        Self::for_density(Density::Standard)
    }
}
impl ThemeMetrics {
    /// Built-in measurements. Typography, border and focus widths do not shrink
    /// with density; all values are further scaled by DPI and UI zoom.
    pub const fn for_density(density: Density) -> Self {
        *BUILT_IN_METRICS.get(density)
    }
    const fn build_for_density(density: Density) -> Self {
        let mut values = [0.0; METRIC_ROLE_COUNT];
        let mut index = 0;
        while index < METRIC_ROLE_COUNT {
            values[index] = *METRIC_DEFAULTS[index].values.get(density);
            index += 1;
        }
        Self { values }
    }
    /// Returns a detached logical-pixel value without registering a dependency.
    pub const fn metric(&self, role: MetricRole) -> f32 {
        self.values[role as usize]
    }
    /// Overrides one measurement. Rejects zero text sizes and a zero
    /// `TooltipMaxWidth`; other roles accept zero.
    /// `Length` already rejects negative and nonfinite values. See the type's
    /// documentation for how text above
    /// [`TextError::MAX_FONT_PIXELS`](crate::TextError::MAX_FONT_PIXELS) physical
    /// pixels is rasterized.
    ///
    /// # Errors
    /// [`GeometryError::Empty`](crate::GeometryError::Empty) for a zero text size
    /// or tooltip width.
    pub fn with_metric(
        mut self,
        role: MetricRole,
        value: crate::Length,
    ) -> Result<Self, crate::GeometryError> {
        if METRIC_DEFAULTS[role as usize].positive && value.get() == 0.0 {
            return Err(crate::GeometryError::Empty);
        }
        self.values[role as usize] = value.get();
        Ok(self)
    }
}

/// A local spacing override: a live theme role or a fixed logical length.
/// Fixed lengths still follow DPI and UI zoom, but not density changes.
///
/// Builders such as `Container::padding`, `Group::padding`, `Row::gap` and
/// `Divider::spacing` take `impl Into<Spacing>`, so they accept a
/// [`MetricRole`], a validated [`Length`](crate::Length) or a whole number of
/// logical pixels as a `u16`, which is [`Spacing::Fixed`]. An integer literal
/// such as `24` is unambiguous: `u16` is the only integer type `Spacing`
/// converts from.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Length, MetricRole, Spacing};
/// fn spacing(value: impl Into<Spacing>) -> Spacing { value.into() }
/// assert_eq!(spacing(24), Spacing::Fixed(Length::from(24)));
/// assert_eq!(spacing(Length::from(16)), Spacing::Fixed(Length::from(16)));
/// assert_eq!(spacing(MetricRole::ItemGap), Spacing::Theme(MetricRole::ItemGap));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spacing {
    /// Resolve this theme measurement whenever layout changes.
    Theme(MetricRole),
    /// Keep this validated logical length across theme and density changes.
    Fixed(crate::Length),
}
impl Spacing {
    /// Resolves this spacing against the active theme metrics in `cx`.
    #[must_use]
    pub fn resolve(self, cx: &crate::MeasureContext<'_>) -> f32 {
        match self {
            Self::Theme(role) => cx.metric(role),
            Self::Fixed(value) => value.get(),
        }
    }
}
