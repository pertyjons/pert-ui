//! Mapping recorded commands into the window scene.

use super::{
    Entry,
    bounds::{box_hidden, mask_shadow_bounds, misses, vector_bounds, vector_texel},
};
use crate::{
    DisplayList, DrawCommand, DrawError, GeometryError, Point, RecordedPaint, Rect, SceneError,
    ShadowCaster, Viewport,
};

/// The window position of a component's local origin.
pub(super) fn window_origin(entry: &Entry) -> (f64, f64) {
    entry.node.bounds().map_or((0.0, 0.0), |bounds| {
        (f64::from(bounds.x()), f64::from(bounds.y()))
    })
}

/// Maps one component's recorded commands into the window scene.
///
/// A resource enters the scene's deduplicating tables only when a command that
/// references it survives clipping, so the scene holds what a backend has to
/// upload and nothing a clip removed.
pub(super) struct Placer<'a> {
    pub(super) entry: &'a Entry,
    pub(super) origin: (f64, f64),
    pub(super) view: f32,
    clip: Option<Rect>,
    /// The clip of outer shadows, which reach past the component's box.
    pub(super) inherited_clip: Option<Rect>,
    viewport: Viewport,
    /// The scene's identifiers of the entry's masks used so far.
    masks: Vec<Option<crate::MaskId>>,
    images: Vec<Option<crate::ImageId>>,
}

impl<'a> Placer<'a> {
    /// `clip` is what the last layout left of `entry` in the window.
    pub(super) fn new(entry: &'a Entry, clip: Option<Rect>, viewport: Viewport) -> Self {
        let geometry = entry.node.geometry.get();
        Self {
            entry,
            origin: window_origin(entry),
            view: entry.node.scale.get(),
            clip,
            inherited_clip: geometry.map(|geometry| geometry.inherited_clip),
            viewport,
            masks: vec![None; entry.masks.len()],
            images: vec![None; entry.images.len()],
        }
    }
    fn rect(&self, rect: Rect) -> Result<Rect, GeometryError> {
        pert_ui_scene::map_rect(rect, self.origin, self.view).ok_or(GeometryError::NonFinite)
    }

    /// A command's clip in window coordinates, inside `within`.
    fn clip_within(
        &self,
        within: Option<Rect>,
        local: Option<Rect>,
    ) -> Result<Option<Rect>, GeometryError> {
        let local = local.map(|clip| self.rect(clip)).transpose()?;
        Ok(match (within, local) {
            (Some(a), Some(b)) => Some(a.intersection(b)),
            (a, b) => a.or(b),
        })
    }

    fn paint(
        &self,
        paint: RecordedPaint,
        scene: &mut DisplayList,
    ) -> Result<RecordedPaint, DrawError> {
        Ok(match paint {
            crate::Paint::Gradient(id) => {
                let gradient = self
                    .entry
                    .gradients
                    .get(id.index())
                    .ok_or(SceneError::MissingGradient(id))?;
                crate::Paint::Gradient(
                    scene.intern_gradient(&gradient.placed(self.origin, self.view)),
                )
            }
            other => other,
        })
    }

