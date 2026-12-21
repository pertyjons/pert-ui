//! Shared text decoration extraction and painting for `TextLayout` and
//! `ParagraphLayout`.

use super::{MAX_SIDE, TextBrush};
use crate::{Color, MaskImage, Painter, Rect, TextColor, TextError, TextLimit};
use std::sync::Arc;

/// One extracted underline or strikethrough segment in logical coordinates
/// relative to Parley's layout origin `(0, 0)`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DecorationLine {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) thickness: f32,
    /// Physical pixel bounds `[left, top, right, bottom]` derived directly
    /// from Parley's physical layout coordinates before logical division so
    /// [`extend_bounds`] never inflates exact-boundary widths via float
    /// roundtrip error.
    bounds_px: [i64; 4],
    pub(crate) color: TextColor,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Underline,
    Strikethrough,
}

struct RawLine {
    x0_px: f32,
    y_px: f32,
    x1_px: f32,
    thickness_px: f32,
    color: TextColor,
}

/// Extracts merged underline and strikethrough lines from a finalized Parley
/// layout in logical coordinates (divided by `scale`).
///
/// - Inline icons (`underline: None`, `strikethrough: None`) and inline gaps
///   (`InlineBox`) receive no decorations and break decoration adjacency.
/// - Non-hanging literal tabs inside decorated spans keep continuous lines.
/// - Hanging whitespace past the end of a wrapped line is excluded.
/// - Consecutive runs on the same visual line with matching kind, color,
///   vertical offset, and thickness merge into one line segment.
pub(crate) fn extract_decorations(
    layout: &parley::Layout<TextBrush>,
    colors: &[TextColor],
    scale: f32,
) -> Arc<[DecorationLine]> {
    let mut raw_lines: Vec<RawLine> = Vec::new();
    let is_rtl = layout.is_rtl();

    for line in layout.lines() {
        let m = line.metrics();
        // Exclude hanging whitespace at the line's trailing edge.
        let (vis_start, vis_end) = if m.hanging_advance > 0.0 {
            if is_rtl {
                (m.offset + m.hanging_advance, m.offset + m.advance)
            } else {
                (m.offset, m.offset + m.advance - m.hanging_advance)
            }
        } else {
            (m.offset, m.offset + m.advance)
        };
        if vis_end <= vis_start {
            continue;
        }

        let mut active_underline: Option<usize> = None;
        let mut active_strikethrough: Option<usize> = None;

        for item in line.items() {
            let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                // Inline boxes (including inline gaps) break adjacency so
                // narrow positive gaps are never bridged by a decoration line.
                active_underline = None;
                active_strikethrough = None;
                continue;
            };
            let style = glyph_run.style();
            if style.underline.is_none() {
                active_underline = None;
            }
            if style.strikethrough.is_none() {
                active_strikethrough = None;
            }
            if style.underline.is_none() && style.strikethrough.is_none() {
                continue;
            }
            let run_start = glyph_run.offset().max(vis_start);
            let run_end = (glyph_run.offset() + glyph_run.advance()).min(vis_end);
            if !run_start.is_finite() || !run_end.is_finite() || run_end <= run_start {
                continue;
            }

            let run = glyph_run.run();
            let fm = run.font_metrics();
            let font_size = run.font_size();
            let baseline = glyph_run.baseline();
            let fallback_thickness = (font_size / 14.0).max(1.0);
            let strike_fallback_offset = if let Some(xh) = fm.x_height
                && xh.is_finite()
                && xh > 0.0
            {
                xh * 0.55
            } else if fm.ascent.is_finite() && fm.ascent > 0.0 {
                fm.ascent * 0.4
            } else {
                font_size * 0.32
            };
            let underline_fallback_y = baseline + (font_size * 0.1).max(fallback_thickness);
            let strike_fallback_y = baseline - strike_fallback_offset;

            for (kind, active, dec, raw_offset, raw_size, fallback_y) in [
                (
                    Kind::Underline,
                    &mut active_underline,
                    style.underline.as_ref(),
                    fm.underline_offset,
                    fm.underline_size,
                    underline_fallback_y,
                ),
                (
                    Kind::Strikethrough,
                    &mut active_strikethrough,
                    style.strikethrough.as_ref(),
                    fm.strikethrough_offset,
                    fm.strikethrough_size,
                    strike_fallback_y,
                ),
            ] {
                let Some(dec) = dec else {
                    continue;
                };
                let TextBrush::Color(brush) = dec.brush else {
                    *active = None;
                    continue;
                };
                let Some(&color) = colors.get(brush) else {
                    *active = None;
                    continue;
                };
                let font_size_valid = raw_size.is_finite() && raw_size > 0.0;
                let thickness_px = match dec.size {
                    Some(s) if s.is_finite() && s > 0.0 => s,
                    _ if font_size_valid => raw_size,
                    _ => fallback_thickness,
                };
                // FontMetrics offsets use font y-up coordinates relative to the
                // baseline (underline_offset is negative, strikethrough_offset
                // is positive), whereas Parley line coordinates are y-down.
                // Zero-valued font metrics (for example zero-filled OS/2 or
                // post fields or FontMetrics::fallback) fall back rather than
                // placing a strikethrough or unset underline on the baseline.
                let use_font_offset = raw_offset.is_finite()
                    && match kind {
                        Kind::Underline => font_size_valid || raw_offset != 0.0,
                        Kind::Strikethrough => raw_offset != 0.0,
                    };
                let y_px = match dec.offset {
                    Some(off) if off.is_finite() => baseline - off,
                    _ if use_font_offset => baseline - raw_offset,
                    _ => fallback_y,
                };
                if !y_px.is_finite() || !thickness_px.is_finite() || thickness_px <= 0.0 {
                    *active = None;
                    continue;
                }

                // Merge only with the immediately preceding eligible segment of
                // the same kind on this visual line.
                const TOL_PX: f32 = 0.5;
                let merged = if let Some(idx) = *active {
                    let prev = &mut raw_lines[idx];
                    if prev.color == color
                        && (prev.y_px - y_px).abs() <= TOL_PX
                        && (prev.thickness_px - thickness_px).abs() <= TOL_PX
                        && (prev.x1_px - run_start).abs() <= TOL_PX
                    {
                        prev.x1_px = prev.x1_px.max(run_end);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !merged {
                    let idx = raw_lines.len();
                    raw_lines.push(RawLine {
                        x0_px: run_start,
                        y_px,
                        x1_px: run_end,
                        thickness_px,
                        color,
                    });
                    *active = Some(idx);
                }
            }
        }
    }

    raw_lines
        .into_iter()
        .filter_map(|line| {
            let x = line.x0_px / scale;
            let y = line.y_px / scale;
            let width = (line.x1_px - line.x0_px) / scale;
            let thickness = line.thickness_px / scale;
            if !x.is_finite()
                || !y.is_finite()
                || !width.is_finite()
                || !thickness.is_finite()
                || width <= 0.0
                || thickness <= 0.0
            {
                return None;
            }
            let bounds_px = [
                line.x0_px.floor() as i64,
                line.y_px.floor() as i64,
                line.x1_px.ceil() as i64,
                (line.y_px + line.thickness_px).ceil() as i64,
            ];
            Some(DecorationLine {
                x,
                y,
                width,
                thickness,
                bounds_px,
                color: line.color,
            })
        })
        .collect()
}

/// Extends physical raster `[left, top, right, bottom]` bounds to include every
/// extracted decoration line, enforcing the shared raster side and area limits.
pub(crate) fn extend_bounds(
    mut bounds: [i64; 4],
    decorations: &[DecorationLine],
) -> Result<[i64; 4], TextError> {
    for line in decorations {
        let [l, t, r, b] = line.bounds_px;
        bounds[0] = bounds[0].min(l);
        bounds[1] = bounds[1].min(t);
        bounds[2] = bounds[2].max(r);
        bounds[3] = bounds[3].max(b);
    }
    let width = bounds[2] - bounds[0];
    let height = bounds[3] - bounds[1];
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(TextError::TooLarge(TextLimit::RasterSide));
    }
    if width * height > MaskImage::MAX_PIXELS as i64 {
        return Err(TextError::TooLarge(TextLimit::Coverage));
    }
    Ok(bounds)
}

/// Resolves a decoration's color against the inherited paint color.
pub(crate) fn resolve_color(painter: &Painter, text_color: TextColor, inherited: Color) -> Color {
    match text_color {
        TextColor::Inherit => inherited,
        TextColor::Literal(color) => color,
        TextColor::Role(role) => painter.color(role),
    }
}

/// Paints one decoration rectangle, guarding short fragments where
/// `upright_width < upright_thickness` so `Painter::fill_line` never treats
/// horizontal span as stroke thickness.
pub(crate) fn paint_line(
    painter: &mut Painter,
    rect: Rect,
    upright_width: f32,
    upright_thickness: f32,
    color: Color,
) {
    if upright_width <= 0.0 || upright_thickness <= 0.0 || rect.is_empty() {
        return;
    }
    if upright_width < upright_thickness {
        painter.fill_rect(rect, color);
    } else {
        painter.fill_line(rect, color);
    }
}
