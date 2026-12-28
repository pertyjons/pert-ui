use super::super::{
    FontData, FontId, Icon, RichText, TextColor, TextLayout, TextOverflow, TextRequest,
    TextService, TextSpan, TextStyle, coverage::MaskPart,
};
use super::*;
use crate::{Color, Length, TextMovement, TextSelection};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

mod blank;
mod fonts;
mod hanging;

type Coverage = HashMap<(i64, i64), u8>;

/// The synthetic font: U+0009 has a visible glyph and `rlig` ligates
/// tab+X, X+tab and tab+tab. See `tests/assets/tab-atoms/README.md`.
const FIXTURE: &[u8] = include_bytes!("../../../tests/assets/tab-atoms/TabAtomFixture.ttf");
/// Glyph IDs in the fixture's glyph order.
const FIXTURE_TAB: u32 = 2;
const FIXTURE_X: u32 = 3;
const FIXTURE_A: u32 = 4;
const FIXTURE_B: u32 = 5;
const FIXTURE_TAB_X: u32 = 6;
const FIXTURE_X_TAB: u32 = 7;
const FIXTURE_TAB_TAB: u32 = 8;
const FIXTURE_SPACE: u32 = 1;

/// A service hiding tabs, and the pre-fix reference that shapes through
/// the same boundary without the overrides, explicitly pinned to Noto.
fn services() -> (TextService, TextService) {
    let source = super::super::fonts::test_noto_fonts();
    let mut reference = TextService::with_test_source(&source).unwrap();
    reference.probe.hide_tabs = false;
    (TextService::with_test_source(&source).unwrap(), reference)
}
fn rich(
    service: &mut TextService,
    content: &RichText,
    width: Option<f32>,
    scale: f64,
) -> TextLayout {
    service
        .prepare_rich(
            content,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default())
                .width(width)
                .scale(scale)
                .inline(16.0, 6.0),
        )
        .unwrap()
}
fn fixture(service: &mut TextService) -> FontId {
    service
        .registry
        .register(&mut service.fonts, FontData::from_static(FIXTURE))
        .unwrap()
}

/// Every positioned glyph in visual order, hidden or not.
fn glyphs(layout: &TextLayout) -> Vec<(u32, f32, f32)> {
    layout
        .shaped
        .lines()
        .flat_map(|line| line.items())
        .filter_map(|item| match item {
            parley::PositionedLayoutItem::GlyphRun(run) => Some(
                run.positioned_glyphs()
                    .map(|g| (g.id, g.x, g.y))
                    .collect::<Vec<_>>(),
            ),
            parley::PositionedLayoutItem::InlineBox(_) => None,
        })
        .flatten()
        .collect()
}
/// The glyph IDs a layout's coverage was rasterized from.
fn drawn(layout: &TextLayout) -> Vec<u32> {
    layout
        .signature
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.0))
        .collect()
}
/// The glyph IDs of every cluster that is not a literal tab, from a
/// reference layout: what hiding must still draw.
fn printable(layout: &TextLayout, text: &str) -> Vec<u32> {
    let mut ids = Vec::new();
    for line in layout.shaped.lines() {
        for run in line.runs() {
            for cluster in run.visual_clusters() {
                if text.get(cluster.text_range()) != Some("\t") {
                    ids.extend(cluster.glyphs().map(|g| g.id));
                }
            }
        }
    }
    ids.sort_unstable();
    ids
}

/// The test-only re-walk of a final layout: every atom of tabs alone is
/// hidden, and no atom holding anything else carries a hidden brush.
fn assert_final_purity(layout: &TextLayout, text: &str) {
    for line in layout.shaped.lines() {
        for run in line.runs() {
            let mut atoms: Vec<Vec<(bool, TextBrush)>> = Vec::new();
            for cluster in run.clusters() {
                if !cluster.is_ligature_continuation() || atoms.is_empty() {
                    atoms.push(Vec::new());
                }
                let tab = text.get(cluster.text_range()) == Some("\t");
                atoms.last_mut().unwrap().push((tab, cluster.style().brush));
            }
            for atom in atoms {
                let pure = atom.iter().all(|(tab, _)| *tab);
                for (_, brush) in &atom {
                    assert_eq!(
                        *brush == TextBrush::HiddenTab,
                        pure,
                        "{text:?}: atom {atom:?}"
                    );
                }
            }
        }
    }
}

