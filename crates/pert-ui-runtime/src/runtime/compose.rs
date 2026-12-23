//! Composition of the retained drawing caches into a window scene.
use super::*;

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
        let viewport_rect = crate::Rect::new(0.0, 0.0, viewport.width(), viewport.height())?;
        let palette = self.shared.theme.borrow().active();
        let mut scene =
            crate::DisplayList::new(viewport, palette.color(crate::ColorRole::Background));
        let mut component_layers: Vec<ComponentLayer> = Vec::new();
        let mut child_clips: Vec<ChildClipLayer> = Vec::new();
        let mut transparent_depth: usize = 0;
        for (serial, foreground) in self.composition_order() {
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
                let _timing = self.shared.profiler.span(
                    crate::ProfileOperation::Paint,
                    Some(serial),
                    &entry.key,
                );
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
            if !foreground {
                let opacity = entry.component.opacity();
                entry.last_opacity.set(opacity);
                if opacity.is_transparent() {
                    transparent_depth += 1;
                    component_layers.push(ComponentLayer::Transparent);
                } else if !opacity.is_opaque() {
                    component_layers.push(ComponentLayer::Opacity {
                        start_idx: scene.len(),
                        opacity,
                    });
                } else {
                    component_layers.push(ComponentLayer::Opaque);
                }
            } else if let Some(child_clip) = child_clips.pop() {
                match child_clip {
                    ChildClipLayer::None => {}
                    ChildClipLayer::Empty => {
                        transparent_depth = transparent_depth.saturating_sub(1);
                    }
                    ChildClipLayer::Active {
                        start_idx,
                        clip_bounds,
                        placed_clip,
                    } => {
                        finish_layer(
                            &mut scene,
                            start_idx,
                            Some(clip_bounds),
                            Some(placed_clip),
                            crate::Opacity::OPAQUE,
                            viewport,
                            viewport_rect,
                        );
                    }
                }
            }
            let view = entry.node.scale.get();
            let origin = (f64::from(bx), f64::from(by));
            let commands = if foreground {
                &entry.drawing[entry.foreground..]
            } else {
                &entry.drawing[..entry.foreground]
            };
            let clip = entry.node.clip.get();
            if transparent_depth == 0
                && !commands.is_empty()
                && !clip.is_some_and(crate::Rect::is_empty)
            {
                let inherited_clip = entry.node.inherited_clip.get();
                // A resource enters the scene's deduplicating tables only when a
                // command that references it survives clipping, so the scene holds
                // what a backend has to upload and nothing a clip removed.
                let mut masks = vec![None; entry.masks.len()];
                let mut images = vec![None; entry.images.len()];
                let mut local_layers: Vec<LocalLayer> = Vec::new();
                let mut local_empty_depth: usize = 0;
                for command in commands {
                    let place = |rect: crate::Rect| {
                        pert_ui_scene::map_rect(rect, origin, view)
                            .ok_or(crate::GeometryError::NonFinite)
                    };
                    match *command {
                        crate::DrawCommand::PushLayer {
                            clip: local_clip,
                            opacity,
                            ..
                        } => {
                            if local_empty_depth > 0 {
                                local_empty_depth += 1;
                                local_layers.push(LocalLayer::Empty);
                                continue;
                            }
                            if let Some(local_lc) = local_clip {
                                let placed = local_lc.placed(origin, view)?;
                                // Each command carries its own clip, and an outer
                                // shadow's is the inherited one, so the layer is
                                // not cut to this component's box.
                                let clip_bounds = placed.map(|pc| {
                                    let r = inherited_clip
                                        .map_or(pc.rect(), |c| pc.rect().intersection(c));
                                    r.intersection(viewport_rect)
                                });
                                match (placed, clip_bounds) {
                                    (Some(placed_clip), Some(clip_bounds))
                                        if !clip_bounds.is_empty() =>
                                    {
                                        local_layers.push(LocalLayer::Active {
                                            start_idx: scene.len(),
                                            clip_bounds: Some(clip_bounds),
                                            placed_clip: Some(placed_clip),
                                            opacity,
                                        });
                                    }
                                    _ => {
                                        local_empty_depth += 1;
                                        local_layers.push(LocalLayer::Empty);
                                    }
                                }
                            } else {
                                local_layers.push(LocalLayer::Active {
                                    start_idx: scene.len(),
                                    clip_bounds: None,
                                    placed_clip: None,
                                    opacity,
                                });
                            }
                            continue;
                        }
                        crate::DrawCommand::PopLayer => {
                            if let Some(layer) = local_layers.pop() {
                                match layer {
                                    LocalLayer::Empty => {
                                        local_empty_depth = local_empty_depth.saturating_sub(1);
                                    }
                                    LocalLayer::Active {
                                        start_idx,
                                        clip_bounds,
                                        placed_clip,
                                        opacity,
                                    } => {
                                        finish_layer(
                                            &mut scene,
                                            start_idx,
                                            clip_bounds,
                                            placed_clip,
                                            opacity,
                                            viewport,
                                            viewport_rect,
                                        );
                                    }
                                }
                            }
                            continue;
                        }
                        _ => {}
                    }
                    if local_empty_depth > 0 {
                        continue;
                    }
                    let mut place_paint = |p: crate::RecordedPaint| -> Result<
                        crate::RecordedPaint,
                        crate::DrawError,
                    > {
                        Ok(match p {
                            crate::Paint::Solid(c) => crate::Paint::Solid(c),
                            crate::Paint::Gradient(id) => {
                                let g = entry
                                    .gradients
                                    .get(id.index())
                                    .ok_or(crate::SceneError::MissingGradient(id))?;
                                crate::Paint::Gradient(
                                    scene.intern_gradient(&g.placed(origin, view)),
                                )
                            }
                            other => other,
                        })
                    };
                    let command = match *command {
                        crate::DrawCommand::DrawVector {
                            vector,
                            origin: local_origin,
                            scale,
                            paint,
                            clip: local_clip,
                        } => {
                            let local_clip = local_clip.map(place).transpose()?;
                            let clip = match (clip, local_clip) {
                                (Some(a), Some(b)) => Some(a.intersection(b)),
                                (a, b) => a.or(b),
                            };
                            if clip.is_some_and(crate::Rect::is_empty) {
                                continue;
                            }
                            let local = entry
                                .vectors
                                .get(vector.index())
                                .ok_or(crate::SceneError::MissingVector(vector))?;
                            let origin = crate::Point::new(
                                (origin.0 + f64::from(view) * f64::from(local_origin.x())) as f32,
                                (origin.1 + f64::from(view) * f64::from(local_origin.y())) as f32,
                            )?;
                            let vector_scale = scale * view;
                            if !vector_scale.is_finite() || vector_scale <= 0.0 {
                                return Err(crate::GeometryError::NonPositiveScale.into());
                            }
                            let paint = place_paint(paint)?;
                            let vector = scene.intern_vector(local);
                            crate::DrawCommand::DrawVector {
                                vector,
                                origin,
                                scale: vector_scale,
                                paint,
                                clip,
                            }
                        }
                        crate::DrawCommand::FillRect { rect, color } => {
                            let rect = place(rect)?;
                            let rect = clip.map_or(rect, |clip| rect.intersection(clip));
                            if rect.is_empty() {
                                continue;
                            }
                            crate::DrawCommand::FillRect { rect, color }
                        }
                        crate::DrawCommand::DrawMask {
                            rect,
                            mask,
                            paint,
                            turn,
                            blend,
                            clip: local_clip,
                        } => {
                            let local_clip = local_clip.map(place).transpose()?;
                            let clip = match (clip, local_clip) {
                                (Some(a), Some(b)) => Some(a.intersection(b)),
                                (a, b) => a.or(b),
                            };
                            let rect = place(rect)?;
                            if rect.is_empty()
                                || clip.is_some_and(|clip| rect.intersection(clip).is_empty())
                            {
                                continue;
                            }
                            let paint = place_paint(paint)?;
                            let slot = masks
                                .get_mut(mask.index())
                                .ok_or(crate::SceneError::MissingMask(mask))?;
                            let local = entry
                                .masks
                                .get(mask.index())
                                .ok_or(crate::SceneError::MissingMask(mask))?;
                            let mask = *slot.get_or_insert_with(|| scene.intern_mask(local));
                            crate::DrawCommand::DrawMask {
                                rect,
                                mask,
                                paint,
                                turn,
                                blend,
                                clip,
                            }
                        }
                        crate::DrawCommand::DrawImage {
                            rect,
                            image,
                            tint,
                            sampling,
                            turn,
                            clip: local_clip,
                        } => {
                            let local_clip = local_clip.map(place).transpose()?;
                            let clip = match (clip, local_clip) {
                                (Some(a), Some(b)) => Some(a.intersection(b)),
                                (a, b) => a.or(b),
                            };
                            let rect = place(rect)?;
                            if rect.is_empty()
                                || clip.is_some_and(|clip| rect.intersection(clip).is_empty())
                            {
                                continue;
                            }
                            let slot = images
                                .get_mut(image.index())
                                .ok_or(crate::SceneError::MissingImage(image))?;
                            let local = entry
                                .images
                                .get(image.index())
                                .ok_or(crate::SceneError::MissingImage(image))?;
                            let image = *slot.get_or_insert_with(|| scene.intern_image(local));
                            crate::DrawCommand::DrawImage {
                                rect,
                                image,
                                tint,
                                sampling,
                                turn,
                                clip,
                            }
                        }
                        crate::DrawCommand::DrawShape {
                            geometry,
                            fill,
                            border,
                            clip: local_clip,
                            ..
                        } => {
                            let local_clip = local_clip.map(place).transpose()?;
                            let clip = match (clip, local_clip) {
                                (Some(a), Some(b)) => Some(a.intersection(b)),
                                (a, b) => a.or(b),
                            };
                            if clip.is_some_and(crate::Rect::is_empty) {
                                continue;
                            }
                            // Positions map through the origin and the view scale,
                            // and lengths by the view scale, so a magnified shape
                            // is evaluated at the size it is shown at.
                            let Some(geometry) = geometry.placed(origin, view)? else {
                                continue;
                            };
                            // As for a rectangle or a mask, what the clip removes
                            // whole costs no command.
                            if clip.is_some_and(|clip| geometry.misses(clip, viewport)) {
                                continue;
                            }
                            let fill = fill.map(&mut place_paint).transpose()?;
                            let border = border
                                .map(|b| -> Result<_, crate::DrawError> {
                                    Ok(crate::Border::new(
                                        b.scaled(view)?.width(),
                                        place_paint(b.paint())?,
                                    ))
                                })
                                .transpose()?;
                            crate::DrawCommand::draw_shape(geometry, fill, border, clip)
                        }
                        crate::DrawCommand::DrawShadow {
                            caster,
                            shadow,
                            color,
                            clip: local_clip,
                            ..
                        } => {
                            let local_clip = local_clip.map(place).transpose()?;
                            let parent = if matches!(caster, crate::ShadowCaster::InnerShape { .. })
                            {
                                clip
                            } else {
                                inherited_clip
                            };
                            let clip = match (parent, local_clip) {
                                (Some(a), Some(b)) => Some(a.intersection(b)),
                                (a, b) => a.or(b),
                            };
                            if clip.is_some_and(crate::Rect::is_empty) {
                                continue;
                            }
                            let shadow = shadow.scaled(view)?;
                            let caster = match caster {
                                crate::ShadowCaster::InnerShape { rect, shape, .. } => {
                                    let rect = place(rect)?;
                                    let shape = shape.scaled(view)?;
                                    let geometry = crate::ShapeGeometry::Rect { rect, shape };
                                    if rect.is_empty()
                                        || clip.is_some_and(|clip| geometry.misses(clip, viewport))
                                    {
                                        continue;
                                    }
                                    crate::ShadowCaster::inner_shape(rect, shape)
                                }
                                crate::ShadowCaster::Shape { rect, shape, .. } => {
                                    let rect = place(rect)?;
                                    if rect.is_empty() {
                                        continue;
                                    }
                                    if clip.is_some_and(|clip| shadow.misses(rect, clip, viewport))
                                    {
                                        continue;
                                    }
                                    crate::ShadowCaster::shape(rect, shape.scaled(view)?)
                                }
                                crate::ShadowCaster::Mask {
                                    rect, mask, turn, ..
                                } => {
                                    let rect = place(rect)?;
                                    let local = entry
                                        .masks
                                        .get(mask.index())
                                        .ok_or(crate::SceneError::MissingMask(mask))?;
                                    if rect.is_empty()
                                        || clip.is_some_and(|clip| {
                                            mask_shadow_bounds(
                                                shadow,
                                                rect,
                                                (local.width(), local.height()),
                                                turn,
                                                viewport,
                                            )
                                            .is_some_and(|bounds| misses(bounds, clip))
                                        })
                                    {
                                        continue;
                                    }
                                    let slot = masks
                                        .get_mut(mask.index())
                                        .ok_or(crate::SceneError::MissingMask(mask))?;
                                    let mask =
                                        *slot.get_or_insert_with(|| scene.intern_mask(local));
                                    crate::ShadowCaster::mask(rect, mask, turn)
                                }
                                crate::ShadowCaster::Vector {
                                    vector,
                                    origin: local_origin,
                                    scale,
                                    ..
                                } => {
                                    let local = entry
                                        .vectors
                                        .get(vector.index())
                                        .ok_or(crate::SceneError::MissingVector(vector))?;
                                    let origin = crate::Point::new(
                                        (origin.0 + f64::from(view) * f64::from(local_origin.x()))
                                            as f32,
                                        (origin.1 + f64::from(view) * f64::from(local_origin.y()))
                                            as f32,
                                    )?;
                                    let vector_scale = scale * view;
                                    if !vector_scale.is_finite() || vector_scale <= 0.0 {
                                        return Err(crate::GeometryError::NonPositiveScale.into());
                                    }
                                    if let Some(clip) = clip
                                        && let Some(bounds) =
                                            vector_bounds(local, origin, vector_scale, viewport)
                                        && shadow.coverage_misses(
                                            bounds,
                                            clip,
                                            viewport,
                                            vector_texel(viewport, vector_scale),
                                        )
                                    {
                                        continue;
                                    }
                                    crate::ShadowCaster::vector(
                                        scene.intern_vector(local),
                                        origin,
                                        vector_scale,
                                    )
                                }
                                _ => continue,
                            };
                            crate::DrawCommand::draw_shadow(caster, shadow, color, clip)
                        }
                        crate::DrawCommand::PushLayer { .. } | crate::DrawCommand::PopLayer | _ => {
                            continue;
                        }
                    };
                    scene.push(command);
                }
            }
            if !foreground {
                if transparent_depth == 0
                    && presented
                    && entry.component.clips_children()
                    && let Some(local_clip) = entry.child_clip
                    && !local_clip.is_trivial()
                {
                    let placed = local_clip.placed(origin, view)?;
                    let children_clip = entry.node.children_clip.get();
                    let clip_bounds = placed.map(|pc| {
                        let r = children_clip.map_or(pc.rect(), |c| pc.rect().intersection(c));
                        r.intersection(viewport_rect)
                    });
                    match (placed, clip_bounds) {
                        (Some(placed_clip), Some(clip_bounds)) if !clip_bounds.is_empty() => {
                            child_clips.push(ChildClipLayer::Active {
                                start_idx: scene.len(),
                                clip_bounds,
                                placed_clip,
                            });
                        }
                        _ => {
                            transparent_depth += 1;
                            child_clips.push(ChildClipLayer::Empty);
                        }
                    }
                } else {
                    child_clips.push(ChildClipLayer::None);
                }
            } else if let Some(layer) = component_layers.pop() {
                match layer {
                    ComponentLayer::Opaque => {}
                    ComponentLayer::Transparent => {
                        transparent_depth = transparent_depth.saturating_sub(1);
                    }
                    ComponentLayer::Opacity { start_idx, opacity } => {
                        finish_opacity_layer(
                            &mut scene,
                            start_idx,
                            opacity,
                            viewport,
                            viewport_rect,
                        );
                    }
                }
            }
        }
        #[cfg(debug_assertions)]
        if overlay {
            self.compose_overlay(&mut scene);
        }
        #[cfg(not(debug_assertions))]
        let _ = overlay;
        self.window.shared.scene_dirty.set(false);
        Ok(scene)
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

