//! The ink of a paragraph: its glyphs by raster cell, and the tiles of coverage
//! that painting takes from them.
use super::{Admission, Bounds, Outline, Outlines, SIDE, Shape, Vector, cells, marker, rounded};
use crate::{
    MaskImage, TextError,
    text::{
        bounds::{intersect, union},
        cache::LruCache,
        coverage::{Canvas, glyph_runs},
        raster::{FontInstance, GlyphRasterizer},
        tabs::TextBrush,
    },
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Weak},
};

#[derive(Debug)]
struct Glyph {
    outline: Arc<Outline>,
    pen: Vector,
    bounds: Bounds,
}

#[derive(Debug)]
struct Cell {
    bounds: Bounds,
    indices: Vec<usize>,
}

/// A paragraph's glyphs, in physical pixels from its origin.
#[derive(Debug, Default)]
pub(super) struct Ink {
    cells: BTreeMap<(i32, i32), Cell>,
    glyphs: Vec<Glyph>,
    /// The places of glyphs with too much outline to draw.
    pub(super) markers: Vec<Bounds>,
    /// Tells its tiles from those of other paragraphs, for as long as either
    /// is kept.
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

type MaskKey = (usize, Bounds, [u32; 2]);

pub(super) struct InkCache {
    // Retain the allocation identity with a weak reference. Cache entries
    // cannot alias a newly allocated outline even after an LRU eviction.
    masks: LruCache<MaskKey, (Weak<Outline>, Arc<[u8]>)>,
    outlines: Outlines,
    tiles: LruCache<TileKey, MaskImage>,
}
impl Default for InkCache {
    fn default() -> Self {
        Self {
            masks: LruCache::new(4096, 4 << 20),
            outlines: Outlines(LruCache::new(4096, 8 << 20)),
            tiles: LruCache::new(2048, 32 << 20),
        }
    }
}

impl InkCache {
    /// The ink of a shaped paragraph and its estimated size in bytes. A glyph
    /// that would cost too much to draw, or that reaches far outside its line,
    /// becomes a marker.
    pub(super) fn collect(
        &mut self,
        rasterizer: &mut GlyphRasterizer,
        layout: &parley::Layout<TextBrush>,
    ) -> Result<(Ink, usize), TextError> {
        let mut ink = Ink::default();
        let mut grid = Admission::default();
        let mut used = HashSet::new();
        let mut bytes = 0;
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
            for glyph_run in glyph_runs(&line) {
                if !matches!(glyph_run.style().brush, TextBrush::Color(_)) {
                    continue;
                }
                let run = glyph_run.run();
                let font = FontInstance::of(run);
                // A repeated glyph does not ask the cache again.
                let mut last: Option<(u16, Shape)> = None;
                for (i, glyph) in glyph_run.positioned_glyphs().enumerate() {
                    let id = u16::try_from(glyph.id).map_err(|_| TextError::Font)?;
                    let shape = match &last {
                        Some((glyph, shape)) if *glyph == id => shape.clone(),
                        _ => self
                            .outlines
                            .get(rasterizer, &font, id)
                            .ok_or(TextError::Font)?,
                    };
                    last = Some((id, shape.clone()));
                    let order = if run.is_rtl() { usize::MAX - i } else { i };
                    let order = (run.text_range().start, order);
                    items.push((order, shape, glyph, run.font_size()));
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
                            bytes += outline.bytes();
                        }
                        let [l, t, r, b] = outline.bounds(pen);
                        bounds = [l, b.saturating_neg(), r, t.saturating_neg()];
                        if bounds[1] >= line_box[1].saturating_sub(halo)
                            && bounds[3] <= line_box[3].saturating_add(halo)
                            && grid.admit(bounds, &outline)
                        {
                            ink.add(Glyph {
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
        for cell in ink.cells.values() {
            bytes += 128 + cell.indices.capacity() * size_of::<usize>();
        }
        bytes += ink.glyphs.capacity() * size_of::<Glyph>()
            + ink.markers.capacity() * size_of::<Bounds>();
        Ok((ink, bytes))
    }

    /// The coverage of `bounds`, which lies in one cell of `ink`, with the
    /// glyphs moved to quarter pixels when it has a `phase`.
    pub(super) fn tile(
        &mut self,
        ink: &Ink,
        bounds: Bounds,
        phase: Option<u8>,
    ) -> Result<MaskImage, TextError> {
        let key = TileKey(ink.identity.clone(), bounds, phase);
        if let Some(tile) = self.tiles.get(&key) {
            return Ok(tile.clone());
        }
        let tile = self.render(ink, bounds, phase)?;
        self.tiles.insert(key, tile.clone(), tile.pixels().len());
        Ok(tile)
    }

    fn render(
        &mut self,
        ink: &Ink,
        bounds: Bounds,
        phase: Option<u8>,
    ) -> Result<MaskImage, TextError> {
        let mut canvas = Canvas::new(bounds.map(i64::from))?;
        let cell = cells(bounds).next().and_then(|cell| ink.cells.get(&cell));
        for &index in cell.into_iter().flat_map(|cell| &cell.indices) {
            let glyph = &ink.glyphs[index];
            let Some([l, t, r, b]) = intersect(bounds, glyph.bounds) else {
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
            let offset = Vector::new(pen.x - x as f32, pen.y - y as f32);
            let mask = self.mask(&glyph.outline, area, offset);
            // The outline's rows go upward.
            let rows = mask.chunks((r - l) as usize).rev();
            canvas.lay([i64::from(l), i64::from(t)], rows)?;
        }
        canvas.into_mask()
    }

    fn mask(&mut self, outline: &Arc<Outline>, area: Bounds, offset: Vector) -> Arc<[u8]> {
        let key = (
            Arc::as_ptr(outline) as usize,
            area,
            [offset.x.to_bits(), offset.y.to_bits()],
        );
        if let Some((_, mask)) = self.masks.get(&key) {
            return mask.clone();
        }
        let mask: Arc<[u8]> = outline.render(area, offset).into();
        if mask.len() <= 4096 {
            let entry = (Arc::downgrade(outline), mask.clone());
            self.masks.insert(key, entry, mask.len() + 128);
        }
        mask
    }
}

impl Ink {
    /// Adds a glyph and indexes it once. Painting draws just the cells that
    /// intersect the viewport, including overhang from another line. Clipped
    /// edge tiles mean that a tiny viewport never allocates a full cell.
    fn add(&mut self, glyph: Glyph) {
        for (column, row) in cells(glyph.bounds) {
            let cell = [
                column * SIDE,
                row * SIDE,
                (column + 1).saturating_mul(SIDE),
                (row + 1).saturating_mul(SIDE),
            ];
            let Some(part) = intersect(glyph.bounds, cell) else {
                continue;
            };
            let cell = self.cells.entry((column, row)).or_insert_with(|| Cell {
                bounds: part,
                indices: Vec::new(),
            });
            cell.bounds = union(cell.bounds, part);
            cell.indices.push(self.glyphs.len());
        }
        self.glyphs.push(glyph);
    }
    /// The parts of the cells that `crop` shows, each in one tile.
    pub(super) fn visible(&self, crop: Bounds) -> impl Iterator<Item = Bounds> {
        self.cells
            .values()
            .filter_map(move |cell| intersect(cell.bounds, crop))
    }
}
