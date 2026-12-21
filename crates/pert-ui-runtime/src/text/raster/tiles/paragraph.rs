//! Reusable paragraph shaping and viewport-local coverage.
use super::{Admission, Bounds, LruCache, Outline, Outlines, SIDE, Shape, Vector, marker, rounded};
use crate::text::{Key, RasterSignature, TextBrush, TextRequest, TextService, effective_scale};
use crate::{
    Color, DrawError, MaskBlend, MaskImage, Painter, Point, QuarterTurn, Rect, RuntimeError,
    SelectionExtension, Size, TextEditError, TextError, TextLayout, TextMovement,
    TextRenderingMode, TextSelection,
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

#[derive(Clone, Hash, PartialEq, Eq)]
struct ShapeKey {
    font: usize,
    format: crate::TextFormat,
    size: u32,
    scale: u64,
    width: Option<u32>,
    direction: ParagraphDirection,
    fallback_generation: u64,
    text: Arc<str>,
}

#[derive(Debug)]
struct Glyph {
    outline: Arc<Outline>,
    pen: Vector,
    bounds: Bounds,
}

#[derive(Debug)]
struct CellInk {
    bounds: Bounds,
    indices: Vec<usize>,
}
#[derive(Debug)]
struct Ink {
    cells: std::collections::BTreeMap<(i32, i32), CellInk>,
    glyphs: Vec<Glyph>,
    markers: Vec<Bounds>,
    identity: Arc<()>,
}

#[derive(Clone)]
struct TileKey(Arc<()>, Bounds, Option<u8>);
impl PartialEq for TileKey {
    fn eq(&self, b: &Self) -> bool {
        Arc::ptr_eq(&self.0, &b.0) && self.1 == b.1 && self.2 == b.2
    }
}
impl Eq for TileKey {}
impl std::hash::Hash for TileKey {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        Arc::as_ptr(&self.0).hash(h);
        self.1.hash(h);
        self.2.hash(h);
    }
}

// Retain the allocation identity with a weak reference. Cache entries
// cannot alias a newly allocated outline even after an LRU eviction.
type MaskKey = (usize, Bounds, [u32; 2]);
type Masks = LruCache<MaskKey, (std::sync::Weak<Outline>, Arc<[u8]>)>;