enum ComponentLayer {
    Opaque,
    Transparent,
    Opacity {
        start_idx: usize,
        opacity: crate::Opacity,
    },
}

enum ChildClipLayer {
    None,
    Empty,
    Active {
        start_idx: usize,
        clip_bounds: crate::Rect,
        placed_clip: crate::LayerClip,
    },
}

enum LocalLayer {
    Empty,
    Active {
        start_idx: usize,
        clip_bounds: Option<crate::Rect>,
        placed_clip: Option<crate::LayerClip>,
        opacity: crate::Opacity,
    },
}

/// Conservative logical bounding box `[x0, y0, x1, y1]` of one composed window
/// command, already intersected with its own `clip` when present.
fn command_logical_bounds(
    command: &crate::DrawCommand,
    scene: &crate::DisplayList,
    viewport: crate::Viewport,
) -> Option<[f64; 4]> {
    let rect_bounds = |r: crate::Rect| -> [f64; 4] {
        let [x, y, w, h] = r.values().map(f64::from);
        [x, y, x + w, y + h]
    };
    let intersect_clip = |b: [f64; 4], clip: Option<crate::Rect>| -> [f64; 4] {
        match clip {
            Some(c) => {
                let c = rect_bounds(c);
                [
                    b[0].max(c[0]),
                    b[1].max(c[1]),
                    b[2].min(c[2]),
                    b[3].min(c[3]),
                ]
            }
            None => b,
        }
    };
    match *command {
        crate::DrawCommand::FillRect { rect, .. } => Some(rect_bounds(rect)),
        crate::DrawCommand::DrawMask { rect, clip, .. }
        | crate::DrawCommand::DrawImage { rect, clip, .. } => {
            Some(intersect_clip(rect_bounds(rect), clip))
        }
        crate::DrawCommand::DrawShape { geometry, clip, .. } => {
            let b = geometry.conservative_bounds(viewport)?;
            Some(intersect_clip(b, clip))
        }
        crate::DrawCommand::DrawShadow {
            caster,
            shadow,
            clip,
            ..
        } => {
            let bounds = match caster {
                crate::ShadowCaster::InnerShape { rect, shape, .. } => {
                    Some(crate::ShapeGeometry::Rect { rect, shape }.conservative_bounds(viewport)?)
                }
                crate::ShadowCaster::Shape { rect, .. } => {
                    shadow.conservative_bounds(rect, viewport)?
                }
                crate::ShadowCaster::Mask {
                    rect, mask, turn, ..
                } => {
                    let mask = scene.mask(mask)?;
                    Some(mask_shadow_bounds(
                        shadow,
                        rect,
                        (mask.width(), mask.height()),
                        turn,
                        viewport,
                    )?)
                }
                crate::ShadowCaster::Vector {
                    vector,
                    origin,
                    scale,
                    ..
                } => Some(shadow.coverage_bounds(
                    vector_bounds(scene.vector(vector)?, origin, scale, viewport)?,
                    viewport,
                    vector_texel(viewport, scale),
                )?),
                _ => None,
            };
            Some(bounds.map_or([0.0; 4], |b| intersect_clip(b, clip)))
        }
        crate::DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            clip,
            ..
        } => {
            let b = vector_bounds(scene.vector(vector)?, origin, scale, viewport)?;
            Some(intersect_clip(b, clip))
        }
        crate::DrawCommand::PushLayer { bounds, .. } => Some(rect_bounds(bounds)),
        crate::DrawCommand::PopLayer | _ => None,
    }
}

