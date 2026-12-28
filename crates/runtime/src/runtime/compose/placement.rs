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
        let mut placer = Placer::new(entry, clip, self.viewport);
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
