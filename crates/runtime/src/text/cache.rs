//! Cache keys, raster signatures and the bounded least-recently-used cache.

use super::{
    layout::TextLayout,
    raster,
    resolve::{Resolved, Typeface},
};
use std::{
    collections::{BTreeMap, HashMap},
    hash::{Hash, Hasher},
    sync::Arc,
};

/// The prepared-text cache budget in bytes, a policy separate from mask size.
pub(super) const CACHE_BYTES: usize = 16 * 1024 * 1024;
/// Keep enough phase-specific lines for several scrolling frames while the
/// coverage budget remains the primary memory limit.
pub(super) const PHASE_LINE_ENTRIES: usize = 2048;

/// The bits of a float under `==`: zero's two signs hash alike. Callers reject
/// NaN, which equals nothing and so needs no consistent hash.
fn float_bits(value: f32) -> u32 {
    if value == 0.0 { 0 } else { value.to_bits() }
}
fn double_bits(value: f64) -> u64 {
    if value == 0.0 { 0 } else { value.to_bits() }
}

impl Hash for Typeface {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.font.hash(state);
        float_bits(self.size).hash(state);
        self.weight.hash(state);
        self.font_style.hash(state);
        self.underline.hash(state);
        self.strikethrough.hash(state);
    }
}

#[derive(PartialEq)]
pub(super) struct Key {
    pub(super) resolved: Resolved,
    pub(super) width: Option<f32>,
    pub(super) scale: f64,
    pub(super) fallback_generation: u64,
}
impl Key {
    /// The part of the key that plain text has too.
    pub(super) fn plain(&self) -> PlainKey<&str> {
        PlainKey {
            text: &self.resolved.text,
            face: self.resolved.default,
            width: self.width,
            scale: self.scale,
            fallback_generation: self.fallback_generation,
        }
    }
}
/// Everything that decides how text in one typeface is prepared. A lookup
/// borrows the text and resolves nothing. No float in it is NaN.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct PlainKey<T> {
    pub(super) text: T,
    pub(super) face: Typeface,
    pub(super) width: Option<f32>,
    pub(super) scale: f64,
    pub(super) fallback_generation: u64,
}
impl<T> PlainKey<T> {
    /// The same key with the text held as a cache keeps it.
    pub(super) fn with_text<U>(self, text: U) -> PlainKey<U> {
        PlainKey {
            text,
            face: self.face,
            width: self.width,
            scale: self.scale,
            fallback_generation: self.fallback_generation,
        }
    }
}
impl<T: PartialEq> Eq for PlainKey<T> {}
impl<T: Hash> Hash for PlainKey<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text.hash(state);
        self.face.hash(state);
        self.width.map(float_bits).hash(state);
        double_bits(self.scale).hash(state);
        self.fallback_generation.hash(state);
    }
}

#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub(super) struct RasterSignature {
    pub(super) canvas: [i64; 2],
    pub(super) runs: Vec<RasterRun>,
}
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct RasterRun {
    pub(super) font: raster::InstanceKey,
    pub(super) glyphs: Vec<(u32, u32, u32)>,
    pub(super) brush: usize,
    // Target ink center and line bounds, in physical coordinates.
    pub(super) alignment: Option<[u32; 3]>,
}
#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) struct PhaseGlyphKey {
    pub(super) font: raster::InstanceKey,
    pub(super) glyph: u16,
    pub(super) phase: [u8; 2],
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
impl<K: Clone + Eq + Hash, V> LruCache<K, V> {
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
    /// The value of `key`, which becomes the most recently used.
    pub(super) fn get(&mut self, key: &K) -> Option<&V> {
        let (value, _, stamp) = self.entries.get_mut(key)?;
        self.order.remove(stamp);
        *stamp = self.next_stamp;
        self.next_stamp += 1;
        self.order.insert(*stamp, key.clone());
        Some(value)
    }
    /// The value of `key`, whose place in the order stays.
    pub(super) fn peek(&self, key: &K) -> Option<&V> {
        self.entries.get(key).map(|(value, ..)| value)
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
    /// Caches `value` as the most recently used and returns what left the cache
    /// to make room: a value under the same key and the least recently used. A
    /// value larger than the whole budget is not cached.
    pub(super) fn insert(&mut self, key: K, value: V, bytes: usize) -> Vec<(K, V)> {
        let mut left = Vec::new();
        if bytes > self.max_bytes {
            return left;
        }
        left.extend(self.remove(&key).map(|value| (key.clone(), value)));
        while self.entries.len() >= self.max_entries || self.bytes + bytes > self.max_bytes {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            left.extend(self.remove(&oldest).map(|value| (oldest, value)));
        }
        let stamp = self.next_stamp;
        self.next_stamp += 1;
        self.bytes += bytes;
        self.order.insert(stamp, key.clone());
        self.entries.insert(key, (value, bytes, stamp));
        left
    }
    fn remove(&mut self, key: &K) -> Option<V> {
        let (value, bytes, stamp) = self.entries.remove(key)?;
        self.order.remove(&stamp);
        self.bytes -= bytes;
        Some(value)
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
                    size_of_val(&*r.font.coordinates)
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
