//! Shaping text and repairing the characters its fonts cannot draw, with the
//! families there are and those a search finds.

use super::{
    cache::Key,
    discovery::FontDiscoveryRequest,
    fallback::{FallbackBudget, cluster_needs_ink},
    raster::FontInstance,
    registry::{NegativeKey, Registry},
    resolve::Resolved,
    service::TextService,
    shape::Shaped,
    tabs::TextBrush,
};
use crate::RuntimeError;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// Safety-net maximum number of shaping passes in one [`TextService::shape`] call.
const MAX_FALLBACK_PASSES: usize = 16;

/// How the search for one cluster's font ended in this operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FontSearch {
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
enum DefectKind {
    /// One or more glyphs in the cluster mapped to `.notdef` (glyph ID 0).
    Missing,
    /// All glyphs in the cluster have non-zero glyph IDs, yet every glyph
    /// draws zero outline commands in the rasterizer.
    CoveredBlank,
}

/// One visible non-icon cluster that needs a drawable fallback font.
#[derive(Clone, Debug)]
struct ClusterDefect {
    range: Range<usize>,
    span_index: usize,
    kind: DefectKind,
}

/// Cache key for lazy blank-outline checks, including normalized variation
/// coordinates so variable instances stay isolated.
pub(super) type BlankGlyphKey = ((u64, u32), u16, Arc<[i16]>);

/// The families of a text's spans and of the ranges in them that were repaired.
pub(super) struct Families {
    pub(super) spans: Vec<Vec<usize>>,
    pub(super) repaired: Vec<(Range<usize>, Vec<usize>)>,
}
impl Families {
    fn new(registry: &Registry, resolved: &Resolved, overrides: &[(Range<usize>, usize)]) -> Self {
        let fallbacks = registry.fallback_family_indices();
        let spans: Vec<Vec<_>> = resolved
            .spans
            .iter()
            .map(|span| {
                // An icon has only its own family.
                let others = if span.icon { &[][..] } else { &fallbacks };
                let font = span.face.font;
                let others = others.iter().copied().filter(|family| *family != font);
                std::iter::once(font).chain(others).collect()
            })
            .collect();
        let repaired = overrides
            .iter()
            .map(|(range, first)| {
                let span = resolved.span_at(range.start).map(|span| &spans[span]);
                let others = span.into_iter().flatten().filter(|family| *family != first);
                (
                    range.clone(),
                    [first].into_iter().chain(others).copied().collect(),
                )
            })
            .collect();
        Self { spans, repaired }
    }
}

/// What the passes over one text did about its defects.
#[derive(Default)]
struct Repairs {
    /// The families that come first in parts of the text.
    overrides: Vec<(Range<usize>, usize)>,
    /// The families each range had already.
    tried: HashMap<Range<usize>, Vec<usize>>,
    /// The families that were found in the last pass and joined the fallback
    /// families, where the shaper may pass them over.
    appended: HashMap<Range<usize>, usize>,
    /// Overrides whose effect the next pass shows.
    pending: HashMap<Range<usize>, (NegativeKey, usize)>,
}
impl Repairs {
    /// Notes that `range` gets `family`; false when it had it before.
    fn try_family(&mut self, range: &Range<usize>, family: usize) -> bool {
        let tried = self.tried.entry(range.clone()).or_default();
        let new = !tried.contains(&family);
        if new {
            tried.push(family);
        }
        new
    }
    fn tried(&self, range: &Range<usize>) -> &[usize] {
        self.tried.get(range).map_or(&[], Vec::as_slice)
    }
    /// Puts `family` first in `range`.
    fn put_first(&mut self, range: Range<usize>, key: NegativeKey, family: usize) {
        upsert_range_override(&mut self.overrides, range.clone(), family);
        self.pending.insert(range, (key, family));
    }
}

