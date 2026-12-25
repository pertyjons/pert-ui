//! UI-local color palettes, density measurements and retained dependencies.

use super::{Node, Runtime, RuntimeError, Shared};
use crate::{
    Color, Invalidation, PaintGroup, PaintRole, ReadSignal, Theme, ThemePaint, ThemeSource,
    theme::{
        metrics::{
            DENSITY_MASK, Density, METRIC_ROLES, MetricRole, Spacing, ThemeMetrics, ThemeMode,
        },
        paint::Resolved,
        palette::{COLOR_ROLES, ColorRole, Palette},
        value::{Overrides, PaintTarget},
    },
};
use std::{
    collections::BTreeMap,
    rc::{Rc, Weak},
};

type PaintTable = Rc<Vec<(ThemePaint, Resolved)>>;

/// One mode's recipes, resolved against its palette.
struct ModePaints {
    entries: PaintTable,
}
impl ModePaints {
    fn new(palette: &Palette) -> Self {
        let entries = PaintRole::ALL
            .iter()
            .map(|role| {
                (
                    ThemePaint::solid(ThemeSource::BASE),
                    Resolved::Solid(palette.color(role.base())),
                )
            })
            .collect();
        Self {
            entries: Rc::new(entries),
        }
    }
    fn refresh(&mut self, overrides: &Overrides, before: &Palette, after: &Palette) {
        for &role in PaintRole::ALL {
            let next = overrides.recipe(role);
            let (previous, prepared) = &self.entries[role as usize];
            if previous == &next && !next.colors_changed(role, before, after) {
                continue;
            }
            let resolved = next.resolve_with(role, after, Some(prepared));
            Rc::make_mut(&mut self.entries)[role as usize] = (next, resolved);
        }
    }
}

impl From<crate::Length> for Spacing {
    fn from(value: crate::Length) -> Self {
        Self::Fixed(value)
    }
}
/// A whole number of logical pixels, as [`Spacing::Fixed`].
impl From<u16> for Spacing {
    fn from(value: u16) -> Self {
        Self::Fixed(crate::Length::from(value))
    }
}
impl From<MetricRole> for Spacing {
    fn from(value: MetricRole) -> Self {
        Self::Theme(value)
    }
}

pub(super) struct State {
    pub(super) density: Density,
    pub(super) metric_subscribers: BTreeMap<u64, Weak<Node>>,
    mode: ThemeMode,
    theme: Theme,
    pub(super) subscribers: BTreeMap<u64, (Weak<Node>, u64, u64)>,
    dark_paints: ModePaints,
    light_paints: ModePaints,
}
impl Default for State {
    fn default() -> Self {
        Self {
            density: Density::Standard,
            metric_subscribers: BTreeMap::new(),
            mode: ThemeMode::Dark,
            theme: Theme::default(),
            subscribers: BTreeMap::new(),
            dark_paints: ModePaints::new(&Palette::dark()),
            light_paints: ModePaints::new(&Palette::light()),
        }
    }
}
impl State {
    pub(crate) fn active_metrics(&self) -> ThemeMetrics {
        self.theme.metrics(self.density)
    }
    pub(super) fn track_metrics(&mut self, node: &Rc<Node>) {
        self.metric_subscribers
            .insert(node.serial, Rc::downgrade(node));
    }
    fn notify_metrics(&mut self, before: ThemeMetrics, density_changed: bool) {
        let after = self.active_metrics();
        let changed = METRIC_ROLES
            .iter()
            .filter(|role| before.metric(**role) != after.metric(**role))
            .fold(
                if density_changed { DENSITY_MASK } else { 0 },
                |mask, role| mask | role.mask(),
            );
        if changed == 0 {
            return;
        }
        // Every subscriber's reads are judged before any is invalidated: a
        // layout invalidation clears the measurement reads of the node and its
        // ancestors, which would otherwise hide an ancestor's own reads.
        let mut invalidated = Vec::new();
        self.metric_subscribers.retain(|_, weak| {
            let Some(node) = weak.upgrade() else {
                return false;
            };
            if node
                .metric_layout
                .iter()
                .any(|reads| reads.get() & changed != 0)
            {
                invalidated.push((node, Invalidation::Layout));
            } else if node.metric_paint.get() & changed != 0 {
                invalidated.push((node, Invalidation::Paint));
            }
            true
        });
        for (node, kind) in invalidated {
            if kind == Invalidation::Layout && node.visible.get() {
                node.window().theme_geometry_change.set(true);
            }
            node.invalidate(kind);
        }
    }