/// Nonzero coverage per brush at physical pixels of the layout's own
/// coordinates, independent of how far ink grew the canvas.
fn coverage(layout: &TextLayout, parts: &[MaskPart]) -> BTreeMap<usize, Coverage> {
    let [x, y] = layout
        .origin
        .map(|origin| (origin * layout.scale).round() as i64);
    let mut canvases: BTreeMap<usize, Coverage> = BTreeMap::new();
    for part in parts {
        let canvas = canvases.entry(part.brush).or_default();
        let left = (part.offset(layout.scale)[0] * layout.scale).round() as i64 - x;
        let top = (part.offset(layout.scale)[1] * layout.scale).round() as i64 - y;
        let w = part.image.width() as usize;
        for (index, value) in part.image.pixels().iter().enumerate() {
            if *value != 0 {
                let pixel = canvas
                    .entry((left + (index % w) as i64, top + (index / w) as i64))
                    .or_default();
                *pixel = (*pixel).max(*value);
            }
        }
    }
    canvases
}
/// Physical layout rectangles `[left, top, right, bottom]` of every hidden
/// glyph's advance on its line box. The re-walk proves that only atoms of
/// tabs alone are hidden.
fn tab_regions(layout: &TextLayout) -> Vec<[i64; 4]> {
    let mut top = 0.0;
    let mut regions = Vec::new();
    for line in layout.shaped.lines() {
        let bottom = top + line.metrics().line_height;
        for item in line.items() {
            let parley::PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            if run.style().brush == TextBrush::HiddenTab {
                regions.extend(run.positioned_glyphs().map(|glyph| {
                    [
                        glyph.x.ceil() as i64,
                        top.ceil() as i64,
                        (glyph.x + glyph.advance).floor() as i64,
                        bottom.floor() as i64,
                    ]
                }));
            }
        }
        top = bottom;
    }
    regions
}
/// The physical canvas `[left, top, right, bottom]` of a prepared layout,
/// from its public size and origin.
fn canvas(layout: &TextLayout) -> [i64; 4] {
    let scale = layout.scale;
    let [left, top] = layout.origin.map(|o| (-o * scale).round() as i64);
    let [width, height] = [layout.size().width(), layout.size().height()]
        .map(|extent| (extent * scale).round() as i64);
    [left, top, left + width, top + height]
}
/// The canvas the visible-ink policy defines for the pre-fix `reference`,
/// computed here independently of the implementation's bounds: Parley's
/// logical box, `width()` by `height()`, joined with the unphased raster
/// placement of every glyph outside an atom of tabs alone whose raster
/// has area. A zero-area raster, as a space has, places nothing and adds
/// no bounds, not even its pen position. Icons are aligned vertically
/// after shaping, so their glyphs give only horizontal bounds; the second
/// value is whether every drawn glyph also gave vertical bounds. With
/// `tab_ink`, the glyphs of tab-only atoms count too: the reference's own
/// canvas. Without tabs, any layout is its own reference.
fn expected_canvas(reference: &TextLayout, text: &str, tab_ink: bool) -> ([i64; 4], bool) {
    let shaped = &reference.shaped;
    let mut bounds = [
        0,
        0,
        shaped.width().ceil() as i64,
        shaped.height().ceil() as i64,
    ];
    let mut vertical = true;
    for placed in expected_placements(reference, text, tab_ink) {
        bounds[0] = bounds[0].min(placed.rect[0]);
        bounds[2] = bounds[2].max(placed.rect[2]);
        if placed.icon {
            vertical = false;
        } else {
            bounds[1] = bounds[1].min(placed.rect[1]);
            bounds[3] = bounds[3].max(placed.rect[3]);
        }
    }
    (bounds, vertical)
}
/// One raster [`expected_placements`] places.
struct Placed {
    /// Physical `[left, top, right, bottom]` in Parley coordinates; an
    /// icon's vertical extent is that of its unaligned raster.
    rect: [i64; 4],
    brush: usize,
    icon: bool,
}
/// The unphased rasters with area that `reference` places, in the order
/// the lines, glyph runs and glyphs are visited: every glyph outside an
/// atom of tabs alone (with `tab_ink`, those too), skipping zero-area
/// rasters such as a space's. Computed with `GlyphRasterizer` directly,
/// without going through `TextService`.
fn expected_placements(reference: &TextLayout, text: &str, tab_ink: bool) -> Vec<Placed> {
    let shaped = &reference.shaped;
    let icons: Vec<usize> = reference
        .signature
        .runs
        .iter()
        .filter(|run| run.alignment.is_some())
        .map(|run| run.brush)
        .collect();
    let mut placed = Vec::new();
    let mut rasterizer = super::super::raster::GlyphRasterizer::default();
    for line in shaped.lines() {
        // Pen positions of the glyphs of atoms of tabs alone on this line.
        let mut tabs = Vec::new();
        for run in line.runs() {
            let mut atom: Vec<parley::Cluster<'_, TextBrush>> = Vec::new();
            let mut close = |atom: &mut Vec<parley::Cluster<'_, TextBrush>>| {
                if !tab_ink
                    && atom
                        .iter()
                        .all(|cluster| text.get(cluster.text_range()) == Some("\t"))
                {
                    for cluster in atom.iter() {
                        let mut x = cluster.visual_offset().unwrap();
                        for glyph in cluster.glyphs() {
                            tabs.push(x + glyph.x);
                            x += glyph.advance;
                        }
                    }
                }
                atom.clear();
            };
            for cluster in run.clusters() {
                if !cluster.is_ligature_continuation() {
                    close(&mut atom);
                }
                atom.push(cluster);
            }
            close(&mut atom);
        }
        for item in line.items() {
            let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let TextBrush::Color(brush) = glyph_run.style().brush else {
                panic!("the reference hides nothing");
            };
            let icon = icons.contains(&brush);
            let run = glyph_run.run();
            let mut run_rasterizer = rasterizer
                .run(&crate::text::raster::FontInstance::of(run))
                .unwrap();
            for glyph in glyph_run.positioned_glyphs() {
                if tabs.iter().any(|x| (x - glyph.x).abs() < 0.01) {
                    continue;
                }
                let Some(image) = run_rasterizer.render(
                    u16::try_from(glyph.id).unwrap(),
                    swash::zeno::Vector::new(
                        glyph.x - glyph.x.floor(),
                        -(glyph.y - glyph.y.floor()),
                    ),
                ) else {
                    continue;
                };
                if image.placement.width == 0 || image.placement.height == 0 {
                    continue;
                }
                let left = glyph.x.floor() as i64 + i64::from(image.placement.left);
                let top = glyph.y.floor() as i64 - i64::from(image.placement.top);
                placed.push(Placed {
                    rect: [
                        left,
                        top,
                        left + i64::from(image.placement.width),
                        top + i64::from(image.placement.height),
                    ],
                    brush,
                    icon,
                });
            }
        }
    }
    placed
}
/// Asserts the repaired canvas is exactly the policy's, keeping the
/// reference's vertical extent, and returns whether the old tab ink alone
/// had defined a canvas edge.
fn assert_policy_canvas(actual: &TextLayout, expected: &TextLayout, text: &str) -> bool {
    let (policy, vertical) = expected_canvas(expected, text, false);
    let (a, e) = (canvas(actual), canvas(expected));
    assert_eq!(
        [a[0], a[2]],
        [policy[0], policy[2]],
        "{text:?}: horizontal canvas"
    );
    if vertical {
        assert_eq!(
            [a[1], a[3]],
            [policy[1], policy[3]],
            "{text:?}: vertical canvas"
        );
    }
    // Hidden tabs never change the vertical extent, origin or baseline.
    assert_eq!([a[1], a[3]], [e[1], e[3]], "{text:?}");
    assert_eq!(actual.origin[1], expected.origin[1], "{text:?}");
    assert_eq!(actual.size().height(), expected.size().height(), "{text:?}");
    assert_eq!(
        actual.first_baseline(),
        expected.first_baseline(),
        "{text:?}"
    );
    let scale = actual.scale;
    let size =
        crate::Size::new((a[2] - a[0]) as f32 / scale, (a[3] - a[1]) as f32 / scale).unwrap();
    assert_eq!(actual.size(), size, "{text:?}");
    assert_eq!(actual.origin[0], -a[0] as f32 / scale, "{text:?}");
    let overhang = a != e;
    if !overhang {
        assert_eq!(actual.size(), expected.size(), "{text:?}");
        assert_eq!(actual.origin, expected.origin, "{text:?}");
    }
    overhang
}
/// The text a rich content is shaped as, icons included.
fn shaped_text(service: &mut TextService, content: &RichText) -> String {
    service
        .resolve(
            content,
            TextRequest::new(TextStyle::Body, 14.0, &crate::runtime::Roles::default())
                .inline(16.0, 6.0),
        )
        .unwrap()
        .text
}
/// A raster signature without the service-specific font handles.
fn positioned(layout: &TextLayout) -> impl PartialEq + std::fmt::Debug {
    let signature = &layout.signature;
    (
        signature.canvas,
        signature
            .runs
            .iter()
            .map(|run| (run.font.size, run.glyphs.clone(), run.brush, run.alignment))
            .collect::<Vec<_>>(),
    )
}
fn inside(regions: &[[i64; 4]], x: i64, y: i64, inset: i64) -> bool {
    regions
        .iter()
        .any(|[l, t, r, b]| x >= l + inset && x < r - inset && y >= t + inset && y < b - inset)
}
/// The largest coverage difference per brush, outside the tab regions.
fn difference_outside(
    regions: &[[i64; 4]],
    actual: &BTreeMap<usize, Coverage>,
    expected: &BTreeMap<usize, Coverage>,
) -> u8 {
    let empty = Coverage::new();
    let mut worst = 0;
    for brush in actual.keys().chain(expected.keys()) {
        let a = actual.get(brush).unwrap_or(&empty);
        let e = expected.get(brush).unwrap_or(&empty);
        for (x, y) in a.keys().chain(e.keys()) {
            if !inside(regions, *x, *y, -1) {
                let a = a.get(&(*x, *y)).copied().unwrap_or(0);
                let e = e.get(&(*x, *y)).copied().unwrap_or(0);
                worst = worst.max(a.abs_diff(e));
            }
        }
    }
    worst
}
fn ink_inside(regions: &[[i64; 4]], canvases: &BTreeMap<usize, Coverage>) -> bool {
    canvases
        .values()
        .any(|canvas| canvas.keys().any(|(x, y)| inside(regions, *x, *y, 1)))
}

