//! Placement of recorded component drawing into the window scene, with the
//! isolated layers its opacities and shaped clips open.
use super::Entry;
use crate::{
    DisplayList, DrawCommand, DrawError, GeometryError, LayerClip, Opacity, Point, RecordedPaint,
    Rect, SceneError, ShadowCaster, Viewport,
};

/// A window scene under construction, fed one component phase at a time in
/// composition order.
pub(super) struct Composition {
    pub(super) scene: DisplayList,
    viewport: Viewport,
    viewport_rect: Rect,
    /// The components whose foreground has not been composed yet.
    components: Vec<Group>,
    /// The child clips of the same components.
    children: Vec<Group>,
    /// How many open groups draw nothing.
    hidden: usize,
}

/// Commands that end up in one isolated layer, or in none.
enum Group {
    /// Draws straight into the scene.
    Plain,
    /// Draws nothing.
    Hidden,
    Layer(OpenLayer),
}

/// A layer whose commands are being added to the scene. It becomes a pair of
/// layer commands when it closes, once its content is known.
struct OpenLayer {
    /// The scene's length when the layer opened.
    start: usize,
    clip: Option<PlacedClip>,
    opacity: Opacity,
}

/// A shaped clip in window coordinates and the visible part of its box.
#[derive(Clone, Copy)]
struct PlacedClip {
    shape: LayerClip,
    bounds: Rect,
}

impl Composition {
    pub(super) fn new(viewport: Viewport, background: crate::Color) -> Result<Self, DrawError> {
        Ok(Self {
            scene: DisplayList::new(viewport, background),
            viewport,
            viewport_rect: Rect::new(0.0, 0.0, viewport.width(), viewport.height())?,
            components: Vec::new(),
            children: Vec::new(),
            hidden: 0,
        })
    }

    /// Starts a component, whose opacity covers its drawing and its children.
    pub(super) fn open_component(&mut self, entry: &Entry) {
        let opacity = entry.component.opacity();
        entry.last_opacity.set(opacity);
        self.components.push(if opacity.is_transparent() {
            self.hidden += 1;
            Group::Hidden
        } else if opacity.is_opaque() {
            Group::Plain
        } else {
            Group::Layer(OpenLayer {
                start: self.scene.len(),
                clip: None,
                opacity,
            })
        });
    }

    /// Ends the component opened last.
    pub(super) fn close_component(&mut self) {
        match self.components.pop() {
            Some(Group::Hidden) => self.hidden = self.hidden.saturating_sub(1),
            Some(Group::Layer(layer)) => self.finish_opacity(layer),
            Some(Group::Plain) | None => {}
        }
    }

    /// Starts the children of the component opened last, inside its shaped clip.
    pub(super) fn open_children(&mut self, entry: &Entry) -> Result<(), DrawError> {
        let shape = entry.child_clip.filter(|clip| {
            self.hidden == 0
                && entry.node.is_presented()
                && entry.component.clips_children()
                && !clip.is_trivial()
        });
        let group = match shape {
            None => Group::Plain,
            Some(shape) => {
                let (origin, view) = (window_origin(entry), entry.node.scale.get());
                match self.place_clip(
                    shape,
                    origin,
                    view,
                    entry
                        .node
                        .geometry
                        .get()
                        .map(|geometry| geometry.children_clip),
                )? {
                    Some(clip) => Group::Layer(OpenLayer {
                        start: self.scene.len(),
                        clip: Some(clip),
                        opacity: Opacity::OPAQUE,
                    }),
                    None => {
                        self.hidden += 1;
                        Group::Hidden
                    }
                }
            }
        };
        self.children.push(group);
        Ok(())
    }

    /// Ends the children opened last.
    pub(super) fn close_children(&mut self) {
        match self.children.pop() {
            Some(Group::Hidden) => self.hidden = self.hidden.saturating_sub(1),
            Some(Group::Layer(layer)) => self.finish(layer),
            Some(Group::Plain) | None => {}
        }
    }