    pub(super) fn active(&self) -> Palette {
        self.palette(self.mode)
    }
    fn palette(&self, mode: ThemeMode) -> Palette {
        self.theme.palette(mode)
    }
    pub(super) fn subscribe(&mut self, node: &Rc<Node>, roles: u64, paints: u64) {
        if roles == 0 && paints == 0 {
            self.subscribers.remove(&node.serial);
        } else {
            self.subscribers
                .insert(node.serial, (Rc::downgrade(node), roles, paints));
        }
    }
    fn mode_paints(&self, mode: ThemeMode) -> &ModePaints {
        match mode {
            ThemeMode::Dark => &self.dark_paints,
            ThemeMode::Light => &self.light_paints,
        }
    }
    pub(super) fn paints(&self) -> PaintTable {
        self.mode_paints(self.mode).entries.clone()
    }
    fn mode_paints_mut(&mut self, mode: ThemeMode) -> &mut ModePaints {
        match mode {
            ThemeMode::Dark => &mut self.dark_paints,
            ThemeMode::Light => &mut self.light_paints,
        }
    }
    fn notify(&mut self, before: Palette, previous: PaintTable) {
        let after = self.active();
        let changed = COLOR_ROLES
            .iter()
            .filter(|role| before.color(**role) != after.color(**role))
            .fold(0, |mask, role| mask | role.mask());
        let active = self.paints();
        let paint_changed = PaintRole::ALL
            .iter()
            .filter(|role| previous[**role as usize] != active[**role as usize])
            .fold(0, |mask, role| mask | role.mask());
        if changed == 0 && paint_changed == 0 {
            return;
        }
        self.subscribers.retain(|_, (weak, roles, paints)| {
            if let Some(node) = weak.upgrade() {
                if changed & *roles != 0 || paint_changed & *paints != 0 {
                    node.invalidate(Invalidation::Paint);
                }
                true
            } else {
                false
            }
        });
    }
}

/// Shared UI-thread handle to one runtime's palettes, surface recipes and density presets.
///
/// Obtain through [`Runtime::theme`]. Clones share configuration, with no global
/// theme or worker/callback-safe endpoint. Setters are allowed in initialization, event
/// callbacks and ordinary external UI updates, but rejected during update, layout,
/// paint or inspection and after runtime shutdown. Changes coalesce; only painters
/// that read changed roles are invalidated. Hidden painters refresh when shown;
/// unmount releases their theme dependencies. Color-only edits retain geometry and text.
/// Metric edits refresh their layout or paint readers; measurement dependencies are
/// recollected independently for limits, measure and arrange callbacks.
/// Mutations compare fixed-size token arrays and visit subscribers on the UI thread.
/// Each mode retains its own paint overrides across palette edits. Install a
/// [`PaintGroup`] recipe once, then use [`Self::set_paint`] for individual
/// state exceptions. Editing an inactive mode reaches only observers of
/// [`Self::theme_binding`].
///
/// Install a complete look with [`Self::set_theme`]. The narrower setters each
/// change one part of the same installed [`Theme`].
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// let theme = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none()).theme();
/// std::thread::spawn(move || drop(theme));
/// ```
#[derive(Clone)]
#[must_use]
pub struct ThemeManager {
    shared: Rc<Shared>,
}

