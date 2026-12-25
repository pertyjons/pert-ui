//! Composition of the retained drawing caches into a window scene.
use super::*;
use placement::Composition;

mod placement;

impl Runtime {
    /// Composes cached drawing in root mount order and child presentation order.
    ///
    /// Only successfully updated components record again. Scene composition copies
    /// commands but never re-runs unchanged components' paint callbacks. The desktop
    /// adapter calls this after flushing updates. No timers or GPU work occur here.
    ///
    /// Queued derived bindings are evaluated before checking for pending
    /// updates. An unchanged result leaves the drawing cache reusable.
    ///
    /// The scene carries what can produce pixels. A component whose effective clip
    /// has no area, such as an item scrolled out of a list, contributes no command
    /// and no coverage resource, and neither does an individual command that its
    /// clip removes; the cost of a composition follows the content on screen rather
    /// than the content mounted. Such a component is still retained, still measured
    /// and still records when it is invalidated, so revealing it composes it again
    /// without repainting it.
    ///
    /// # Errors
    /// Returns [`DrawError::Runtime`](crate::DrawError::Runtime) holding a
    /// runtime phase or binding evaluation error (see [`Runtime`]);
    /// [`DrawError::PendingUpdates`](crate::DrawError::PendingUpdates) while
    /// updates, layout or queued requests wait for a flush; and a component's
    /// own drawing error as it returned it. Failed or panicking callbacks keep
    /// their prior cache dirty.
    ///
    /// `DrawError` does not convert into [`RuntimeError`], so a helper that
    /// flushes and paints, such as a test that inspects the scene, returns
    /// `Result<_, DrawError>`: `RuntimeError` and every leaf error convert into
    /// it with `?`. With the facade's `native` feature its `AppError` accepts
    /// both as well.
    pub fn paint(&mut self) -> Result<crate::DisplayList, crate::DrawError> {
        self.paint_scene(true)
    }

