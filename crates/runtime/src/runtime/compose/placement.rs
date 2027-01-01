//! Placement of recorded component drawing into the window scene, with the
//! isolated layers its opacities and shaped clips open.
use super::Entry;
use crate::{DisplayList, DrawCommand, DrawError, LayerClip, Opacity, Rect, Viewport};
use bounds::{can_elide_shape_clip, slice_content_bounds, top_level};
use placer::{Placer, window_origin};

mod bounds;
mod placer;

/// A window scene under construction, fed one component phase at a time in
/// composition order.
pub(super) struct Composition {
    pub(super) scene: DisplayList,
    viewport: Viewport,
    viewport_rect: Rect,
    /// The opacity layers of the components whose foreground has not been
    /// composed yet, `None` for an opaque one.
    components: Vec<Option<OpenLayer>>,
    /// The child clip layers of the same components, `None` without a clip.
    children: Vec<Option<OpenLayer>>,
    /// How many groups are open from the outermost one that draws nothing.
    /// Those are only counted here, and the stacks above stand still meanwhile.
    hidden: usize,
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
        if self.hidden > 0 || opacity.is_transparent() {
            self.hidden += 1;
            return;
        }
        self.components
            .push((!opacity.is_opaque()).then(|| OpenLayer {
                start: self.scene.len(),
                clip: None,
                opacity,
            }));
    }

    /// Ends the component opened last.
    pub(super) fn close_component(&mut self) {
        if self.hidden > 0 {
            self.hidden -= 1;
        } else if let Some(layer) = self.components.pop().flatten() {
            self.finish_opacity(layer);
        }
    }

    /// Starts the children of the component opened last, inside its shaped clip.
    pub(super) fn open_children(&mut self, entry: &Entry) -> Result<(), DrawError> {
        if self.hidden > 0 {
            self.hidden += 1;
            return Ok(());
        }
        let shape = entry.child_clip.filter(|clip| {
            entry.node.is_presented() && entry.component.clips_children() && !clip.is_trivial()
        });
        let Some(shape) = shape else {
            self.children.push(None);
            return Ok(());
        };
        let within = entry.node.geometry.get();
        let within = within.map(|geometry| geometry.children_clip);
        let view = entry.node.scale.get();
        match self.place_clip(shape, window_origin(entry), view, within)? {
            Some(clip) => self.children.push(Some(OpenLayer {
                start: self.scene.len(),
                clip: Some(clip),
                opacity: Opacity::OPAQUE,
            })),
            None => self.hidden += 1,
        }
        Ok(())
    }

    /// Ends the children opened last.
    pub(super) fn close_children(&mut self) {
        if self.hidden > 0 {
            self.hidden -= 1;
        } else if let Some(layer) = self.children.pop().flatten() {
            self.finish(layer);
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
        let mut placer = Placer::new(entry, clip, self.viewport);
        let mut layers = Vec::new();
        // As `self.hidden`, for the layers that `commands` opens.
        let mut hidden = 0usize;
        for command in commands {
            match *command {
                DrawCommand::PushLayer { .. } if hidden > 0 => hidden += 1,
                DrawCommand::PopLayer if hidden > 0 => hidden -= 1,
                _ if hidden > 0 => {}
                DrawCommand::PushLayer { clip, opacity, .. } => {
                    // Each command carries its own clip, and an outer shadow's
                    // is the inherited one, so the layer is not cut to this
                    // component's box.
                    let clip = match clip {
                        Some(shape) => self
                            .place_clip(shape, placer.origin, placer.view, placer.inherited_clip)?
                            .map(Some),
                        None => Some(None),
                    };
                    match clip {
                        Some(clip) => layers.push(OpenLayer {
                            start: self.scene.len(),
                            clip,
                            opacity,
                        }),
                        None => hidden += 1,
                    }
                }
                DrawCommand::PopLayer => {
                    if let Some(layer) = layers.pop() {
                        self.finish(layer);
                    }
                }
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