/// Shows no theme values: they are read through the manager, which fails after
/// shutdown.
impl std::fmt::Debug for ThemeManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThemeManager").finish_non_exhaustive()
    }
}
impl ThemeManager {
    /// Copies the installed theme without subscribing: both palettes, the surface
    /// recipes and every density's measurements.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn theme(&self) -> Result<Theme, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.theme.borrow().theme.clone())
    }
    /// Replaces the whole theme in one step, keeping the selected mode and
    /// density. Returns whether anything stored changed; [`Theme::default`]
    /// restores the built-in look.
    ///
    /// No frame shows a mixture of the two themes. Work is limited to the readers
    /// of values that differ in the active mode and density, as with the narrower
    /// setters; differences elsewhere reach only observers of
    /// [`Self::theme_binding`]. A changed measurement that
    /// moves visible layout cancels active pointer, drag and
    /// edit gestures and a focused held key.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; the installed theme
    /// is left unchanged.
    pub fn set_theme(&self, theme: Theme) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        let mut state = self.shared.theme.borrow_mut();
        if state.theme == theme {
            return Ok(false);
        }
        let (palette, metrics, paints) = (state.active(), state.active_metrics(), state.paints());
        let mut recolored = false;
        let before = std::mem::replace(&mut state.theme, theme.clone());
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let (from, to) = (before.palette(mode), theme.palette(mode));
            if from != to || before.overrides(mode) != theme.overrides(mode) {
                state
                    .mode_paints_mut(mode)
                    .refresh(theme.overrides(mode), &from, &to);
                recolored |= mode == state.mode;
            }
        }
        if recolored {
            self.notify(&mut state, palette, paints);
        }
        if state.active_metrics() != metrics {
            state.notify_metrics(metrics, false);
        }
        let (palette, metrics) = (state.active(), state.active_metrics());
        drop(state);
        let signals = &self.shared.settings_signals;
        signals.palette.publish(palette);
        signals.metrics.publish(metrics);
        signals.theme.publish(theme);
        Ok(true)
    }
    /// Installs what `change` makes of the installed theme, in one step as
    /// [`Self::set_theme`]. Returns whether anything stored changed.
    ///
    /// The closure gets a copy and should change only that. Writes it makes through
    /// a `ThemeManager` take effect at once. The theme it returns replaces those that
    /// changed the theme, an error it returns takes none of them back, and the
    /// returned flag compares with the theme they left.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Color, ColorRole, FontSource, Runtime, ThemeMode};
    /// let ui = Runtime::with_fonts(FontSource::none());
    /// let theme = ui.theme();
    /// theme.update_theme(|theme| {
    ///     Ok(theme
    ///         .with_color(ThemeMode::Dark, ColorRole::FocusRing, Color::WHITE)
    ///         .with_color(ThemeMode::Light, ColorRole::FocusRing, Color::from_srgb8(0, 0, 0, 255)))
    /// })?;
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    ///
    /// # Errors
    /// The errors of [`Self::set_theme`], checked before `change` runs, and any error
    /// `change` returns. Nothing is installed then.
    pub fn update_theme(
        &self,
        change: impl FnOnce(Theme) -> Result<Theme, RuntimeError>,
    ) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        self.set_theme(change(self.theme()?)?)
    }
    /// Observes the installed theme after every change made through any setter,
    /// including edits of the inactive mode and of densities that are not selected.
    /// Selecting a mode or density does not change it.
    ///
    /// Theme editors and settings that save the theme follow this;
    /// [`Self::palette_binding`] and [`Self::metrics_binding`] follow only what is
    /// active. Sharing and cost follow [`Self::density_binding`].
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn theme_binding(&self) -> Result<ReadSignal<Theme>, RuntimeError> {
        self.shared.readable()?;
        Ok(self
            .shared
            .settings_signals
            .theme
            .read_cloned(&self.shared, &self.shared.theme.borrow().theme))
    }
    /// Current density, independent of dark/light.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn density(&self) -> Result<Density, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.theme.borrow().density)
    }
    /// Copies one density's metrics without subscribing.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn metrics(&self, density: Density) -> Result<ThemeMetrics, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.theme.borrow().theme.metrics(density))
    }
    /// Selects a density, retaining each preset's overrides and the color mode.
    /// Changed layout readers remeasure; paint-only readers repaint. Hidden readers
    /// defer work until shown. Returns whether selection changed.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; the configuration is left
    /// unchanged.
    pub fn set_density(&self, density: Density) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        let mut state = self.shared.theme.borrow_mut();
        if state.density == density {
            return Ok(false);
        }
        let before = state.active_metrics();
        state.density = density;
        state.notify_metrics(before, true);
        let metrics = state.active_metrics();
        drop(state);
        self.shared.settings_signals.density.publish(density);
        self.shared.settings_signals.metrics.publish(metrics);
        Ok(true)
    }
    /// Observes the selected density: a read-only signal that every change
    /// through [`Self::set_density`], including one made by
    /// [`Runtime::restore_workspace`], updates.
    ///
    /// A component reading it in `update` is invalidated when the selection
    /// changes, like any signal, so a menu radio row can follow it. Components
    /// that only draw with the active metrics need not read it: the painter
    /// already subscribes them to what they use. Clones and later calls share
    /// one signal while any of them is alive, and the runtime publishes
    /// nothing while none is.
    ///
    /// # Errors
    /// Returns `Closed` after shutdown.
    pub fn density_binding(&self) -> Result<ReadSignal<Density>, RuntimeError> {
        self.shared.readable()?;
        let density = self.shared.theme.borrow().density;
        Ok(self
            .shared
            .settings_signals
            .density
            .read(&self.shared, density))
    }
    /// Observes the complete metrics of the active density, including edits and
    /// density switches. Editors can derive numeric readouts from this signal.
    /// Ordinary components subscribe to individual roles through their paint or
    /// measurement context. The signal is allocated only when observed.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn metrics_binding(&self) -> Result<ReadSignal<ThemeMetrics>, RuntimeError> {
        self.shared.readable()?;
        Ok(self
            .shared
            .settings_signals
            .metrics
            .read(&self.shared, self.shared.theme.borrow().active_metrics()))
    }
    /// Replaces one density's validated metrics. Editing a density that is not
    /// selected reaches only observers of [`Self::theme_binding`].
    /// Supply `ThemeMetrics::for_density` to reset a preset. Returns whether stored
    /// values changed.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; the stored metrics are
    /// left unchanged.
    pub fn set_metrics(
        &self,
        density: Density,
        metrics: ThemeMetrics,
    ) -> Result<bool, RuntimeError> {
        self.edit(|theme| theme.with_metrics(density, metrics))
    }

    /// Reads the selected mode without subscribing.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn mode(&self) -> Result<ThemeMode, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.theme.borrow().mode)
    }
    /// Copies a mode's palette without subscribing.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn palette(&self, mode: ThemeMode) -> Result<Palette, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.theme.borrow().palette(mode))
    }
    /// Switches mode, preserving both palettes and their overrides.
    /// Returns whether the mode changed, even if the palettes have equal colors.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; failure leaves state
    /// intact.
    pub fn set_mode(&self, mode: ThemeMode) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        let mut state = self.shared.theme.borrow_mut();
        if state.mode == mode {
            return Ok(false);
        }
        let before = state.active();
        let paints = state.paints();
        state.mode = mode;
        self.notify(&mut state, before, paints);
        let palette = state.active();
        drop(state);
        self.shared.settings_signals.palette.publish(palette);
        self.shared.settings_signals.theme_mode.publish(mode);
        Ok(true)
    }
    /// Observes the selected color mode as a read-only signal that every
    /// change through [`Self::set_mode`], including one made by
    /// [`Runtime::restore_workspace`], updates. Sharing, cost and
    /// invalidation follow [`Self::density_binding`].
    ///
    /// # Errors
    /// Returns `Closed` after shutdown.
    pub fn mode_binding(&self) -> Result<ReadSignal<ThemeMode>, RuntimeError> {
        self.shared.readable()?;
        let mode = self.shared.theme.borrow().mode;
        Ok(self
            .shared
            .settings_signals
            .theme_mode
            .read(&self.shared, mode))
    }
    /// Observes the active palette after mode switches, seed changes and individual
    /// color overrides. Editors can derive color readouts or swatches from this
    /// signal. Ordinary painters track individual roles through [`crate::Painter::color`].
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn palette_binding(&self) -> Result<ReadSignal<Palette>, RuntimeError> {
        self.shared.readable()?;
        Ok(self
            .shared
            .settings_signals
            .palette
            .read(&self.shared, self.shared.theme.borrow().active()))
    }
    /// Replaces one mode's complete palette. Returns whether its stored value changed.
    /// To reset overrides, supply [`Palette::dark`] or [`Palette::light`].
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; failure leaves state
    /// intact.
    pub fn set_palette(&self, mode: ThemeMode, palette: Palette) -> Result<bool, RuntimeError> {
        self.edit(|theme| theme.with_palette(mode, palette))
    }
    /// Overrides one role in one mode; other values and the active mode are preserved.
    /// Returns whether the stored color changed. As with [`Palette::with_color`],
    /// the role then keeps this color instead of following its source, and roles
    /// that follow it take it; remove the override with
    /// [`Palette::with_default_color`] and [`Self::set_palette`].
    /// No automatic contrast adjustment occurs.
    ///
    /// # Errors
    /// As [`Self::set_palette`]; failure leaves state intact.
    pub fn set_color(
        &self,
        mode: ThemeMode,
        role: ColorRole,
        color: Color,
    ) -> Result<bool, RuntimeError> {
        self.edit(|theme| theme.with_color(mode, role, color))
    }
    /// Returns the owned explicit group recipe in this mode, if set.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn group_paint_override(
        &self,
        mode: ThemeMode,
        group: PaintGroup,
    ) -> Result<Option<ThemePaint>, RuntimeError> {
        self.shared.readable()?;
        Ok(self
            .shared
            .theme
            .borrow()
            .theme
            .group_paint_override(mode, group)
            .cloned())
    }
    /// Replaces the group recipe in one mode. Returns whether the stored override changed.
    ///
    /// # Errors
    /// Uses the same phase and shutdown checks as [`Self::set_palette`].
    pub fn set_group_paint(
        &self,
        mode: ThemeMode,
        group: PaintGroup,
        paint: ThemePaint,
    ) -> Result<bool, RuntimeError> {
        self.change_paint(mode, PaintTarget::Group(group), Some(paint))
    }
    /// Removes the explicit group recipe, revealing the inherited treatment. Returns whether an override existed.
    ///
    /// # Errors
    /// Uses the same phase and shutdown checks as [`Self::set_palette`].
    pub fn reset_group_paint(
        &self,
        mode: ThemeMode,
        group: PaintGroup,
    ) -> Result<bool, RuntimeError> {
        self.change_paint(mode, PaintTarget::Group(group), None)
    }
    /// Returns the owned explicit role recipe in this mode, if set.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn paint_override(
        &self,
        mode: ThemeMode,
        role: PaintRole,
    ) -> Result<Option<ThemePaint>, RuntimeError> {
        self.shared.readable()?;
        Ok(self
            .shared
            .theme
            .borrow()
            .theme
            .paint_override(mode, role)
            .cloned())
    }
    /// Replaces the role recipe in one mode. Returns whether the stored override changed.
    ///
    /// # Errors
    /// Uses the same phase and shutdown checks as [`Self::set_palette`].
    pub fn set_paint(
        &self,
        mode: ThemeMode,
        role: PaintRole,
        paint: ThemePaint,
    ) -> Result<bool, RuntimeError> {
        self.change_paint(mode, PaintTarget::Role(role), Some(paint))
    }
    /// Removes the explicit role recipe, revealing the inherited treatment. Returns whether an override existed.
    ///
    /// # Errors
    /// Uses the same phase and shutdown checks as [`Self::set_palette`].
    pub fn reset_paint(&self, mode: ThemeMode, role: PaintRole) -> Result<bool, RuntimeError> {
        self.change_paint(mode, PaintTarget::Role(role), None)
    }
    fn change_paint(
        &self,
        mode: ThemeMode,
        target: PaintTarget,
        paint: Option<ThemePaint>,
    ) -> Result<bool, RuntimeError> {
        self.edit(|theme| theme.with_override(mode, target, paint))
    }
    /// Installs the current theme with one change made by the library itself.
    fn edit(&self, change: impl FnOnce(Theme) -> Theme) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        let theme = self.shared.theme.borrow().theme.clone();
        self.set_theme(change(theme))
    }
    fn notify(&self, state: &mut State, before: Palette, paints: PaintTable) {
        if before.color(ColorRole::Background) != state.active().color(ColorRole::Background) {
            for window in self
                .shared
                .windows
                .borrow()
                .iter()
                .filter_map(Weak::upgrade)
            {
                if window.scene_background.get().is_none() {
                    window.scene_dirty.set(true);
                }
            }
        }
        state.notify(before, paints);
    }
}
impl Runtime {
    /// Returns the runtime's shared theme manager, initially dark with built-in palettes.
    /// Retain a clone in event callbacks to change modes or role overrides at runtime.
    pub fn theme(&self) -> ThemeManager {
        ThemeManager {
            shared: self.shared.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
