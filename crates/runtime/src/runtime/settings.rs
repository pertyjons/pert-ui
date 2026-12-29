//! User-controlled presentation scale, independent of theme and native DPI.
use super::*;
pub use crate::UiZoom;
use crate::signal::Observed;

/// Whether components may run decorative or continuous animation.
///
/// This is a user preference that a host typically takes from its operating
/// system or its own settings; the library neither detects nor persists it, and
/// it is not part of the workspace document. It governs presentation a component
/// chooses, such as an indeterminate sweep. It does not throttle
/// [`UpdateContext::animate`], live data, caret blinking or timed dismissal,
/// which carry information rather than decoration.
///
/// Component authors read it with [`UpdateContext::motion`] and, when it is
/// [`Reduced`](Self::Reduced), present the same state without movement and
/// without requesting frames.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MotionPreference {
    /// Animation is welcome. The default.
    #[default]
    Full,
    /// Present state without decorative movement. Built-in activity indicators
    /// become still and schedule nothing.
    Reduced,
}

/// Text coverage strategy for this runtime.
///
/// [`PhaseLine`](Self::PhaseLine) is the default: it rasterizes glyphs for
/// their quarter-pixel horizontal physical phase while snapping vertical
/// baselines to whole physical pixels, which may use additional UI-thread
/// raster work and cache memory during fractional horizontal scrolling.
/// [`LineMask`](Self::LineMask) reuses a single prepared mask per text run
/// while still snapping vertical baselines to whole physical pixels on
/// fractional origin changes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TextRenderingMode {
    /// Reuse one prepared coverage mask per text run, snapped vertically to
    /// whole physical pixels while keeping exact horizontal coordinates.
    LineMask,
    /// Rasterize glyphs for their quarter-pixel horizontal physical phase while
    /// snapping vertical baselines to whole physical pixels, then composite
    /// adjacent glyphs of one brush into an integer-aligned run mask before
    /// drawing. This is the default; a phase mask that exceeds raster limits
    /// falls back to the already prepared line mask for that paint.
    #[default]
    PhaseLine,
}

/// The observers of the theme and the default fonts.
#[derive(Default)]
pub(crate) struct SettingsSignals {
    pub(super) theme_mode: Observed<crate::ThemeMode>,
    pub(super) density: Observed<crate::Density>,
    pub(super) metrics: Observed<crate::ThemeMetrics>,
    pub(super) palette: Observed<crate::Palette>,
    pub(super) theme: Observed<crate::Theme>,
    /// By [`crate::FontRole`].
    pub(super) default_fonts:
        [Observed<Option<crate::FontFamilyId>>; crate::text::FONT_ROLES.len()],
}

/// Shared UI-thread presentation settings for one runtime, obtained from
/// [`Runtime::ui_settings`]. Clones share the preference, with no global state,
/// file persistence or worker/callback-safe endpoint. Hosts own persistence if desired.
/// Setters follow the same lifecycle restrictions as theme and signal writes.
#[derive(Clone)]
#[must_use]
pub struct UiSettings {
    shared: Rc<Shared>,
}