    /// Adds what the clips leave of `commands`, recorded by `entry`.
    pub(super) fn place(
        &mut self,
        entry: &Entry,
        commands: &[DrawCommand],
    ) -> Result<(), DrawError> {
        let clip = entry.node.clip();
        if self.hidden > 0 || commands.is_empty() || clip.is_some_and(Rect::is_empty) {
            return Ok(());
        }
        let mut placer = Placer {
            entry,
            origin: window_origin(entry),
            view: entry.node.scale.get(),
            clip,
            inherited_clip: entry
                .node
                .geometry
                .get()
                .map(|geometry| geometry.inherited_clip),
            viewport: self.viewport,
            masks: vec![None; entry.masks.len()],
            images: vec![None; entry.images.len()],
        };
        let mut layers: Vec<Group> = Vec::new();
        let mut hidden = 0usize;
        for command in commands {
            match *command {
                DrawCommand::PushLayer { clip, opacity, .. } => {
                    // Each command carries its own clip, and an outer shadow's
                    // is the inherited one, so the layer is not cut to this
                    // component's box.
                    let clip = match clip {
                        Some(shape) if hidden == 0 => self
                            .place_clip(shape, placer.origin, placer.view, placer.inherited_clip)?
                            .map(Some),
                        Some(_) => None,
                        None => Some(None),
                    };
                    layers.push(match clip {
                        Some(clip) if hidden == 0 => Group::Layer(OpenLayer {
                            start: self.scene.len(),
                            clip,
                            opacity,
                        }),
                        _ => {
                            hidden += 1;
                            Group::Hidden
                        }
                    });
                }
                DrawCommand::PopLayer => match layers.pop() {
                    Some(Group::Hidden) => hidden = hidden.saturating_sub(1),
                    Some(Group::Layer(layer)) => self.finish(layer),
                    Some(Group::Plain) | None => {}
                },
                _ if hidden > 0 => {}
                command => {
                    if let Some(command) = placer.command(command, &mut self.scene)? {
                        self.scene.push(command);
                    }
                }
            }
        }
        Ok(())
    }

    /// Places a shaped clip inside `within` and the window, or `None` when
    /// nothing of it shows.
    fn place_clip(
        &self,
        clip: LayerClip,
        origin: (f64, f64),
        view: f32,
        within: Option<Rect>,
    ) -> Result<Option<PlacedClip>, DrawError> {
        Ok(clip.placed(origin, view)?.and_then(|shape| {
            let bounds = within
                .map_or(shape.rect(), |within| shape.rect().intersection(within))
                .intersection(self.viewport_rect);
            (!bounds.is_empty()).then_some(PlacedClip { shape, bounds })
        }))
    }

    /// Wraps the commands added since `layer` opened in a layer around their
    /// content, unless it has none or its shaped clip cuts none of it.
    fn finish(&mut self, layer: OpenLayer) {
        let OpenLayer {
            start,
            clip,
            opacity,
        } = layer;
        if self.scene.len() <= start {
            return;
        }
        let limit = clip.map_or(self.viewport_rect, |clip| clip.bounds);
        let content = &self.scene.commands()[start..];
        let Some(bounds) = slice_content_bounds(content, &self.scene, self.viewport, limit) else {
            self.scene.commands_mut().truncate(start);
            return;
        };
        let shape = clip.map(|clip| clip.shape);
        if let Some(shape) = shape
            && opacity.is_opaque()
            && can_elide_shape_clip(shape, bounds, content, &self.scene, self.viewport)
        {
            return;
        }
        self.scene
            .commands_mut()
            .insert(start, DrawCommand::push_layer(bounds, shape, opacity));
        self.scene.push(DrawCommand::PopLayer);
    }

    /// Finishes a component's opacity layer. A component whose whole content
    /// is one child-clip layer gives that layer its opacity instead.
    fn finish_opacity(&mut self, layer: OpenLayer) {
        let content = self.scene.commands().get(layer.start..).unwrap_or_default();
        let single = top_level(content).nth(1).is_none();
        if single
            && let Some(DrawCommand::PushLayer { opacity, .. }) =
                self.scene.commands_mut().get_mut(layer.start)
            && opacity.is_opaque()
        {
            *opacity = layer.opacity;
            return;
        }
        self.finish(layer);
    }
}

/// The window position of a component's local origin.
fn window_origin(entry: &Entry) -> (f64, f64) {
    entry.node.bounds().map_or((0.0, 0.0), |bounds| {
        (f64::from(bounds.x()), f64::from(bounds.y()))
    })
}

/// Maps one component's recorded commands into the window scene.
///
/// A resource enters the scene's deduplicating tables only when a command that
/// references it survives clipping, so the scene holds what a backend has to
/// upload and nothing a clip removed.
struct Placer<'a> {
    entry: &'a Entry,
    origin: (f64, f64),
    view: f32,
    clip: Option<Rect>,
    /// The clip of outer shadows, which reach past the component's box.
    inherited_clip: Option<Rect>,
    viewport: Viewport,
    /// The scene's identifiers of the entry's masks used so far.
    masks: Vec<Option<crate::MaskId>>,
    images: Vec<Option<crate::ImageId>>,
}

impl<'a> Placer<'a> {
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

