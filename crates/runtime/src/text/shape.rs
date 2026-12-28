//! Building shaped and positioned layouts with Parley.

use super::{
    bounds::raster_size,
    cache::Key,
    coverage::{MaskPart, RasterPass, composite_runs, ink_bounds, raster_signature},
    decorations,
    error::TextError,
    layout::TextLayout,
    repair::Families,
    resolve::{Resolved, Typeface},
    service::TextService,
    tabs::{self, TextBrush},
};
use crate::{RuntimeError, Size};
use parley::{FontFamily, FontFamilyName, StyleProperty};
use std::{ops::Range, sync::Arc};

/// Shaped text, which is cached unless it may improve on another attempt.
pub(super) struct Shaped {
    pub(super) layout: parley::Layout<TextBrush>,
    pub(super) cacheable: bool,
}

impl TextService {
    /// Measures shaped text: the pixels its glyphs and decorations cover and
    /// the work their coverage takes. The coverage of a cached entry whose
    /// positioned glyphs are identical is reused, and other coverage is
    /// rendered when the layout is first painted.
    pub(super) fn measure(
        &mut self,
        resolved: &Resolved,
        scale: f32,
        layout: parley::Layout<TextBrush>,
    ) -> Result<TextLayout, RuntimeError> {
        if !layout.width().is_finite() || !layout.height().is_finite() {
            return Err(TextError::Geometry.into());
        }
        let canvas = [layout.width().ceil() as i64, layout.height().ceil() as i64];
        raster_size([0, 0, canvas[0], canvas[1]])?;
        let signature = raster_signature(resolved, &layout, canvas);
        let decorations = decorations::extract_decorations(&layout, &resolved.colors, scale);
        if let Some(entry) = self.cache.find_signature(resolved, scale, &signature)
            && entry.layout.decorations == decorations
        {
            return Ok(TextLayout {
                shaped: Arc::new(layout),
                ..entry.layout.clone()
            });
        }
        let (glyphs, glyph_bounds) =
            self.rasterize_glyphs(&layout, &signature, RasterPass::Bounds)?;
        let bounds = decorations::extend_bounds(glyph_bounds, &decorations);
        let [width, height] = raster_size(bounds)?;
        let [left, top, ..] = bounds;
        let coverage_bytes = composite_runs(&glyphs, bounds)?
            .iter()
            .map(|run| run.pixels() as usize + size_of::<MaskPart>())
            .sum();
        Ok(TextLayout {
            size: Size::new(width as f32 / scale, height as f32 / scale)
                .map_err(|_| TextError::Geometry)?,
            ink: ink_bounds(&glyphs, bounds, scale),
            parts: Arc::default(),
            canvas: bounds,
            coverage_bytes,
            colors: resolved.colors.clone().into(),
            decorations,
            shaped: Arc::new(layout),
            scale,
            origin: [-left as f32 / scale, -top as f32 / scale],
            signature: Arc::new(signature),
        })
    }

    /// Shapes, wraps and aligns the resolved spans in physical pixels, with
    /// each literal tab's brush tagged hidden.
    ///
    /// Text without tabs is built once with no further scan. With tabs, one
    /// walk of the shaped atoms finds tabs a font ligated with other text; only
    /// then is the same text built once more with those tabs' original brush,
    /// which cannot change shaping, so the second layout is final.
    pub(super) fn build_with_tabs(
        &mut self,
        key: &Key,
        families: &Families,
        direction: parley::BaseDirection,
    ) -> Result<parley::Layout<TextBrush>, TextError> {
        let text = &key.resolved.text;
        let hidden = tabs::hidden_ranges(text, &[]);
        #[cfg(test)]
        let hidden = if self.probe.hide_tabs {
            hidden
        } else {
            Vec::new()
        };
        let layout = self.build_parley(key, families, &hidden, direction)?;
        let mixed = if hidden.is_empty() {
            Vec::new()
        } else {
            tabs::mixed_tabs(&layout, text)
        };
        if mixed.is_empty() {
            return Ok(layout);
        }
        let hidden = tabs::hidden_ranges(text, &mixed);
        self.build_parley(key, families, &hidden, direction)
    }

