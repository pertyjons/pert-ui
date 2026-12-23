//! Building shaped and positioned layouts with Parley.

use super::{
    MAX_SIDE,
    cache::{Key, RasterSignature},
    coverage::{MaskPart, RasterPass, composite_runs, ink_bounds, raster_signature},
    decorations,
    discovery::FontDiscoveryRequest,
    error::{TextError, TextLimit},
    fallback,
    layout::TextLayout,
    registry,
    service::TextService,
    tabs::{self, TextBrush},
};
use crate::{MaskImage, RuntimeError, Size};
use std::{collections::HashMap, sync::Arc};

impl TextService {
    /// Shapes `key`, then reuses the coverage of a cached entry whose positioned
    /// glyphs are identical, or rasterizes and composites new coverage.
    pub(super) fn shape(
        &mut self,
        key: &Key,
        shaped: Option<(parley::Layout<TextBrush>, bool)>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<(RasterSignature, TextLayout, bool), RuntimeError> {
        let resolved = &key.resolved;
        let scale = key.scale as f32;
        let (layout, cacheable) = match shaped {
            Some(pair) => pair,
            None => self.build_layout(key, budget)?,
        };
        if !layout.width().is_finite() || !layout.height().is_finite() {
            return Err(TextError::Geometry.into());
        }
        let canvas = [layout.width().ceil() as i64, layout.height().ceil() as i64];
        if canvas[0] > MAX_SIDE || canvas[1] > MAX_SIDE {
            return Err(TextError::TooLarge(TextLimit::RasterSide).into());
        }
        if canvas[0] * canvas[1] > MaskImage::MAX_PIXELS as i64 {
            return Err(TextError::TooLarge(TextLimit::Coverage).into());
        }
        let signature = raster_signature(resolved, &layout, canvas);
        let decorations = decorations::extract_decorations(&layout, &resolved.colors, scale);
        if let Some(entry) = self.cache.find_signature(resolved, scale, &signature)
            && entry.layout.decorations == decorations
        {
            let mut result = entry.layout.clone();
            result.shaped = Arc::new(layout);
            result.decorations = decorations;
            return Ok((signature, result, cacheable));
        }
        // Measurement needs only where the glyphs land; their coverage is
        // rendered when the layout is first painted.
        let (glyphs, glyph_bounds) =
            self.rasterize_glyphs(&layout, &signature, RasterPass::Bounds)?;
        let bounds = decorations::extend_bounds(glyph_bounds, &decorations)?;
        let [left, top, right, bottom] = bounds;
        let width = u32::try_from(right - left).map_err(|_| TextError::Geometry)?;
        let height = u32::try_from(bottom - top).map_err(|_| TextError::Geometry)?;
        let size = Size::new(width as f32 / scale, height as f32 / scale)
            .map_err(|_| TextError::Geometry)?;
        let ink = ink_bounds(&glyphs, bounds, scale);
        let coverage_bytes = composite_runs(&glyphs, bounds)?
            .iter()
            .map(|run| run.pixels() + size_of::<MaskPart>())
            .sum();
        let retained_signature = Arc::new(signature.clone());
        Ok((
            signature,
            TextLayout {
                size,
                ink,
                parts: Arc::default(),
                canvas: bounds,
                coverage_bytes,
                colors: resolved.colors.clone().into(),
                decorations,
                shaped: Arc::new(layout),
                scale,
                origin: [-left as f32 / scale, -top as f32 / scale],
                signature: retained_signature,
            },
            cacheable,
        ))
    }

    /// Shapes, wraps and aligns the resolved spans in physical pixels, with
    /// each literal tab's brush tagged hidden.
    ///
    /// Text without tabs is built once with no further scan. With tabs, one
    /// walk of the shaped atoms finds tabs a font ligated with other text; only
    /// then is the same text built once more with those tabs' original brush,
    /// which cannot change shaping, so the second layout is final.
    pub(super) fn build_layout(
        &mut self,
        key: &Key,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<(parley::Layout<TextBrush>, bool), RuntimeError> {
        self.build_directed(key, parley::BaseDirection::Auto, budget)
    }

    fn build_with_tabs(
        &mut self,
        key: &Key,
        span_families: &[Vec<usize>],
        range_overrides: &[(std::ops::Range<usize>, Vec<usize>)],
        direction: parley::BaseDirection,
    ) -> Result<parley::Layout<TextBrush>, TextError> {
        let resolved = &key.resolved;
        let hidden = tabs::hidden_ranges(&resolved.text, &[]);
        #[cfg(test)]
        let hidden = if self.hide_tabs { hidden } else { Vec::new() };
        let layout = self.build_parley(key, span_families, range_overrides, &hidden, direction)?;
        if hidden.is_empty() {
            return Ok(layout);
        }
        let mixed = tabs::mixed_tabs(&layout, &resolved.text);
        if mixed.is_empty() {
            return Ok(layout);
        }
        let hidden = tabs::hidden_ranges(&resolved.text, &mixed);
        self.build_parley(key, span_families, range_overrides, &hidden, direction)
    }

    pub(super) fn build_directed(
        &mut self,
        key: &Key,
        direction: parley::BaseDirection,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<(parley::Layout<TextBrush>, bool), RuntimeError> {
        #[cfg(test)]
        {
            self.shapings.set(self.shapings.get() + 1);
            let length = key.resolved.text.len().max(self.longest_shaped.get());
            self.longest_shaped.set(length);
        }
        let resolved = &key.resolved;
        let build_span_families = |registry: &registry::Registry| -> Vec<Vec<usize>> {
            let fallback = registry.fallback_family_indices();
            resolved
                .spans
                .iter()
                .map(|s| {
                    if s.icon || fallback.is_empty() {
                        vec![s.font]
                    } else {
                        let mut list = Vec::with_capacity(1 + fallback.len());
                        list.push(s.font);
                        for &fam in &fallback {
                            if fam != s.font {
                                list.push(fam);
                            }
                        }
                        list
                    }
                })
                .collect()
        };
        if !self.registry.has_discovery() {
            let span_families = build_span_families(&self.registry);
            let layout = self.build_with_tabs(key, &span_families, &[], direction)?;
            return Ok((layout, true));
        }

        let mut raw_overrides: Vec<(std::ops::Range<usize>, usize)> = Vec::new();
        let mut tried_by_range: HashMap<std::ops::Range<usize>, Vec<usize>> = HashMap::new();
        let mut prev_missing: HashMap<std::ops::Range<usize>, usize> = HashMap::new();
        let mut pending_repairs: HashMap<std::ops::Range<usize>, (registry::NegativeKey, usize)> =
            HashMap::new();

        let mut family_maps: HashMap<(usize, &str), bool> = HashMap::new();

        for pass in 0..fallback::MAX_FALLBACK_PASSES {
            let span_families = build_span_families(&self.registry);
            let range_overrides: Vec<(std::ops::Range<usize>, Vec<usize>)> = raw_overrides
                .iter()
                .map(|(range, fam)| {
                    let mut list = vec![*fam];
                    if let Some(span_idx) = resolved
                        .spans
                        .iter()
                        .position(|s| s.range.start <= range.start && range.start < s.range.end)
                    {
                        for &f in &span_families[span_idx] {
                            if !list.contains(&f) {
                                list.push(f);
                            }
                        }
                    }
                    (range.clone(), list)
                })
                .collect();
            let layout = self.build_with_tabs(key, &span_families, &range_overrides, direction)?;
            let defects = {
                let registry = &self.registry;
                fallback::collect_defects(
                    &layout,
                    resolved,
                    &mut self.rasterizer,
                    &mut self.blank_glyphs,
                    |blob_id| registry.is_discovered_blob(blob_id),
                )
            };
            // Any previously overridden range that is no longer defective
            // succeeded: persist the repair in the session cache so future
            // texts and paragraphs reuse it immediately without re-querying.
            let active_ranges: std::collections::HashSet<&std::ops::Range<usize>> =
                defects.iter().map(|d| &d.range).collect();
            pending_repairs.retain(|range, (neg_key, fam)| {
                if !active_ranges.contains(range) {
                    self.registry.record_override_repair(neg_key.clone(), *fam);
                    false
                } else {
                    true
                }
            });

            if defects.is_empty() {
                return Ok((layout, !budget.hit_limit));
            }
            if pass + 1 == fallback::MAX_FALLBACK_PASSES {
                budget.hit_limit = true;
                return Ok((layout, false));
            }

            // If any cluster is `.notdef` and unoverridden source defaults
            // (`Body`/`Monospace`) are still unresolved, resolve them first.
            if defects
                .iter()
                .any(|d| d.kind == fallback::DefectKind::Missing)
                && self.registry.has_unresolved_source_roles()
                && self.registry.resolve_source_fallbacks(&mut self.fonts)?
            {
                continue;
            }

            let mut made_progress = false;
            let mut next_missing: HashMap<std::ops::Range<usize>, usize> = HashMap::new();
            // Deduplicate identical cluster queries within the same pass so
            // repeated missing clusters (e.g. "★ ★ ★") trigger one query.
            let mut pass_queried: HashMap<registry::NegativeKey, Option<usize>> = HashMap::new();

            for defect in defects {
                let Some(cluster_text) = resolved.text.get(defect.range.clone()) else {
                    continue;
                };
                let primary_family = resolved.spans[defect.span_index].font;
                let neg_key = registry::NegativeKey {
                    text: cluster_text.to_owned(),
                    weight: defect.weight,
                    style: defect.style,
                    primary_family,
                };

                // 1. Escalate a family appended on the previous pass if the
                //    same range is still `.notdef` (e.g. cmap-covered by primary
                //    but missing after shaping).
                if defect.kind == fallback::DefectKind::Missing
                    && let Some(prev_fam) = prev_missing.remove(&defect.range)
                {
                    let already_overridden = raw_overrides
                        .iter()
                        .any(|(r, f)| *r == defect.range && *f == prev_fam);
                    if !already_overridden {
                        fallback::upsert_range_override(
                            &mut raw_overrides,
                            defect.range.clone(),
                            prev_fam,
                        );
                        pending_repairs.insert(defect.range, (neg_key, prev_fam));
                        made_progress = true;
                        continue;
                    }
                }

                // 2. Reuse a session-remembered range override before querying
                //    discovery (keeps covered-blank / escalated repairs working
                //    across subsequent layouts, paragraphs and cache evictions).
                if let Some(repaired_fam) = self.registry.override_repair(&neg_key) {
                    let tried = tried_by_range.entry(defect.range.clone()).or_default();
                    if !tried.contains(&repaired_fam) {
                        tried.push(repaired_fam);
                        fallback::upsert_range_override(
                            &mut raw_overrides,
                            defect.range.clone(),
                            repaired_fam,
                        );
                        pending_repairs.insert(defect.range, (neg_key, repaired_fam));
                        made_progress = true;
                        continue;
                    }
                }

                // 3. Try any already-admitted fallback family in this span that
                //    maps the cluster as a fallback-first override before
                //    calling the provider or negative-caching. Shaping skips
                //    such a family when an earlier one claims the cluster but
                //    draws it blank or, after shaping, as `.notdef`. The others
                //    cannot help, and trying them would use up the passes.
                //    Half of the passes are left for families the search finds.
                {
                    let tried = tried_by_range.entry(defect.range.clone()).or_default();
                    let candidate = span_families[defect.span_index]
                        .iter()
                        .find(|&&f| {
                            f != primary_family
                                && !tried.contains(&f)
                                && *family_maps
                                    .entry((f, cluster_text))
                                    .or_insert_with(|| self.registry.family_maps(f, cluster_text))
                        })
                        .copied();
                    if let Some(candidate_fam) = candidate
                        && tried.len() < fallback::MAX_FALLBACK_PASSES / 2
                    {
                        tried.push(candidate_fam);
                        fallback::upsert_range_override(
                            &mut raw_overrides,
                            defect.range.clone(),
                            candidate_fam,
                        );
                        pending_repairs.insert(defect.range, (neg_key, candidate_fam));
                        made_progress = true;
                        continue;
                    }
                }

                // 4. Reuse a decision already made for an identical cluster in
                //    this same pass.
                if let Some(cached_outcome) = pass_queried.get(&neg_key) {
                    if let Some(&fam_idx) = cached_outcome.as_ref() {
                        let tried = tried_by_range.entry(defect.range.clone()).or_default();
                        if !tried.contains(&fam_idx) {
                            tried.push(fam_idx);
                            let already_in_span =
                                span_families[defect.span_index].contains(&fam_idx);
                            if defect.kind == fallback::DefectKind::CoveredBlank || already_in_span
                            {
                                fallback::upsert_range_override(
                                    &mut raw_overrides,
                                    defect.range.clone(),
                                    fam_idx,
                                );
                                pending_repairs.insert(defect.range, (neg_key, fam_idx));
                            } else {
                                next_missing.insert(defect.range, fam_idx);
                            }
                            made_progress = true;
                        }
                    }
                    continue;
                }

                if self.registry.is_negative_cached(&neg_key) {
                    continue;
                }
                let mut rejected: Vec<u64> = self.registry.rejected_admission_ids().collect();
                let tried = tried_by_range.get(&defect.range).into_iter().flatten();
                for &fam in span_families[defect.span_index].iter().chain(tried) {
                    if let Some(pid) = self.registry.family_provider_id(fam)
                        && !rejected.contains(&pid)
                    {
                        rejected.push(pid);
                    }
                }
                let fam_idx = match self.search_font(&neg_key, rejected, budget)? {
                    fallback::FontSearch::Found(family) => family,
                    fallback::FontSearch::Absent => {
                        pass_queried.insert(neg_key.clone(), None);
                        // Admitted families are tried before this is asked, so
                        // it holds whichever of them stayed blank.
                        self.search.end_absent(&neg_key);
                        self.registry.insert_negative_cache(neg_key);
                        continue;
                    }
                    fallback::FontSearch::Unfinished => {
                        budget.hit_limit = true;
                        budget.unfinished = true;
                        pass_queried.insert(neg_key, None);
                        continue;
                    }
                    fallback::FontSearch::Refused => {
                        budget.hit_limit = true;
                        pass_queried.insert(neg_key, None);
                        continue;
                    }
                };
                pass_queried.insert(neg_key.clone(), Some(fam_idx));
                let tried = tried_by_range.entry(defect.range.clone()).or_default();
                if tried.contains(&fam_idx) {
                    continue;
                }
                tried.push(fam_idx);
                let already_in_span = span_families[defect.span_index].contains(&fam_idx);
                if defect.kind == fallback::DefectKind::CoveredBlank || already_in_span {
                    fallback::upsert_range_override(
                        &mut raw_overrides,
                        defect.range.clone(),
                        fam_idx,
                    );
                    pending_repairs.insert(defect.range, (neg_key, fam_idx));
                } else {
                    next_missing.insert(defect.range, fam_idx);
                }
                made_progress = true;
            }
            prev_missing = next_missing;
            if !made_progress {
                return Ok((layout, !budget.hit_limit));
            }
        }
        unreachable!("fallback loop returns on the final pass")
    }

    /// Asks discovery for a family covering the text of `key`, besides those in
    /// `rejected`, until one is admitted, none is left or the budget is used
    /// up. A search that used up its budget waits for the next turn. A family
    /// the runtime cannot admit, such as one too large for what remains of the
    /// byte limit, is passed over for the next.
    fn search_font(
        &mut self,
        key: &registry::NegativeKey,
        mut rejected: Vec<u64>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<fallback::FontSearch, RuntimeError> {
        use fallback::FontSearch;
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

    /// One Parley build of `key` with its span `families`, optional range-scoped
    /// fallback-first `range_overrides`, and `hidden` ascending byte ranges
    /// carrying [`TextBrush::HiddenTab`].
    ///
    /// Each pushed property is inserted into Parley's span list, shifting the
    /// later spans, so overrides in rich text cost time proportional to the
    /// spans after them, and each override adds style entries, font metric
    /// queries and glyph sub-runs.
    fn build_parley(
        &mut self,
        key: &Key,
        span_families: &[Vec<usize>],
        range_overrides: &[(std::ops::Range<usize>, Vec<usize>)],
        hidden: &[std::ops::Range<usize>],
        direction: parley::BaseDirection,
    ) -> Result<parley::Layout<TextBrush>, TextError> {
        #[cfg(test)]
        self.parley_builds.set(self.parley_builds.get() + 1);
        let resolved = &key.resolved;
        let text = &resolved.text;
        let scale = key.scale as f32;
        let named_family = |indices: &[usize]| -> parley::FontFamily<'_> {
            let list: Vec<_> = indices
                .iter()
                .map(|&idx| {
                    parley::FontFamilyName::Named(std::borrow::Cow::Borrowed(
                        self.registry.families[idx].name.as_str(),
                    ))
                })
                .collect();
            parley::FontFamily::List(std::borrow::Cow::Owned(list))
        };
        let mut builder = self
            .layout
            .ranged_builder(&mut self.fonts, text, scale, true);
        builder.set_base_direction(direction);
        builder.push_default(named_family(&[resolved.default_font]));
        // Round text line height to whole physical pixels so multi-line text
        // keeps an even baseline rhythm instead of alternating 19/20 px rows.
        let line_height = |size: f32| (size * 1.4 * scale).round().max(1.0) / scale;
        builder.push_default(parley::StyleProperty::FontSize(resolved.default_size));
        builder.push_default(parley::StyleProperty::FontWeight(parley::FontWeight::new(
            resolved.default_weight.get(),
        )));
        builder.push_default(parley::StyleProperty::FontStyle(
            resolved.default_font_style.to_parley(),
        ));
        builder.push_default(parley::LineHeight::Absolute(line_height(
            resolved.default_size,
        )));
        for (span, families) in resolved.spans.iter().zip(span_families) {
            builder.push(named_family(families), span.range.clone());
            builder.push(
                parley::StyleProperty::FontSize(span.size),
                span.range.clone(),
            );
            builder.push(
                parley::StyleProperty::FontWeight(parley::FontWeight::new(span.weight.get())),
                span.range.clone(),
            );
            builder.push(
                parley::StyleProperty::FontStyle(span.font_style.to_parley()),
                span.range.clone(),
            );
            if let Some(ub) = span.underline_brush {
                builder.push(parley::StyleProperty::Underline(true), span.range.clone());
                builder.push(
                    parley::StyleProperty::UnderlineBrush(Some(TextBrush::Color(ub))),
                    span.range.clone(),
                );
            }
            if let Some(sb) = span.strikethrough_brush {
                builder.push(
                    parley::StyleProperty::Strikethrough(true),
                    span.range.clone(),
                );
                builder.push(
                    parley::StyleProperty::StrikethroughBrush(Some(TextBrush::Color(sb))),
                    span.range.clone(),
                );
            }
            // Icons reserve their nominal height at the top of Parley's line
            // box; the ink is centered on neighboring text below. Text keeps
            // its ordinary 40% leading, and an absolute default keeps inline
            // gaps from inheriting icon leading.
            builder.push(
                parley::LineHeight::Absolute(if span.icon {
                    span.size
                } else {
                    line_height(span.size)
                }),
                span.range.clone(),
            );
            if span.icon {
                builder.push(parley::VerticalAlign::TOP, span.range.clone());
            }
            builder.push(
                parley::StyleProperty::Brush(TextBrush::Color(span.brush)),
                span.range.clone(),
            );
        }
        for (range, families) in range_overrides {
            builder.push(named_family(families), range.clone());
        }
        // After the spans, so a tab keeps its span's font, size and line height.
        for range in hidden {
            builder.push(
                parley::StyleProperty::Brush(TextBrush::HiddenTab),
                range.clone(),
            );
        }
        for (id, (index, width)) in resolved.gaps.iter().enumerate() {
            builder.push_inline_box(parley::InlineBox {
                id: id as u64,
                index: *index,
                width: *width * scale,
                height: 0.0,
                baseline: None,
                vertical_align: parley::VerticalAlign::BASELINE,
            });
        }
        let mut layout = builder.build(text);
        let physical_width = key.width.map(|w| w * scale);
        if physical_width.is_some_and(|v| !v.is_finite()) {
            return Err(TextError::Geometry);
        }
        // Start alignment is Parley's default.
        layout.break_all_lines(physical_width);
        Ok(layout)
    }
}
