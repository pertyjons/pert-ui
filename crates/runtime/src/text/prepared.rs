//! The prepared-text cache: bounded by bytes and entries, evicting the least
//! recently used entry, with hashed lookups by preparation key, by plain text
//! and by raster signature.

use super::{
    cache::{CACHE_BYTES, CachedText, Key, LruCache, PlainKey, RasterSignature},
    resolve::Resolved,
};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
};

/// The most prepared texts the cache holds. The byte budget
/// ([`CACHE_BYTES`]) is the primary limit; this one bounds the index sizes
/// when many small texts are prepared. It holds a page of a thousand labels
/// measured at several widths.
pub(super) const TEXT_ENTRIES: usize = 4096;

/// A cached entry with the hashes its indexes hold it under.
struct Slot {
    entry: CachedText,
    key_hash: u64,
    signature_hash: u64,
}

/// Prepared texts by identity.
pub(super) struct PreparedCache {
    slots: LruCache<u64, Slot>,
    by_key: Index,
    by_signature: Index,
    next_id: u64,
}

/// The identities of the entries under each hash.
#[derive(Default)]
struct Index(HashMap<u64, Vec<u64>>);
impl Index {
    fn add(&mut self, hash: u64, id: u64) {
        self.0.entry(hash).or_default().push(id);
    }
    fn remove(&mut self, hash: u64, id: u64) {
        if let Some(ids) = self.0.get_mut(&hash) {
            ids.retain(|candidate| *candidate != id);
            if ids.is_empty() {
                self.0.remove(&hash);
            }
        }
    }
    /// The entry under `hash` that `matches`, which becomes the most recently
    /// used.
    fn find<'a>(
        &self,
        hash: u64,
        slots: &'a mut LruCache<u64, Slot>,
        matches: impl Fn(&CachedText) -> bool,
    ) -> Option<&'a CachedText> {
        let id = *self
            .0
            .get(&hash)?
            .iter()
            .find(|id| slots.peek(id).is_some_and(|slot| matches(&slot.entry)))?;
        slots.get(&id).map(|slot| &slot.entry)
    }
}

/// Equal keys, and the plain lookup of a key's text, share this hash.
fn key_hash(key: &PlainKey<&str>) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// Hashes what a coverage reuse compares: the text, its raster scale and
/// its positioned glyphs.
fn signature_hash(resolved: &Resolved, scale: f32, signature: &RasterSignature) -> u64 {
    let mut hasher = DefaultHasher::new();
    resolved.text.hash(&mut hasher);
    resolved.default.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    signature.hash(&mut hasher);
    hasher.finish()
}

impl Default for PreparedCache {
    fn default() -> Self {
        Self {
            slots: LruCache::new(TEXT_ENTRIES, CACHE_BYTES),
            by_key: Index::default(),
            by_signature: Index::default(),
            next_id: 0,
        }
    }
}
impl PreparedCache {
    /// The total accounted bytes of the cached entries.
    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        self.slots.bytes
    }
    /// How many entries the cache holds.
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }
    /// The entries, in no order.
    #[cfg(test)]
    pub(super) fn iter(&self) -> impl Iterator<Item = &CachedText> {
        self.slots.values().map(|slot| &slot.entry)
    }
    /// The most recently used or inserted entry.
    #[cfg(test)]
    pub(super) fn newest(&self) -> Option<&CachedText> {
        let (_, id) = self.slots.order.last_key_value()?;
        self.slots.peek(id).map(|slot| &slot.entry)
    }
    /// Empties the cache.
    #[cfg(test)]
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The entry prepared under exactly `key`.
    pub(super) fn find_key(&mut self, key: &Key) -> Option<&CachedText> {
        self.by_key
            .find(key_hash(&key.plain()), &mut self.slots, |entry| {
                entry.key == *key
            })
    }

    /// The entry the plain text of `key` prepares to.
    pub(super) fn find_plain(&mut self, key: &PlainKey<&str>) -> Option<&CachedText> {
        self.by_key.find(key_hash(key), &mut self.slots, |entry| {
            entry.key.plain() == *key && entry.key.resolved.is_plain()
        })
    }

    /// An entry of the same resolved text and raster scale whose positioned
    /// glyphs are `signature`, so its coverage can be reused.
    pub(super) fn find_signature(
        &mut self,
        resolved: &Resolved,
        scale: f32,
        signature: &RasterSignature,
    ) -> Option<&CachedText> {
        let hash = signature_hash(resolved, scale, signature);
        self.by_signature.find(hash, &mut self.slots, |entry| {
            entry.key.resolved == *resolved
                && entry.key.scale as f32 == scale
                && entry.signature.as_ref() == signature
        })
    }

    /// Caches `entry`, evicting the least recently used entries until it fits
    /// both limits. An entry larger than the whole budget is not cached.
    pub(super) fn insert(&mut self, entry: CachedText) {
        let bytes = entry.bytes;
        if bytes > CACHE_BYTES {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let key_hash = key_hash(&entry.key.plain());
        let signature_hash = signature_hash(
            &entry.key.resolved,
            entry.key.scale as f32,
            &entry.signature,
        );
        self.by_key.add(key_hash, id);
        self.by_signature.add(signature_hash, id);
        let slot = Slot {
            entry,
            key_hash,
            signature_hash,
        };
        for (id, evicted) in self.slots.insert(id, slot, bytes) {
            self.by_key.remove(evicted.key_hash, id);
            self.by_signature.remove(evicted.signature_hash, id);
        }
    }
}
