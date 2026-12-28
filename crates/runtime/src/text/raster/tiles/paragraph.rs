//! Reusable paragraph shaping and viewport-local coverage.
use super::{
    Bounds,
    ink::{Ink, InkCache},
    rounded,
};
use crate::{
    Color, DrawError, MaskBlend, Painter, Point, QuarterTurn, Rect, RichText, RuntimeError,
    SelectionExtension, Size, TextEditError, TextLayout, TextMovement, TextRenderingMode,
    TextSelection,
    text::{
        bounds::intersect,
        cache::{LruCache, PlainKey},
        decorations::{DecorationLine, extract_decorations},
        fallback::FallbackBudget,
        input::check_text_rules,
        service::{TextRequest, TextService},
        shape::Shaped,
    },
};
use std::sync::Arc;

/// Base direction for shaping and aligning one paragraph.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Default)]
pub enum ParagraphDirection {
    /// Let the first strong character determine the direction.
    #[default]
    Auto,
    /// Set a left-to-right base, including for neutral text.
    LeftToRight,
    /// Set a right-to-left base, including for neutral text.
    RightToLeft,
}

impl ParagraphDirection {
    const fn to_parley(self) -> parley::BaseDirection {
        match self {
            Self::Auto => parley::BaseDirection::Auto,
            Self::LeftToRight => parley::BaseDirection::Ltr,
            Self::RightToLeft => parley::BaseDirection::Rtl,
        }
    }
}

type ShapeKey = (PlainKey<Arc<str>>, ParagraphDirection);

pub(in crate::text) struct ParagraphCache {
    layouts: LruCache<ShapeKey, ParagraphLayout>,
    ink: InkCache,
}
impl Default for ParagraphCache {
    fn default() -> Self {
        Self {
            layouts: LruCache::new(1024, 16 << 20),
            ink: InkCache::default(),
        }
    }
}

/// One shaped paragraph. Clone to reuse geometry and admission decisions.
/// Byte positions refer to its original UTF-8 string. Recreate it when
/// the text, direction, width, font or scale changes.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Component, Element, ParagraphDirection, Runtime, RuntimeError, TextStyle, UpdateContext};
/// struct Host;
/// impl Component for Host {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
/// }
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let id = ui.mount_tree(Element::new("example", Host))?;
/// let layout = ui.event(&id, |cx| cx.paragraph("abc", None,
///     TextStyle::Body, ParagraphDirection::Auto))??;
/// assert_eq!(layout.selection(3, 0)?.byte_range(), 0..3);
/// let boxes = layout.cluster_boxes(pert_ui::Rect::from_size(layout.size()))?;
/// assert_eq!(boxes[0].0, 0..1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct ParagraphLayout {
    pub(in crate::text) geometry: TextLayout,
    ink: Arc<Ink>,
}

impl TextService {
    pub(crate) fn paragraph(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        direction: ParagraphDirection,
    ) -> Result<ParagraphLayout, RuntimeError> {
        check_text_rules(text, &['\t'])?;
        let plain = self.plain_key(text, request)?.with_text(Arc::from(text));
        let mut cache_key = (plain, direction);
        if let Some(hit) = self.paragraphs.layouts.get(&cache_key) {
            return Ok(hit.clone());
        }
        let resolved = self.resolve(&RichText::from(text), request)?;
        let key = self.key(resolved, request)?;
        let mut budget = FallbackBudget::new();
        let Shaped { layout, cacheable } = self.shape(&key, direction.to_parley(), &mut budget)?;
        self.note_search(&budget, request.reads);
        let scale = key.scale as f32;
        let size = Size::new(layout.full_width() / scale, layout.height() / scale)?;
        let (ink, ink_bytes) = self.paragraphs.ink.collect(&mut self.rasterizer, &layout)?;
        let decorations = extract_decorations(&layout, &key.resolved.colors, scale);
        // Include estimated shaping storage for clusters, runs and lines.
        // Parley does not expose the capacities of all its allocations.
        let bytes = 512
            + ink_bytes
            + layout.len() * 256
            + text.len() * 96
            + decorations.len() * size_of::<DecorationLine>();
        let layout = ParagraphLayout {
            geometry: TextLayout {
                size,
                parts: Arc::default(),
                canvas: [0; 4],
                coverage_bytes: 0,
                colors: Arc::default(),
                decorations,
                ink: None,
                shaped: Arc::new(layout),
                scale,
                origin: [0.; 2],
                signature: Arc::default(),
            },
            ink: Arc::new(ink),
        };
        if cacheable {
            // Shaping may have admitted fallback fonts, which this text now has.
            cache_key.0.fallback_generation = self.registry.fallback_generation();
            self.paragraphs
                .layouts
                .insert(cache_key, layout.clone(), bytes);
        }
        Ok(layout)
    }
}

