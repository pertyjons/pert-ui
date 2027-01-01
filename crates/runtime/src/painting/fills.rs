//! Filled rectangles and lines.

use super::painter::Painter;
use crate::{Color, DrawCommand, Rect};

impl Painter {
    /// Fills a thin straight line, such as a separator, an underline or a
    /// caret, so that it shows at every display scale.
    ///
    /// `rect` is the line in logical pixels; its smaller side is the
    /// thickness. A [filled rectangle](Self::fill_rect) covers the pixels
    /// whose centers it contains, so a line thinner than a physical pixel can
    /// cover none, and equal lines at different positions can differ by a
    /// pixel. This rounds the thickness to whole physical pixels, at least
    /// one, about the line's own center, and the line then covers that many
    /// pixel rows or columns wherever it lies: whenever the component is
    /// prepared at its current physical scale (outside a
    /// [view transform](crate::ViewTransform), or inside a settled one within
    /// the raster-scale cap of [`Self::pixel_scale`]), its edges are moved
    /// onto the nearest physical pixel boundaries and the component is painted
    /// again when its sub-pixel position changes. While a zoom gesture is in
    /// flight or magnified past that cap, the thickness is rounded the same
    /// way and the position is not moved, so the count can differ by one
    /// there. A line that grows this way
    /// and lay inside the component's bounds and the active clip stays
    /// inside them where they have room for it. A zero thickness draws
    /// nothing.
    /// The length is unchanged, and layout is not moved.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::*;
    ///
    /// fn underline(painter: &mut Painter, width: f32, y: f32) -> Result<(), DrawError> {
    ///     let thickness = painter.metric(MetricRole::BorderWidth);
    ///     let color = painter.color(ColorRole::Divider);
    ///     painter.fill_line(Rect::new(0.0, y, width, thickness)?, color);
    ///     Ok(())
    /// }
    /// ```
    pub fn fill_line(&mut self, rect: Rect, color: Color) {
        let [x, y, w, h] = rect.values();
        let thickness = w.min(h);
        if thickness <= 0.0 {
            return;
        }
        let scale = self.pixel_scale();
        let pixels = (f64::from(thickness) * scale).round().max(1.0);
        // A span of exactly `pixels` physical pixels contains that many pixel
        // centers wherever it starts. Rounding to `f32` must not shorten it.
        let mut snapped = (pixels / scale) as f32;
        if f64::from(snapped) * scale < pixels {
            snapped = f32::from_bits(snapped.to_bits() + 1);
        }
        let grown = snapped - thickness;
        // A line that grew keeps an edge it had inside the component and the
        // active clip, so an edge line is not cut thin again; a line outside
        // them stays outside.
        let [cx, cy, cw, ch] = self.clipped(Rect::from_size(self.size())).values();
        // Without a view transform the component's own position on the
        // physical grid is known, and the line's edges go onto pixel
        // boundaries, half a pixel from every center.
        let aligned = (self.physical_scale - scale).abs() < 1e-6;
        if aligned {
            self.grid_aligned.set(true);
        }
        let place = |start: f32, low: f32, extent: f32, origin: f64| {
            let centered = start - grown / 2.0;
            let inside = start >= low && start + thickness <= low + extent;
            let kept = inside && extent >= snapped;
            // Rounding can put the upper limit a unit below the lower one.
            let high = (low + extent - snapped).max(low);
            let placed = if grown > 0.0 && kept {
                centered.clamp(low, high)
            } else {
                centered
            };
            if !aligned {
                return placed;
            }
            let physical = origin + f64::from(placed) * scale;
            let local = |edge: f64| ((edge - origin) / scale) as f32;
            let nearest = local(physical.round());
            // A line kept inside its limits is not rounded out of them.
            if kept && nearest < low {
                local(physical.ceil())
            } else if kept && nearest > high {
                local(physical.floor())
            } else {
                nearest
            }
        };
        let [ox, oy] = self.physical_origin;
        let line = if h <= w {
            Rect::new(x, place(y, cy, ch, oy), w, snapped)
        } else {
            Rect::new(place(x, cx, cw, ox), y, snapped, h)
        };
        // The inputs are a valid rectangle and a finite positive scale.
        if let Ok(line) = line {
            self.fill_rect(line, color);
        }
    }
    /// Fills a rectangle with a solid color or a component-local gradient.
    /// A gradient uses the analytic rectangle's pixel-center coverage. Its
    /// positions stay anchored when the rectangle or ancestor clip changes.
    /// Later commands draw over earlier commands.
    ///
    /// A solid rectangle is intersected with the active clip when recorded and only the
    /// result is kept, since intersecting a rectangle with a rectangle is exact. An
    /// empty intersection is a zero-area rectangle, never a negative one, and
    /// produces no pixels. Compare [`Self::draw_mask`], which must carry its clip.
    pub fn fill_rect(&mut self, rect: Rect, paint: impl Into<crate::Paint>) {
        match paint.into() {
            crate::Paint::Solid(color) => {
                let whole = rect;
                let rect = self.clipped(whole);
                if rect != whole {
                    self.note_unclipped(whole);
                }
                self.list.push(DrawCommand::FillRect { rect, color });
            }
            gradient @ crate::Paint::Gradient(_) if !rect.is_empty() => {
                let fill = self.intern_paint(gradient);
                let shape = crate::Shape::RECTANGLE;
                let area = crate::ShapeGeometry::Rect { rect, shape };
                self.push_shape(area, Some(fill), None);
            }
            _ => {}
        }
    }
}