    fn local_mask(&self, id: crate::MaskId) -> Result<&'a crate::MaskImage, SceneError> {
        self.entry
            .masks
            .get(id.index())
            .ok_or(SceneError::MissingMask(id))
    }

    /// The scene's identifier of a recorded mask, added at its first use.
    fn mask(
        &mut self,
        id: crate::MaskId,
        scene: &mut DisplayList,
    ) -> Result<crate::MaskId, SceneError> {
        let local = self.local_mask(id)?;
        let slot = self
            .masks
            .get_mut(id.index())
            .ok_or(SceneError::MissingMask(id))?;
        Ok(*slot.get_or_insert_with(|| scene.intern_mask(local)))
    }

    /// The scene's identifier of a recorded image, added at its first use.
    fn image(
        &mut self,
        id: crate::ImageId,
        scene: &mut DisplayList,
    ) -> Result<crate::ImageId, SceneError> {
        let local = self
            .entry
            .images
            .get(id.index())
            .ok_or(SceneError::MissingImage(id))?;
        let slot = self
            .images
            .get_mut(id.index())
            .ok_or(SceneError::MissingImage(id))?;
        Ok(*slot.get_or_insert_with(|| scene.intern_image(local)))
    }

    /// A recorded vector with its window position and scale.
    fn vector(
        &self,
        id: crate::VectorId,
        local: Point,
        scale: f32,
    ) -> Result<(&crate::VectorGeometry, Point, f32), DrawError> {
        let vector = self
            .entry
            .vectors
            .get(id.index())
            .ok_or(SceneError::MissingVector(id))?;
        let view = f64::from(self.view);
        let origin = Point::new(
            (self.origin.0 + view * f64::from(local.x())) as f32,
            (self.origin.1 + view * f64::from(local.y())) as f32,
        )?;
        let scale = scale * self.view;
        if !scale.is_finite() || scale <= 0.0 {
            return Err(GeometryError::NonPositiveScale.into());
        }
        Ok((vector, origin, scale))
    }

    /// The whole rectangle of a fill in the window, when a clip left only
    /// `placed` of it. `whole` is the local one, if the component's own clip had
    /// already cut `recorded`. `None` also when the window cannot hold it, as a
    /// view can magnify it beyond what a number reaches.
    pub(super) fn unclipped(
        &self,
        recorded: &DrawCommand,
        whole: Option<Rect>,
        placed: &DrawCommand,
    ) -> Option<Rect> {
        let (DrawCommand::FillRect { rect, .. }, DrawCommand::FillRect { rect: left, .. }) =
            (recorded, placed)
        else {
            return None;
        };
        let whole = self.rect(whole.unwrap_or(*rect)).ok()?;
        (whole != *left).then_some(whole)
    }

    /// Places one drawing command, or `None` when its clip removes all of it.
    pub(super) fn command(
        &mut self,
        command: DrawCommand,
        scene: &mut DisplayList,
    ) -> Result<Option<DrawCommand>, DrawError> {
        Ok(Some(match command {
            DrawCommand::DrawVector {
                vector,
                origin,
                scale,
                paint,
                clip,
            } => {
                let clip = self.clip_within(self.clip, clip)?;
                if clip.is_some_and(Rect::is_empty) {
                    return Ok(None);
                }
                let (local, origin, scale) = self.vector(vector, origin, scale)?;
                let paint = self.paint(paint, scene)?;
                DrawCommand::DrawVector {
                    vector: scene.intern_vector(local),
                    origin,
                    scale,
                    paint,
                    clip,
                }
            }
            DrawCommand::FillRect { rect, color } => {
                let rect = self.rect(rect)?;
                let rect = self.clip.map_or(rect, |clip| rect.intersection(clip));
                if rect.is_empty() {
                    return Ok(None);
                }
                DrawCommand::FillRect { rect, color }
            }
            DrawCommand::DrawMask {
                rect,
                mask,
                paint,
                turn,
                blend,
                clip,
            } => {
                let clip = self.clip_within(self.clip, clip)?;
                let rect = self.rect(rect)?;
                if box_hidden(rect, clip) {
                    return Ok(None);
                }
                DrawCommand::DrawMask {
                    rect,
                    paint: self.paint(paint, scene)?,
                    mask: self.mask(mask, scene)?,
                    turn,
                    blend,
                    clip,
                }
            }
            DrawCommand::DrawImage {
                rect,
                image,
                tint,
                sampling,
                turn,
                clip,
            } => {
                let clip = self.clip_within(self.clip, clip)?;
                let rect = self.rect(rect)?;
                if box_hidden(rect, clip) {
                    return Ok(None);
                }
                DrawCommand::DrawImage {
                    rect,
                    image: self.image(image, scene)?,
                    tint,
                    sampling,
                    turn,
                    clip,
                }
            }
            DrawCommand::DrawExternalTexture {
                rect,
                texture,
                sampling,
                turn,
                alpha,
                tint,
                clip,
                ..
            } => {
                let clip = self.clip_within(self.clip, clip)?;
                let rect = self.rect(rect)?;
                if box_hidden(rect, clip) {
                    return Ok(None);
                }
                DrawCommand::draw_external_texture(rect, texture, sampling, turn, alpha, tint, clip)
            }
            DrawCommand::DrawShape {
                geometry,
                fill,
                border,
                clip,
                ..
            } => {
                let clip = self.clip_within(self.clip, clip)?;
                if clip.is_some_and(Rect::is_empty) {
                    return Ok(None);
                }
                // Positions map through the origin and the view scale, and
                // lengths by the view scale, so a magnified shape is evaluated
                // at the size it is shown at.
                let Some(geometry) = geometry.placed(self.origin, self.view)? else {
                    return Ok(None);
                };
                // As for a rectangle or a mask, what the clip removes whole
                // costs no command.
                if clip.is_some_and(|clip| geometry.misses(clip, self.viewport)) {
                    return Ok(None);
                }
                let fill = fill.map(|paint| self.paint(paint, scene)).transpose()?;
                let border = border
                    .map(|border| -> Result<_, DrawError> {
                        Ok(crate::Border::new(
                            border.scaled(self.view)?.width(),
                            self.paint(border.paint(), scene)?,
                        ))
                    })
                    .transpose()?;
                DrawCommand::draw_shape(geometry, fill, border, clip)
            }
            DrawCommand::DrawShadow {
                caster,
                shadow,
                color,
                clip,
                ..
            } => {
                let within = if matches!(caster, ShadowCaster::InnerShape { .. }) {
                    self.clip
                } else {
                    self.inherited_clip
                };
                let clip = self.clip_within(within, clip)?;
                if clip.is_some_and(Rect::is_empty) {
                    return Ok(None);
                }
                let shadow = shadow.scaled(self.view)?;
                let Some(caster) = self.caster(caster, shadow, clip, scene)? else {
                    return Ok(None);
                };
                DrawCommand::draw_shadow(caster, shadow, color, clip)
            }
            _ => return Ok(None),
        }))
    }

    /// Places what casts `shadow`, or `None` when none of the shadow shows.
    fn caster(
        &mut self,
        caster: ShadowCaster,
        shadow: crate::Shadow,
        clip: Option<Rect>,
        scene: &mut DisplayList,
    ) -> Result<Option<ShadowCaster>, DrawError> {
        let viewport = self.viewport;
        Ok(Some(match caster {
            ShadowCaster::InnerShape { rect, shape, .. } => {
                let rect = self.rect(rect)?;
                let shape = shape.scaled(self.view)?;
                let geometry = crate::ShapeGeometry::Rect { rect, shape };
                if rect.is_empty() || clip.is_some_and(|clip| geometry.misses(clip, viewport)) {
                    return Ok(None);
                }
                ShadowCaster::inner_shape(rect, shape)
            }
            ShadowCaster::Shape { rect, shape, .. } => {
                let rect = self.rect(rect)?;
                if rect.is_empty() || clip.is_some_and(|clip| shadow.misses(rect, clip, viewport)) {
                    return Ok(None);
                }
                ShadowCaster::shape(rect, shape.scaled(self.view)?)
            }
            ShadowCaster::Mask {
                rect, mask, turn, ..
            } => {
                let rect = self.rect(rect)?;
                let local = self.local_mask(mask)?;
                let size = (local.width(), local.height());
                if rect.is_empty()
                    || clip.is_some_and(|clip| {
                        mask_shadow_bounds(shadow, rect, size, turn, viewport)
                            .is_some_and(|bounds| misses(bounds, clip))
                    })
                {
                    return Ok(None);
                }
                ShadowCaster::mask(rect, self.mask(mask, scene)?, turn)
            }
            ShadowCaster::Vector {
                vector,
                origin,
                scale,
                ..
            } => {
                let (local, origin, scale) = self.vector(vector, origin, scale)?;
                if let Some(clip) = clip
                    && let Some(bounds) = vector_bounds(local, origin, scale, viewport)
                    && shadow.coverage_misses(bounds, clip, viewport, vector_texel(viewport, scale))
                {
                    return Ok(None);
                }
                ShadowCaster::vector(scene.intern_vector(local), origin, scale)
            }
            _ => return Ok(None),
        }))
    }
}