impl TextService {
    /// Shapes the text of `key`, looking for a font for each character that the
    /// ones there are cannot draw.
    pub(super) fn shape(
        &mut self,
        key: &Key,
        direction: parley::BaseDirection,
        budget: &mut FallbackBudget,
    ) -> Result<Shaped, RuntimeError> {
        #[cfg(test)]
        self.probe.count_shaping(&key.resolved.text);
        let resolved = &key.resolved;
        let mut repairs = Repairs::default();
        // Which families map which clusters, as asked in this text.
        let mut family_maps: HashMap<(usize, &str), bool> = HashMap::new();
        let mut pass = 0;
        loop {
            pass += 1;
            let families = Families::new(&self.registry, resolved, &repairs.overrides);
            let layout = self.build_with_tabs(key, &families, direction)?;
            if !self.registry.has_discovery() {
                return Ok(Shaped {
                    layout,
                    cacheable: true,
                });
            }
            let defects = self.collect_defects(&layout, resolved);
            // Any previously overridden range that is no longer defective
            // succeeded: persist the repair in the session cache so future
            // texts and paragraphs reuse it immediately without re-querying.
            let defective: HashSet<_> = defects.iter().map(|defect| &defect.range).collect();
            repairs.pending.retain(|range, (key, family)| {
                let pending = defective.contains(range);
                if !pending {
                    self.registry.record_override_repair(key.clone(), *family);
                }
                pending
            });
            if pass == MAX_FALLBACK_PASSES && !defects.is_empty() {
                budget.hit_limit = true;
            }
            if defects.is_empty() || pass == MAX_FALLBACK_PASSES {
                return Ok(Shaped {
                    layout,
                    cacheable: !budget.hit_limit,
                });
            }
            // If any cluster is `.notdef` and unoverridden source defaults
            // (`Body`/`Monospace`) are still unresolved, resolve them first.
            let missing = |defect: &ClusterDefect| defect.kind == DefectKind::Missing;
            if defects.iter().any(missing)
                && self.registry.resolve_source_fallbacks(&mut self.fonts)?
            {
                continue;
            }

            let mut progress = false;
            let mut appended = std::mem::take(&mut repairs.appended);
            // Deduplicate identical cluster queries within the same pass so
            // repeated missing clusters (e.g. "★ ★ ★") trigger one query.
            let mut found: HashMap<NegativeKey, Option<usize>> = HashMap::new();
            for defect in defects {
                let Some(text) = resolved.text.get(defect.range.clone()) else {
                    continue;
                };
                let face = &resolved.spans[defect.span_index].face;
                let families = &families.spans[defect.span_index];
                let range = &defect.range;
                let key = NegativeKey {
                    text: text.to_owned(),
                    weight: face.weight,
                    style: face.font_style,
                    primary_family: face.font,
                };
                // 1. Put a family appended on the previous pass first if the
                //    same range is still `.notdef` (e.g. cmap-covered by primary
                //    but missing after shaping).
                let escalated = missing(&defect)
                    .then(|| appended.remove(range))
                    .flatten()
                    .filter(|family| !repairs.overrides.contains(&(range.clone(), *family)));
                // 2. Reuse a session-remembered range override before querying
                //    discovery (keeps covered-blank / escalated repairs working
                //    across subsequent layouts, paragraphs and cache evictions).
                let known = escalated.or_else(|| {
                    let family = self.registry.override_repair(&key)?;
                    repairs.try_family(range, family).then_some(family)
                });
                // 3. Try any already-admitted fallback family in this span that
                //    maps the cluster as a fallback-first override before
                //    calling the provider or negative-caching. Shaping skips
                //    such a family when an earlier one claims the cluster but
                //    draws it blank or, after shaping, as `.notdef`. The others
                //    cannot help, and trying them would use up the passes.
                //    Half of the passes are left for families the search finds.
                let known = known.or_else(|| {
                    if repairs.tried(range).len() >= MAX_FALLBACK_PASSES / 2 {
                        return None;
                    }
                    let family = families.iter().copied().find(|&family| {
                        family != face.font
                            && !repairs.tried(range).contains(&family)
                            && *family_maps
                                .entry((family, text))
                                .or_insert_with(|| self.registry.family_maps(family, text))
                    })?;
                    repairs.try_family(range, family).then_some(family)
                });
                if let Some(family) = known {
                    repairs.put_first(defect.range, key, family);
                    progress = true;
                    continue;
                }
                // 4. Search for one, once for identical clusters in this pass.
                let family = match found.get(&key) {
                    Some(family) => *family,
                    None => {
                        let had = families.iter().chain(repairs.tried(range));
                        let family = self.search_font(&key, had, budget)?;
                        found.insert(key.clone(), family);
                        family
                    }
                };
                let Some(family) = family.filter(|family| repairs.try_family(range, *family))
                else {
                    continue;
                };
                if defect.kind == DefectKind::CoveredBlank || families.contains(&family) {
                    repairs.put_first(defect.range, key, family);
                } else {
                    repairs.appended.insert(defect.range, family);
                }
                progress = true;
            }
            if !progress {
                return Ok(Shaped {
                    layout,
                    cacheable: !budget.hit_limit,
                });
            }
        }
    }

