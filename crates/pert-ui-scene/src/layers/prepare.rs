//! The layer rules every renderer shares: nesting, visible area and clip.
use crate::{
    DisplayList, DrawCommand, FrameMapping, LimitError, Opacity, PreparedShape, Rect, SceneError,
    ShapePrepareError,
};

/// Why a scene's isolated layers could not be prepared.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum LayerPrepareError {
    /// The layer commands are not balanced: [`SceneError::InvalidLayer`].
    #[error(transparent)]
    Scene(#[from] SceneError),
    /// The layers nest deeper than [`DisplayList::MAX_LAYER_DEPTH`]:
    /// [`LimitError::LayerDepth`].
    #[error(transparent)]
    Limit(#[from] LimitError),
    /// A layer's shaped clip lies outside the range a renderer evaluates.
    #[error(transparent)]
    Shape(#[from] ShapePrepareError),
}

/// One isolated layer of a scene, ready for a renderer to allocate and
/// composite: where it shows, the clip it is composited through and how deep
/// it nests.
///
/// It is output of [`PreparedLayer::of_scene`] for a renderer to read. How
/// layers are stored, and the memory they may take, is the renderer's own.
///
/// ```
/// # use pert_ui_scene as pert_ui;
/// use pert_ui::{
///     Color, DisplayList, DrawCommand, FrameMapping, Opacity, PreparedLayer, Rect, Viewport,
/// };
///
/// let viewport = Viewport::new(100.0, 50.0, 2.0)?;
/// let mut scene = DisplayList::new(viewport, Color::BACKGROUND);
/// let bounds = Rect::new(10.0, 10.0, 20.0, 20.0)?;
/// scene.push(DrawCommand::push_layer(bounds, None, Opacity::new(0.5)?));
/// scene.push(DrawCommand::PopLayer);
///
/// let mapping = FrameMapping::new(200, 100, viewport)?;
/// let layers = PreparedLayer::of_scene(&scene, Some(&mapping))?;
/// assert_eq!(layers.len(), 1);
/// assert_eq!(layers[0].span(), Some([20, 20, 60, 60]));
/// assert_eq!((layers[0].depth(), layers[0].parent()), (1, None));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreparedLayer {
    parent: Option<usize>,
    depth: u32,
    span: Option<[u32; 4]>,
    clip: Option<PreparedShape>,
    opacity: Opacity,
}

impl PreparedLayer {
    /// Checks and prepares every layer of `scene`, in the order of their
    /// [`DrawCommand::PushLayer`] commands. Without a `mapping`, as for a
    /// surface without pixels, only the nesting is checked and no layer shows.
    ///
    /// # Errors
    /// [`LayerPrepareError::Scene`] for unbalanced layer commands,
    /// [`LayerPrepareError::Limit`] for too deep nesting and
    /// [`LayerPrepareError::Shape`] for a clip that cannot be prepared, also
    /// inside a layer that shows nothing.
    pub fn of_scene(
        scene: &DisplayList,
        mapping: Option<&FrameMapping>,
    ) -> Result<Vec<Self>, LayerPrepareError> {
        let mut layers: Vec<Self> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        for command in scene.commands() {
            match *command {
                DrawCommand::PushLayer {
                    bounds,
                    clip,
                    opacity,
                } => {
                    let depth = open.len() as u32 + 1;
                    if depth > DisplayList::MAX_LAYER_DEPTH {
                        return Err(LimitError::LayerDepth {
                            depth,
                            max: DisplayList::MAX_LAYER_DEPTH,
                        }
                        .into());
                    }
                    let parent = open.last().copied();
                    let mut layer = Self {
                        parent,
                        depth,
                        span: None,
                        clip: None,
                        opacity,
                    };
                    if let Some(mapping) = mapping {
                        layer.clip = clip
                            .map(|clip| {
                                PreparedShape::new(&clip.as_geometry(), None, Some(bounds), mapping)
                            })
                            .transpose()?
                            .flatten();
                        let area = match (&clip, &layer.clip) {
                            _ if opacity.is_transparent() => None,
                            (_, Some(shape)) => Some(shape.span()),
                            // The clip leaves nothing of the layer.
                            (Some(_), None) => None,
                            (None, None) => rect_span(bounds, mapping),
                        };
                        let within = match parent {
                            Some(parent) => layers[parent].span,
                            None => Some([0, 0, mapping.frame_width(), mapping.frame_height()]),
                        };
                        layer.span = area
                            .zip(within)
                            .and_then(|(area, within)| intersect(area, within));
                    }
                    open.push(layers.len());
                    layers.push(layer);
                }
                DrawCommand::PopLayer => {
                    open.pop().ok_or(SceneError::InvalidLayer)?;
                }
                _ => {}
            }
        }
        if open.is_empty() {
            Ok(layers)
        } else {
            Err(SceneError::InvalidLayer.into())
        }
    }

    /// The position in [`Self::of_scene`]'s result of the layer this one is
    /// composited into, or `None` for the frame itself.
    #[must_use]
    pub const fn parent(&self) -> Option<usize> {
        self.parent
    }

    /// The nesting depth, from one for a layer composited into the frame.
    #[must_use]
    pub const fn depth(&self) -> u32 {
        self.depth
    }

    /// The physical pixels `[x0, y0, x1, y1]` of the frame the layer can
    /// change, `x1` and `y1` excluded, whatever is drawn in it. `None` when it
    /// is transparent or nothing is left of its bounds inside its clip, its
    /// parent and the frame; the layers inside such a layer have none either.
    #[must_use]
    pub const fn span(&self) -> Option<[u32; 4]> {
        self.span
    }

    /// The shaped clip the layer is composited through.
    #[must_use]
    pub const fn clip(&self) -> Option<&PreparedShape> {
        self.clip.as_ref()
    }

    /// The opacity the layer is composited with.
    pub const fn opacity(&self) -> Opacity {
        self.opacity
    }
}

fn intersect(a: [u32; 4], b: [u32; 4]) -> Option<[u32; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = a[2].min(b[2]);
    let y1 = a[3].min(b[3]);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

/// The frame pixels whose centers lie inside `bounds`.
fn rect_span(bounds: Rect, mapping: &FrameMapping) -> Option<[u32; 4]> {
    let [sx, sy, _] = mapping.factors();
    let [x, y, w, h] = bounds.values().map(f64::from);
    let (width, height) = (mapping.frame_width(), mapping.frame_height());
    let pixel = |edge: f64, limit: u32| (edge - 0.5).ceil().clamp(0.0, f64::from(limit)) as u32;
    let span = [
        pixel(x * sx, width),
        pixel(y * sy, height),
        pixel((x + w) * sx, width),
        pixel((y + h) * sy, height),
    ];
    (span[2] > span[0] && span[3] > span[1]).then_some(span)
}

#[cfg(test)]
mod tests;