/// Shows no settings: they are read through the handle, which fails after
/// shutdown.
impl std::fmt::Debug for UiSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiSettings").finish_non_exhaustive()
    }
}
impl UiSettings {
    pub(crate) fn from_shared(shared: Rc<Shared>) -> Self {
        Self { shared }
    }
    /// Returns the current text coverage strategy, initially
    /// [`TextRenderingMode::PhaseLine`]. The choice belongs to this runtime and
    /// is not persisted by the library.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn text_rendering(&self) -> Result<TextRenderingMode, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.text_rendering.get())
    }

    /// Selects a text coverage strategy. Returns false when unchanged. The
    /// next paint refreshes text commands without remeasuring text or changing
    /// caret and selection geometry. [`TextRenderingMode::PhaseLine`] (the
    /// default) may re-composite when text changes its horizontal fractional
    /// physical-pixel position.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Runtime, TextRenderingMode};
    /// # fn main() -> Result<(), pert_ui::RuntimeError> {
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let settings = ui.ui_settings();
    /// assert_eq!(settings.text_rendering()?, TextRenderingMode::PhaseLine);
    /// assert!(settings.set_text_rendering(TextRenderingMode::LineMask)?);
    /// assert!(!settings.set_text_rendering(TextRenderingMode::LineMask)?);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// Rejects writes in update, layout, paint, inspection or delivery, and
    /// after shutdown, leaving the current mode unchanged.
    pub fn set_text_rendering(&self, mode: TextRenderingMode) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        let changed = self.shared.text_rendering.set(mode);
        if changed {
            self.shared.damage_scenes();
        }
        Ok(changed)
    }

    /// Observes the runtime's text strategy for settings controls. No polling
    /// or repaint is scheduled while the value is unchanged.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn text_rendering_binding(&self) -> Result<ReadSignal<TextRenderingMode>, RuntimeError> {
        self.shared.text_rendering.binding(&self.shared)
    }
    /// Current user zoom, independent of DPI.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn zoom(&self) -> Result<UiZoom, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.zoom.get())
    }
    /// Changes zoom without resizing the native window. Returns false for a no-op.
    /// The effective viewport changes immediately; the next flush cancels active
    /// component gestures before layout, retaining physical key state and focus.
    /// Visible components refresh once; hidden components retain pending dirtiness.
    /// No timer or implicit zoom shortcut is installed.
    /// Zooming never makes a font size too large to prepare, but the raster-side
    /// and coverage limits of [`TextLimit`](crate::TextLimit) scale with zoom: text
    /// that fits at the old zoom, such as a long unwrapped label, can fail the next
    /// flush with [`TextError::TooLarge`](crate::TextError::TooLarge) after this
    /// returns `Ok`. See [`UiZoom`].
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; and
    /// [`RuntimeError::Geometry`] when a window's zoomed viewport is not valid geometry.
    /// Either leaves the preference and viewport unchanged.
    pub fn set_zoom(&self, zoom: UiZoom) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        if self.shared.zoom.get() == zoom {
            return Ok(false);
        }
        let windows = self
            .shared
            .windows
            .live()
            .into_iter()
            .map(|window| {
                effective(window.native_viewport.get(), zoom).map(|viewport| (window, viewport))
            })
            .collect::<Result<Vec<_>, _>>()?;
        for (window, viewport) in windows {
            window.change_viewport(viewport);
        }
        Ok(self.shared.zoom.set(zoom))
    }
    /// Observes the user zoom: a read-only signal that every change through
    /// [`Self::set_zoom`], including one made by
    /// [`Runtime::restore_workspace`], updates.
    ///
    /// A component reading it in `update` is invalidated when the zoom
    /// changes, like any signal; a menu row can mark the current preset
    /// without polling. Clones and later calls share one signal while any of
    /// them is alive, and the runtime publishes nothing while none is.
    ///
    /// # Errors
    /// Returns `Closed` after shutdown.
    pub fn zoom_binding(&self) -> Result<ReadSignal<UiZoom>, RuntimeError> {
        self.shared.zoom.binding(&self.shared)
    }
    /// Current motion preference, [`MotionPreference::Full`] unless set.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn motion(&self) -> Result<MotionPreference, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.motion.get())
    }
    /// Changes the motion preference. Returns false for a no-op.
    ///
    /// Only components whose last update read [`UpdateContext::motion`] are
    /// invalidated, for paint; hidden ones keep the dirtiness until shown. An
    /// animation that a component stops requesting leaves no deadline behind,
    /// and one it resumes starts from the runtime's clock. No timer is installed.
    ///
    /// # Errors
    /// Returns `Closed` after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` from inside that phase.
    pub fn set_motion(&self, motion: MotionPreference) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        let changed = self.shared.motion.set(motion);
        if changed {
            self.shared.invalidate_readers(|node| {
                let reads = node.reads.update.motion.get();
                reads.then_some(Invalidation::Paint)
            });
        }
        Ok(changed)
    }
    /// Observes the motion preference as a read-only signal that
    /// [`Self::set_motion`] updates, for application chrome such as a settings
    /// row. Components that adapt their own animation read
    /// [`UpdateContext::motion`] instead. Sharing and cost follow
    /// [`Self::zoom_binding`].
    ///
    /// # Errors
    /// Returns `Closed` after shutdown.
    pub fn motion_binding(&self) -> Result<ReadSignal<MotionPreference>, RuntimeError> {
        self.shared.motion.binding(&self.shared)
    }
    /// The installed table of library strings, [`UiStrings::english`](crate::UiStrings::english)
    /// unless replaced.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn strings(&self) -> Result<crate::UiStrings, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.strings.get())
    }
    /// Installs a table of library strings. Returns false when it equals the
    /// installed one.
    ///
    /// Built-in components read the table in their update through
    /// [`UpdateContext::strings`], so exactly the components that show one of
    /// its strings are invalidated for layout; hidden ones keep the dirtiness
    /// until shown. Nothing polls, and the table is not part of the workspace
    /// document. Text an application gave a component itself, such as a
    /// dialog's cancel label, is not replaced.
    ///
    /// # Errors
    /// Rejects writes during update, layout, paint, inspection or delivery, or
    /// after shutdown, leaving the installed table unchanged.
    pub fn set_strings(&self, strings: crate::UiStrings) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        Ok(self.shared.strings.set(strings))
    }
    /// Observes the table of library strings as a read-only signal that
    /// [`Self::set_strings`] updates, for application chrome such as a language
    /// menu. Components read [`UpdateContext::strings`] instead. Sharing and
    /// cost follow [`Self::zoom_binding`].
    ///
    /// # Errors
    /// Returns `Closed` after shutdown.
    pub fn strings_binding(&self) -> Result<ReadSignal<crate::UiStrings>, RuntimeError> {
        self.shared.strings.binding(&self.shared)
    }
    /// Clones the currently installed string table without checking whether
    /// the runtime has shut down.
    pub fn current_strings(&self) -> crate::UiStrings {
        self.shared.strings.get()
    }
    /// Returns `configured`, or a [`TextSource`](crate::TextSource) following
    /// `role` in the installed string table with its current text as initial
    /// content until the first update read.
    pub fn library_text(
        &self,
        configured: Option<crate::TextSource>,
        role: crate::StringRole,
    ) -> crate::TextSource {
        library_text(&self.shared, configured, role)
    }
    /// A binding to one role's text in the installed string table, for retained
    /// items that take their label from a signal. Returns `None` when a derived
    /// binding cannot be created in the current phase (for example during
    /// layout).
    #[must_use]
    pub fn string_binding(&self, role: crate::StringRole) -> Option<ReadSignal<String>> {
        string_signal(&self.shared, role)
    }
    /// Current development overlay.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown.
    pub fn debug_overlay(&self) -> Result<crate::DebugOverlay, RuntimeError> {
        self.shared.readable()?;
        Ok(self.shared.overlay.get())
    }
    /// Selects the development overlay from an event callback, with the contract
    /// of [`Runtime::set_debug_overlay`]. Returns false for a no-op.
    ///
    /// # Errors
    /// Returns `Closed` after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` from inside that phase.
    pub fn set_debug_overlay(&self, overlay: crate::DebugOverlay) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        Ok(self.shared.set_overlay(overlay))
    }
    /// Observes the development overlay as a read-only signal that this
    /// handle's [`Self::set_debug_overlay`] and
    /// [`Runtime::set_debug_overlay`] update. Sharing and cost follow
    /// [`Self::zoom_binding`].
    ///
    /// # Errors
    /// Returns `Closed` after shutdown.
    pub fn debug_overlay_binding(&self) -> Result<ReadSignal<crate::DebugOverlay>, RuntimeError> {
        self.shared.overlay.binding(&self.shared)
    }
}
pub(super) fn effective(
    native: crate::Viewport,
    zoom: UiZoom,
) -> Result<crate::Viewport, RuntimeError> {
    let factor = zoom.get();
    crate::Viewport::new(
        (f64::from(native.width()) / factor) as f32,
        (f64::from(native.height()) / factor) as f32,
        native.scale() * factor,
    )
    .and_then(|viewport| viewport.with_physical(native.physical()))
    .map_err(RuntimeError::from)
}
impl native_windows::WindowShared {
    pub(super) fn change_viewport(&self, viewport: crate::Viewport) {
        let previous = self.viewport.replace(viewport);
        if previous == viewport {
            return;
        }
        if self.geometry_change.get().is_none() {
            self.geometry_change.set(Some(previous.scale()));
        }
        self.scene_dirty.set(true);
        self.layout_pending.set(true);
    }
}
impl Runtime {
    /// Shared presentation settings. Default zoom is 100%, independent of theme/DPI.
    pub fn ui_settings(&self) -> UiSettings {
        UiSettings {
            shared: self.shared.clone(),
        }
    }
    /// Effective logical UI extent and physical pixels per logical UI pixel,
    /// including user zoom. Custom hosts use its scale for pointer/pixel-wheel
    /// conversion, and supply unzoomed native geometry to `set_viewport`.
    #[must_use]
    pub fn viewport(&self) -> crate::Viewport {
        self.window.shared.viewport.get()
    }
    pub(super) fn native_viewport(&self, native: crate::Viewport) -> Result<(), RuntimeError> {
        let viewport = effective(native, self.shared.zoom.get())?;
        self.window.shared.native_viewport.set(native);
        self.window.shared.change_viewport(viewport);
        Ok(())
    }
    pub(super) fn geometry_pending(&self) -> bool {
        self.window.shared.geometry_change.get().is_some()
            || self.window.shared.theme_geometry_change.get()
    }
    pub(super) fn apply_geometry_change(&mut self) -> Result<(), RuntimeError> {
        let previous_scale = self.window.shared.geometry_change.take();
        let theme_changed = self.window.shared.theme_geometry_change.replace(false);
        if previous_scale.is_none() && !theme_changed {
            return Ok(());
        }
        let window = self.window.shared.clone();
        let held = self.keyboard.pressed().next().is_some();
        let mut targets: std::collections::BTreeSet<u64> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.node.in_window(&window))
            .filter(|(_, entry)| entry.node.gestures.any(|_| true))
            .map(|(&serial, _)| serial)
            .collect();
        targets.extend(window.capture.get());
        targets.extend(window.focused_serial().filter(|_| held));
        // Cancel actual owners once, even when zoom and density coalesce. Idle
        // focused or hovered components keep their local state and keyboard focus.
        for serial in targets {
            if let Some(entry) = self.entries.get_mut(&serial) {
                entry.cancel_input();
                entry.node.invalidate(Invalidation::Paint);
            }
        }
        // Cancellation callbacks may legally adjust presentation settings. Fold
        // those writes into this transition using its earliest coordinate scale.
        let callback_scale = window.geometry_change.take();
        window.theme_geometry_change.set(false);
        let Some(previous_scale) = previous_scale.or(callback_scale) else {
            return Ok(());
        };
        let point = window.pointer_position.get();
        let target = self.window.pointer_target.take();
        let leave = target.zip(point).map(|(target, point)| {
            let leave = crate::PointerEvent::new(point, crate::PointerKind::Leave);
            self.deliver_pointer_to(target.0.serial, leave)
        });
        // Finish coordinate cleanup even if Leave failed, and coalesce any
        // settings changed by that callback before the single reprojection.
        window.geometry_change.set(None);
        window.theme_geometry_change.set(false);
        let scale = window.viewport.get().scale();
        let project = |value: f32| (f64::from(value) * previous_scale / scale) as f32;
        let point =
            point.and_then(|point| crate::Point::new(project(point.x()), project(point.y())).ok());
        window.pointer_position.set(point);
        self.invalidate_extent_readers(previous_scale != scale);
        leave.transpose()?;
        Ok(())
    }
    /// Invalidates what a change of the window extent can change: everything if
    /// the scale changed too. At an unchanged scale, layout follows from the
    /// roots' new constraints: retained measurements are keyed by constraints and
    /// arrangement by size and clip. Beyond that, only explicit readers of the
    /// extent and the surfaces placed against the window depend on it.
    fn invalidate_extent_readers(&self, rescaled: bool) {
        self.shared.invalidate_readers(|node| {
            if !node.in_window(&self.window.shared) {
                return None;
            }
            let reads = &node.reads;
            if rescaled
                || reads.layout_viewport.get()
                || reads.update.viewport.get()
                || self.surface_kind(node.serial).is_some()
            {
                Some(Invalidation::Layout)
            } else {
                let drawn = reads.paint.borrow().viewport.get();
                drawn.then_some(Invalidation::Paint)
            }
        });
    }
}
impl UpdateContext {
    /// Shared UI-thread presentation settings; constructing this handle
    /// subscribes nothing. Use [`Self::strings`] to track texts during update.
    pub fn ui_settings(&self) -> UiSettings {
        UiSettings {
            shared: self.node.shared.clone(),
        }
    }

