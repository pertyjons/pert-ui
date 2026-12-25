//! Profiling, development validation and the debug overlay.

use super::{Runtime, error::RuntimeError, node::WidgetId};
#[cfg(debug_assertions)]
use super::{flush::FlushReport, overlay};
use std::rc::Rc;
#[cfg(debug_assertions)]
use std::rc::Weak;

impl Runtime {
    pub(super) fn profile_target(
        &self,
        id: &WidgetId,
        operation: crate::ProfileOperation,
    ) -> Option<crate::tooling::profiling::Span> {
        if let Some(entry) = self.entries.get(&id.0.serial)
            && Rc::ptr_eq(&entry.node, &id.0)
        {
            self.shared
                .profiler
                .span(operation, Some(id.0.serial), &entry.key)
        } else {
            self.shared.profiler.span(operation, None, "")
        }
    }

    /// Enables/disables UI elapsed-time profiling, off by default. Pausing retains
    /// aggregates but discards in-flight scopes. Adds no scheduled work. Timing
    /// includes waiting/preemption; it is not CPU percentage or GPU execution time.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase.
    pub fn set_profiling(&self, enabled: bool) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        self.shared.profiler.enable(enabled);
        Ok(())
    }

    /// Returns bounded owned timing data without scheduling work or measuring the
    /// snapshot itself. Only completed scopes are included; see `ProfileSnapshot`.
    #[must_use]
    pub fn profile(&self) -> crate::ProfileSnapshot {
        self.shared.profiler.snapshot()
    }

    /// Clears timing aggregates, recent samples and in-flight scopes, preserving enablement.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase.
    pub fn clear_profile(&self) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        self.shared.profiler.clear();
        Ok(())
    }

    /// Returns the latest development errors and per-component marker data.
    ///
    /// Automatically populated after changed components are flushed, regardless
    /// of diagnostic history mode. No callbacks or validation run when reading
    /// this report. Default release builds always return a disabled empty report.
    ///
    /// Geometry is validated only for a native window whose latest layout ran
    /// with a viewport that has width and height: content flushed before the
    /// first [`set_viewport`](Self::set_viewport), or laid out while a window's
    /// viewport has no area, reports no bounds, clip, padding-exceeding-bounds,
    /// hit-area, parent or overlap issue, and the overlay draws no boxes for it. An empty report
    /// then says nothing about that geometry. Until the next layout after a
    /// viewport change, the report keeps the last validation and is
    /// [`pending`](crate::ValidationReport::pending), which covers every
    /// window: a validation run while another window's layout is pending
    /// leaves that window's geometry unchecked, and an issue it had is not
    /// logged again when it reappears. Rules that do not depend on
    /// geometry, such as keys, colors and shortcuts, apply in every window.
    #[must_use]
    pub fn validation_report(&self) -> crate::ValidationReport {
        #[cfg(debug_assertions)]
        {
            // Pending in any window: validation is application-wide.
            let pending = self
                .shared
                .windows
                .borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .any(|window| !window.pending.borrow().is_empty() || window.layout_pending.get());
            self.validator.report(pending)
        }
        #[cfg(not(debug_assertions))]
        {
            crate::ValidationReport::default()
        }
    }

    /// Enables or disables bounded event-history recording.
    ///
    /// Defaults to Off. Changing mode schedules no work and draws nothing; see
    /// [`set_debug_overlay`](Self::set_debug_overlay) for drawing. Off stops
    /// recording but retains existing history until explicitly cleared or the
    /// runtime is dropped.
    pub fn set_debug_mode(&self, mode: crate::DebugMode) {
        let mut history = self.shared.history.borrow_mut();
        if history.mode != mode {
            history.mode = mode;
            history.generation = history.generation.saturating_add(1);
        }
    }

    /// Selects the development drawing [`paint`](Self::paint) appends to every
    /// window's scene. Defaults to [`DebugOverlay::Off`](crate::DebugOverlay::Off).
    ///
    /// A changed setting marks each window's scene for one repaint and schedules
    /// nothing else; setting the current value does nothing. While an overlay is
    /// on, a completed validation pass that changes what it shows marks the scene
    /// again, and nothing else does, so stable issues cost no frames. The setting
    /// is accepted in every build, but only builds with `debug_assertions` have
    /// validation data to draw.
    pub fn set_debug_overlay(&self, overlay: crate::DebugOverlay) {
        if self.shared.overlay.replace(overlay) != overlay {
            self.shared.damage_scenes();
            self.shared.settings_signals.debug_overlay.publish(overlay);
        }
    }

    /// The current development overlay setting.
    #[must_use]
    pub fn debug_overlay(&self) -> crate::DebugOverlay {
        self.shared.overlay.get()
    }

    /// Refreshes development validation outside a flush.
    ///
    /// Inside a flush (a component's requested move, children, removal, or a
    /// nested flush) the tree is between arrangements: moved, added or removed
    /// components and their siblings still carry the previous pass's bounds, so
    /// a pass then would log transient issues. The validator stays dirty and the
    /// outermost flush validates once it has settled, or after it failed.
    #[cfg(debug_assertions)]
    pub(super) fn refresh_validation(&mut self) {
        if self.flush_state.depth.get() == 0 {
            self.refresh_validation_now();
        }
    }

    /// Validates after an outermost flush that failed before it settled, so the
    /// failure's own issues (an update limit, a duplicate key a component
    /// requested) are reported. A nested flush leaves this to the outermost one.
    #[cfg(debug_assertions)]
    pub(super) fn validate_failed_flush(&mut self, result: &Result<FlushReport, RuntimeError>) {
        if result.is_err() {
            self.refresh_validation();
        }
    }

    /// Refreshes development validation and requests the one repaint an active
    /// overlay needs when the pass changed what it shows.
    #[cfg(debug_assertions)]
    pub(super) fn refresh_validation_now(&mut self) {
        // Geometry is validated where it is current and has area: the window's
        // latest layout ran against its present viewport, which is not empty.
        let measured = self
            .shared
            .windows
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|window| {
                let viewport = window.viewport.get();
                viewport.width() > 0.0 && viewport.height() > 0.0 && !window.layout_pending.get()
            })
            .map(|window| window.serial)
            .collect();
        self.validator.set_measured(measured);
        let refreshed = self.validator.refresh();
        let damaged = match self.shared.overlay.get() {
            crate::DebugOverlay::Off => false,
            crate::DebugOverlay::Issues => refreshed.markers_changed,
            crate::DebugOverlay::Boxes => refreshed.ran,
        };
        if damaged {
            self.shared.damage_scenes();
        }
    }

    /// Appends the selected development overlay for the current window.
    #[cfg(debug_assertions)]
    pub(super) fn compose_overlay(&self, scene: &mut crate::DisplayList) {
        let window = self.window.shared.serial;
        let viewport = scene.viewport();
        match self.shared.overlay.get() {
            crate::DebugOverlay::Off => {}
            crate::DebugOverlay::Issues => overlay::issues(
                scene.commands_mut(),
                viewport,
                // A marker whose component is gone belongs to no window any
                // more; every window counts it rather than none.
                self.validator
                    .markers()
                    .filter(|(owner, _)| owner.is_none_or(|owner| owner == window))
                    .map(|(_, marker)| marker),
                Self::MAX_OVERLAY_MARKERS,
            ),
            crate::DebugOverlay::Boxes => overlay::boxes(
                scene.commands_mut(),
                viewport,
                self.validator.boxes(window),
                Self::MAX_OVERLAY_BOXES,
            ),
        }
    }
}