    /// Places one drawing command, or `None` when its clip removes all of it.
    fn command(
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

/// Whether nothing of a drawn rectangle is left inside its clip.
fn box_hidden(rect: Rect, clip: Option<Rect>) -> bool {
    rect.is_empty() || clip.is_some_and(|clip| rect.intersection(clip).is_empty())
}

/// The commands outside every layer of `commands`, with each outermost layer
/// standing for its content.
fn top_level(commands: &[DrawCommand]) -> impl Iterator<Item = &DrawCommand> {
    let mut depth = 0usize;
    commands.iter().filter(move |command| match command {
        DrawCommand::PushLayer { .. } => {
            depth += 1;
            depth == 1
        }
        DrawCommand::PopLayer => {
            depth = depth.saturating_sub(1);
            false
        }
        _ => depth == 0,
    })
}

/// Conservative logical bounding box `[x0, y0, x1, y1]` of one composed window
/// command, already intersected with its own `clip` when present.
fn command_logical_bounds(
    command: &DrawCommand,
    scene: &DisplayList,
    viewport: Viewport,
) -> Option<[f64; 4]> {
    let intersect_clip = |b: [f64; 4], clip: Option<Rect>| -> [f64; 4] {
        match clip {
            Some(c) => {
                let c = rect_edges(c);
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
        DrawCommand::FillRect { rect, .. } => Some(rect_edges(rect)),
        DrawCommand::DrawMask { rect, clip, .. }
        | DrawCommand::DrawImage { rect, clip, .. }
        | DrawCommand::DrawExternalTexture { rect, clip, .. } => {
            Some(intersect_clip(rect_edges(rect), clip))
        }
        DrawCommand::DrawShape { geometry, clip, .. } => {
            let b = geometry.conservative_bounds(viewport)?;
            Some(intersect_clip(b, clip))
        }
        DrawCommand::DrawShadow {
            caster,
            shadow,
            clip,
            ..
        } => {
            let bounds = match caster {
                ShadowCaster::InnerShape { rect, shape, .. } => {
                    Some(crate::ShapeGeometry::Rect { rect, shape }.conservative_bounds(viewport)?)
                }
                ShadowCaster::Shape { rect, .. } => shadow.conservative_bounds(rect, viewport)?,
                ShadowCaster::Mask {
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
                ShadowCaster::Vector {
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
        DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            clip,
            ..
        } => {
            let b = vector_bounds(scene.vector(vector)?, origin, scale, viewport)?;
            Some(intersect_clip(b, clip))
        }
        DrawCommand::PushLayer { bounds, .. } => Some(rect_edges(bounds)),
        DrawCommand::PopLayer | _ => None,
    }
}

/// Logical bounds `[x0, y0, x1, y1]` of the shadow of a `size` mask drawn
/// over `rect` turned by `turn`: the rectangle its lowering draws, and a frame
/// pixel of antialiasing on each side. `None` without a frame, or when the
/// shadow cannot be prepared, which its lowering reports.
fn mask_shadow_bounds(
    shadow: crate::Shadow,
    rect: Rect,
    size: (u32, u32),
    turn: crate::QuarterTurn,
    viewport: Viewport,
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
fn misses([x0, y0, x1, y1]: [f64; 4], clip: Rect) -> bool {
    let [cx, cy, cw, ch] = clip.values().map(f64::from);
    x1 <= cx || x0 >= cx + cw || y1 <= cy || y0 >= cy + ch
}

/// Frame pixels per pixel of a vector's coverage at view `scale`, on the axis
/// where the frame is denser: one, or more where a magnifying view holds a
/// fill below its displayed size.
fn vector_texel(viewport: Viewport, scale: f32) -> f64 {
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
    (wanted / Viewport::raster_scale(window, scale)).max(1.0)
}

/// The edges `[x0, y0, x1, y1]` of a rectangle.
fn rect_edges(r: Rect) -> [f64; 4] {
    let [x, y, w, h] = r.values().map(f64::from);
    [x, y, x + w, y + h]
}

/// Conservative logical bounds `[x0, y0, x1, y1]` of a vector's coverage
/// placed by `origin` and `scale`: a stroke grown by its half width times
/// its miter reach, and a pixel of its coverage on each side for
/// antialiasing.
fn vector_bounds(
    geom: &crate::VectorGeometry,
    origin: Point,
    scale: f32,
    viewport: Viewport,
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
        crate::VectorStyle::Fill(_) => scale / Viewport::raster_scale(viewport.scale(), geom_scale),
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
    commands: &[DrawCommand],
    scene: &DisplayList,
    viewport: Viewport,
    limit: Rect,
) -> Option<Rect> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for command in top_level(commands) {
        let Some([x0, y0, x1, y1]) = command_logical_bounds(command, scene, viewport) else {
            return Some(limit);
        };
        if x1 > x0 && y1 > y0 {
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x1);
            max_y = max_y.max(y1);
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
    Rect::new(fx0, fy0, w, h).ok().filter(|r| !r.is_empty())
}

/// Sound physical-pixel corner-intersection elision for a shaped clip layer.
///
/// Returns `true` only when every top-level command in `commands` lies inside
/// the prepared silhouette's outer snapped edges and is strictly disjoint from
/// all four conservative corner exclusion boxes (`ceil(size) + 1.0` physical
/// pixels for both `Round` and `Cut`).
fn can_elide_shape_clip(
    placed_clip: LayerClip,
    bounds: Rect,
    commands: &[DrawCommand],
    scene: &DisplayList,
    viewport: Viewport,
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
    top_level(commands).all(|command| {
        command_logical_bounds(command, scene, viewport).is_some_and(|bounds| {
            box_clear_of_corners(bounds, [sx, sy], [e_l, e_t, e_r, e_b], &corners)
        })
    })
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