/// Logical bounds `[x0, y0, x1, y1]` of the shadow of a `size` mask drawn
/// over `rect` turned by `turn`: the rectangle its lowering draws, and a frame
/// pixel of antialiasing on each side. `None` without a frame, or when the
/// shadow cannot be prepared, which its lowering reports.
fn mask_shadow_bounds(
    shadow: crate::Shadow,
    rect: crate::Rect,
    size: (u32, u32),
    turn: crate::QuarterTurn,
    viewport: crate::Viewport,
) -> Option<[f64; 4]> {
    let extent = viewport.frame_extent();
    let mapping = crate::FrameMapping::new(extent.width(), extent.height(), viewport).ok()?;
    let factors = mapping.factors();
    let rect = shadow.mask_bounds(rect, size, turn, factors).ok()?;
    let [x0, y0, x1, y1] = rect_edges(rect);
    let (ax, ay) = (1.0 / factors[0], 1.0 / factors[1]);
    Some([x0 - ax, y0 - ay, x1 + ax, y1 + ay])
}

/// Whether the bounds `[x0, y0, x1, y1]` miss `clip`.
fn misses([x0, y0, x1, y1]: [f64; 4], clip: crate::Rect) -> bool {
    let [cx, cy, cw, ch] = clip.values().map(f64::from);
    x1 <= cx || x0 >= cx + cw || y1 <= cy || y0 >= cy + ch
}