impl ParagraphLayout {
    /// Logical line-box extent, including hanging whitespace.
    pub fn size(&self) -> Size {
        self.geometry.size()
    }
    /// Number of replaced glyphs, independent of clipping and painting phase.
    pub fn raster_markers(&self) -> usize {
        self.ink.markers.len()
    }
    /// Creates a local selection. Both ends must be grapheme boundaries.
    ///
    /// # Errors
    /// Returns [`TextEditError::InvalidSelection`] for an invalid endpoint.
    pub fn selection(&self, anchor: usize, focus: usize) -> Result<TextSelection, TextEditError> {
        TextSelection::new(&self.geometry, anchor, focus)
    }
    /// Places a collapsed caret at an explicit grapheme boundary. At either
    /// end the only available side takes precedence over the requested one.
    ///
    /// # Errors
    /// Returns [`TextEditError::InvalidSelection`] for an invalid stop.
    pub fn at_byte(
        &self,
        byte: usize,
        affinity: crate::CaretAffinity,
    ) -> Result<TextSelection, TextEditError> {
        let _valid = self.selection(byte, byte)?;
        Ok(TextSelection::at_stop(&self.geometry, byte, affinity))
    }
    /// Restores both visual endpoints, including their side at a wrap or
    /// direction change. The offsets are local UTF-8 bytes.
    ///
    /// # Errors
    /// Returns [`TextEditError::InvalidSelection`] for an invalid endpoint.
    pub fn selection_with_affinity(
        &self,
        anchor: (usize, crate::CaretAffinity),
        focus: (usize, crate::CaretAffinity),
    ) -> Result<TextSelection, TextEditError> {
        let a = self.at_byte(anchor.0, anchor.1)?;
        let b = self.at_byte(focus.0, focus.1)?;
        Ok(a.with_focus(b))
    }
    /// Moves a selection belonging to this paragraph in visual order.
    pub fn moved(
        &self,
        s: TextSelection,
        m: TextMovement,
        extension: SelectionExtension,
    ) -> TextSelection {
        s.moved(&self.geometry, m, extension)
    }
    /// Places a collapsed caret at the nearest stop in paragraph-local logical pixels.
    pub fn at_point(&self, p: Point) -> TextSelection {
        TextSelection::default().at_point(&self.geometry, p, SelectionExtension::Collapse)
    }
    /// Selects the word at a local logical point.
    pub fn word_at_point(&self, p: Point) -> TextSelection {
        TextSelection::word_at_point(&self.geometry, p)
    }
    /// Returns the focus caret in local logical pixels.
    ///
    /// # Errors
    /// Returns a geometry error for invalid shaped coordinates.
    pub fn caret(&self, s: TextSelection) -> Result<Rect, crate::GeometryError> {
        s.caret(&self.geometry)
    }
    /// Returns selected run rectangles in local logical pixels.
    ///
    /// # Errors
    /// Returns a geometry error for invalid shaped coordinates.
    pub fn rectangles(&self, s: TextSelection) -> Result<Vec<Rect>, crate::GeometryError> {
        s.rectangles(&self.geometry)
    }

