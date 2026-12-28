//! UI-local color palettes, density measurements and retained dependencies.

use super::{Runtime, RuntimeError, Shared, settings::SettingsSignals};
use crate::{
    Color, Invalidation, PaintGroup, PaintRole, ReadSignal, Theme, ThemePaint, ThemeSource,
    signal::Observed,
    theme::{
        metrics::{DENSITY_MASK, Density, MetricRole, PerMode, Spacing, ThemeMetrics, ThemeMode},
        paint::Resolved,
        palette::{ColorRole, Palette},
        value::{Overrides, PaintTarget},
    },
};
use std::rc::Rc;

/// One mode's recipes, resolved against its palette.
#[derive(Clone)]
pub(crate) struct Paints(Rc<Vec<(ThemePaint, Resolved)>>);
impl Paints {
    fn new(palette: &Palette) -> Self {
        let flat = |role: &PaintRole| {
            (
                ThemePaint::solid(ThemeSource::BASE),
                Resolved::Solid(palette.color(role.base())),
            )
        };
        Self(Rc::new(PaintRole::ALL.iter().map(flat).collect()))
    }
    fn refresh(&mut self, overrides: &Overrides, before: &Palette, after: &Palette) {
        for &role in PaintRole::ALL {
            let next = overrides.recipe(role);
            let (previous, prepared) = &self.0[role as usize];
            if previous == &next && !next.colors_changed(role, before, after) {
                continue;
            }
            let resolved = next.resolve_with(role, after, Some(prepared));
            Rc::make_mut(&mut self.0)[role as usize] = (next, resolved);
        }
    }
    pub(crate) fn resolved(&self, role: PaintRole) -> &Resolved {
        &self.0[role as usize].1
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
    density: Density,
    mode: ThemeMode,
    theme: Theme,
    paints: PerMode<Paints>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            density: Density::Standard,
            mode: ThemeMode::Dark,
            theme: Theme::default(),
            paints: PerMode {
                dark: Paints::new(&Palette::dark()),
                light: Paints::new(&Palette::light()),
            },
        }
    }
}
impl State {
    pub(super) fn density(&self) -> Density {
        self.density
    }
    pub(super) fn metrics(&self) -> ThemeMetrics {
        self.theme.metrics(self.density)
    }
    pub(super) fn palette(&self) -> Palette {
        self.theme.palette(self.mode)
    }
    /// What the selected mode and density show.
    pub(super) fn look(&self) -> Look {
        Look {
            density: self.density,
            metrics: self.metrics(),
            palette: self.palette(),
            paints: self.paints.get(self.mode).clone(),
        }
    }
}

/// The part of the theme that components draw and measure with.
#[derive(Clone)]
pub(crate) struct Look {
    pub(crate) density: Density,
    pub(crate) metrics: ThemeMetrics,
    pub(crate) palette: Palette,
    pub(crate) paints: Paints,
}