/// Frame pixels per pixel of a vector's coverage at view `scale`, on the axis
/// where the frame is denser: one, or more where a magnifying view holds a
/// fill below its displayed size.
fn vector_texel(viewport: crate::Viewport, scale: f32) -> f64 {
    let window = viewport.scale();
    // The frame can be denser along one axis than the window's scale says.
    let extent = viewport.frame_extent();
    let density = |pixels: u32, length: f32| {
        if length > 0.0 {
            f64::from(pixels) / f64::from(length)
        } else {
            window
        }
    };
    let densest =
        density(extent.width(), viewport.width()).max(density(extent.height(), viewport.height()));
    let wanted = densest * f64::from(scale);
    (wanted / crate::runtime::raster_scale(window, scale)).max(1.0)
}

/// The edges `[x0, y0, x1, y1]` of a rectangle.
fn rect_edges(r: crate::Rect) -> [f64; 4] {
    let [x, y, w, h] = r.values().map(f64::from);
    [x, y, x + w, y + h]
}

/// Conservative logical bounds `[x0, y0, x1, y1]` of a vector's coverage
/// placed by `origin` and `scale`: a stroke grown by its half width times
/// its miter reach, and a pixel of its coverage on each side for
/// antialiasing.
fn vector_bounds(
    geom: &crate::VectorGeometry,
    origin: crate::Point,
    scale: f32,
    viewport: crate::Viewport,
) -> Option<[f64; 4]> {
    let [lx, ly, lw, lh] = geom.path().bounds().values().map(f64::from);
    let geom_scale = scale;
    let scale = f64::from(scale);
    // How far coverage reaches past the path in physical pixels, as the
    // stroke's preparation bounds it, plus a pixel of antialiasing.
    let reach = match geom.style() {
        crate::VectorStyle::Fill(_) => 0.0,
        crate::VectorStyle::Stroke(style) => {
            let width = f64::from(style.width().get()) * viewport.scale() * scale;
            crate::PreparedStroke::reach(style, width)
        }
    } + 1.0;
    // Physical pixels to logical units along each axis of the frame.
    let extent = viewport.frame_extent();
    let per_x = if extent.width() > 0 {
        f64::from(viewport.width()) / f64::from(extent.width())
    } else {
        1.0 / viewport.scale()
    };
    let per_y = if extent.height() > 0 {
        f64::from(viewport.height()) / f64::from(extent.height())
    } else {
        1.0 / viewport.scale()
    };
    // A fill's coverage pixel, in logical units, is wider than a frame pixel
    // where a magnifying view holds the fill below its displayed size.
    let texel = match geom.style() {
        crate::VectorStyle::Fill(_) => {
            scale / crate::runtime::raster_scale(viewport.scale(), geom_scale)
        }
        crate::VectorStyle::Stroke(_) => 0.0,
    };
    let (mx, my) = ((reach * per_x).max(texel), (reach * per_y).max(texel));
    let ox = f64::from(origin.x());
    let oy = f64::from(origin.y());
    let b = [
        ox + lx * scale - mx,
        oy + ly * scale - my,
        ox + (lx + lw) * scale + mx,
        oy + (ly + lh) * scale + my,
    ];
    b.iter().all(|v| v.is_finite()).then_some(b)
}

