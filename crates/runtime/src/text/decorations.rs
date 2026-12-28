//! Shared text decoration extraction and painting for `TextLayout` and
//! `ParagraphLayout`.

use super::{
    bounds::{Pixels, enclosing},
    tabs::TextBrush,
};
use crate::{Color, Painter, Rect, TextColor};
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
    bounds_px: Pixels,
    pub(crate) color: TextColor,
}

impl DecorationLine {
    /// Records the line at `rect`, its place after any turn. A fragment shorter
    /// than it is thick is filled as a rectangle, so that `Painter::fill_line`
    /// never takes its length for the stroke's thickness.
    pub(crate) fn paint(&self, painter: &mut Painter, rect: Rect, inherited: Color) {
        let color = resolve_color(painter, self.color, inherited);
        if self.width < self.thickness {
            painter.fill_rect(rect, color);
        } else {
            painter.fill_line(rect, color);
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Underline,
    Strikethrough,
}

/// A line in Parley's physical coordinates, which has a finite position and
/// extent.
struct RawLine {
    x0_px: f32,
    y_px: f32,
    x1_px: f32,
    thickness_px: f32,
    color: TextColor,
}
impl RawLine {
    /// Joins `next` when it goes on from the end of this line in the same way.
    fn join(&mut self, next: &Self) -> bool {
        const TOLERANCE_PX: f32 = 0.5;
        let near = |a: f32, b: f32| (a - b).abs() <= TOLERANCE_PX;
        let joins = self.color == next.color
            && near(self.y_px, next.y_px)
            && near(self.thickness_px, next.thickness_px)
            && near(self.x1_px, next.x0_px);
        if joins {
            self.x1_px = self.x1_px.max(next.x1_px);
        }
        joins
    }
    fn logical(&self, scale: f32) -> Option<DecorationLine> {
        let line = DecorationLine {
            x: self.x0_px / scale,
            y: self.y_px / scale,
            width: (self.x1_px - self.x0_px) / scale,
            thickness: self.thickness_px / scale,
            bounds_px: [
                self.x0_px.floor() as i64,
                self.y_px.floor() as i64,
                self.x1_px.ceil() as i64,
                (self.y_px + self.thickness_px).ceil() as i64,
            ],
            color: self.color,
        };
        let finite = [line.x, line.y, line.width, line.thickness]
            .into_iter()
            .all(f32::is_finite);
        (finite && line.width > 0.0 && line.thickness > 0.0).then_some(line)
    }
}

/// A font's or a style's own measurement, unless it is missing or not usable.
fn positive(value: f32) -> Option<f32> {
    Some(value).filter(|value| value.is_finite() && *value > 0.0)
}

/// The vertical position and thickness of a decoration of `run`, whose own
/// values override the font's; zeroed or missing font metrics fall back to
/// shares of the font size.
fn placement(
    kind: Kind,
    decoration: &parley::Decoration<TextBrush>,
    run: &parley::GlyphRun<'_, TextBrush>,
) -> Option<[f32; 2]> {
    let metrics = run.run().font_metrics();
    let font_size = run.run().font_size();
    let least = (font_size / 14.0).max(1.0);
    let (offset, size) = match kind {
        Kind::Underline => (metrics.underline_offset, metrics.underline_size),
        Kind::Strikethrough => (metrics.strikethrough_offset, metrics.strikethrough_size),
    };
    let size = positive(size);
    // Offsets use font y-up coordinates relative to the baseline
    // (underline_offset is negative, strikethrough_offset is positive), whereas
    // Parley line coordinates are y-down. Zero-valued font metrics (for example
    // zero-filled OS/2 or post fields or FontMetrics::fallback) fall back
    // rather than placing a strikethrough or unset underline on the baseline.
    let known = offset != 0.0 || (kind == Kind::Underline && size.is_some());
    let offset = decoration
        .offset
        .filter(|offset| offset.is_finite())
        .or_else(|| Some(offset).filter(|offset| offset.is_finite() && known))
        .unwrap_or_else(|| match kind {
            Kind::Underline => -(font_size * 0.1).max(least),
            Kind::Strikethrough => metrics
                .x_height
                .and_then(positive)
                .map(|height| height * 0.55)
                .or_else(|| positive(metrics.ascent).map(|ascent| ascent * 0.4))
                .unwrap_or(font_size * 0.32),
        });
    let thickness = decoration.size.and_then(positive).or(size).unwrap_or(least);
    let y = run.baseline() - offset;
    (y.is_finite() && thickness.is_finite()).then_some([y, thickness])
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
    let mut lines: Vec<RawLine> = Vec::new();
    for line in layout.lines() {
        let m = line.metrics();
        // Exclude hanging whitespace at the line's trailing edge.
        let (mut start, mut end) = (m.offset, m.offset + m.advance);
        if m.hanging_advance > 0.0 {
            if layout.is_rtl() {
                start += m.hanging_advance;
            } else {
                end -= m.hanging_advance;
            }
        }
        if end <= start {
            continue;
        }
        // The line of each kind that the next segment may go on from.
        let mut open = [None::<usize>; 2];
        for item in line.items() {
            let parley::PositionedLayoutItem::GlyphRun(run) = item else {
                // Inline boxes (including inline gaps) break adjacency so
                // narrow positive gaps are never bridged by a decoration line.
                open = [None; 2];
                continue;
            };
            let run_start = run.offset().max(start);
            let run_end = (run.offset() + run.advance()).min(end);
            let visible = run_start.is_finite() && run_end.is_finite() && run_end > run_start;
            let style = run.style();
            let decorations = [
                (Kind::Underline, &style.underline),
                (Kind::Strikethrough, &style.strikethrough),
            ];
            for (open, (kind, decoration)) in open.iter_mut().zip(decorations) {
                let Some(decoration) = decoration else {
                    *open = None;
                    continue;
                };
                if !visible {
                    continue;
                }
                let color = match decoration.brush {
                    TextBrush::Color(brush) => colors.get(brush).copied(),
                    TextBrush::HiddenTab => None,
                };
                let next = color.zip(placement(kind, decoration, &run)).map(
                    |(color, [y_px, thickness_px])| RawLine {
                        x0_px: run_start,
                        y_px,
                        x1_px: run_end,
                        thickness_px,
                        color,
                    },
                );
                // Join only the immediately preceding segment of the same kind
                // on this visual line.
                *open = next.map(|next| match *open {
                    Some(last) if lines[last].join(&next) => last,
                    _ => {
                        lines.push(next);
                        lines.len() - 1
                    }
                });
            }
        }
    }
    lines
        .iter()
        .filter_map(|line| line.logical(scale))
        .collect()
}

/// Extends physical raster bounds to include every extracted decoration line.
pub(crate) fn extend_bounds(bounds: Pixels, decorations: &[DecorationLine]) -> Pixels {
    let lines = decorations.iter().map(|line| line.bounds_px);
    enclosing(lines.chain([bounds])).unwrap_or(bounds)
}

/// Resolves a decoration's color against the inherited paint color.
pub(crate) fn resolve_color(painter: &Painter, text_color: TextColor, inherited: Color) -> Color {
    match text_color {
        TextColor::Inherit => inherited,
        TextColor::Literal(color) => color,
        TextColor::Role(role) => painter.color(role),
    }
}
