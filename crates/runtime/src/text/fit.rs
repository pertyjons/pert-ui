//! Single-line truncation with an ellipsis where text does not fit.
use super::{
    TextLayout,
    cache::{LruCache, PlainKey},
    fallback::FallbackBudget,
    resolve::Resolved,
    rich::RichText,
    service::{TextRequest, TextService},
    shape::Shaped,
};
use crate::{RuntimeError, TextEditError};
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;

/// The character that marks removed text: U+2026 HORIZONTAL ELLIPSIS.
pub(crate) const ELLIPSIS: &str = "\u{2026}";

/// How text that does not fit its width is shown.
///
/// The default, [`Self::Wrap`], breaks text into lines at the width it is given,
/// so the whole text always shows. The ellipsis variants keep the text on one
/// line and replace removed grapheme clusters with "…" (U+2026); the full text
/// stays available to inspection and, for a `Label` whose text
/// is within the limit below, in a delayed tooltip. Truncation never splits a grapheme cluster, so combining
/// marks, emoji sequences and other clusters stay whole, and the whitespace
/// trimmed beside the ellipsis is removed only as whole clusters. Text with a
/// line break (a line feed, carriage return, vertical tab, form feed, next
/// line, or Unicode line or paragraph separator) keeps only its first line and
/// always shows the ellipsis. Text far wider than its width is measured
/// without being rasterized, and a width beyond the
/// [raster limit](crate::TextLimit::MAX_RASTER_SIDE) truncates a longer line
/// there.
///
/// A first line longer than
/// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES) is
/// cut before it is fitted, so its length never makes truncation fail or
/// costs more than a bounded amount of shaping: [`Self::Ellipsis`] keeps its
/// start and [`Self::MiddleEllipsis`] as many grapheme clusters from its start
/// as from its end, within the limit together with the ellipsis. The cut
/// line is then fitted like a line followed by a line break, so it always
/// shows the ellipsis. Finding where the line ends still reads the whole
/// text.
///
/// Truncation applies to plain text, including labels with leading or trailing
/// icon slots. Icons and gaps take space first. Explicit inline icons or styled
/// spans in rich text keep the whole line and clip at its edge.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum TextOverflow {
    /// Wrap at the available width; nothing is removed. The default.
    #[default]
    Wrap,
    /// Keep the start, ending in "…", as in `A long file na…`.
    Ellipsis,
    /// Keep the start and the end around "…", as in `/home/…/report.txt`,
    /// which suits paths and identifiers whose ending matters.
    MiddleEllipsis,
}

/// Text prepared to fit a width, from
/// [`MeasureContext::fitted_text`](crate::MeasureContext::fitted_text) during
/// layout or [`Painter::fitted_text`](crate::Painter::fitted_text) while
/// painting.
///
/// The layout is what to measure and paint. When the text had to be
/// truncated, [`Self::shown`] holds the text the layout shows, including the
/// ellipsis; the caller keeps the full text for inspection and help.
#[derive(Clone, Debug)]
#[must_use]
pub struct FittedText {
    pub(crate) layout: TextLayout,
    pub(crate) shown: Option<String>,
}
impl FittedText {
    /// The prepared layout to measure and paint.
    pub const fn layout(&self) -> &TextLayout {
        &self.layout
    }
    /// The prepared layout, consuming the result.
    pub fn into_layout(self) -> TextLayout {
        self.layout
    }
    /// Whether text was removed to fit.
    #[must_use]
    pub const fn is_truncated(&self) -> bool {
        self.shown.is_some()
    }
    /// The text the layout shows, including the ellipsis, when it was
    /// truncated; `None` when the whole text fits.
    #[must_use]
    pub fn shown(&self) -> Option<&str> {
        self.shown.as_deref()
    }
}

/// The text a truncation candidate shows when it keeps `kept` grapheme
/// clusters of `line`, whose cluster boundaries are `bounds` (including the
/// end). The clusters next to the ellipsis lose surrounding whitespace,
/// judged by those boundaries, so a cut line keeps its source clusters.
pub(crate) fn candidate(
    line: &str,
    bounds: &[usize],
    kept: usize,
    overflow: TextOverflow,
) -> String {
    let count = bounds.len() - 1;
    let cluster = |index: usize| &line[bounds[index]..bounds[index + 1]];
    // The end of the kept start, without the whitespace clusters before it.
    let head_end = |mut head: usize| {
        while head > 0 && blank(cluster(head - 1)) {
            head -= 1;
        }
        bounds[head]
    };
    match overflow {
        TextOverflow::MiddleEllipsis => {
            let tail = kept / 2;
            let head = kept - tail;
            let mut start = count - tail;
            while start < count && blank(cluster(start)) {
                start += 1;
            }
            format!(
                "{}{ELLIPSIS}{}",
                &line[..head_end(head)],
                &line[bounds[start]..]
            )
        }
        _ => format!("{}{ELLIPSIS}", &line[..head_end(kept)]),
    }
}

