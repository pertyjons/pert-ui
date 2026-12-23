//! Cluster-level drawable-glyph fallback helpers shared by `TextLayout` and
//! `ParagraphLayout`.

use super::{Resolved, TextBrush, raster::GlyphRasterizer, registry::NegativeKey};
use crate::{FontStyle, FontWeight};
use std::{collections::HashMap, ops::Range, sync::Arc};

/// Safety-net maximum number of shaping passes in one `build_directed` call.
pub(super) const MAX_FALLBACK_PASSES: usize = 16;

/// Aggregate candidate-face budget shared across one text-preparation or fit
/// operation (including fit retries).
pub(super) const MAX_OPERATION_CANDIDATES: usize = 32;

/// How many times the search for one character can run out of its budget of
/// [`MAX_OPERATION_CANDIDATES`] faces before the character counts as absent,
/// which bounds a provider that never gets further.
pub(super) const MAX_SEARCH_TURNS: u16 = 256;

/// How many turns in a row a waiting search can miss before it is forgotten.
const MAX_MISSED_TURNS: u64 = 64;

/// The searches that go on from turn to turn, until none is left.
///
/// Every turn gives each search one budget, however often its text is prepared
/// meanwhile. A run ends for any provider and any text: a search has a limited
/// number of turns, and a run that searched for more characters than the
/// negative cache remembers starts no new ones, since it would forget the first
/// before it found the last.
#[derive(Debug, Default)]
pub(super) struct SearchRun {
    /// Text was prepared this turn before one of its searches ended.
    pub(super) unfinished: bool,
    pub(super) turn: u64,
    waiting: HashMap<NegativeKey, WaitingSearch>,
    absent: usize,
    absent_bytes: usize,
}

/// A search that waits for its next turn.
#[derive(Clone, Copy, Debug)]
struct WaitingSearch {
    /// How many times it ran out of its budget.
    turns: u16,
    /// The last turn that prepared its text.
    turn: u64,
}

impl SearchRun {
    /// Whether the search for `key` already had its budget this turn.
    pub(super) fn waits(&self, key: &NegativeKey) -> bool {
        self.waiting
            .get(key)
            .is_some_and(|search| search.turn == self.turn)
    }

    /// Whether the run searches for as many characters as it can.
    pub(super) fn refuses(&self, key: &NegativeKey) -> bool {
        !self.waiting.contains_key(key)
            && (self.waiting.len() >= MAX_NEGATIVE_CACHE_ENTRIES
                || self.absent >= MAX_NEGATIVE_CACHE_ENTRIES
                || self.absent_bytes >= MAX_NEGATIVE_CACHE_BYTES)
    }

    /// Lets the search for `key` wait for the next turn, or returns `false`
    /// when it has had all of them. `searched` tells whether it used the budget
    /// itself, and not another search in its text.
    pub(super) fn wait(&mut self, key: &NegativeKey, searched: bool) -> bool {
        let turns = self.waiting.get(key).map_or(0, |search| search.turns) + u16::from(searched);
        if turns >= MAX_SEARCH_TURNS {
            return false;
        }
        let turn = self.turn;
        self.waiting
            .insert(key.clone(), WaitingSearch { turns, turn });
        true
    }

    /// Ends the search for `key`, which found no font.
    pub(super) fn end_absent(&mut self, key: &NegativeKey) {
        self.waiting.remove(key);
        self.absent += 1;
        self.absent_bytes += key.bytes();
    }

    /// Starts the next turn, without the searches whose texts are gone. A window
    /// that is painted seldom can miss some turns.
    pub(super) fn next_turn(&mut self) {
        let ended = self.turn;
        self.waiting
            .retain(|_, search| ended - search.turn < MAX_MISSED_TURNS);
        self.unfinished = false;
        self.turn += 1;
    }

    /// Whether anything is left to forget by [`Self::end`].
    pub(super) fn active(&self) -> bool {
        self.unfinished || self.absent > 0 || !self.waiting.is_empty()
    }

    /// Ends the run.
    pub(super) fn end(&mut self) {
        *self = Self {
            turn: self.turn,
            ..Self::default()
        };
    }
}

/// The bit in a component's font dependency mask for text prepared before the
/// search for one of its characters ended. The bits below are font roles and
/// icons.
pub(crate) const UNFINISHED_SEARCH: u64 = 1 << 63;