/// Union of top-level commands in `commands`, intersected with `limit`.
fn slice_content_bounds(
    commands: &[crate::DrawCommand],
    scene: &crate::DisplayList,
    viewport: crate::Viewport,
    limit: crate::Rect,
) -> Option<crate::Rect> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut depth = 0usize;
    for command in commands {
        match command {
            crate::DrawCommand::PushLayer { .. } => {
                if depth == 0
                    && let Some([x0, y0, x1, y1]) = command_logical_bounds(command, scene, viewport)
                    && x1 > x0
                    && y1 > y0
                {
                    min_x = min_x.min(x0);
                    min_y = min_y.min(y0);
                    max_x = max_x.max(x1);
                    max_y = max_y.max(y1);
                }
                depth += 1;
            }
            crate::DrawCommand::PopLayer => {
                depth = depth.saturating_sub(1);
            }
            _ if depth == 0 => {
                let Some([x0, y0, x1, y1]) = command_logical_bounds(command, scene, viewport)
                else {
                    return Some(limit);
                };
                if x1 > x0 && y1 > y0 {
                    min_x = min_x.min(x0);
                    min_y = min_y.min(y0);
                    max_x = max_x.max(x1);
                    max_y = max_y.max(y1);
                }
            }
            _ => {}
        }
    }
    if !(min_x < max_x && min_y < max_y) {
        return None;
    }
    let [lx, ly, lw, lh] = limit.values().map(f64::from);
    let x0 = min_x.max(lx);
    let y0 = min_y.max(ly);
    let x1 = max_x.min(lx + lw);
    let y1 = max_y.min(ly + lh);
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    let mut fx0 = x0 as f32;
    if f64::from(fx0) > x0 {
        fx0 = fx0.next_down();
    }
    let mut fy0 = y0 as f32;
    if f64::from(fy0) > y0 {
        fy0 = fy0.next_down();
    }
    let mut w = (x1 - f64::from(fx0)) as f32;
    let mut h = (y1 - f64::from(fy0)) as f32;
    if f64::from(fx0) + f64::from(w) < x1 {
        w = w.next_up();
    }
    if f64::from(fy0) + f64::from(h) < y1 {
        h = h.next_up();
    }
    crate::Rect::new(fx0, fy0, w, h)
        .ok()
        .filter(|r| !r.is_empty())
}