/// Whether a grapheme cluster is whitespace throughout, so trimming it keeps
/// every cluster whole: a no-break space carrying a combining mark stays.
fn blank(cluster: &str) -> bool {
    cluster.chars().all(char::is_whitespace)
}

/// The characters that force a line break when text is shaped (Unicode line
/// breaking classes BK, CR, LF and NL), so a single-line fit ends its first
/// line at any of them.
pub(crate) const HARD_BREAKS: [char; 7] = [
    '\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}',
];

/// The first line of `text` cut so that its kept clusters and the ellipsis
/// fit [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES),
/// with the boundaries of the kept clusters (including the end), when the
/// line is longer than that limit; `None` otherwise.
///
/// [`TextOverflow::MiddleEllipsis`] keeps as many clusters from the end as
/// from the start, joined, so a candidate keeping all of them puts the
/// ellipsis at the join. Clusters are found by iterating the line from its
/// start and from its end, never from inside it, so every boundary is one
/// of the line's own; the work stays within the limit except where the
/// segmenter must look back through a long run of regional indicators, or
/// read one cluster longer than the limit, such as a base with many
/// combining marks, before it can leave it out.
pub(crate) fn bounded(text: &str, overflow: TextOverflow) -> Option<(String, Vec<usize>)> {
    let line = &text[..text.find(HARD_BREAKS).unwrap_or(text.len())];
    if line.len() <= TextEditError::MAX_TEXT_BYTES {
        return None;
    }
    let budget = TextEditError::MAX_TEXT_BYTES - ELLIPSIS.len();
    let tail_share = if overflow == TextOverflow::MiddleEllipsis {
        budget / 2
    } else {
        0
    };
    let head_share = budget - tail_share;
    // Ends of the clusters kept from the start, in order.
    let mut head: Vec<usize> = line
        .grapheme_indices(true)
        .map(|(index, cluster)| index + cluster.len())
        .take_while(|end| *end <= head_share)
        .collect();
    // Starts of the clusters kept from the end, nearest the end first.
    let mut tail: Vec<usize> = if tail_share == 0 {
        Vec::new()
    } else {
        line.grapheme_indices(true)
            .rev()
            .map(|(index, _)| index)
            .take_while(|start| line.len() - start <= tail_share)
            .collect()
    };
    if overflow == TextOverflow::MiddleEllipsis {
        let kept = head.len().min(tail.len());
        head.truncate(kept);
        tail.truncate(kept);
    }
    let head_end = head.last().copied().unwrap_or(0);
    let tail_start = tail.last().copied().unwrap_or(line.len());
    let mut cut = String::with_capacity(head_end + line.len() - tail_start);
    cut.push_str(&line[..head_end]);
    cut.push_str(&line[tail_start..]);
    let shift = |index: usize| index - tail_start + head_end;
    let bounds = std::iter::once(0)
        .chain(head)
        .chain(tail.iter().rev().skip(1).map(|start| shift(*start)))
        .chain((!tail.is_empty()).then_some(cut.len()))
        .collect();
    Some((cut, bounds))
}

/// The boundaries of the grapheme clusters of `text`, including its end.
pub(super) fn cluster_bounds(text: &str) -> Vec<usize> {
    text.grapheme_indices(true)
        .map(|(index, _)| index)
        .chain([text.len()])
        .collect()
}