    /// The user's motion preference, subscribing this component to its changes.
    ///
    /// A change invalidates the component for paint, so its next update sees the
    /// new value and can start or stop requesting [`animate`](Self::animate).
    /// The subscription lasts until an update that does not call this: a
    /// component whose last update did not read the preference is not
    /// invalidated by it.
    #[must_use]
    pub fn motion(&self) -> MotionPreference {
        self.node.reads.update.motion.set(true);
        self.node.shared.motion.get()
    }
    /// The installed table of library strings, subscribing this component to
    /// its replacement.
    ///
    /// [`UiSettings::set_strings`] invalidates the component for layout, so its
    /// next update reads the new texts; the subscription lasts until an update
    /// that does not call this. A built-in component reads the table here and
    /// keeps the texts it needs for layout, paint, inspection and events. A
    /// custom component can do the same for its own use of library words.
    ///
    /// # Errors
    /// Returns `Closed` after shutdown or `BorrowConflict` for a read during the
    /// table's publication.
    pub fn strings(&mut self) -> Result<crate::UiStrings, RuntimeError> {
        let shared = self.node.shared.clone();
        let signal = shared.strings.binding(&shared)?;
        let strings = self.read(&signal)?;
        // The setting's signal lives only while someone holds it; this
        // component holds it until its next update releases its subscriptions.
        self.subscriptions
            .push(crate::signal::Subscription::keep_alive(signal));
        Ok(strings)
    }
    /// Current application zoom. Every zoom change invalidates visible components,
    /// so readouts refresh without polling. This does not include native DPI.
    #[must_use]
    pub fn ui_zoom(&self) -> UiZoom {
        self.node.shared.zoom.get()
    }
}
impl EventContext {
    /// Shared UI-thread presentation settings for constructing initial parts
    /// or changing preferences from an event. Clones share the same runtime.
    pub fn ui_settings(&self) -> UiSettings {
        UiSettings {
            shared: self.node.shared.clone(),
        }
    }

    /// The installed table of library strings, for text a component produces
    /// in an event, such as a refusal message. It subscribes nothing; text a
    /// component shows should be read in update through
    /// [`UpdateContext::strings`].
    pub fn strings(&self) -> crate::UiStrings {
        self.node.shared.strings.get()
    }
}

/// A binding to one role's text in the installed table, for retained rows
/// such as menu items that take their label from a signal. `None` when it
/// cannot be derived in the current phase, such as during layout; the caller
/// then keeps its constructor text.
pub(crate) fn string_signal(
    shared: &Rc<Shared>,
    role: crate::StringRole,
) -> Option<ReadSignal<String>> {
    let strings = shared.strings.binding(shared).ok()?;
    strings.map(move |table| table.text(role).to_owned()).ok()
}

/// The application's `configured` text, or the library text for `role`,
/// following the installed table and showing its current text until the
/// first read.
pub(crate) fn library_text(
    shared: &Rc<Shared>,
    configured: Option<crate::TextSource>,
    role: crate::StringRole,
) -> crate::TextSource {
    configured.unwrap_or_else(|| {
        crate::TextSource::library(role, shared.strings.borrow().text(role).to_owned())
    })
}