/// Maximum number of entries in the session-wide definitive-absence negative
/// cache.
pub(super) const MAX_NEGATIVE_CACHE_ENTRIES: usize = 4096;

/// Approximate byte cap for the session-wide negative cache (1 MiB).
pub(super) const MAX_NEGATIVE_CACHE_BYTES: usize = 1024 * 1024;

/// Inclusive scalar ranges that legitimately require no visible glyph ink on
/// their own (joiners, variation selectors, bidi controls, soft hyphen, tag
/// characters, BOM and inline object replacement).
pub(super) const IGNORABLE_INK_RANGES: &[(char, char)] = &[
    ('\u{00AD}', '\u{00AD}'),   // Soft hyphen
    ('\u{034F}', '\u{034F}'),   // Combining grapheme joiner
    ('\u{061C}', '\u{061C}'),   // Arabic letter mark
    ('\u{180B}', '\u{180F}'),   // Mongolian free variation selectors + MVS
    ('\u{200B}', '\u{200F}'),   // ZWSP, ZWNJ, ZWJ, LRM, RLM
    ('\u{202A}', '\u{202E}'),   // Bidi embeddings/overrides/pop
    ('\u{2060}', '\u{206F}'),   // Word joiner, invisible math ops, bidi isolates
    ('\u{FE00}', '\u{FE0F}'),   // Variation selectors 1..16
    ('\u{FEFF}', '\u{FEFF}'),   // BOM / ZWNBSP
    ('\u{FFFC}', '\u{FFFC}'),   // Object replacement (inline gap)
    ('\u{E0000}', '\u{E007F}'), // Tag characters
    ('\u{E0100}', '\u{E01EF}'), // Variation selectors supplement
];

/// Returns `true` when `ch` legitimately produces no visible glyph ink on its
/// own and must not trigger missing-glyph or blank-outline fallback.
pub(super) fn is_ignorable_for_ink(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || IGNORABLE_INK_RANGES
            .iter()
            .any(|&(lo, hi)| ch >= lo && ch <= hi)
}

/// Returns `true` when `cluster_text` contains at least one scalar that expects
/// visible ink.
pub(super) fn cluster_needs_ink(cluster_text: &str) -> bool {
    cluster_text.chars().any(|ch| !is_ignorable_for_ink(ch))
}

/// Aggregate work budget for one shaping or truncation operation.
#[derive(Clone, Copy, Debug)]
pub(super) struct FallbackBudget {
    pub(super) remaining_candidates: usize,
    /// The result may improve on another attempt, so it is not cached.
    pub(super) hit_limit: bool,
    /// A search stopped at the candidate budget and can go on later.
    pub(super) unfinished: bool,
}

impl FallbackBudget {
    pub(super) const fn new() -> Self {
        Self {
            remaining_candidates: MAX_OPERATION_CANDIDATES,
            hit_limit: false,
            unfinished: false,
        }
    }
}

/// How the search for one cluster's font ended in this operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FontSearch {
    /// This admitted family may cover it.
    Found(usize),
    /// No installed font that can be admitted covers it.
    Absent,
    /// The candidate budget ran out first, and the search goes on next turn.
    Unfinished,
    /// The run has too many searches for another.
    Refused,
}

/// Kind of rendering defect observed on a visible non-icon cluster.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DefectKind {
    /// One or more glyphs in the cluster mapped to `.notdef` (glyph ID 0).
    Missing,
    /// All glyphs in the cluster have non-zero glyph IDs, yet every glyph
    /// draws zero outline commands in the rasterizer.
    CoveredBlank,
}

/// One visible non-icon cluster that needs a drawable fallback font.
#[derive(Clone, Debug)]
pub(super) struct ClusterDefect {
    pub(super) range: Range<usize>,
    pub(super) span_index: usize,
    pub(super) kind: DefectKind,
    pub(super) weight: FontWeight,
    pub(super) style: FontStyle,
}

/// Cache key for lazy blank-outline checks, including normalized variation
/// coordinates so variable instances stay isolated.
pub(super) type BlankGlyphKey = (u64, u32, u16, Arc<[i16]>);