/// The bits of those `roles` that `changed` names.
fn mask<R: Copy>(roles: &[R], changed: impl Fn(R) -> bool, bit: fn(R) -> u64) -> u64 {
    let changed = roles.iter().filter(|role| changed(**role));
    changed.fold(0, |mask, role| mask | bit(*role))
}
impl Shared {
    /// Refreshes the components that read something the change from `before` to
    /// `after` gave a new value.
    fn look_changed(&self, before: &Look, after: &Look) {
        if before.palette.color(ColorRole::Background) != after.palette.color(ColorRole::Background)
        {
            for window in self.windows.live() {
                if window.scene_background.get().is_none() {
                    window.scene_dirty.set(true);
                }
            }
        }
        let colors = mask(
            ColorRole::ALL,
            |role| before.palette.color(role) != after.palette.color(role),
            ColorRole::mask,
        );
        let paints = mask(
            PaintRole::ALL,
            |role| before.paints.0[role as usize] != after.paints.0[role as usize],
            PaintRole::mask,
        );
        if colors | paints != 0 {
            self.invalidate_readers(|node| {
                let reads = node.reads.paint.borrow();
                let stale = reads.colors.has(colors) || reads.paints.has(paints);
                stale.then_some(Invalidation::Paint)
            });
        }
        let metrics = mask(
            MetricRole::ALL,
            |role| before.metrics.metric(role) != after.metrics.metric(role),
            MetricRole::mask,
        );
        let density = before.density != after.density;
        let metrics = metrics | if density { DENSITY_MASK } else { 0 };
        if metrics != 0 {
            self.invalidate_moved(|reads| {
                reads.affected(|layout| &layout.metrics, |paint| &paint.metrics, metrics)
            });
        }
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
/// Mutations compare fixed-size token arrays and visit the mounted components on
/// the UI thread.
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
    fn read<R>(&self, read: impl FnOnce(&State) -> R) -> Result<R, RuntimeError> {
        self.shared.readable()?;
        Ok(read(&self.shared.theme.borrow()))
    }
    fn observe<T: PartialEq>(
        &self,
        observed: impl FnOnce(&SettingsSignals) -> &Observed<T>,
        read: impl FnOnce(&State) -> T,
    ) -> Result<ReadSignal<T>, RuntimeError> {
        observed(&self.shared.settings_signals)
            .read(&self.shared, || read(&self.shared.theme.borrow()))
    }
    /// Makes one change, which tells whether there was one, and refreshes what
    /// it reached. The one way the theme, its mode and its density change.
    fn change(&self, change: impl FnOnce(&mut State) -> bool) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        let mut state = self.shared.theme.borrow_mut();
        let before = state.look();
        if !change(&mut state) {
            return Ok(false);
        }
        let after = state.look();
        drop(state);
        self.shared.look_changed(&before, &after);
        let state = self.shared.theme.borrow();
        let signals = &self.shared.settings_signals;
        signals.palette.publish(|| after.palette);
        signals.metrics.publish(|| after.metrics);
        signals.density.publish(|| state.density);
        signals.theme_mode.publish(|| state.mode);
        signals.theme.publish(|| state.theme.clone());
        Ok(true)
    }
    /// Copies the installed theme without subscribing: both palettes, the surface
    /// recipes and every density's measurements.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn theme(&self) -> Result<Theme, RuntimeError> {
        self.read(|state| state.theme.clone())
    }
    /// Replaces the whole theme in one step, keeping the selected mode and
    /// density. Returns whether anything stored changed; [`Theme::default`]
    /// restores the built-in look.
    ///
    /// No frame shows a mixture of the two themes. Only the readers of values that
    /// differ in the active mode and density are laid out or drawn again, as with
    /// the narrower setters; differences elsewhere reach only observers of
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
        self.change(|state| {
            if state.theme == theme {
                return false;
            }
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                state.paints.get_mut(mode).refresh(
                    theme.overrides(mode),
                    &state.theme.palette(mode),
                    &theme.palette(mode),
                );
            }
            state.theme = theme;
            true
        })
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
        self.observe(|signals| &signals.theme, |state| state.theme.clone())
    }
    /// Current density, independent of dark/light.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn density(&self) -> Result<Density, RuntimeError> {
        self.read(|state| state.density)
    }
    /// Copies one density's metrics without subscribing.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn metrics(&self, density: Density) -> Result<ThemeMetrics, RuntimeError> {
        self.read(|state| state.theme.metrics(density))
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
        self.change(|state| std::mem::replace(&mut state.density, density) != density)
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
        self.observe(|signals| &signals.density, |state| state.density)
    }
    /// Observes the complete metrics of the active density, including edits and
    /// density switches. Editors can derive numeric readouts from this signal.
    /// Ordinary components subscribe to individual roles through their paint or
    /// measurement context. The signal is allocated only when observed.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn metrics_binding(&self) -> Result<ReadSignal<ThemeMetrics>, RuntimeError> {
        self.observe(|signals| &signals.metrics, |state| state.metrics())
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
        self.read(|state| state.mode)
    }
    /// Copies a mode's palette without subscribing.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn palette(&self, mode: ThemeMode) -> Result<Palette, RuntimeError> {
        self.read(|state| state.theme.palette(mode))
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
        self.change(|state| std::mem::replace(&mut state.mode, mode) != mode)
    }
    /// Observes the selected color mode as a read-only signal that every
    /// change through [`Self::set_mode`], including one made by
    /// [`Runtime::restore_workspace`], updates. Sharing, cost and
    /// invalidation follow [`Self::density_binding`].
    ///
    /// # Errors
    /// Returns `Closed` after shutdown.
    pub fn mode_binding(&self) -> Result<ReadSignal<ThemeMode>, RuntimeError> {
        self.observe(|signals| &signals.theme_mode, |state| state.mode)
    }
    /// Observes the active palette after mode switches, seed changes and individual
    /// color overrides. Editors can derive color readouts or swatches from this
    /// signal. Ordinary painters track individual roles through [`crate::Painter::color`].
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn palette_binding(&self) -> Result<ReadSignal<Palette>, RuntimeError> {
        self.observe(|signals| &signals.palette, |state| state.palette())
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
        self.read(|state| state.theme.group_paint_override(mode, group).cloned())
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
        self.read(|state| state.theme.paint_override(mode, role).cloned())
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
        self.set_theme(change(self.theme()?))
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
