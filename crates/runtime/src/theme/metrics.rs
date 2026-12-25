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
crate::tables::variant_list! {
    pub(crate) const DENSITIES: Density = [Compact, Standard, Comfortable];
}
impl Density {
    /// This density's column in a `[Compact, Standard, Comfortable]` table row,
    /// by name, so reordering the variants cannot swap columns.
    const fn column(self) -> usize {
        match self {
            Self::Compact => 0,
            Self::Standard => 1,
            Self::Comfortable => 2,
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

/// Semantic theme measurement in logical pixels, before DPI and user zoom.
/// Read through `MeasureContext::metric` for layout or `Painter::metric` for paint.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum MetricRole {
    /// Gap between layout children.
    ItemGap,
    /// Gap between related sections.
    SectionGap,
    /// Space inside a group border.
    GroupPadding,
    /// Opt-in padding at an outer content boundary.
    ContentMargin,
    /// Horizontal control padding on each side.
    ControlPaddingX,
    /// Vertical control padding on each side.
    ControlPaddingY,
    /// Minimum control height; text may require more.
    ControlHeight,
    /// Minimum action button width.
    ControlWidth,
    /// Minimum tab strip height; text may require more.
    TabHeight,
    /// Gap between an icon and its label.
    IconGap,
    /// Default square icon extent.
    IconSize,
    /// Space between tab silhouettes.
    TabGap,
    /// Divider allocation and hit width, retained while locked.
    ResizeWidth,
    /// Panel, separator, editable-field and disabled framed-button stroke width.
    /// Zero omits a stroke; inward strokes reaching half the smaller extent
    /// fill their shape. This metric does not change a button's layout.
    BorderWidth,
    /// Keyboard focus stroke width.
    FocusWidth,
    /// Rounded group, button, field and upper tab corner radius.
    CornerRadius,
    /// Pointer lane of an overlay scrollbar along the trailing edge, and the space
    /// one bar reserves where two cross. Wider than the visible thumb, so the bar
    /// stays reachable without enlarging what is drawn.
    ScrollbarLane,
    /// Visible overlay scrollbar thumb thickness across its axis.
    ScrollbarThumb,
    /// Shortest overlay scrollbar thumb along its axis, so long content keeps a
    /// grabbable target; a shorter track still limits it.
    ScrollbarMinimumThumb,
    /// Thickness of a progress bar's track and fill.
    ProgressHeight,
    /// Thickness of a level meter across its axis, and the preferred height of a
    /// trace in multiples of it.
    MeterThickness,
    /// Preferred side of a color picker's square saturation/value area.
    ColorAreaSize,
    /// Thickness of a color picker's hue and alpha strips across their axis.
    ColorStripThickness,
    /// Space between tooltip help text and its outline, on every side.
    TooltipPadding,
    /// Distance between tooltip help and the bounds of its anchor.
    TooltipGap,
    /// Width at which tooltip help text wraps, or the window width when that
    /// is narrower. Help is never narrower than its padding and outline, even
    /// when this is smaller.
    TooltipMaxWidth,
    /// Body text size, independent of density.
    BodySize,
    /// Heading text size, independent of density.
    HeadingSize,
    /// Small panel text size, 10 logical pixels in every default density.
    MicroSize,
    /// Caption text size, independent of density.
    CaptionSize,
    /// Monospace text size, independent of density.
    MonospaceSize,
}

crate::tables::variant_list! {
    pub(crate) const METRIC_ROLES: MetricRole = [
        ItemGap,
        SectionGap,
        GroupPadding,
        ContentMargin,
        ControlPaddingX,
        ControlPaddingY,
        ControlHeight,
        ControlWidth,
        TabHeight,
        IconGap,
        IconSize,
        TabGap,
        ResizeWidth,
        BorderWidth,
        FocusWidth,
        CornerRadius,
        ScrollbarLane,
        ScrollbarThumb,
        ScrollbarMinimumThumb,
        ProgressHeight,
        MeterThickness,
        ColorAreaSize,
        ColorStripThickness,
        TooltipPadding,
        TooltipGap,
        TooltipMaxWidth,
        BodySize,
        HeadingSize,
        MicroSize,
        CaptionSize,
        MonospaceSize,
    ];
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

/// Built-in measurements by role, as `[Compact, Standard, Comfortable]`, which
/// [`Density::column`] selects by name. Rows may appear in any order;
/// `ThemeMetrics::for_density` places each value at its role's index, and the
/// const evaluation below rejects missing or duplicated roles at compile time.
const METRIC_DEFAULTS: [(MetricRole, [f32; 3]); METRIC_ROLE_COUNT] = [
    (MetricRole::ItemGap, [4.0, 8.0, 12.0]),
    (MetricRole::SectionGap, [8.0, 12.0, 16.0]),
    (MetricRole::GroupPadding, [8.0, 12.0, 16.0]),
    (MetricRole::ContentMargin, [8.0, 12.0, 20.0]),
    (MetricRole::ControlPaddingX, [8.0, 12.0, 16.0]),
    (MetricRole::ControlPaddingY, [4.0, 6.0, 10.0]),
    (MetricRole::ControlHeight, [28.0, 32.0, 40.0]),
    (MetricRole::ControlWidth, [56.0, 64.0, 72.0]),
    (MetricRole::TabHeight, [30.0, 36.0, 44.0]),
    (MetricRole::IconGap, [4.0, 6.0, 8.0]),
    (MetricRole::IconSize, [16.0, 16.0, 20.0]),
    (MetricRole::TabGap, [2.0, 2.0, 4.0]),
    (MetricRole::ResizeWidth, [6.0, 8.0, 12.0]),
    (MetricRole::BorderWidth, [1.0, 1.0, 1.0]),
    (MetricRole::FocusWidth, [2.0, 2.0, 2.0]),
    (MetricRole::CornerRadius, [4.0, 4.0, 4.0]),
    (MetricRole::ScrollbarLane, [6.0, 8.0, 12.0]),
    (MetricRole::ScrollbarThumb, [3.0, 4.0, 6.0]),
    (MetricRole::ScrollbarMinimumThumb, [10.0, 12.0, 16.0]),
    (MetricRole::ProgressHeight, [4.0, 6.0, 8.0]),
    (MetricRole::MeterThickness, [8.0, 12.0, 16.0]),
    (MetricRole::ColorAreaSize, [160.0, 192.0, 224.0]),
    (MetricRole::ColorStripThickness, [12.0, 16.0, 20.0]),
    (MetricRole::TooltipPadding, [3.0, 4.0, 6.0]),
    (MetricRole::TooltipGap, [4.0, 6.0, 8.0]),
    (MetricRole::TooltipMaxWidth, [240.0, 280.0, 320.0]),
    (MetricRole::BodySize, [14.0, 14.0, 14.0]),
    (MetricRole::HeadingSize, [18.0, 18.0, 18.0]),
    (MetricRole::MicroSize, [10.0; 3]),
    (MetricRole::CaptionSize, [12.0, 12.0, 12.0]),
    (MetricRole::MonospaceSize, [14.0, 14.0, 14.0]),
];
// Evaluates every built-in preset at compile time, so a missing or duplicated
// row fails the build.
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
        let mut values = [None; METRIC_ROLE_COUNT];
        let mut index = 0;
        while index < METRIC_DEFAULTS.len() {
            let (role, by_density) = METRIC_DEFAULTS[index];
            assert!(
                values[role as usize].is_none(),
                "metric role has two defaults"
            );
            values[role as usize] = Some(by_density[density.column()]);
            index += 1;
        }
        let mut resolved = [0.0; METRIC_ROLE_COUNT];
        index = 0;
        while index < METRIC_ROLE_COUNT {
            resolved[index] = match values[index] {
                Some(value) => value,
                None => panic!("metric role has no default"),
            };
            index += 1;
        }
        Self { values: resolved }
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
        let requires_positive = match role {
            MetricRole::BodySize
            | MetricRole::HeadingSize
            | MetricRole::CaptionSize
            | MetricRole::MonospaceSize
            | MetricRole::MicroSize
            | MetricRole::TooltipMaxWidth => true,
            MetricRole::ItemGap
            | MetricRole::SectionGap
            | MetricRole::GroupPadding
            | MetricRole::ContentMargin
            | MetricRole::ControlPaddingX
            | MetricRole::ControlPaddingY
            | MetricRole::ControlHeight
            | MetricRole::ControlWidth
            | MetricRole::TabHeight
            | MetricRole::IconGap
            | MetricRole::IconSize
            | MetricRole::TabGap
            | MetricRole::ResizeWidth
            | MetricRole::BorderWidth
            | MetricRole::FocusWidth
            | MetricRole::CornerRadius
            | MetricRole::ScrollbarLane
            | MetricRole::ScrollbarThumb
            | MetricRole::ScrollbarMinimumThumb
            | MetricRole::ProgressHeight
            | MetricRole::MeterThickness
            | MetricRole::ColorAreaSize
            | MetricRole::ColorStripThickness
            | MetricRole::TooltipPadding
            | MetricRole::TooltipGap => false,
        };
        if requires_positive && value.get() == 0.0 {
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