    /// Composes the selected window's scene, with the active development
    /// overlay when `overlay` is set and the build has debug assertions.
    pub(super) fn paint_scene(
        &mut self,
        overlay: bool,
    ) -> Result<crate::DisplayList, crate::DrawError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Compose, None, "");
        self.shared.writable()?;
        // A new paint describes its own failure, if any.
        self.shared.reset_failure();
        // Only a changed derived value queues its readers for update.
        self.shared.settle_computations()?;
        if !self.shared.command_requests.borrow().is_empty()
            || !self.window.focus_errors.is_empty()
            || self.window.restore_focus
            || self.window.shared.presentation_pending()
            || self.shared.component_requests_pending()
        {
            return Err(crate::DrawError::PendingUpdates);
        }
        let previous = self.shared.phase.replace(Phase::Paint);
        let _guard = InspectionGuard {
            shared: self.shared.clone(),
            previous,
        };
        let viewport = self.window.shared.viewport.get();
        let palette = self.shared.theme.borrow().active();
        let background = self
            .window
            .shared
            .scene_background
            .get()
            .unwrap_or_else(|| palette.color(crate::ColorRole::Background));
        let mut composition = Composition::new(viewport, background)?;
        for (serial, foreground) in self.composition_order() {
            self.record(serial, viewport, palette)?;
            let entry = self.entries.get(&serial).ok_or(RuntimeError::Unmounted)?;
            if foreground {
                composition.close_children();
                composition.place(entry, &entry.drawing[entry.foreground..])?;
                composition.close_component();
            } else {
                composition.open_component(entry);
                composition.place(entry, &entry.drawing[..entry.foreground])?;
                composition.open_children(entry)?;
            }
        }
        #[cfg(debug_assertions)]
        if overlay {
            self.compose_overlay(&mut composition.scene);
        }
        #[cfg(not(debug_assertions))]
        let _ = overlay;
        self.window.shared.scene_dirty.set(false);
        Ok(composition.scene)
    }

    /// Records a presented component's drawing again when its cache no longer
    /// holds for where and how it is shown.
    fn record(
        &mut self,
        serial: u64,
        viewport: crate::Viewport,
        palette: crate::Palette,
    ) -> Result<(), crate::DrawError> {
        let entry = self
            .entries
            .get_mut(&serial)
            .ok_or(RuntimeError::Unmounted)?;
        let presented = entry.node.is_presented();
        let [bx, by, _, _] = entry
            .node
            .bounds
            .get()
            .map_or([0.0; 4], crate::Rect::values);
        let physical_origin = [
            f64::from(bx) * viewport.scale(),
            f64::from(by) * viewport.scale(),
        ];
        // Integer-pixel movement changes only where retained commands are
        // composed, not the phase of their local text coverage.
        let origin_key = physical_origin.map(|value| (value - value.floor()).to_bits());
        let text_mode = self.shared.text_rendering.get();
        // Drawing placed on the physical grid (including snapped LineMask
        // text and 1:1 icons) follows the origin's fractional pixel phase.
        if presented && entry.grid_aligned && entry.text_origin != Some(origin_key) {
            entry.paint_dirty.set(true);
        }
        if presented
            && entry.text_drawn
            && (entry.text_mode != text_mode || entry.text_origin != Some(origin_key))
        {
            entry.paint_dirty.set(true);
        }
        if presented && entry.paint_dirty.get() {
            // Layout gives every presented component a size before a paint
            // is admitted; an entry without one is work layout has not
            // finished, never a guessed size.
            let size = entry.node.size.get();
            debug_assert!(size.is_some(), "a presented component has no allocation");
            let Some(size) = size else {
                return Err(crate::DrawError::PendingUpdates);
            };
            let _timing =
                self.shared
                    .profiler
                    .span(crate::ProfileOperation::Paint, Some(serial), &entry.key);
            let mut focused = self.window.focus.as_ref().map(|id| id.0.clone());
            let mut focus_within = false;
            while let Some(node) = focused {
                if node.serial == serial {
                    focus_within = true;
                    break;
                }
                focused = node.presentation_parent();
            }
            let mut painter = crate::Painter {
                text: self.text.clone(),
                font_reads: Cell::new(0),
                text_drawn: Cell::new(false),
                grid_aligned: Cell::new(false),
                text_rendering: text_mode,
                physical_origin,
                physical_scale: viewport.scale() * f64::from(entry.node.scale.get()),
                profiler: self.shared.profiler.clone(),
                focus_within,
                focus_read: Cell::new(false),
                metrics: self.shared.theme.borrow().active_metrics(),
                metric_roles: Cell::new(0),
                viewport_read: Cell::new(false),
                paints: self.shared.theme.borrow().paints(),
                paint_roles: Cell::new(0),
                palette,
                roles: Cell::new(0),
                size,
                clip: None,
                child_clip: None,
                in_foreground: false,
                view_scale: entry.node.prepared_scale.get(),
                window_scale: viewport.scale(),
                list: crate::DisplayList::new(
                    viewport.with_scale(entry.node.raster_scale()),
                    crate::Color::BACKGROUND,
                ),
            };
            let painted = entry.component.paint(&mut painter).and_then(|()| {
                let foreground = painter.list.len();
                painter.in_foreground = true;
                entry
                    .component
                    .paint_foreground(&mut painter)
                    .map(|()| foreground)
            });
            let foreground = match painted {
                Ok(foreground) => foreground,
                Err(error) => {
                    self.note_failure(serial, crate::FailurePhase::Paint);
                    return Err(error);
                }
            };
            self.shared.theme.borrow_mut().subscribe(
                &entry.node,
                painter.roles.get(),
                painter.paint_roles.get(),
            );
            entry.node.focus_reader.set(painter.focus_read.get());
            entry.node.metric_paint.set(painter.metric_roles.get());
            entry.node.viewport_paint.set(painter.viewport_read.get());
            entry.node.font_paint.set(painter.font_reads.get());
            entry.text_drawn = painter.text_drawn.get();
            entry.grid_aligned = painter.grid_aligned.get();
            entry.text_origin = Some(origin_key);
            entry.text_mode = text_mode;
            self.shared.font_subscribers.borrow_mut().track(&entry.node);
            if painter.metric_roles.get() != 0 {
                self.shared.theme.borrow_mut().track_metrics(&entry.node);
            }
            entry.foreground = foreground;
            let parts = painter.list.into_parts();
            entry.drawing = parts.commands;
            entry.child_clip = painter.child_clip;
            entry.masks = parts.masks;
            entry.images = parts.images;
            entry.gradients = parts.gradients;
            entry.vectors = parts.vectors;
            entry.paint_dirty.set(false);
        }
        Ok(())
    }

    // Documented on `crate::host::HostIntegration::set_scene_background`.
    pub(crate) fn set_scene_background(
        &mut self,
        background: Option<crate::Color>,
    ) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        let current = self.window.shared.scene_background.get();
        if current == background {
            return Ok(());
        }
        let theme_background = self
            .shared
            .theme
            .borrow()
            .active()
            .color(crate::ColorRole::Background);
        let before = current.unwrap_or(theme_background);
        let after = background.unwrap_or(theme_background);
        self.window.shared.scene_background.set(background);
        if before != after {
            self.window.shared.scene_dirty.set(true);
        }
        Ok(())
    }

    // Documented on `crate::host::HostIntegration::scene_background`.
    #[must_use]
    pub(crate) fn scene_background(&self) -> Option<crate::Color> {
        self.window.shared.scene_background.get()
    }

    // Documented on `crate::host::HostIntegration::needs_paint`.
    #[must_use]
    pub(crate) fn needs_paint(&self) -> bool {
        !self.window.focus_errors.is_empty()
            || self.window.shared.scene_dirty.get()
            || self.shared.captures.borrow().iter().any(|capture| {
                !capture.handle.is_cancelled() && capture.window == self.window.shared.serial
            })
            || self.window.restore_focus
            || self.window.shared.presentation_pending()
            || self.shared.component_requests_pending()
            || self.entries.values().any(|entry| {
                Rc::ptr_eq(&entry.node.window(), &self.window.shared)
                    && entry.node.is_presented()
                    && entry.paint_dirty.get()
            })
    }
}
