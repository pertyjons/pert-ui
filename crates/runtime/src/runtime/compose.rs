//! Composition of the retained drawing caches into a window scene.
use super::*;
use crate::painting::origins::{OriginsBuilder, RecordedOrigins};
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

    /// Composes the same scene as [`Self::paint`], and says where its drawing
    /// comes from: the component and the [part](crate::PaintPart) behind each
    /// command, what clips cut from filled rectangles, and the components
    /// presented.
    ///
    /// It is for a host that does more with a scene than draw it flat, such as
    /// one that places controls in a 3D scene. The
    /// [`PaintOrigins`](crate::PaintOrigins) describe this scene and no other.
    /// Everything [`Self::paint`] promises holds here too, except that the
    /// development overlay, which belongs to no component, is left out.
    ///
    /// # Cost
    ///
    /// Only this call asks components for their parts, so a runtime that is
    /// painted with [`Self::paint`] alone keeps none. Drawing that was recorded
    /// without them is recorded again: every presented component the first
    /// time, and later those that [`Self::paint`] recorded in between. A host
    /// that switches to this method calls it itself;
    /// [`HostIntegration::needs_paint`](crate::host::HostIntegration::needs_paint)
    /// does not report drawing that only lacks its parts. Each call also lists
    /// the visible components, and asks a component for its role with
    /// [`Component::inspect`](crate::Component::inspect) once after each of its
    /// updates and layouts.
    ///
    /// # Errors
    /// Those of [`Self::paint`].
    pub fn paint_attributed(
        &mut self,
    ) -> Result<(crate::DisplayList, crate::PaintOrigins), crate::DrawError> {
        let (scene, origins) = self.compose_scene(false, true)?;
        let origins = origins.unwrap_or_default();
        Ok((scene, origins.finish(self.presented_components())))
    }

    /// The visible components of the selected window that layout has placed.
    fn presented_components(&self) -> Vec<crate::PresentedComponent> {
        let _guard = self.shared.enter(Phase::Inspect);
        let presented = |entry: &Entry| {
            let node = &entry.node;
            if !node.visible.get() || !node.in_window(&self.window.shared) {
                return None;
            }
            let bounds = node.committed_geometry()?.bounds;
            let role = entry.role.get().unwrap_or_else(|| {
                let semantics = entry.component.inspect().semantics;
                semantics.map(|semantics| semantics.role)
            });
            entry.role.set(Some(role));
            Some(crate::PresentedComponent {
                id: node.serial,
                presentation_parent: node.presentation_parent_serial(),
                bounds,
                role,
                surface: self.surface_kind(node.serial),
            })
        };
        self.entries.values().filter_map(presented).collect()
    }

    /// Composes the selected window's scene, with the active development
    /// overlay when `overlay` is set and the build has debug assertions.
    pub(super) fn paint_scene(
        &mut self,
        overlay: bool,
    ) -> Result<crate::DisplayList, crate::DrawError> {
        self.compose_scene(overlay, false).map(|(scene, _)| scene)
    }

    /// Composes a scene as [`Self::paint_scene`] does, with the origins of its
    /// drawing when it is `attributed`.
    fn compose_scene(
        &mut self,
        overlay: bool,
        attributed: bool,
    ) -> Result<(crate::DisplayList, Option<OriginsBuilder>), crate::DrawError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Compose, None, "");
        self.shared.writable()?;
        // A new paint describes its own failure, if any.
        self.shared.reset_failure();
        // Only a changed derived value queues its readers for update.
        self.shared.settle_computations()?;
        if !self.shared.command_requests.borrow().is_empty() || self.settlement_pending() {
            return Err(crate::DrawError::PendingUpdates);
        }
        let _guard = self.shared.enter(Phase::Paint);
        let viewport = self.window.shared.viewport.get();
        let look = self.shared.theme.borrow().look();
        let background = self
            .window
            .shared
            .scene_background
            .get()
            .unwrap_or_else(|| look.palette.color(crate::ColorRole::Background));
        let mut composition = Composition::new(viewport, background, attributed)?;
        for (serial, foreground) in self.composition_order() {
            self.record(serial, viewport, &look, attributed)?;
            let entry = self.entries.get(&serial).ok_or(RuntimeError::Unmounted)?;
            if foreground {
                composition.close_children();
                composition.place(entry, true)?;
                composition.close_component();
            } else {
                composition.open_component(entry);
                composition.place(entry, false)?;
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
        Ok((composition.scene, composition.origins))
    }

    /// Whether a flush has work left that the window's scene waits for.
    fn settlement_pending(&self) -> bool {
        !self.window.focus_errors.is_empty()
            || self.window.restore_focus
            || self.window.shared.presentation_pending()
            || self.shared.component_requests_pending()
    }

    /// Records a presented component's drawing again when its cache no longer
    /// holds for where and how it is shown, or lacks what an `attributed` scene
    /// says about it.
    fn record(
        &mut self,
        serial: u64,
        viewport: crate::Viewport,
        look: &super::theme::Look,
        attributed: bool,
    ) -> Result<(), crate::DrawError> {
        let entry = self
            .entries
            .get_mut(&serial)
            .ok_or(RuntimeError::Unmounted)?;
        if !entry.node.is_presented() {
            return Ok(());
        }
        let [bx, by, _, _] = entry.node.bounds().map_or([0.0; 4], crate::Rect::values);
        let physical_origin = [
            f64::from(bx) * viewport.scale(),
            f64::from(by) * viewport.scale(),
        ];
        // Integer-pixel movement changes only where retained commands are
        // composed, not the phase of their local text coverage.
        let origin_key = physical_origin.map(|value| (value - value.floor()).to_bits());
        let text_mode = self.shared.text_rendering.get();
        let moved = entry.text_origin != Some(origin_key);
        // Drawing placed on the physical grid (including snapped LineMask
        // text and 1:1 icons) follows the origin's fractional pixel phase.
        if (moved && (entry.grid_aligned || entry.text_drawn))
            || (entry.text_drawn && entry.text_mode != text_mode)
            || (attributed && entry.origins.is_none())
        {
            entry.paint_dirty.set(true);
        }
        if !entry.paint_dirty.get() {
            return Ok(());
        }
        // Layout gives every presented component a size before a paint
        // is admitted; an entry without one is work layout has not
        // finished, never a guessed size.
        let size = entry.node.size();
        debug_assert!(size.is_some(), "a presented component has no allocation");
        let Some(size) = size else {
            return Err(crate::DrawError::PendingUpdates);
        };
        let _timing =
            self.shared
                .profiler
                .span(crate::ProfileOperation::Paint, Some(serial), &entry.key);
        let raster_viewport = match viewport.with_scale(entry.node.raster_scale()) {
            Ok(viewport) => viewport,
            Err(error) => {
                self.note_failure(serial, crate::FailurePhase::Paint);
                return Err(error.into());
            }
        };
        let mut painter = crate::Painter {
            text: self.text.clone(),
            text_drawn: Cell::new(false),
            grid_aligned: Cell::new(false),
            text_rendering: text_mode,
            physical_origin,
            physical_scale: viewport.scale() * f64::from(entry.node.scale.get()),
            profiler: self.shared.profiler.clone(),
            focus_within: entry.node.focus_within(),
            reads: PaintReads::default(),
            look: look.clone(),
            size,
            clip: None,
            child_clip: None,
            in_foreground: false,
            origins: attributed.then(Box::<RecordedOrigins>::default),
            view_scale: entry.node.prepared_scale.get(),
            window_scale: viewport.scale(),
            list: crate::DisplayList::new(raster_viewport, crate::Color::BACKGROUND),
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
        entry.node.reads.paint.replace(painter.reads);
        entry.text_drawn = painter.text_drawn.get();
        entry.grid_aligned = painter.grid_aligned.get();
        entry.text_origin = Some(origin_key);
        entry.text_mode = text_mode;
        entry.foreground = foreground;
        entry.origins = painter.origins;
        let parts = painter.list.into_parts();
        entry.drawing = parts.commands;
        entry.child_clip = painter.child_clip;
        entry.masks = parts.masks;
        entry.images = parts.images;
        entry.gradients = parts.gradients;
        entry.vectors = parts.vectors;
        entry.paint_dirty.set(false);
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
            .palette()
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
        self.settlement_pending()
            || self.window.shared.scene_dirty.get()
            || self.shared.captures.borrow().iter().any(|capture| {
                !capture.handle.is_cancelled() && capture.job.window == self.window.shared.serial
            })
            || self.entries.values().any(|entry| {
                entry.node.in_window(&self.window.shared)
                    && entry.node.is_presented()
                    && entry.paint_dirty.get()
            })
    }
}
