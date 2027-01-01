//! Drawing under a clip or an opacity.

use super::painter::Painter;
use crate::{DrawCommand, Rect};

/// What becomes of the commands recorded in a scope.
enum Group {
    /// They join those before them.
    Joined,
    /// They are composited once, in this layer.
    Layer(DrawCommand),
    /// They join those before them, as this part of the component.
    Part(crate::PaintPart),
    /// They are taken back.
    Discarded,
}

impl Painter {
    /// The part of `rect` inside the active clip.
    pub(super) fn clipped(&self, rect: Rect) -> Rect {
        self.clip.map_or(rect, |clip| clip.intersection(rect))
    }
    /// Records a clipped group in local coordinates, intersecting any outer clip.
    /// The previous clip is restored even if the callback returns an error.
    ///
    /// Local clips compose with the ancestor clip applied during composition and the
    /// viewport clip applied by the backend. A group's clip never leaks to later
    /// siblings, including when its callback panics.
    pub fn with_clip<T>(&mut self, clip: Rect, draw: impl FnOnce(&mut Self) -> T) -> T {
        self.within(Some(self.clipped(clip)), Group::Joined, draw)
    }
    /// Records a drawing group clipped to a rectangular silhouette (`Round`,
    /// `Cut`, or per-corner mixed) in component-local logical coordinates.
    ///
    /// Restores the prior clip even if `draw` returns an error or panics. When
    /// `shape == Shape::RECTANGLE`, behaves identically to [`Self::with_clip`]
    /// without opening an isolated layer. During scene composition, if every
    /// recorded command stays strictly clear of all four corner exclusion
    /// regions, the layer is elided with zero offscreen overhead.
    ///
    /// ```
    /// use pert_ui_runtime::{
    ///     Color, Component, DrawError, Element, Length, Painter, Rect, Runtime, RuntimeError,
    ///     Shape, UpdateContext, Viewport,
    /// };
    /// use std::time::Duration;
    ///
    /// struct ClippedBanner;
    /// impl Component for ClippedBanner {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let rect = Rect::from_size(painter.size());
    ///         painter.with_shape_clip(rect, Shape::rounded(Length::from(8)), |p| {
    ///             p.fill_rect(rect, Color::ACCENT);
    ///             Ok(())
    ///         })
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
    /// ui.set_viewport(Viewport::new(80.0, 40.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("banner", ClippedBanner))?;
    /// ui.flush(Duration::ZERO)?;
    /// let _scene = ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_shape_clip<T>(
        &mut self,
        rect: Rect,
        shape: crate::Shape,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if shape == crate::Shape::RECTANGLE {
            return self.with_clip(rect, draw);
        }
        let layer = Some(crate::LayerClip::new(rect, shape));
        let layer = DrawCommand::push_layer(rect, layer, crate::Opacity::OPAQUE);
        self.within(Some(self.clipped(rect)), Group::Layer(layer), draw)
    }
    /// Records an isolated drawing group composited once with `opacity`.
    ///
    /// Overlapping commands inside `draw` composite at full coverage first and
    /// fade together once, eliminating double-blending. Restores layer state
    /// even if `draw` returns an error or panics. When `opacity.is_opaque()`,
    /// runs `draw` directly without opening a layer. When
    /// `opacity.is_transparent()`, runs `draw` (preserving validation errors
    /// and theme reads) and discards the group's recorded commands.
    ///
    /// ```
    /// use pert_ui_runtime::{
    ///     Color, Component, DrawError, Element, Opacity, Painter, Rect, Runtime, RuntimeError,
    ///     UpdateContext, Viewport,
    /// };
    /// use std::time::Duration;
    ///
    /// struct OverlapGroup;
    /// impl Component for OverlapGroup {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         painter.with_opacity(Opacity::new(0.5)?, |p| {
    ///             p.fill_rect(Rect::new(0.0, 0.0, 30.0, 30.0)?, Color::ACCENT);
    ///             p.fill_rect(Rect::new(10.0, 10.0, 30.0, 30.0)?, Color::WHITE);
    ///             Ok(())
    ///         })
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
    /// ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("group", OverlapGroup))?;
    /// ui.flush(Duration::ZERO)?;
    /// let _scene = ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_opacity<T>(
        &mut self,
        opacity: crate::Opacity,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if opacity.is_opaque() {
            return draw(self);
        }
        let group = if opacity.is_transparent() {
            Group::Discarded
        } else {
            let unbounded = Rect::from_size(crate::Size::ZERO);
            Group::Layer(DrawCommand::push_layer(unbounded, None, opacity))
        };
        self.within(self.clip, group, draw)
    }
    /// [`Self::with_part`] when parts are recorded.
    pub(super) fn within_part<T>(
        &mut self,
        part: crate::PaintPart,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.within(self.clip, Group::Part(part), draw)
    }
    /// Draws a group under `clip`, and restores the clip, the part and the layers
    /// even if `draw` panics. A layer that got no command, or that a panic left
    /// unfinished, is taken back with everything in it.
    fn within<T>(
        &mut self,
        clip: Option<Rect>,
        group: Group,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.clip, clip);
        let part = self.current_part();
        let mark = self.list.len();
        let discarded = matches!(group, Group::Discarded);
        let layered = matches!(group, Group::Layer(_));
        match group {
            Group::Layer(layer) => self.list.push(layer),
            Group::Part(part) => self.continue_as(Some(part)),
            Group::Joined | Group::Discarded => {}
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(self)));
        self.clip = previous;
        let unused = layered && (result.is_err() || self.list.len() == mark + 1);
        if discarded || unused {
            self.list.commands_mut().truncate(mark);
        } else if layered {
            self.list.push(DrawCommand::PopLayer);
        }
        self.continue_as(part);
        result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }
    /// Sets a shaped clip applied exclusively to this component's non-surface
    /// children during scene composition, in component-local logical
    /// coordinates.
    ///
    /// Call from [`Component::paint`](crate::Component::paint); calling from
    /// [`Component::paint_foreground`](crate::Component::paint_foreground) has
    /// no effect because children have already been composed. Later calls in
    /// the same `paint` replace the earlier clip. All commands recorded by
    /// `paint` draw before the child clip opens, and all commands recorded by
    /// `paint_foreground` draw after the child clip closes. Has no effect when
    /// [`Component::clips_children`](crate::Component::clips_children) returns
    /// `false`, or when `clip.shape() == Shape::RECTANGLE` and
    /// `clip.inset().get() == 0.0`.
    ///
    /// ```
    /// use pert_ui_runtime::{
    ///     Color, Component, DrawError, Element, LayerClip, Length, Painter, Rect, Runtime,
    ///     RuntimeError, Shape, UpdateContext, Viewport,
    /// };
    /// use std::time::Duration;
    ///
    /// struct Inside;
    /// impl Component for Inside {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct RoundedFrame(Option<Element>);
    /// impl Component for RoundedFrame {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         self.0.take().into_iter().collect()
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let rect = Rect::from_size(painter.size());
    ///         let shape = Shape::rounded(Length::from(10));
    ///         painter.fill_shape(rect, shape, Color::SURFACE)?;
    ///         painter.clip_children_shape(LayerClip::new(rect, shape).with_inset(Length::from(1)));
    ///         Ok(())
    ///     }
    ///     fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let rect = Rect::from_size(painter.size());
    ///         painter.stroke_shape(rect, Shape::rounded(Length::from(10)), Length::from(1), Color::WHITE)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
    /// ui.set_viewport(Viewport::new(100.0, 60.0, 1.0)?)?;
    /// ui.mount_tree(Element::new(
    ///     "frame",
    ///     RoundedFrame(Some(Element::new("child", Inside))),
    /// ))?;
    /// ui.flush(Duration::ZERO)?;
    /// let _scene = ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn clip_children_shape(&mut self, clip: crate::LayerClip) {
        if !self.in_foreground {
            self.child_clip = Some(clip);
        }
    }
}