pub(in crate::text) struct ParagraphCache {
    masks: Masks,
    outlines: Outlines,
    layouts: LruCache<ShapeKey, ParagraphLayout>,
    tiles: LruCache<TileKey, MaskImage>,
}
impl Default for ParagraphCache {
    fn default() -> Self {
        Self {
            masks: LruCache::new(4096, 4 << 20),
            outlines: Outlines(LruCache::new(4096, 8 << 20)),
            layouts: LruCache::new(1024, 16 << 20),
            tiles: LruCache::new(2048, 32 << 20),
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
    geometry: TextLayout,
    ink: Arc<Ink>,
    pub(in crate::text) decorations: Arc<[crate::text::decorations::DecorationLine]>,
}

impl TextService {
    pub(crate) fn paragraph(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        direction: ParagraphDirection,
    ) -> Result<ParagraphLayout, RuntimeError> {
        if text.len() > TextEditError::MAX_TEXT_BYTES {
            return Err(TextEditError::TooLarge.into());
        }
        if text
            .chars()
            .any(|c| (c.is_control() && c != '\t') || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err(TextEditError::InvalidText.into());
        }
        if !request.font_size.is_finite() {
            return Err(TextError::Geometry.into());
        }
        let scale = effective_scale(request.scale, [request.font_size]);
        let px = scale as f32;
        if !px.is_finite()
            || px <= 0.
            || request.font_size <= 0.
            || request.width.is_some_and(|w| !w.is_finite() || w < 0.)
        {
            return Err(TextError::Geometry.into());
        }
        let role = request.format.style().font_role();
        request.reads.set(request.reads.get() | role.mask());
        let font = self
            .registry
            .default_family_index(&mut self.fonts, role)?
            .ok_or(TextError::NoFont)?;
        let mut cache_key = ShapeKey {
            font,
            format: request.format,
            size: request.font_size.to_bits(),
            scale: scale.to_bits(),
            width: request.width.map(f32::to_bits),
            direction,
            fallback_generation: self.registry.fallback_generation(),
            text: text.into(),
        };
        if let Some(hit) = self.paragraphs.layouts.get(&cache_key) {
            return Ok(hit);
        }
        let resolved = self.resolve(&crate::RichText::from(text), request)?;
        let key = Key {
            resolved,
            width: request.width,
            scale,
            fallback_generation: self.registry.fallback_generation(),
        };
        let mut budget = crate::text::fallback::FallbackBudget::new();
        let (layout, cacheable) = self.build_directed(
            &key,
            match direction {
                ParagraphDirection::Auto => parley::BaseDirection::Auto,
                ParagraphDirection::LeftToRight => parley::BaseDirection::Ltr,
                ParagraphDirection::RightToLeft => parley::BaseDirection::Rtl,
            },
            &mut budget,
        )?;
        cache_key.fallback_generation = self.registry.fallback_generation();
        let size = Size::new(layout.full_width() / px, layout.height() / px)?;
        let mut ink = Ink {
            cells: Default::default(),
            glyphs: Vec::new(),
            markers: Vec::new(),
            identity: Arc::new(()),
        };
        let mut grid = Admission::default();
        let mut used = std::collections::HashSet::new();
        let mut stored = 0usize;
        for line in layout.lines() {
            let m = line.metrics();
            let line_box = rounded([
                m.inline_min_coord.into(),
                m.block_min_coord.into(),
                m.inline_max_coord.into(),
                m.block_max_coord.into(),
            ]);
            let halo = line_box[3].saturating_sub(line_box[1]).saturating_mul(2);
            let mut items = Vec::new();
            for item in line.items() {
                let parley::PositionedLayoutItem::GlyphRun(gr) = item else {
                    continue;
                };
                if !matches!(gr.style().brush, TextBrush::Color(_)) {
                    continue;
                }
                let run = gr.run();
                let font = run.font();
                let coords: Vec<_> = run
                    .normalized_coords()
                    .iter()
                    .map(|c| c.to_bits())
                    .collect();
                let skew = run.synthesis().skew().unwrap_or(0.0);
                let mut last = None;
                for (i, g) in gr.positioned_glyphs().enumerate() {
                    let id = u16::try_from(g.id).map_err(|_| TextError::Font)?;
                    let shape = match &last {
                        Some((old, shape)) if *old == id => Shape::clone(shape),
                        _ => {
                            let shape = self
                                .paragraphs
                                .outlines
                                .get(
                                    &mut self.rasterizer,
                                    &font.data,
                                    font.index,
                                    run.font_size(),
                                    &coords,
                                    skew,
                                    id,
                                )
                                .ok_or(TextError::Font)?;
                            last = Some((id, shape.clone()));
                            shape
                        }
                    };
                    let order = if run.is_rtl() { usize::MAX - i } else { i };
                    items.push(((run.text_range().start, order), shape, g, run.font_size()));
                }
            }
            items.sort_by_key(|item| item.0);
            for (_, shape, g, em) in items {
                let pen = Vector::new(g.x, -g.y);
                let mut bounds = [g.x as i32, g.y as i32, g.x as i32, g.y as i32];
                match shape {
                    Shape::Empty => continue,
                    Shape::Ink(outline) => {
                        if used.insert(Arc::as_ptr(&outline)) {
                            stored += size_of::<Outline>()
                                + outline.edges.capacity() * size_of::<super::Edge>();
                        }
                        let [l, t, r, b] = outline.bounds(pen);
                        bounds = [l, b.saturating_neg(), r, t.saturating_neg()];
                        if bounds[1] >= line_box[1].saturating_sub(halo)
                            && bounds[3] <= line_box[3].saturating_add(halo)
                            && grid.admit(bounds, &outline)
                        {
                            ink.glyphs.push(Glyph {
                                outline,
                                pen,
                                bounds,
                            });
                            continue;
                        }
                    }
                    Shape::Excessive => {}
                }
                ink.markers.push(marker(
                    bounds,
                    line_box,
                    [(g.x + g.advance * 0.5) as i32, g.y as i32],
                    em.ceil() as i32,
                ));
            }
        }
        // Index coverage once. Painting visits just the cells that intersect
        // the viewport, including overhang from another line. Keep clipped
        // edge tiles so a tiny viewport never allocates a full cell.
        for (index, glyph) in ink.glyphs.iter().enumerate() {
            let [l, t, r, b] = glyph.bounds;
            for cy in t.div_euclid(SIDE)..=(b - 1).div_euclid(SIDE) {
                for cx in l.div_euclid(SIDE)..=(r - 1).div_euclid(SIDE) {
                    let rect = [
                        l.max(cx * SIDE),
                        t.max(cy * SIDE),
                        r.min((cx + 1).saturating_mul(SIDE)),
                        b.min((cy + 1).saturating_mul(SIDE)),
                    ];
                    let cell = ink.cells.entry((cx, cy)).or_insert_with(|| CellInk {
                        bounds: rect,
                        indices: Vec::new(),
                    });
                    let a = &mut cell.bounds;
                    *a = [
                        a[0].min(rect[0]),
                        a[1].min(rect[1]),
                        a[2].max(rect[2]),
                        a[3].max(rect[3]),
                    ];
                    cell.indices.push(index);
                }
            }
        }
        let cells: usize = ink
            .cells
            .values()
            .map(|c| 128 + c.indices.capacity() * size_of::<usize>())
            .sum();
        let decorations =
            crate::text::decorations::extract_decorations(&layout, &key.resolved.colors, px);
        // Include estimated shaping storage for clusters, runs and lines.
        // Parley does not expose the capacities of all its allocations.
        let bytes = 512
            + cells
            + layout.len() * 256
            + stored
            + text.len() * 96
            + ink.glyphs.capacity() * size_of::<Glyph>()
            + ink.markers.capacity() * size_of::<Bounds>()
            + decorations.len() * size_of::<crate::text::decorations::DecorationLine>();
        let layout = ParagraphLayout {
            geometry: TextLayout {
                size,
                parts: Arc::default(),
                canvas: [0; 4],
                coverage_bytes: 0,
                colors: Arc::default(),
                decorations: Arc::default(),
                ink: None,
                shaped: Arc::new(layout),
                scale: px,
                origin: [0.; 2],
                signature: Arc::new(RasterSignature {
                    canvas: [0; 2],
                    runs: Vec::new(),
                }),
            },
            ink: Arc::new(ink),
            decorations,
        };
        if cacheable {
            self.paragraphs
                .layouts
                .insert(cache_key, layout.clone(), bytes);
        }
        Ok(layout)
    }
}

fn intersect(a: Bounds, b: Bounds) -> Option<Bounds> {
    let out = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (out[0] < out[2] && out[1] < out[3]).then_some(out)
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

    fn tile(
        &self,
        rect: Bounds,
        phase: Option<u8>,
        masks: &mut Masks,
    ) -> Result<MaskImage, RuntimeError> {
        let [left, top, right, bottom] = rect;
        let width = (right - left) as usize;
        let mut pixels = vec![0; width * (bottom - top) as usize];
        let cell = self
            .ink
            .cells
            .get(&(left.div_euclid(SIDE), top.div_euclid(SIDE)));
        for &index in cell.into_iter().flat_map(|cell| &cell.indices) {
            let glyph = &self.ink.glyphs[index];
            let Some([l, t, r, b]) = intersect(rect, glyph.bounds) else {
                continue;
            };
            let mut pen = glyph.pen;
            if let Some(phase) = phase {
                pen.x = (pen.x * 4. + f32::from(phase)).round() * 0.25;
                pen.y = (pen.y * 4.).round() * 0.25;
            }
            let x = pen.x.floor() as i32;
            let y = pen.y.floor() as i32;
            let area = [
                l.saturating_sub(x),
                b.saturating_neg().saturating_sub(y),
                r.saturating_sub(x),
                t.saturating_neg().saturating_sub(y),
            ];
            let sub = Vector::new(pen.x - x as f32, pen.y - y as f32);
            let key = (
                Arc::as_ptr(&glyph.outline) as usize,
                area,
                [sub.x.to_bits(), sub.y.to_bits()],
            );
            let data = if let Some((_, data)) = masks.get(&key) {
                data
            } else {
                let data: Arc<[u8]> = glyph.outline.render(area, sub).into();
                if data.len() <= 4096 {
                    masks.insert(
                        key,
                        (Arc::downgrade(&glyph.outline), data.clone()),
                        data.len() + 128,
                    );
                }
                data
            };
            for (dy, line) in data.chunks((r - l) as usize).rev().enumerate() {
                let start = ((t - top) as usize + dy) * width + (l - left) as usize;
                for (out, &v) in pixels[start..].iter_mut().zip(line) {
                    *out =
                        (u16::from(v) + (u16::from(*out) * (255 - u16::from(v)) + 127) / 255) as u8;
                }
            }
        }
        MaskImage::new(width as u32, (bottom - top) as u32, pixels)
            .map_err(|_| TextError::Geometry.into())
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
        let s = self.geometry.scale;
        let mut x = origin.x();
        let mut y = origin.y();
        let mut phase = None;
        if (p.physical_scale - f64::from(s)).abs() < 0.001 {
            let [ox, oy] = p.physical_origin;
            y = (((oy + f64::from(y) * p.physical_scale).round() - oy) / p.physical_scale) as f32;
            if p.text_rendering == TextRenderingMode::PhaseLine {
                let pos = ((ox + f64::from(x) * p.physical_scale) * 4.).round() * 0.25;
                phase = Some(((pos - pos.floor()) * 4.) as u8);
                x = ((pos.floor() - ox) / p.physical_scale) as f32;
            }
        }
        let [vx, vy, w, h] = viewport.values();
        let crop = rounded([
            ((vx - x) * s).into(),
            ((vy - y) * s).into(),
            ((vx + w - x) * s).into(),
            ((vy + h - y) * s).into(),
        ]);
        if viewport.is_empty() {
            return Ok(());
        }
        p.with_clip(viewport, |p| -> Result<(), DrawError> {
            for cell in self.ink.cells.values() {
                let Some(rect) = intersect(cell.bounds, crop) else {
                    continue;
                };
                let key = TileKey(self.ink.identity.clone(), rect, phase);
                let image = p.text.with_service(|service| {
                    let cache = &mut service.paragraphs.tiles;
                    if let Some(hit) = cache.get(&key) {
                        return Ok(hit);
                    }
                    let image = self.tile(rect, phase, &mut service.paragraphs.masks)?;
                    cache.insert(
                        key,
                        image.clone(),
                        image.width() as usize * image.height() as usize,
                    );
                    Ok(image)
                })?;
                let [l, t, r, b] = rect;
                p.draw_mask_blended(
                    &image,
                    Rect::new(
                        x + l as f32 / s,
                        y + t as f32 / s,
                        (r - l) as f32 / s,
                        (b - t) as f32 / s,
                    )?,
                    color,
                    QuarterTurn::None,
                    MaskBlend::Text,
                );
            }
            for &[l, t, r, b] in &self.ink.markers {
                if intersect([l, t, r, b], crop).is_none() {
                    continue;
                }
                let w = r.saturating_sub(l);
                let h = b.saturating_sub(t);
                for [i, j, w, h] in [
                    [l, t, w, 1],
                    [l, b - 1, w, i32::from(h > 1)],
                    [l, t + 1, 1, h - 2],
                    [r - 1, t + 1, i32::from(w > 1), h - 2],
                ] {
                    if w <= 0 || h <= 0 {
                        continue;
                    }
                    p.fill_rect(
                        Rect::new(
                            x + i as f32 / s,
                            y + j as f32 / s,
                            w as f32 / s,
                            h as f32 / s,
                        )?,
                        color,
                    );
                }
            }
            if !self.decorations.is_empty() {
                let dec_x = x + phase.map_or(0.0, |ph| f32::from(ph) * 0.25 / s);
                let v_right = vx + w;
                let v_bottom = vy + h;
                for line in self.decorations.iter() {
                    let rx = dec_x + line.x;
                    let ry = y + line.y;
                    if rx + line.width <= vx
                        || rx >= v_right
                        || ry + line.thickness <= vy
                        || ry >= v_bottom
                    {
                        continue;
                    }
                    let tint = crate::text::decorations::resolve_color(p, line.color, color);
                    crate::text::decorations::paint_line(
                        p,
                        Rect::new(rx, ry, line.width, line.thickness)?,
                        line.width,
                        line.thickness,
                        tint,
                    );
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Component, Element, Runtime, TextStyle, UpdateContext};
    struct Empty;
    impl Component for Empty {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
    }
    #[test]
    fn visible_clusters_follow_wrapping_and_bidi_selection() -> Result<(), RuntimeError> {
        let mut ui = Runtime::with_fonts(TextService::noto_source());
        let id = ui.mount_tree(Element::new("root", Empty))?;
        ui.event(&id, |cx| -> Result<(), RuntimeError> {
            let text = "abc אבג abc אבג abc אבג";
            let layout = cx.paragraph(
                text,
                Some(72.),
                TextStyle::Body,
                ParagraphDirection::LeftToRight,
            )?;
            let full = Rect::from_size(layout.size());
            let boxes = layout.cluster_boxes(full)?;
            assert!(boxes.windows(2).any(|p| p[0].0.start > p[1].0.start));
            assert!(boxes.last().unwrap().1.y() > boxes[0].1.y());
            for (bytes, rect) in &boxes {
                let selection = layout.selection(bytes.start, bytes.end)?;
                let expected = layout.rectangles(selection)?[0];
                assert!((rect.x() - expected.x()).abs() < 0.001);
                assert!((rect.width() - expected.width()).abs() < 0.001);
                assert_eq!(rect.y(), expected.y());
                assert!((rect.height() - expected.height()).abs() < 0.001);
            }
            assert!(layout.cluster_boxes(Rect::new(1., 1., 0., 1.)?)?.is_empty());
            let first = boxes[0].1;
            let slice = Rect::new(first.x() + first.width() / 2., first.y(), 1., 1.)?;
            assert_eq!(layout.cluster_boxes(slice)?, boxes[..1]);
            Ok(())
        })?
    }

    #[test]
    fn oversized_paragraph_is_selectable_and_tiles_are_cropped() -> Result<(), RuntimeError> {
        let mut ui = Runtime::with_fonts(TextService::noto_source());
        let id = ui.mount_tree(Element::new("root", Empty))?;
        ui.event(&id, |cx| -> Result<(), RuntimeError> {
            let content = "H".repeat(TextEditError::MAX_TEXT_BYTES);
            let line = cx.paragraph(
                &content,
                None,
                TextStyle::Monospace,
                ParagraphDirection::Auto,
            )?;
            assert!(line.size().width() > 8192.);
            assert_eq!(line.raster_markers(), 0);
            let saved = line.selection_with_affinity(
                (1, crate::CaretAffinity::Downstream),
                (5, crate::CaretAffinity::Upstream),
            )?;
            assert_eq!(saved.byte_range(), 1..5);
            assert_eq!(saved.anchor_affinity(), crate::CaretAffinity::Downstream);
            assert_eq!(saved.affinity(), crate::CaretAffinity::Upstream);
            let end = line.selection(content.len(), content.len())?;
            assert!(line.caret(end)?.x() > 8192.);
            assert_eq!(
                line.tile([0, 0, 320, 24], Some(0), &mut Masks::new(64, 1 << 20))?
                    .width(),
                320
            );
            let empty = cx.paragraph(
                "",
                Some(10.),
                TextStyle::Body,
                ParagraphDirection::RightToLeft,
            )?;
            assert!(empty.size().height() > 0.);
            assert!(
                cx.paragraph("a\nb", None, TextStyle::Body, ParagraphDirection::Auto)
                    .is_err()
            );
            assert!(
                cx.paragraph(
                    &(content + "x"),
                    None,
                    TextStyle::Body,
                    ParagraphDirection::Auto
                )
                .is_err()
            );
            Ok(())
        })?
    }
}