/// Scans `layout` once per logical run (respecting ligature continuations,
/// skipping icon spans, `HiddenTab` brushes and ignorable-only clusters) and
/// returns all clusters requiring drawable fallback.
pub(super) fn collect_defects(
    layout: &parley::Layout<TextBrush>,
    resolved: &Resolved,
    rasterizer: &mut GlyphRasterizer,
    blank_cache: &mut super::LruCache<BlankGlyphKey, bool>,
    check_blank_blob: impl Fn(u64) -> bool,
) -> Vec<ClusterDefect> {
    let mut defects = Vec::new();
    for line in layout.lines() {
        for run in line.runs() {
            let font = run.font();
            let blob_id = font.data.id();
            let check_blanks = check_blank_blob(blob_id);
            let coords: Arc<[i16]> = run
                .normalized_coords()
                .iter()
                .map(|c| c.to_bits())
                .collect::<Vec<_>>()
                .into();
            let skew = run.synthesis().skew().unwrap_or(0.0);
            let font_size = run.font_size();
            let clusters: Vec<_> = run.clusters().collect();
            for (i, cluster) in clusters.iter().enumerate() {
                if cluster.is_ligature_continuation() {
                    continue;
                }
                if !matches!(cluster.style().brush, TextBrush::Color(_)) {
                    continue;
                }
                let start = cluster.text_range().start;
                let mut end = cluster.text_range().end;
                for cont in &clusters[i + 1..] {
                    if !cont.is_ligature_continuation() {
                        break;
                    }
                    end = end.max(cont.text_range().end);
                }
                let range = start..end;
                let Some(cluster_text) = resolved.text.get(range.clone()) else {
                    continue;
                };
                if !cluster_needs_ink(cluster_text) {
                    continue;
                }
                let Some(span_index) = resolved
                    .spans
                    .iter()
                    .position(|span| span.range.start <= start && start < span.range.end)
                else {
                    continue;
                };
                let span = &resolved.spans[span_index];
                if span.icon {
                    continue;
                }

                let mut has_glyph = false;
                let mut has_notdef = false;
                let mut all_blank = check_blanks;
                for glyph in cluster.glyphs() {
                    has_glyph = true;
                    if glyph.id == 0 {
                        has_notdef = true;
                        break;
                    }
                    if all_blank {
                        let Ok(gid) = u16::try_from(glyph.id) else {
                            continue;
                        };
                        let key: BlankGlyphKey = (blob_id, font.index, gid, Arc::clone(&coords));
                        let empty = if let Some(cached) = blank_cache.get(&key) {
                            cached
                        } else {
                            let is_empty = rasterizer.is_glyph_outline_empty(
                                &font.data, font.index, font_size, &coords, skew, gid,
                            );
                            let entry_bytes =
                                size_of::<(BlankGlyphKey, bool)>() + size_of_val(&*coords);
                            blank_cache.insert(key, is_empty, entry_bytes);
                            is_empty
                        };
                        if !empty {
                            all_blank = false;
                        }
                    }
                }
                let kind = if has_notdef {
                    DefectKind::Missing
                } else if has_glyph && all_blank {
                    DefectKind::CoveredBlank
                } else {
                    continue;
                };
                defects.push(ClusterDefect {
                    range,
                    span_index,
                    kind,
                    weight: span.weight,
                    style: span.font_style,
                });
            }
        }
    }
    defects
}

/// Inserts or updates a range-scoped fallback-first family override, preserving
/// unaffected left and right fragments of partially overlapping overrides and
/// coalescing adjacent overrides that target the same `family`.
pub(super) fn upsert_range_override(
    overrides: &mut Vec<(Range<usize>, usize)>,
    range: Range<usize>,
    family: usize,
) {
    if range.is_empty() {
        return;
    }
    let mut next = Vec::with_capacity(overrides.len() + 2);
    for (existing, existing_family) in overrides.drain(..) {
        if existing.end <= range.start || existing.start >= range.end {
            next.push((existing, existing_family));
        } else {
            if existing.start < range.start {
                next.push((existing.start..range.start, existing_family));
            }
            if existing.end > range.end {
                next.push((range.end..existing.end, existing_family));
            }
        }
    }
    next.push((range, family));
    next.sort_by_key(|(r, _)| (r.start, r.end));
    let mut merged: Vec<(Range<usize>, usize)> = Vec::with_capacity(next.len());
    for (r, f) in next {
        if let Some((last_r, last_f)) = merged.last_mut()
            && *last_f == f
            && last_r.end == r.start
        {
            last_r.end = r.end;
        } else {
            merged.push((r, f));
        }
    }
    *overrides = merged;
}

#[cfg(test)]
mod tests;
