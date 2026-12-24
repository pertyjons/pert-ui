//! One value holding everything a theme author sets.

use crate::{
    Color, ColorRole, Density, GeometryError, Length, MetricRole, PaintGroup, PaintRole, Palette,
    ThemeMetrics, ThemeMode, ThemePaint, ThemeSource,
    theme::metrics::{BUILT_IN_METRICS, DENSITIES, PerDensity},
};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PaintTarget {
    Role(PaintRole),
    Group(PaintGroup),
}

/// One mode's explicit recipes. Shared, so that copying a theme to change one
/// color does not copy them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Overrides(Arc<HashMap<PaintTarget, ThemePaint>>);
impl PartialEq for Overrides {
    /// A recipe holds no NaN, so a shared table equals itself.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}
impl Overrides {
    fn get(&self, target: PaintTarget) -> Option<&ThemePaint> {
        self.0.get(&target)
    }
    fn set(&mut self, target: PaintTarget, paint: Option<ThemePaint>) {
        if self.get(target) == paint.as_ref() {
            return;
        }
        let table = Arc::make_mut(&mut self.0);
        match paint {
            Some(paint) => table.insert(target, paint),
            None => table.remove(&target),
        };
    }
    /// The recipe a role draws with: its own, its group's or its flat color.
    pub(crate) fn recipe(&self, role: PaintRole) -> ThemePaint {
        self.get(PaintTarget::Role(role))
            .or_else(|| self.get(PaintTarget::Group(role.group()?)))
            .cloned()
            .unwrap_or_else(|| ThemePaint::solid(ThemeSource::BASE))
    }
}

/// A complete look as one owned value: a palette and surface recipes per color
/// mode, and measurements per density.
///
/// The default is the built-in look. Build a variant with the `with_` methods,
/// install it with [`ThemeManager::set_theme`](crate::ThemeManager::set_theme) and
/// read the installed one with [`ThemeManager::theme`](crate::ThemeManager::theme).
/// Copies are detached, and equality compares what is stored, so a theme can be
/// kept to compare with or return to.
///
/// What a person chooses is not part of the theme and survives replacing it: the
/// selected [`ThemeMode`] and [`Density`], fonts, icons, zoom and motion.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{
///     Color, ColorRole, Density, FontSource, Length, MetricRole, OpaqueColor, Palette,
///     Runtime, Theme, ThemeMetrics, ThemeMode,
/// };
///
/// fn brand() -> Result<Theme, Box<dyn std::error::Error>> {
///     let seed = OpaqueColor::try_from(Color::from_srgb8(0, 122, 90, 255))?;
///     let compact = ThemeMetrics::for_density(Density::Compact)
///         .with_metric(MetricRole::ItemGap, Length::from(6))?;
///     Ok(Theme::default()
///         .with_palette(ThemeMode::Dark, Palette::from_seeds(ThemeMode::Dark, seed, None))
///         .with_palette(ThemeMode::Light, Palette::from_seeds(ThemeMode::Light, seed, None))
///         .with_color(ThemeMode::Light, ColorRole::FocusRing, Color::from_srgb8(0, 0, 0, 255))
///         .with_metrics(Density::Compact, compact))
/// }
///
/// let ui = Runtime::with_fonts(FontSource::none());
/// let theme = ui.theme();
/// theme.set_theme(brand()?)?;
/// assert_eq!(theme.theme()?, brand()?);
/// // Back to the built-in look, in the mode and density the person chose.
/// theme.set_theme(Theme::default())?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct Theme {
    dark: Palette,
    light: Palette,
    dark_paints: Overrides,
    light_paints: Overrides,
    metrics: PerDensity<ThemeMetrics>,
}
impl Default for Theme {
    fn default() -> Self {
        Self {
            dark: Palette::dark(),
            light: Palette::light(),
            dark_paints: Overrides::default(),
            light_paints: Overrides::default(),
            metrics: BUILT_IN_METRICS,
        }
    }
}
impl Theme {
    /// Copies one mode's palette.
    pub const fn palette(&self, mode: ThemeMode) -> Palette {
        match mode {
            ThemeMode::Dark => self.dark,
            ThemeMode::Light => self.light,
        }
    }
    /// Replaces one mode's palette. The mode's surface recipes stay and take
    /// their colors from the new palette.
    pub const fn with_palette(mut self, mode: ThemeMode, palette: Palette) -> Self {
        match mode {
            ThemeMode::Dark => self.dark = palette,
            ThemeMode::Light => self.light = palette,
        }
        self
    }
    /// Overrides one color in one mode, as [`Palette::with_color`] does.
    pub const fn with_color(self, mode: ThemeMode, role: ColorRole, color: Color) -> Self {
        let palette = self.palette(mode).with_color(role, color);
        self.with_palette(mode, palette)
    }
    /// Removes one color override in one mode, as [`Palette::with_default_color`]
    /// does.
    pub const fn with_default_color(self, mode: ThemeMode, role: ColorRole) -> Self {
        let palette = self.palette(mode).with_default_color(role);
        self.with_palette(mode, palette)
    }
    /// Copies one density's measurements.
    pub const fn metrics(&self, density: Density) -> ThemeMetrics {
        *self.metrics.get(density)
    }
    /// Replaces one density's measurements.
    pub const fn with_metrics(mut self, density: Density, metrics: ThemeMetrics) -> Self {
        *self.metrics.get_mut(density) = metrics;
        self
    }
    /// Overrides one measurement in every density, for a trait of the look that
    /// does not vary with spacing, such as the corner radius, the border and focus
    /// widths or a text size.
    ///
    /// Each density stores its own copy, so a later [`Self::with_metrics`] can still
    /// differ. Spacing and control sizes normally vary with density; this gives them
    /// one value too.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Density, GeometryError, Length, MetricRole, Theme};
    /// let square = Theme::default()
    ///     .with_metric_in_all_densities(MetricRole::CornerRadius, Length::ZERO)?
    ///     .with_metric_in_all_densities(MetricRole::BodySize, Length::from(15))?;
    /// assert_eq!(square.metrics(Density::Compact).metric(MetricRole::BodySize), 15.0);
    /// # Ok::<(), GeometryError>(())
    /// ```
    ///
    /// # Errors
    /// [`GeometryError::Empty`] for a zero text size or tooltip width.
    pub fn with_metric_in_all_densities(
        mut self,
        role: MetricRole,
        value: Length,
    ) -> Result<Self, GeometryError> {
        for density in DENSITIES {
            let metrics = self.metrics(density).with_metric(role, value)?;
            self = self.with_metrics(density, metrics);
        }
        Ok(self)
    }
    /// The explicit recipe a group has in one mode, if any.
    #[must_use]
    pub fn group_paint_override(&self, mode: ThemeMode, group: PaintGroup) -> Option<&ThemePaint> {
        self.overrides(mode).get(PaintTarget::Group(group))
    }
    /// Sets the recipe that the roles of a group take in one mode, except those
    /// with a recipe of their own.
    pub fn with_group_paint(self, mode: ThemeMode, group: PaintGroup, paint: ThemePaint) -> Self {
        self.with_override(mode, PaintTarget::Group(group), Some(paint))
    }
    /// Removes a group's recipe in one mode. Its roles are flat again, except those
    /// with a recipe of their own.
    pub fn with_default_group_paint(self, mode: ThemeMode, group: PaintGroup) -> Self {
        self.with_override(mode, PaintTarget::Group(group), None)
    }
    /// The explicit recipe a role has in one mode, if any. A role without one
    /// takes its group's recipe, or is flat.
    #[must_use]
    pub fn paint_override(&self, mode: ThemeMode, role: PaintRole) -> Option<&ThemePaint> {
        self.overrides(mode).get(PaintTarget::Role(role))
    }
    /// Sets one role's recipe in one mode, ahead of its group's.
    pub fn with_paint(self, mode: ThemeMode, role: PaintRole, paint: ThemePaint) -> Self {
        self.with_override(mode, PaintTarget::Role(role), Some(paint))
    }
    /// Removes a role's recipe in one mode, so it takes its group's again or is flat.
    pub fn with_default_paint(self, mode: ThemeMode, role: PaintRole) -> Self {
        self.with_override(mode, PaintTarget::Role(role), None)
    }
    /// Removes every group and role recipe of one mode, so all its surfaces are
    /// flat. The palette stays.
    pub fn with_default_paints(mut self, mode: ThemeMode) -> Self {
        *self.overrides_mut(mode) = Overrides::default();
        self
    }
    pub(crate) fn with_override(
        mut self,
        mode: ThemeMode,
        target: PaintTarget,
        paint: Option<ThemePaint>,
    ) -> Self {
        self.overrides_mut(mode).set(target, paint);
        self
    }
    pub(crate) const fn overrides(&self, mode: ThemeMode) -> &Overrides {
        match mode {
            ThemeMode::Dark => &self.dark_paints,
            ThemeMode::Light => &self.light_paints,
        }
    }
    const fn overrides_mut(&mut self, mode: ThemeMode) -> &mut Overrides {
        match mode {
            ThemeMode::Dark => &mut self.dark_paints,
            ThemeMode::Light => &mut self.light_paints,
        }
    }
}