/// What a single-line fit can show of a text: its first line, whole or cut to
/// the byte limit.
struct Line<'a> {
    text: Cow<'a, str>,
    /// The boundaries of the clusters a candidate can keep.
    bounds: Vec<usize>,
    /// Whether text was removed already, so the ellipsis always shows.
    more: bool,
}
impl<'a> Line<'a> {
    fn of(text: &'a str, overflow: TextOverflow) -> Self {
        // A line too long to prepare is cut first.
        if let Some((cut, bounds)) = bounded(text, overflow) {
            return Self {
                text: cut.into(),
                bounds,
                more: true,
            };
        }
        let end = text.find(HARD_BREAKS);
        let line = &text[..end.unwrap_or(text.len())];
        Self {
            text: line.into(),
            bounds: cluster_bounds(line),
            more: end.is_some(),
        }
    }
    /// The most clusters a truncation keeps. The whole line did not fit unless
    /// more text follows, so at least one cluster goes then.
    fn most(&self) -> usize {
        let count = self.bounds.len() - 1;
        if self.more {
            count
        } else {
            count.saturating_sub(1)
        }
    }
    /// The candidate that keeps `kept` clusters, or `None` when it is longer
    /// than text may be, which counts as too wide.
    fn candidate(&self, kept: usize, overflow: TextOverflow) -> Option<String> {
        let shown = candidate(&self.text, &self.bounds, kept, overflow);
        (shown.len() <= TextEditError::MAX_TEXT_BYTES).then_some(shown)
    }
}

/// Everything that decides where plain text is cut to fit a width.
#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) struct FitKey {
    /// The first line, which is all a truncation shows, and the width to fit.
    line: PlainKey<String>,
    /// Whether more text follows the line, so the ellipsis always shows.
    more: bool,
    /// Whether the line is the bounded cut of a longer line, whose cluster
    /// boundaries at the join differ from a text of the same bytes.
    cut: bool,
    overflow: TextOverflow,
}
/// The prepared layout, or `None` for a line beyond the raster limit.
fn unless_too_wide(
    layout: Result<TextLayout, RuntimeError>,
) -> Result<Option<TextLayout>, RuntimeError> {
    match layout {
        Err(RuntimeError::Text(crate::TextError::TooLarge(crate::TextLimit::RasterSide))) => {
            Ok(None)
        }
        layout => layout.map(Some),
    }
}
/// The most truncation results the service remembers: enough for a canvas that
/// fits a name in each of many items every time it paints.
pub(super) const FIT_MEMORY: usize = 1024;
/// The truncation results the service remembers, within 1 MiB of text.
pub(super) fn memory() -> LruCache<FitKey, usize> {
    LruCache::new(FIT_MEMORY, 1024 * 1024)
}