    /// Returns UTF-8 byte ranges and advance boxes for shaped clusters that
    /// intersect the paragraph-local viewport, in visual order on each line.
    /// Boxes use logical pixels and are returned whole. They include spaces,
    /// exclude zero-area advances and can differ from glyph ink bounds.
    /// A cluster can span multiple characters. Byte order can run backwards.
    ///
    /// Use this to paint many ranges without querying selection geometry
    /// separately for each. Scans lines and the clusters on intersecting
    /// lines once, allocating for returned boxes. No rasterization occurs.
    ///
    /// # Errors
    /// Returns a geometry error for unrepresentable shaped coordinates.
    pub fn cluster_boxes(
        &self,
        viewport: Rect,
    ) -> Result<Vec<(std::ops::Range<usize>, Rect)>, crate::GeometryError> {
        let mut boxes = Vec::new();
        if viewport.is_empty() {
            return Ok(boxes);
        }
        let scale = self.geometry.scale;
        for line in self.geometry.shaped.lines() {
            // Match selection geometry, including the content outside the line box.
            let m = line.metrics();
            let top = m.block_min_coord.min(m.content_block_min_coord) / scale;
            let bottom = m.block_max_coord.max(m.content_block_max_coord) / scale;
            if bottom <= top || bottom <= viewport.y() || top >= viewport.y() + viewport.height() {
                continue;
            }
            let mut x = f64::from(m.offset) + f64::from(m.inline_min_coord);
            for cluster in line.runs().flat_map(|run| run.visual_clusters()) {
                let next = x + f64::from(cluster.advance());
                let left = x as f32 / scale;
                let right = next as f32 / scale;
                x = next;
                if right <= left || right <= viewport.x() || left >= viewport.x() + viewport.width()
                {
                    continue;
                }
                let rect = Rect::new(left, top, right - left, bottom - top)?;
                if !rect.intersection(viewport).is_empty() {
                    boxes.push((cluster.text_range(), rect));
                }
            }
        }
        Ok(boxes)
    }

    /// Draws at a logical origin, clipping to the local viewport. Only visible
    /// cells get masks. Excessive outlines appear as outlined markers.
    ///
    /// # Errors
    /// Returns drawing errors for invalid geometry or reentrant text access.
    pub fn paint(
        &self,
        p: &mut Painter,
        origin: Point,
        viewport: Rect,
        color: Color,
    ) -> Result<(), DrawError> {
        p.text_drawn.set(true);
        p.grid_aligned.set(true);
        if viewport.is_empty() {
            return Ok(());
        }
        let scale = self.geometry.scale;
        let snap = p
            .at_raster_scale(scale)
            .then(|| p.snap_text(origin, p.text_rendering == TextRenderingMode::PhaseLine));
        let origin = [origin.x(), origin.y()];
        let ([x, y], text, phase) = snap.map_or((origin, origin, None), |snap| {
            (snap.origin, snap.lines, snap.phase)
        });
        let place = |[l, t, r, b]: Bounds| {
            Rect::new(
                x + l as f32 / scale,
                y + t as f32 / scale,
                r.saturating_sub(l) as f32 / scale,
                b.saturating_sub(t) as f32 / scale,
            )
        };
        let [left, top, width, height] = viewport.values();
        let crop = rounded([
            ((left - x) * scale).into(),
            ((top - y) * scale).into(),
            ((left + width - x) * scale).into(),
            ((top + height - y) * scale).into(),
        ]);
        p.with_clip(viewport, |p| {
            for tile in self.ink.visible(crop) {
                let image = p.text.with_service(|service| {
                    let ink = &mut service.paragraphs.ink;
                    Ok(ink.tile(&self.ink, tile, phase)?)
                })?;
                let (turn, blend) = (QuarterTurn::None, MaskBlend::Text);
                p.draw_mask_blended(&image, place(tile)?, color, turn, blend);
            }
            for &marker in &self.ink.markers {
                if intersect(marker, crop).is_none() {
                    continue;
                }
                // The four edges, one pixel thick and without shared pixels.
                let [l, t, r, b] = marker;
                for edge in [
                    [l, t, r, t + 1],
                    [l, (b - 1).max(t + 1), r, b],
                    [l, t + 1, l + 1, b - 1],
                    [(r - 1).max(l + 1), t + 1, r, b - 1],
                ] {
                    if intersect(edge, marker).is_some() {
                        p.fill_rect(place(edge)?, color);
                    }
                }
            }
            for line in self.geometry.decorations.iter() {
                let [x, y] = [text[0] + line.x, text[1] + line.y];
                let rect = Rect::new(x, y, line.width, line.thickness)?;
                if rect.intersects(viewport) {
                    line.paint(p, rect, color);
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;