/// Sound physical-pixel corner-intersection elision for a shaped clip layer.
///
/// Returns `true` only when every top-level command in `commands` lies inside
/// the prepared silhouette's outer snapped edges and is strictly disjoint from
/// all four conservative corner exclusion boxes (`ceil(size) + 1.0` physical
/// pixels for both `Round` and `Cut`).
fn can_elide_shape_clip(
    placed_clip: crate::LayerClip,
    bounds: crate::Rect,
    commands: &[crate::DrawCommand],
    scene: &crate::DisplayList,
    viewport: crate::Viewport,
) -> bool {
    let extent = viewport.frame_extent();
    if extent.width() == 0 || extent.height() == 0 {
        return false;
    }
    let Ok(mapping) = crate::FrameMapping::new(extent.width(), extent.height(), viewport) else {
        return false;
    };
    let Ok(Some(prepared)) =
        crate::PreparedShape::new(&placed_clip.as_geometry(), None, Some(bounds), &mapping)
    else {
        return false;
    };
    let Some(([e_l, e_t, e_r, e_b], sizes)) = prepared.outer_elision_geometry() else {
        return false;
    };
    let margins = sizes.map(|s| if s > 0.0 { s.ceil() + 1.0 } else { 0.0 });
    let corners = [
        [e_l, e_t, e_l + margins[0], e_t + margins[0]],
        [e_r - margins[1], e_t, e_r, e_t + margins[1]],
        [e_r - margins[2], e_b - margins[2], e_r, e_b],
        [e_l, e_b - margins[3], e_l + margins[3], e_b],
    ];
    let [sx, sy, _] = mapping.factors();
    let mut depth = 0usize;
    for command in commands {
        match command {
            crate::DrawCommand::PushLayer { .. } => {
                if depth == 0 {
                    let Some([x0, y0, x1, y1]) = command_logical_bounds(command, scene, viewport)
                    else {
                        return false;
                    };
                    if !box_clear_of_corners(
                        [x0, y0, x1, y1],
                        [sx, sy],
                        [e_l, e_t, e_r, e_b],
                        &corners,
                    ) {
                        return false;
                    }
                }
                depth += 1;
            }
            crate::DrawCommand::PopLayer => {
                depth = depth.saturating_sub(1);
            }
            _ if depth == 0 => {
                let Some([x0, y0, x1, y1]) = command_logical_bounds(command, scene, viewport)
                else {
                    return false;
                };
                if !box_clear_of_corners([x0, y0, x1, y1], [sx, sy], [e_l, e_t, e_r, e_b], &corners)
                {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

fn box_clear_of_corners(
    logical: [f64; 4],
    [sx, sy]: [f64; 2],
    [e_l, e_t, e_r, e_b]: [f64; 4],
    corners: &[[f64; 4]; 4],
) -> bool {
    let px0 = (logical[0] * sx).floor();
    let py0 = (logical[1] * sy).floor();
    let px1 = (logical[2] * sx).ceil();
    let py1 = (logical[3] * sy).ceil();
    if px1 <= px0 || py1 <= py0 {
        return true;
    }
    if px0 < e_l || py0 < e_t || px1 > e_r || py1 > e_b {
        return false;
    }
    for &[cx0, cy0, cx1, cy1] in corners {
        if cx1 > cx0 && cy1 > cy0 && px0 < cx1 && px1 > cx0 && py0 < cy1 && py1 > cy0 {
            return false;
        }
    }
    true
}

fn finish_layer(
    scene: &mut crate::DisplayList,
    start_idx: usize,
    clip_bounds: Option<crate::Rect>,
    placed_clip: Option<crate::LayerClip>,
    opacity: crate::Opacity,
    viewport: crate::Viewport,
    viewport_rect: crate::Rect,
) {
    if scene.len() <= start_idx {
        return;
    }
    let limit = clip_bounds.unwrap_or(viewport_rect);
    let Some(bounds) = slice_content_bounds(&scene.commands()[start_idx..], scene, viewport, limit)
    else {
        scene.commands_mut().truncate(start_idx);
        return;
    };
    if let Some(pc) = placed_clip
        && opacity.is_opaque()
        && can_elide_shape_clip(pc, bounds, &scene.commands()[start_idx..], scene, viewport)
    {
        return;
    }
    scene.commands_mut().insert(
        start_idx,
        crate::DrawCommand::push_layer(bounds, placed_clip, opacity),
    );
    scene.push(crate::DrawCommand::PopLayer);
}

fn finish_opacity_layer(
    scene: &mut crate::DisplayList,
    start_idx: usize,
    opacity: crate::Opacity,
    viewport: crate::Viewport,
    viewport_rect: crate::Rect,
) {
    if scene.len() <= start_idx {
        return;
    }
    // Combine adjacent opacity + child-clip layers when the component emitted
    // no commands outside its non-elided child clip.
    if scene.len() >= start_idx + 2
        && matches!(
            scene.commands()[start_idx],
            crate::DrawCommand::PushLayer {
                opacity: inner_opacity,
                ..
            } if inner_opacity.is_opaque()
        )
        && matches!(scene.commands().last(), Some(crate::DrawCommand::PopLayer))
    {
        let mut depth = 0usize;
        let mut single_span = true;
        for (i, cmd) in scene.commands()[start_idx..].iter().enumerate() {
            match cmd {
                crate::DrawCommand::PushLayer { .. } => depth += 1,
                crate::DrawCommand::PopLayer => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 && start_idx + i + 1 < scene.len() {
                        single_span = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if single_span
            && let crate::DrawCommand::PushLayer {
                opacity: ref mut inner_opacity,
                ..
            } = scene.commands_mut()[start_idx]
        {
            *inner_opacity = opacity;
            return;
        }
    }
    finish_layer(
        scene,
        start_idx,
        None,
        None,
        opacity,
        viewport,
        viewport_rect,
    );
}
