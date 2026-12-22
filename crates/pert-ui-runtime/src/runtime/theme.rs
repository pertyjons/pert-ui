//! UI-local color palettes, density measurements and retained dependencies.

use super::{Node, Runtime, RuntimeError, Shared};
use crate::{
    Color, Invalidation, PaintGroup, PaintRole, ReadSignal, ThemePaint, ThemeSource,
    theme::{
        metrics::{
            BUILT_IN_METRICS, DENSITY_MASK, Density, METRIC_ROLES, MetricRole, PerDensity, Spacing,
            ThemeMetrics, ThemeMode,
        },
        paint::Resolved,
        palette::{COLOR_ROLES, ColorRole, Palette},
    },
};
use std::{
    collections::{BTreeMap, HashMap},
    rc::{Rc, Weak},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PaintTarget {
    Role(PaintRole),
    Group(PaintGroup),
}

type Overrides = HashMap<PaintTarget, ThemePaint>;

fn recipe(table: &Overrides, role: PaintRole) -> ThemePaint {
    table
        .get(&PaintTarget::Role(role))
        .or_else(|| {
            role.group()
                .and_then(|group| table.get(&PaintTarget::Group(group)))
        })
        .cloned()
        .unwrap_or_else(|| ThemePaint::solid(ThemeSource::BASE))
}

type PaintTable = Rc<Vec<(ThemePaint, Resolved)>>;

struct ModePaints {
    overrides: Overrides,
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
            overrides: Overrides::new(),
            entries: Rc::new(entries),
        }
    }
    fn refresh(&mut self, before: &Palette, after: &Palette) {
        for &role in PaintRole::ALL {
            let next = recipe(&self.overrides, role);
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
    metrics: PerDensity<ThemeMetrics>,
    pub(super) metric_subscribers: BTreeMap<u64, Weak<Node>>,
    mode: ThemeMode,
    dark: Palette,
    light: Palette,
    pub(super) subscribers: BTreeMap<u64, (Weak<Node>, u64, u64)>,
    dark_paints: ModePaints,
    light_paints: ModePaints,
}
impl Default for State {
    fn default() -> Self {
        Self {
            density: Density::Standard,
            metrics: BUILT_IN_METRICS,
            metric_subscribers: BTreeMap::new(),
            mode: ThemeMode::Dark,
            dark: Palette::dark(),
            light: Palette::light(),
            subscribers: BTreeMap::new(),
            dark_paints: ModePaints::new(&Palette::dark()),
            light_paints: ModePaints::new(&Palette::light()),
        }
    }
}
impl State {
    pub(crate) fn active_metrics(&self) -> ThemeMetrics {
        *self.metrics.get(self.density)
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
        match mode {
            ThemeMode::Dark => self.dark,
            ThemeMode::Light => self.light,
        }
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
/// state exceptions. Editing an inactive mode schedules no presentation work.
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
        Ok(*self.shared.theme.borrow().metrics.get(density))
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
    /// Replaces one density's validated metrics. Inactive presets schedule no work.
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
        self.shared.writable()?;
        let mut state = self.shared.theme.borrow_mut();
        if *state.metrics.get(density) == metrics {
            return Ok(false);
        }
        let before = state.active_metrics();
        *state.metrics.get_mut(density) = metrics;
        state.notify_metrics(before, false);
        let active = state.density == density;
        drop(state);
        if active {
            self.shared.settings_signals.metrics.publish(metrics);
        }
        Ok(true)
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
        self.shared.writable()?;
        let mut state = self.shared.theme.borrow_mut();
        if state.palette(mode) == palette {
            return Ok(false);
        }
        let before = state.palette(mode);
        let paints = state.paints();
        match mode {
            ThemeMode::Dark => state.dark = palette,
            ThemeMode::Light => state.light = palette,
        }
        state.mode_paints_mut(mode).refresh(&before, &palette);
        if mode == state.mode {
            self.notify(&mut state, before, paints);
            drop(state);
            self.shared.settings_signals.palette.publish(palette);
        }
        Ok(true)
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
        self.set_palette(mode, self.palette(mode)?.with_color(role, color))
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
            .mode_paints(mode)
            .overrides
            .get(&PaintTarget::Group(group))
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
            .mode_paints(mode)
            .overrides
            .get(&PaintTarget::Role(role))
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
        self.shared.writable()?;
        let mut state = self.shared.theme.borrow_mut();
        let palette = state.palette(mode);
        let previous = state.paints();
        let table = &mut state.mode_paints_mut(mode).overrides;
        if table.get(&target) == paint.as_ref() {
            return Ok(false);
        }
        if let Some(paint) = paint {
            table.insert(target, paint);
        } else {
            table.remove(&target);
        }
        state.mode_paints_mut(mode).refresh(&palette, &palette);
        if state.mode == mode {
            state.notify(palette, previous);
        }
        Ok(true)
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
                window.scene_dirty.set(true);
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