/// Asserts everything the pre-fix reference shows except tab ink: the
/// policy's size and origin, lines, every glyph, caret stops, movement,
/// selection and word geometry relative to each layout's origin, with the
/// tabs' own glyphs the only ones not drawn.
fn assert_matches_reference(actual: &TextLayout, expected: &TextLayout, text: &str) {
    // Size and origin follow the visible-ink policy exactly. The rest of
    // this comparison is in Parley coordinates: each layout's own origin
    // is removed. Public coordinates at a fixed paint origin are
    // `hanging_tabs_shrink_the_extent_and_translate_right_to_left_public_coordinates`.
    assert_policy_canvas(actual, expected, text);
    // To a thousandth of a logical pixel: removing the origin rounds.
    let unpainted = |layout: &TextLayout, rect: crate::Rect| {
        [
            rect.x() - layout.origin[0],
            rect.y() - layout.origin[1],
            rect.width(),
            rect.height(),
        ]
        .map(|value| (value * 1000.0).round() as i64)
    };
    let caret = |layout: &TextLayout, selection: TextSelection| {
        unpainted(layout, selection.caret(layout).unwrap())
    };
    let rectangles = |layout: &TextLayout, selection: TextSelection| {
        selection
            .rectangles(layout)
            .unwrap()
            .into_iter()
            .map(|rect| unpainted(layout, rect))
            .collect::<Vec<_>>()
    };
    assert_eq!(actual.shaped.width(), expected.shaped.width());
    assert_eq!(actual.shaped.height(), expected.shaped.height());
    let lines = |layout: &TextLayout| {
        layout
            .shaped
            .lines()
            .map(|line| {
                let m = line.metrics();
                let runs: Vec<_> = line
                    .runs()
                    .map(|run| (run.text_range(), run.is_rtl(), run.font_size()))
                    .collect();
                (
                    line.text_range(),
                    m.baseline,
                    m.line_height,
                    m.advance,
                    runs,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(actual), lines(expected), "{text:?}");
    let (a, e) = (glyphs(actual), glyphs(expected));
    assert_eq!(a.len(), e.len(), "{text:?}");
    for (a, e) in a.iter().zip(&e) {
        assert_eq!(a.0, e.0, "{text:?}");
        assert!(
            (a.1 - e.1).abs() < 0.01 && (a.2 - e.2).abs() < 0.01,
            "{text:?}: {a:?} vs {e:?}"
        );
    }
    let mut shown = drawn(actual);
    shown.sort_unstable();
    assert_eq!(shown, printable(expected, text), "{text:?}");
    let movements = [
        TextMovement::Left,
        TextMovement::Right,
        TextMovement::WordLeft,
        TextMovement::WordRight,
        TextMovement::Up,
        TextMovement::Down,
        TextMovement::LineStart,
        TextMovement::LineEnd,
        TextMovement::Start,
        TextMovement::End,
    ];
    for index in 0..=text.len() {
        let (a, e) = (
            TextSelection::snapped(actual, index, index),
            TextSelection::snapped(expected, index, index),
        );
        assert_eq!(a, e, "{text:?} at {index}");
        assert_eq!(caret(actual, a), caret(expected, e), "{text:?} at {index}");
        assert_eq!(
            TextSelection::new(actual, index, index).is_ok(),
            TextSelection::new(expected, index, index).is_ok()
        );
        for movement in movements {
            let extension = crate::SelectionExtension::Extend;
            let (a, e) = (
                a.moved(actual, movement, extension),
                e.moved(expected, movement, extension),
            );
            assert_eq!(a, e, "{text:?} {movement:?} from {index}");
            assert_eq!(rectangles(actual, a), rectangles(expected, e));
        }
    }
    assert_eq!(
        rectangles(actual, TextSelection::snapped(actual, 0, text.len())),
        rectangles(expected, TextSelection::snapped(expected, 0, text.len()))
    );
    let (width, height) = (
        actual.shaped.width() / actual.scale,
        actual.shaped.height() / actual.scale,
    );
    for step in 0..12 {
        let at = |layout: &TextLayout| {
            crate::Point::new(
                width * step as f32 / 11.0 + layout.origin[0],
                height * (step % 3) as f32 / 2.0 + layout.origin[1],
            )
            .unwrap()
        };
        assert_eq!(
            TextSelection::word_at_point(actual, at(actual)),
            TextSelection::word_at_point(expected, at(expected)),
            "{text:?} word at step {step}"
        );
        assert_eq!(
            TextSelection::default().at_point(
                actual,
                at(actual),
                crate::SelectionExtension::Collapse
            ),
            TextSelection::default().at_point(
                expected,
                at(expected),
                crate::SelectionExtension::Collapse
            ),
        );
    }
    assert_final_purity(actual, text);
}

/// A selection's caret offset and affinity.
fn focus(selection: TextSelection) -> (usize, parley::Affinity) {
    cursor(selection, "focus")
}
/// The offset and affinity of a selection's `anchor` or `focus` end.
/// `TextSelection` keeps its Parley cursors private, and its debug form
/// names both.
fn cursor(selection: TextSelection, end: &str) -> (usize, parley::Affinity) {
    let debug = format!("{selection:?}");
    let field = format!("{end}: Cursor {{ index: ");
    let rest = &debug[debug.find(&field).unwrap() + field.len()..];
    let index = rest[..rest.find(',').unwrap()].parse().unwrap();
    let affinity = if rest.starts_with(&format!("{index}, affinity: Upstream")) {
        parley::Affinity::Upstream
    } else {
        assert!(rest.starts_with(&format!("{index}, affinity: Downstream")));
        parley::Affinity::Downstream
    };
    (index, affinity)
}
/// The cluster a pointer at Parley `x` on `line` lands on, from that
/// line's own visual cluster offsets: the cluster under `x`, else the
/// nearer end cluster; and whether `x` is on its left half.
fn cluster_at(layout: &TextLayout, line: usize, x: f32) -> (parley::Cluster<'_, TextBrush>, bool) {
    let line = layout.shaped.get(line).unwrap();
    let clusters: Vec<_> = line
        .runs()
        .flat_map(|run| run.visual_clusters().collect::<Vec<_>>())
        .map(|cluster| (cluster.visual_offset().unwrap(), cluster))
        .collect();
    let (first, last) = (clusters[0], clusters[clusters.len() - 1]);
    if x < first.0 {
        (first.1, true)
    } else if x >= last.0 + last.1.advance() {
        (last.1, false)
    } else {
        let (start, cluster) = clusters
            .into_iter()
            .find(|(start, cluster)| x >= *start && x < start + cluster.advance())
            .unwrap();
        (cluster, x <= start + cluster.advance() * 0.5)
    }
}
/// The caret a pointer at Parley `x` on `line` gets: the cluster from
/// `cluster_at` and Parley's documented side rule. A left-side hit
/// before a left-to-right cluster, or a right-side hit after a
/// right-to-left one, is downstream at the cluster's start; the other
/// sides are upstream at its end.
fn expected_hit(layout: &TextLayout, line: usize, x: f32) -> (usize, parley::Affinity) {
    let (cluster, left) = cluster_at(layout, line, x);
    let range = cluster.text_range();
    let explicit = cluster.is_line_break() == Some(parley::BreakReason::Explicit);
    if cluster.is_rtl() != left || (!cluster.is_rtl() && explicit) {
        (range.start, parley::Affinity::Downstream)
    } else {
        (range.end, parley::Affinity::Upstream)
    }
}
/// A word selection's anchor and focus offsets and affinities.
type Word = ((usize, parley::Affinity), (usize, parley::Affinity));
/// Word starts in `text` by the word-boundary rules its test texts
/// need (UAX #29): letters join, runs of spaces join, and any other
/// character, a tab or a line break, is a word of its own.
fn word_starts(text: &str) -> Vec<usize> {
    let class = |c: char| u8::from(c.is_alphanumeric()) + 2 * u8::from(c == ' ');
    let mut starts = Vec::new();
    let mut previous = None;
    for (index, c) in text.char_indices() {
        let current = class(c);
        if previous != Some(current) || current == 0 {
            starts.push(index);
        }
        previous = Some(current);
    }
    starts
}
/// The word a pointer at Parley `x` on `line` selects, as its anchor
/// and focus: the word of `text` around the start of the cluster from
/// `cluster_at`. In text of one direction both ends are upstream,
/// entered from inside the word, except a downstream start at offset 0;
/// Parley gives a focus before a word of the other direction downstream
/// affinity, so mixed-direction text is refused here.
fn expected_word(layout: &TextLayout, text: &str, line: usize, x: f32) -> Word {
    let directions: std::collections::BTreeSet<bool> = layout
        .shaped
        .lines()
        .flat_map(|line| line.runs().map(|run| run.is_rtl()).collect::<Vec<_>>())
        .collect();
    assert_eq!(directions.len(), 1, "{text:?}");
    let at = cluster_at(layout, line, x).0.text_range().start;
    let starts = word_starts(text);
    let start = starts.iter().rev().find(|s| **s <= at).copied().unwrap();
    let end = starts
        .iter()
        .find(|s| **s > at)
        .copied()
        .unwrap_or(text.len());
    let affinity = |index: usize| {
        if index == 0 {
            parley::Affinity::Downstream
        } else {
            parley::Affinity::Upstream
        }
    };
    ((start, affinity(start)), (end, parley::Affinity::Upstream))
}
/// Asserts a word selection's byte range and both ends.
fn assert_word(word: TextSelection, expected: Word, context: &str) {
    assert_eq!(
        (
            word.byte_range(),
            cursor(word, "anchor"),
            cursor(word, "focus")
        ),
        (expected.0.0..expected.1.0, expected.0, expected.1),
        "{context}"
    );
}
/// Whether a tab cluster lies in a line's hanging whitespace, from
/// Parley's line metrics: past the end edge, on the right in a
/// left-to-right paragraph and on the left in a right-to-left one.
fn tab_hangs(layout: &TextLayout, text: &str, rtl: bool) -> bool {
    layout.shaped.lines().any(|line| {
        let m = line.metrics();
        let (from, to) = if rtl {
            (m.offset, m.offset + m.hanging_advance)
        } else {
            (
                m.offset + m.advance - m.hanging_advance,
                m.offset + m.advance,
            )
        };
        m.hanging_advance > 0.0
            && line.runs().any(|run| {
                run.visual_clusters().any(|cluster| {
                    let x = cluster.visual_offset().unwrap();
                    text.get(cluster.text_range()) == Some("\t")
                        && x < to - 0.01
                        && x + cluster.advance() > from + 0.01
                })
            })
    })
}
/// `rect` moved from one paint origin to another.
fn translated(rect: crate::Rect, from: [f32; 2], to: [f32; 2]) -> [f32; 4] {
    let [x, y, w, h] = rect.values();
    [x - from[0] + to[0], y - from[1] + to[1], w, h]
}
fn assert_near(actual: crate::Rect, expected: [f32; 4], context: &str) {
    let actual = actual.values();
    assert!(
        actual
            .iter()
            .zip(&expected)
            .all(|(a, e)| (a - e).abs() < 1e-3),
        "{context}: {actual:?} vs {expected:?}"
    );
}

/// Byte ranges from `(start, end)` pairs.
fn ranges(pairs: &[(usize, usize)]) -> Vec<Range<usize>> {
    pairs.iter().map(|(start, end)| *start..*end).collect()
}

#[test]
fn consecutive_tabs_merge_and_retained_tabs_split_them() {
    assert_eq!(hidden_ranges("plain", &[]), []);
    assert_eq!(hidden_ranges("plain", &[]).capacity(), 0);
    // (text, retained tab bytes, hidden ranges)
    type Case<'a> = (&'a str, &'a [usize], &'a [(usize, usize)]);
    let cases: [Case<'_>; 6] = [
        ("\ta\t\tb\t", &[], &[(0, 1), (2, 4), (5, 6)]),
        ("\t\t\tX", &[2], &[(0, 2)]),
        ("\t\t\t", &[1], &[(0, 1), (2, 3)]),
        ("\t\t\t", &[0, 1, 2], &[]),
        // Multi-byte neighbors: offsets are bytes.
        ("é\t\u{5d0}\t", &[2], &[(5, 6)]),
        ("\t\t\t\t", &[], &[(0, 4)]),
    ];
    for (text, retained, expected) in cases {
        assert_eq!(hidden_ranges(text, retained), ranges(expected), "{text:?}");
    }
}

#[test]
fn tabs_keep_the_reference_geometry_and_unicode_analysis_without_their_ink() {
    let texts = [
        "\tLeading",
        "A\tB",
        "a\t\t\tb",
        "Name\tValue\tUnit and several more words\tend",
        "x\t\u{301}y",
        "\t\u{301}",
        "\t",
        "\t\t",
        "one\t\ttwo three\t\tfour",
        "e\u{301}\t\u{5d0}\u{5d1}\t123 abc",
        "\u{5d0}\u{5d1}\u{5d2}\tabc\t123",
        "abc \u{5d3}\u{5d4}\t\u{5d5} def\tghi",
        "first\tline\nsecond\t\tline",
    ];
    for style in [TextStyle::Body, TextStyle::Monospace] {
        for scale in [1.0, 1.25, 2.0] {
            let (mut fixed, mut reference) = services();
            for text in texts {
                for width in [None, Some(220.0), Some(60.0), Some(12.0)] {
                    let shapings = fixed.probe.shapings.get();
                    let builds = fixed.probe.parley_builds.get();
                    let actual = fixed.prepare(text, width, scale, style).unwrap();
                    let expected = reference.prepare(text, width, scale, style).unwrap();
                    // Bundled fonts never ligate a tab: one build per shaping.
                    assert_eq!(fixed.probe.shapings.get() - shapings, 1);
                    assert_eq!(fixed.probe.parley_builds.get() - builds, 1);
                    assert_eq!(mixed_tabs(&expected.shaped, text), []);
                    assert_matches_reference(&actual, &expected, text);
                    let regions = tab_regions(&actual);
                    let a = coverage(&actual, &actual.parts);
                    let e = coverage(&expected, &expected.parts);
                    assert!(
                        difference_outside(&regions, &a, &e) <= 1,
                        "{text:?} {style:?} {scale} {width:?}"
                    );
                    // A combining mark after a tab is a grapheme of its
                    // own; its ink may fall in the tab's advance.
                    if !text.contains('\u{301}') {
                        assert!(!ink_inside(&regions, &a), "{text:?} {style:?} {scale}");
                        // The reference draws the missing-glyph box there.
                        let wide = regions.iter().any(|[l, _, r, _]| r - l > 4);
                        assert_eq!(ink_inside(&regions, &e), wide, "{text:?}");
                    }
                }
            }
        }
    }
}