impl TextService {
    /// Prepares plain text to fit `width` as `overflow` asks. A truncated
    /// result is searched once per text, font, size, scale and width: the
    /// search shapes candidates without rasterizing them, and the cut is
    /// remembered so later layout passes prepare only the shown text.
    ///
    /// A line too wide to prepare does not fit, whatever `width` is.
    pub(crate) fn fit_plain(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        width: f32,
        overflow: TextOverflow,
    ) -> Result<FittedText, RuntimeError> {
        if overflow == TextOverflow::Wrap {
            return Ok(FittedText {
                layout: self.prepare_plain(text, request.width(Some(width)))?,
                shown: None,
            });
        }
        let request = request.width(None);
        let line = Line::of(text, overflow);
        // One budget for all attempts. A new attempt requires that
        // `fallback_generation` advanced, which the session's font budgets
        // bound, so the loop ends.
        let mut budget = FallbackBudget::new();
        loop {
            let attempt = self.try_fit(text, &line, request, width, overflow, &mut budget)?;
            if let Some(fitted) = attempt {
                self.note_search(&budget, request.reads);
                return Ok(fitted);
            }
        }
    }
    /// One attempt to fit `line`, the first line of `text`, or `None` when it
    /// found a fallback font: what was measured before it no longer holds.
    fn try_fit(
        &mut self,
        text: &str,
        line: &Line<'_>,
        request: TextRequest<'_>,
        width: f32,
        overflow: TextOverflow,
        budget: &mut FallbackBudget,
    ) -> Result<Option<FittedText>, RuntimeError> {
        let key = self.plain_key(&line.text, request.width(Some(width)))?;
        let generation = key.fallback_generation;
        let key = FitKey {
            line: key.with_text(line.text.clone().into_owned()),
            more: line.more,
            cut: matches!(line.text, Cow::Owned(_)),
            overflow,
        };
        // A cut is remembered only for a text that did not fit at this key,
        // so with one the whole text is not measured again.
        let remembered = self.fits.get(&key).copied();
        if remembered.is_none()
            && !line.more
            && let Some(layout) = self.fit_whole(text, request, width, budget)?
        {
            return Ok(Some(FittedText {
                layout,
                shown: None,
            }));
        }
        if self.registry.fallback_generation() != generation {
            return Ok(None);
        }
        let found = match remembered {
            Some(kept) => Some(kept),
            None => {
                // The widest line that can be prepared: ink may reach a little outside it.
                let side = f64::from(crate::TextLimit::MAX_RASTER_SIDE);
                let advance = width.min((side * 0.98 / key.line.scale) as f32);
                self.longest_cut(line, request, advance, overflow, generation, budget)?
            }
        };
        let Some(mut kept) = found else {
            return Ok(None);
        };
        // The search measures advances; the prepared layout also counts glyph
        // overhangs, so step back while the result is still too wide.
        loop {
            if let Some(shown) = line.candidate(kept, overflow) {
                let layout = self.prepare_plain_with_budget(&shown, request, budget);
                if self.registry.fallback_generation() != generation {
                    return Ok(None);
                }
                let layout = if kept == 0 {
                    Some(layout?)
                } else {
                    unless_too_wide(layout)?.filter(|layout| layout.size().width() <= width)
                };
                if let Some(layout) = layout {
                    if !budget.hit_limit && remembered != Some(kept) {
                        // The cache holds the line as the key and in its order.
                        let bytes = 2 * (size_of::<FitKey>() + key.line.text.capacity());
                        self.fits.insert(key, kept, bytes);
                    }
                    return Ok(Some(FittedText {
                        layout,
                        shown: Some(shown),
                    }));
                }
            }
            kept -= 1;
        }
    }
    /// How much of `line` a cut can keep with at most `advance` logical pixels
    /// of advance: zero when nothing fits, not even the ellipsis alone. `None`
    /// once the fallback fonts are no longer those of `generation`.
    fn longest_cut(
        &mut self,
        line: &Line<'_>,
        request: TextRequest<'_>,
        advance: f32,
        overflow: TextOverflow,
        generation: u64,
        budget: &mut FallbackBudget,
    ) -> Result<Option<usize>, RuntimeError> {
        #[cfg(test)]
        self.probe
            .fit_searches
            .set(self.probe.fit_searches.get() + 1);
        let (mut low, mut high) = (0, line.most());
        while low < high {
            let middle = (low + high).div_ceil(2);
            let fits = match line.candidate(middle, overflow) {
                Some(shown) => self.plain_shape(&shown, request, budget)?.0 <= advance,
                None => false,
            };
            if self.registry.fallback_generation() != generation {
                return Ok(None);
            }
            if fits {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        Ok(Some(low))
    }
    /// Shapes plain text unwrapped without rasterizing, and returns its
    /// logical width with what it resolved to and its shape.
    pub(super) fn plain_shape(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        budget: &mut FallbackBudget,
    ) -> Result<(f32, Resolved, Shaped), RuntimeError> {
        let resolved = self.resolve(&RichText::from(text), request)?;
        let key = self.key(resolved, request)?;
        let shaped = self.shape(&key, parley::BaseDirection::Auto, budget)?;
        let width = shaped.layout.width() / key.scale as f32;
        Ok((width, key.resolved, shaped))
    }
    /// The whole unwrapped plain text prepared, if it fits `width`.
    ///
    /// Its advance width is read from a cached layout under the key
    /// `prepare_plain` uses, or else measured by shaping without rasterizing
    /// first: text far wider than `width` may exceed the raster limit as a
    /// whole, though a truncation fits. A fitting text then reuses that
    /// shaping for its raster, so it is shaped once. The prepared layout also
    /// counts glyph overhangs, which can still make it too wide.
    fn fit_whole(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        width: f32,
        budget: &mut FallbackBudget,
    ) -> Result<Option<TextLayout>, RuntimeError> {
        let plain = self.plain_key(text, request)?;
        let layout = if let Some(entry) = self.cache.find_plain(&plain) {
            if entry.layout.advance_width() > width {
                return Ok(None);
            }
            entry.layout.clone()
        } else {
            let (advance, resolved, shaped) = self.plain_shape(text, request, budget)?;
            if advance > width {
                return Ok(None);
            }
            let layout = self.prepare_resolved(resolved, request, Some(shaped), budget);
            let Some(layout) = unless_too_wide(layout)? else {
                return Ok(None);
            };
            layout
        };
        Ok((layout.size().width() <= width).then_some(layout))
    }
}