    /// The font to use for `key`, which the families in `had` do not draw:
    /// admitted by a search that goes on where an earlier turn left it, or
    /// `None` when there is none or not yet.
    fn search_font<'f>(
        &mut self,
        key: &NegativeKey,
        had: impl Iterator<Item = &'f usize>,
        budget: &mut FallbackBudget,
    ) -> Result<Option<usize>, RuntimeError> {
        if self.registry.is_negative_cached(key) {
            return Ok(None);
        }
        let mut rejected: Vec<u64> = self.registry.rejected_admission_ids().collect();
        for &family in had {
            if let Some(id) = self.registry.family_provider_id(family)
                && !rejected.contains(&id)
            {
                rejected.push(id);
            }
        }
        match self.run_search(key, rejected, budget)? {
            FontSearch::Found(family) => return Ok(Some(family)),
            FontSearch::Absent => {
                // Admitted families are tried before this is asked, so
                // it holds whichever of them stayed blank.
                self.search.end_absent(key);
                self.registry.insert_negative_cache(key.clone());
            }
            FontSearch::Unfinished => {
                budget.hit_limit = true;
                budget.unfinished = true;
            }
            FontSearch::Refused => budget.hit_limit = true,
        }
        Ok(None)
    }

    /// Asks discovery for a family covering the text of `key`, besides those in
    /// `rejected`, until one is admitted, none is left or the budget is used
    /// up. A search that used up its budget waits for the next turn. A family
    /// the runtime cannot admit, such as one too large for what remains of the
    /// byte limit, is passed over for the next.
    fn run_search(
        &mut self,
        key: &NegativeKey,
        mut rejected: Vec<u64>,
        budget: &mut FallbackBudget,
    ) -> Result<FontSearch, RuntimeError> {
        if self.search.waits(key) {
            return Ok(FontSearch::Unfinished);
        }
        if self.search.refuses(key) {
            return Ok(FontSearch::Refused);
        }
        let mut searched = false;
        loop {
            // Nothing more can be admitted, so looking further is useless.
            if self.registry.discovery_full() {
                return Ok(FontSearch::Absent);
            }
            if budget.remaining_candidates == 0 {
                return Ok(if self.search.wait(key, searched) {
                    FontSearch::Unfinished
                } else {
                    FontSearch::Absent
                });
            }
            let request = FontDiscoveryRequest::new(
                &key.text,
                key.weight,
                key.style,
                &rejected,
                budget.remaining_candidates,
            );
            let outcome = self.registry.discover_fallback(&request)?;
            searched = true;
            if outcome.is_budget_exhausted() {
                budget.remaining_candidates = 0;
                continue;
            }
            // Every answer costs something, so the loop ends for any provider.
            budget.remaining_candidates = budget
                .remaining_candidates
                .saturating_sub(outcome.candidates_checked().max(1));
            let Some(family) = outcome.into_family() else {
                return Ok(FontSearch::Absent);
            };
            let id = family.id();
            if let Some(index) =
                self.registry
                    .admit_discovered_family(&mut self.fonts, family, true)
            {
                return Ok(FontSearch::Found(index));
            }
            if rejected.contains(&id) {
                // A provider that repeats a family it was told to skip has
                // no other to offer.
                return Ok(FontSearch::Absent);
            }
            rejected.push(id);
        }
    }

    /// All clusters of `layout` that need a drawable fallback: visible ones, in
    /// logical order of each run, that are not icons or hidden tabs.
    fn collect_defects(
        &mut self,
        layout: &parley::Layout<TextBrush>,
        resolved: &Resolved,
    ) -> Vec<ClusterDefect> {
        let mut defects = Vec::new();
        for line in layout.lines() {
            for run in line.runs() {
                let font = FontInstance::of(&run);
                let clusters: Vec<_> = run.clusters().collect();
                for (i, cluster) in clusters.iter().enumerate() {
                    if cluster.is_ligature_continuation()
                        || !matches!(cluster.style().brush, TextBrush::Color(_))
                    {
                        continue;
                    }
                    // A ligature's later characters belong to its first cluster.
                    let own = cluster.text_range();
                    let end = clusters[i + 1..]
                        .iter()
                        .take_while(|next| next.is_ligature_continuation())
                        .map(|next| next.text_range().end)
                        .fold(own.end, usize::max);
                    let range = own.start..end;
                    if !resolved
                        .text
                        .get(range.clone())
                        .is_some_and(cluster_needs_ink)
                    {
                        continue;
                    }
                    let Some(span_index) = resolved.span_at(range.start) else {
                        continue;
                    };
                    if resolved.spans[span_index].icon {
                        continue;
                    }
                    if let Some(kind) = self.defect_kind(cluster, &font) {
                        defects.push(ClusterDefect {
                            range,
                            span_index,
                            kind,
                        });
                    }
                }
            }
        }
        defects
    }
    /// What is wrong with the glyphs of `cluster`, if anything. Only discovered
    /// fonts are checked for glyphs that draw nothing.
    fn defect_kind(
        &mut self,
        cluster: &parley::Cluster<'_, TextBrush>,
        font: &FontInstance<'_>,
    ) -> Option<DefectKind> {
        let glyphs = || cluster.glyphs().map(|glyph| glyph.id);
        if glyphs().any(|id| id == 0) {
            return Some(DefectKind::Missing);
        }
        let blank = self.registry.is_discovered_blob(font.key.font.0)
            && glyphs().next().is_some()
            && glyphs()
                .filter_map(|id| u16::try_from(id).ok())
                .all(|glyph| self.is_blank(font, glyph));
        blank.then_some(DefectKind::CoveredBlank)
    }
    fn is_blank(&mut self, font: &FontInstance<'_>, glyph: u16) -> bool {
        let coordinates = font.key.coordinates.clone();
        let bytes = size_of::<(BlankGlyphKey, bool)>() + size_of_val(&*coordinates);
        let key = (font.key.font, glyph, coordinates);
        if let Some(blank) = self.blank_glyphs.get(&key) {
            return *blank;
        }
        let blank = self.rasterizer.is_glyph_outline_empty(font, glyph);
        self.blank_glyphs.insert(key, blank, bytes);
        blank
    }
}

/// Inserts or updates a range-scoped fallback-first family override, preserving
/// unaffected left and right fragments of partially overlapping overrides and
/// coalescing adjacent overrides that target the same `family`.
fn upsert_range_override(
    overrides: &mut Vec<(Range<usize>, usize)>,
    range: Range<usize>,
    family: usize,
) {
    if range.is_empty() {
        return;
    }
    let mut next: Vec<_> = overrides
        .drain(..)
        .flat_map(|(old, family)| {
            let before = old.start..old.end.min(range.start);
            let after = old.start.max(range.end)..old.end;
            [(before, family), (after, family)]
        })
        .chain([(range.clone(), family)])
        .filter(|(range, _)| !range.is_empty())
        .collect();
    next.sort_by_key(|(range, _)| range.start);
    next.dedup_by(|(next, next_family), (last, family)| {
        let joined = next_family == family && last.end == next.start;
        if joined {
            last.end = next.end;
        }
        joined
    });
    *overrides = next;
}

#[cfg(test)]
mod tests;