    /// One Parley build of `key` with its span and range `families`, and
    /// `hidden` ascending byte ranges carrying [`TextBrush::HiddenTab`].
    ///
    /// Each pushed property is inserted into Parley's span list, shifting the
    /// later spans, so overrides in rich text cost time proportional to the
    /// spans after them, and each override adds style entries, font metric
    /// queries and glyph sub-runs.
    fn build_parley(
        &mut self,
        key: &Key,
        families: &Families,
        hidden: &[Range<usize>],
        direction: parley::BaseDirection,
    ) -> Result<parley::Layout<TextBrush>, TextError> {
        #[cfg(test)]
        self.probe
            .parley_builds
            .set(self.probe.parley_builds.get() + 1);
        let resolved = &key.resolved;
        let scale = key.scale as f32;
        let named = |families: &[usize]| {
            let names = families.iter().map(|&index| {
                FontFamilyName::Named(self.registry.families[index].name.as_str().into())
            });
            StyleProperty::FontFamily(FontFamily::List(names.collect()))
        };
        // Round text line height to whole physical pixels so multi-line text
        // keeps an even baseline rhythm instead of alternating 19/20 px rows.
        let line_height = |size: f32| (size * 1.4 * scale).round().max(1.0) / scale;
        let typeface = |face: &Typeface, line_height: f32| {
            [
                StyleProperty::FontSize(face.size),
                StyleProperty::FontWeight(parley::FontWeight::new(face.weight.get())),
                StyleProperty::FontStyle(face.font_style.to_parley()),
                StyleProperty::LineHeight(parley::LineHeight::Absolute(line_height)),
            ]
        };
        let color = |brush| Some(TextBrush::Color(brush));
        let mut builder = self
            .layout
            .ranged_builder(&mut self.fonts, &resolved.text, scale, true);
        builder.set_base_direction(direction);
        let default = &resolved.default;
        builder.push_default(named(&[default.font]));
        for property in typeface(default, line_height(default.size)) {
            builder.push_default(property);
        }
        for (span, families) in resolved.spans.iter().zip(&families.spans) {
            let mut push = |property| builder.push(property, span.range.clone());
            push(named(families));
            // Icons reserve their nominal height at the top of Parley's line
            // box; the ink is centered on neighboring text below. Text keeps
            // its ordinary 40% leading, and an absolute default keeps inline
            // gaps from inheriting icon leading.
            let height = if span.icon {
                span.face.size
            } else {
                line_height(span.face.size)
            };
            typeface(&span.face, height).into_iter().for_each(&mut push);
            if span.icon {
                push(StyleProperty::VerticalAlign(parley::VerticalAlign::TOP));
            }
            if let Some(brush) = span.underline_brush {
                push(StyleProperty::Underline(true));
                push(StyleProperty::UnderlineBrush(color(brush)));
            }
            if let Some(brush) = span.strikethrough_brush {
                push(StyleProperty::Strikethrough(true));
                push(StyleProperty::StrikethroughBrush(color(brush)));
            }
            push(StyleProperty::Brush(TextBrush::Color(span.brush)));
        }
        for (range, families) in &families.repaired {
            builder.push(named(families), range.clone());
        }
        // After the spans, so a tab keeps its span's font, size and line height.
        for range in hidden {
            builder.push(StyleProperty::Brush(TextBrush::HiddenTab), range.clone());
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
        let mut layout = builder.build(&resolved.text);
        let physical_width = key.width.map(|w| w * scale);
        if physical_width.is_some_and(|v| !v.is_finite()) {
            return Err(TextError::Geometry);
        }
        // Start alignment is Parley's default.
        layout.break_all_lines(physical_width);
        Ok(layout)
    }
}
