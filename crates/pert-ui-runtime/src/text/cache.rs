//! Cache keys, raster signatures and the bounded least-recently-used cache.

use super::{layout::TextLayout, raster, service::Resolved};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// The prepared-text cache budget in bytes, a policy separate from mask size.
pub(super) const CACHE_BYTES: usize = 16 * 1024 * 1024;
/// Keep enough phase-specific lines for several scrolling frames while the
/// coverage budget remains the primary memory limit.
pub(super) const PHASE_LINE_ENTRIES: usize = 2048;

#[derive(PartialEq)]
pub(super) struct Key {
    pub(super) resolved: Resolved,
    pub(super) width: Option<f32>,
    pub(super) scale: f64,
    pub(super) fallback_generation: u64,
}
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct RasterSignature {
    pub(super) canvas: [i64; 2],
    pub(super) runs: Vec<RasterRun>,
}
/// Normalizes an optional synthesis skew angle to hashable bits (`0` for
/// upright / zero / non-finite).
pub(super) fn skew_bits(skew: Option<f32>) -> u32 {
    match skew {
        Some(deg) if deg.is_finite() && deg != 0.0 => deg.to_bits(),
        _ => 0,
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct RasterRun {
    pub(super) font: (u64, u32),
    pub(super) size: u32,
    pub(super) coordinates: Vec<i16>,
    pub(super) skew: u32,
    pub(super) glyphs: Vec<(u32, u32, u32)>,
    pub(super) brush: usize,
    // Target ink center and line bounds, in physical coordinates.
    pub(super) alignment: Option<[u32; 3]>,
}
#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) struct PhaseGlyphKey {
    pub(super) font: (u64, u32),
    pub(super) size: u32,
    pub(super) coordinates: Vec<i16>,
    pub(super) skew: u32,
    pub(super) glyph: u16,
    pub(super) phase: [u8; 2],
}
#[derive(Clone)]
pub(super) struct CachedGlyph {
    pub(super) image: Arc<raster::GlyphRaster>,
}
/// Bounded LRU cache keyed by `K`, evicting least-recently-used entries by
/// entry count and byte budget.
pub(super) struct LruCache<K, V> {
    entries: HashMap<K, (V, usize, u64)>,
    pub(super) order: BTreeMap<u64, K>,
    next_stamp: u64,
    pub(super) bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}
impl<K: Clone + Eq + std::hash::Hash, V: Clone> LruCache<K, V> {
    pub(super) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            next_stamp: 0,
            bytes: 0,
            max_entries,
            max_bytes,
        }
    }
    pub(super) fn get(&mut self, key: &K) -> Option<V> {
        let (value, _, stamp) = self.entries.get_mut(key)?;
        self.order.remove(stamp);
        let next = self.next_stamp;
        self.next_stamp += 1;
        *stamp = next;
        self.order.insert(next, key.clone());
        Some(value.clone())
    }
    pub(super) fn contains_key(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
    #[cfg(test)]
    pub(super) fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(k, (v, _, _))| (k, v))
    }
    #[cfg(test)]
    pub(super) fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.values().map(|(v, _, _)| v)
    }
    #[cfg(test)]
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }
    pub(super) fn insert(&mut self, key: K, value: V, bytes: usize) {
        if bytes > self.max_bytes {
            return;
        }
        if let Some((_, old_bytes, old_stamp)) = self.entries.remove(&key) {
            self.order.remove(&old_stamp);
            self.bytes -= old_bytes;
        }
        while self.entries.len() >= self.max_entries || self.bytes + bytes > self.max_bytes {
            let Some((_, old_key)) = self.order.pop_first() else {
                break;
            };
            if let Some((_, old_bytes, _)) = self.entries.remove(&old_key) {
                self.bytes -= old_bytes;
            }
        }
        let stamp = self.next_stamp;
        self.next_stamp += 1;
        self.bytes += bytes;
        self.order.insert(stamp, key.clone());
        self.entries.insert(key, (value, bytes, stamp));
    }
}
#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) struct PhaseLineKey {
    pub(super) signature: Arc<RasterSignature>,
    pub(super) scale: u32,
    pub(super) phase: [u8; 2],
    pub(super) canvas_origin: [i64; 2],
}
impl RasterSignature {
    pub(super) fn bytes(&self) -> usize {
        self.runs.capacity() * size_of::<RasterRun>()
            + self
                .runs
                .iter()
                .map(|r| {
                    r.coordinates.capacity() * size_of::<i16>()
                        + r.glyphs.capacity() * size_of::<(u32, u32, u32)>()
                })
                .sum::<usize>()
    }
}
pub(super) struct CachedText {
    pub(super) key: Key,
    pub(super) signature: Arc<RasterSignature>,
    pub(super) layout: TextLayout,
    pub(super) bytes: usize,
}
