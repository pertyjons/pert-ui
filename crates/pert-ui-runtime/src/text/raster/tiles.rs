//! Per-paragraph coverage from cached outlines, in physical pixels.
mod paragraph;
use super::super::LruCache;
use super::{Blob, GlyphRasterizer};
use super::{Command, Vector};
pub(in crate::text) use paragraph::ParagraphCache;
pub use paragraph::{ParagraphDirection, ParagraphLayout};
use std::{collections::BTreeMap, sync::Arc};

const SIDE: i32 = 1024;
const BUDGET: u64 = 16 * 1024 * 1024;
type Bounds = [i32; 4]; // Half-open, already rounded outwards.
type Edge = [Vector; 2];

#[derive(Default)]
struct Admission(BTreeMap<(i32, i32), u64>);

impl Admission {
    // All touched cells commit together, including cells outside the viewport.
    fn admit(&mut self, bounds: Bounds, outline: &Outline) -> bool {
        let [l, t, r, b] = bounds;
        let width = i64::from(r) - i64::from(l);
        let height = i64::from(b) - i64::from(t);
        if !(1..=super::super::MAX_SIDE).contains(&width)
            || !(1..=super::super::MAX_SIDE).contains(&height)
        {
            return false;
        }
        let xs = l.div_euclid(SIDE)..=(r - 1).div_euclid(SIDE);
        let ys = t.div_euclid(SIDE)..=(b - 1).div_euclid(SIDE);
        // Every row visits every edge. Each crossing writes at most two
        // differences plus one fractional contribution per crossed column.
        let w = width.min(i64::from(SIDE)) as u64;
        let h = height.min(i64::from(SIDE)) as u64;
        let cost = w * h + h * (1 + outline.edges.len() as u64) + outline.crossings;
        let cells = || ys.clone().flat_map(|y| xs.clone().map(move |x| (x, y)));
        if cost > BUDGET
            || cells().any(|key| self.0.get(&key).copied().unwrap_or_default() > BUDGET - cost)
        {
            return false;
        }
        for key in cells() {
            *self.0.entry(key).or_default() += cost;
        }
        true
    }
}

#[derive(Debug, Default)]
struct Outline {
    edges: Vec<Edge>,
    limits: [f64; 4],
    crossings: u64,
}

impl Outline {
    fn push(&mut self, a: Vector, b: Vector) -> Option<()> {
        if self.edges.len() >= 65536 || ![a.x, a.y, b.x, b.y].into_iter().all(f32::is_finite) {
            return None;
        }
        if a.y != b.y {
            if self.edges.is_empty() {
                self.limits = [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ]
            }
            for v in [a, b] {
                self.limits[0] = self.limits[0].min(v.x.into());
                self.limits[1] = self.limits[1].min(v.y.into());
                self.limits[2] = self.limits[2].max(v.x.into());
                self.limits[3] = self.limits[3].max(v.y.into());
            }
            let span = |a: f32, b: f32| {
                ((f64::from(a) - f64::from(b)).abs().ceil() as u64)
                    .saturating_add(2)
                    .min(SIDE as u64)
            };
            // The x spans of a straight segment's successive scanline
            // fragments do not overlap except for rounding at row edges.
            let rows = span(a.y, b.y);
            let columns = (f64::from(a.x) - f64::from(b.x)).abs().ceil() as u64;
            self.crossings += columns.min(rows * SIDE as u64) + 4 * rows;
            self.edges.push([a, b]);
        }
        Some(())
    }

    fn cubic(&mut self, [a, b, c, d]: [Vector; 4], depth: u8) -> Option<()> {
        // The chord as a cubic has its controls at 1/3 and 2/3.
        // Convexity bounds the pointwise deviation by the largest control error.
        if (b - (a + (d - a) * (1. / 3.)))
            .length_squared()
            .max((c - (d + (a - d) * (1. / 3.))).length_squared())
            <= 0.25 * 0.25
        {
            return self.push(a, d);
        }
        let depth = depth.checked_sub(1)?;
        let ab = (a + b) * 0.5;
        let bc = (b + c) * 0.5;
        let cd = (c + d) * 0.5;
        let abc = (ab + bc) * 0.5;
        let bcd = (bc + cd) * 0.5;
        let mid = (abc + bcd) * 0.5;
        self.cubic([a, ab, abc, mid], depth)?;
        self.cubic([mid, bcd, cd, d], depth)
    }

    fn flatten(commands: &[Command]) -> Option<Self> {
        let mut result = Self::default();
        let mut start = Vector::ZERO;
        let mut p = start;
        for &command in commands {
            p = match command {
                Command::MoveTo(q) => {
                    result.push(p, start)?;
                    start = q;
                    q
                }
                Command::LineTo(q) => {
                    result.push(p, q)?;
                    q
                }
                Command::QuadTo(c, q) => {
                    result.cubic([p, p + (c - p) * (2. / 3.), q + (c - q) * (2. / 3.), q], 12)?;
                    q
                }
                Command::CurveTo(b, c, q) => {
                    result.cubic([p, b, c, q], 12)?;
                    q
                }
                Command::Close => {
                    result.push(p, start)?;
                    start
                }
            };
        }
        result.push(p, start)?;
        Some(result)
    }

    // One-row bands, signed area differences in exact fixed-point units so
    // prefix sums are associative and cropped tiles match full renders
    // bit-for-bit with no 1/255 tile seams. Coordinates stay relative to the
    // paragraph, so clipping does not change interpolation or phase.
    fn render(&self, [l, t, r, b]: Bounds, offset: Vector) -> Vec<u8> {
        // 2^32 sub-units per unit winding: 65,536 max edges * 2^32 = 2^48 << i64::MAX.
        const SCALE: f64 = (1i64 << 32) as f64;
        let width = (r - l) as usize;
        assert!(width <= SIDE as usize && (1..=SIDE).contains(&(b - t)));
        let mut pixels = Vec::with_capacity(width * (b - t) as usize);
        let mut row = [0i64; SIDE as usize + 1];
        for y in t..b {
            row[..=width].fill(0);
            for &[a, b] in &self.edges {
                let (a, b, sign) = if a.y < b.y { (a, b, 1.) } else { (b, a, -1.) };
                let top = f64::from(a.y) + f64::from(offset.y);
                let bottom = f64::from(b.y) + f64::from(offset.y);
                let y0 = top.max(f64::from(y));
                let y1 = bottom.min(f64::from(y) + 1.);
                if y0 >= y1 {
                    continue;
                }
                let at = |v| {
                    f64::from(a.x)
                        + f64::from(offset.x)
                        + (v - top) / (bottom - top) * (f64::from(b.x) - f64::from(a.x))
                };
                let (x0, x1) = (at(y0), at(y1));
                let (lo, hi) = (x0.min(x1), x0.max(x1));
                let dy = sign * (y1 - y0);
                let total = (dy * SCALE).round() as i64;
                let first = (lo.floor() as i32).clamp(l, r);
                let end = (hi.ceil() as i32).clamp(l, r);
                // Entirely left edges still contribute their full winding.
                let mut prev = 0i64;
                for x in first..end {
                    let right = f64::from(x) + 1.;
                    let area = if hi == lo {
                        right - lo
                    } else {
                        let u = lo.max(right - 1.);
                        let v = hi.min(right);
                        ((u - lo) + (v - u) * (right - (u + v) * 0.5)) / (hi - lo)
                    };
                    let cum = (dy * area * SCALE).round() as i64;
                    row[(x - l) as usize] += cum - prev;
                    prev = cum;
                }
                row[(end - l) as usize] += total - prev;
            }
            let mut winding = 0i64;
            for &delta in &row[..width] {
                winding += delta;
                pixels.push(((winding.unsigned_abs() as f64 / SCALE) * 255.).round() as u8);
            }
        }
        pixels
    }
}

#[derive(Clone, Hash, Eq, PartialEq)]
struct Descriptor {
    face: (u64, u32),
    size: u32,
    coords: Arc<[i16]>,
    skew: u32,
    glyph: u16,
}

#[derive(Clone)]
enum Shape {
    Ink(Arc<Outline>),
    Empty,
    Excessive,
}

struct Outlines(LruCache<Descriptor, Shape>);

impl Outlines {
    #[allow(clippy::too_many_arguments)]
    fn get(
        &mut self,
        raster: &mut GlyphRasterizer,
        data: &Blob<u8>,
        index: u32,
        size: f32,
        coords: &[i16],
        skew_degrees: f32,
        glyph: u16,
    ) -> Option<Shape> {
        let skew = if !skew_degrees.is_finite() || skew_degrees == 0.0 {
            0
        } else {
            skew_degrees.to_bits()
        };
        let key = Descriptor {
            face: (data.id(), index),
            size: size.to_bits(),
            coords: coords.into(),
            skew,
            glyph,
        };
        if let Some(hit) = self.0.get(&key) {
            return Some(hit);
        }
        let mut run = raster.run(data, index, size, coords, skew_degrees)?;
        let mut bytes = 2 * size_of::<Descriptor>() + size_of_val(coords) + size_of::<Shape>();
        let shape = if run.extract_outline(glyph) {
            match Outline::flatten(&run.pen.commands) {
                Some(path) if path.edges.is_empty() => Shape::Empty,
                Some(path) => {
                    bytes += size_of::<Outline>() + path.edges.capacity() * size_of::<Edge>();
                    Shape::Ink(Arc::new(path))
                }
                None => Shape::Excessive,
            }
        } else {
            Shape::Empty
        };
        self.0.insert(key, shape.clone(), bytes);
        Some(shape)
    }
}

impl Outline {
    fn bounds(&self, pen: Vector) -> Bounds {
        let [l, t, r, b] = self.limits;
        let (x, y) = (f64::from(pen.x), f64::from(pen.y));
        rounded([l + x - 1., t + y - 1., r + x + 1., b + y + 1.])
    }
}

#[test]
fn cache_identity_and_phase_independent_admission() {
    use skrifa::MetadataProvider;
    let mut raster = GlyphRasterizer::new();
    let mut cache = Outlines(LruCache::new(8, 1024 * 1024));
    for bytes in [pert_ui_noto::SANS, pert_ui_noto::SANS_MONO] {
        let data = Blob::new(Arc::new(bytes));
        let glyph = skrifa::FontRef::from_index(bytes, 0)
            .unwrap()
            .charmap()
            .map('g')
            .unwrap()
            .to_u32() as u16;
        for coords in [&[0i16][..], &[8192][..]] {
            let mut fetch = || {
                let Some(Shape::Ink(outline)) =
                    cache.get(&mut raster, &data, 0, 28., coords, 0.0, glyph)
                else {
                    panic!("expected ink")
                };
                outline
            };
            let outline = fetch();
            assert!(Arc::ptr_eq(&outline, &fetch()));
            let pen = Vector::new(1018.3, 1.2);
            let bounds = outline.bounds(pen);
            let mut grid = Admission::default();
            assert!(grid.admit(bounds, &outline));
            for phase in [0., 0.25, 0.5, 0.75] {
                let [l, t, r, b] = bounds;
                let image =
                    outline.render([l - 1, t - 1, r + 1, b + 1], pen + Vector::new(phase, 0.));
                let stride = (r - l + 2) as usize;
                assert!(
                    image[..stride]
                        .iter()
                        .chain(&image[image.len() - stride..])
                        .all(|&p| p == 0)
                );
                assert!(
                    image
                        .chunks(stride)
                        .all(|row| row[0] == 0 && row[stride - 1] == 0)
                );
            }
        }
    }
    assert_eq!(cache.0.len(), 4);
}

#[test]
fn cropped_counter_keeps_winding_across_all_phases() {
    use Command::*;
    let p = Vector::new;
    let outline = Outline::flatten(&[
        MoveTo(p(-100., -100.)),
        LineTo(p(100., -100.)),
        LineTo(p(100., 100.)),
        LineTo(p(-100., 100.)),
        Close,
        MoveTo(p(-2., -2.)),
        LineTo(p(-2., 2.)),
        LineTo(p(2., 2.)),
        LineTo(p(2., -2.)),
        Close,
    ])
    .unwrap();
    for phase in [0., 0.25, 0.5, 0.75] {
        let offset = p(phase, 0.);
        let image = outline.render([-8, -8, 8, 8], offset);
        assert_eq!(image[0], 255);
        assert_eq!(image[8 * 16 + 8], 0);
        assert_eq!(image[8 * 16 + 10], ((1. - phase) * 255.).round() as u8);
        for x in -8..8 {
            assert_eq!(
                outline.render([x, -8, x + 1, 8], offset),
                image
                    .chunks(16)
                    .map(|row| row[(x + 8) as usize])
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn hinted_curves_have_no_tile_seams() {
    let mut raster = super::GlyphRasterizer::new();
    use skrifa::MetadataProvider;
    let check_outline = |outline: &Outline| {
        for phase in [0., 0.25, 0.5, 0.75, 0.37] {
            let offset = Vector::new(phase, 0.17);
            let full = outline.render([-4, -12, 28, 36], offset);
            assert!(full.iter().any(|&v| v > 100));
            for y in [-12, 0, 12, 24] {
                for x in [-4, 4, 12, 20] {
                    let crop = outline.render([x, y, x + 8, y + 12], offset);
                    for (i, row) in crop.chunks(8).enumerate() {
                        let start = ((y + 12) as usize + i) * 32 + (x + 4) as usize;
                        assert_eq!(row, &full[start..start + 8]);
                    }
                }
            }
        }
    };
    // Test Noto Sans, Noto Sans Mono (TrueType outlines) and Material Icons (CFF outlines).
    for (bytes, chars) in [
        (pert_ui_noto::SANS, &['S', 'g', 'é', 'O'][..]),
        (pert_ui_noto::SANS_MONO, &['S', 'g', 'é', 'O'][..]),
        (
            crate::text::fonts::MATERIAL_ICONS,
            &['\u{e8b8}', '\u{e5cd}', '\u{e161}'][..],
        ),
    ] {
        let data = super::Blob::new(std::sync::Arc::new(bytes));
        let font = skrifa::FontRef::from_index(bytes, 0).unwrap();
        for size in [14., 17.5, 28.] {
            let mut run = raster.run(&data, 0, size, &[], 0.0).unwrap();
            for &c in chars {
                let id = font.charmap().map(c).unwrap().to_u32() as u16;
                assert!(run.extract_outline(id));
                let outline = Outline::flatten(&run.pen.commands).unwrap();
                check_outline(&outline);
            }
        }
    }
    // Synthetic outline with slanted edges to the left of tile boundary x=4 and a
    // vertical stem landing on exact half-pixel coverage (127.5 / 255) at x=4:
    // non-associative f64 prefix sums flipped this pixel by 1/255 across the seam.
    use Command::*;
    let p = Vector::new;
    let half_boundary = Outline::flatten(&[
        MoveTo(p(0.1, 0.0)),
        LineTo(p(3.7, 0.3)),
        LineTo(p(4.5, 10.0)),
        LineTo(p(0.3, 9.7)),
        Close,
        MoveTo(p(4.5, 0.0)),
        LineTo(p(12.0, 0.0)),
        LineTo(p(12.0, 10.0)),
        LineTo(p(4.5, 10.0)),
        Close,
    ])
    .unwrap();
    for phase in [0.0, 0.25, 0.5, 0.75] {
        let offset = Vector::new(phase, 0.0);
        let full = half_boundary.render([-4, -12, 28, 36], offset);
        for y in [-12, 0, 12, 24] {
            for x in [-4, 4, 12, 20] {
                let crop = half_boundary.render([x, y, x + 8, y + 12], offset);
                for (i, row) in crop.chunks(8).enumerate() {
                    let start = ((y + 12) as usize + i) * 32 + (x + 4) as usize;
                    assert_eq!(row, &full[start..start + 8]);
                }
            }
        }
    }
}

#[test]
fn over_budget_glyph_does_not_consume_adjacent_cells() {
    let mut cells = Admission::default();
    let edge = [Vector::ZERO, Vector::new(1., 10.)];
    let mut outline = Outline::default();
    outline.push(edge[0], edge[1]).unwrap();
    assert!(cells.admit([-1, 0, 1, 10], &outline));
    cells.0.insert((0, 0), BUDGET);
    let before = cells.0.clone();
    assert!(!cells.admit([-1, 0, 1, 10], &outline));
    assert_eq!(before, cells.0);
    assert!(!cells.admit([0, 0, 8193, 10], &outline));
    assert!(
        Outline::default()
            .cubic([Vector::ZERO, edge[1], edge[1], Vector::ZERO], 0)
            .is_none()
    );
}

// Physical marker geometry. Only a narrow line may force horizontal
// overflow. Keep every marker within its line's vertical halo.
fn marker(ink: Bounds, line: Bounds, center: [i32; 2], em: i32) -> Bounds {
    let mut result = [0; 4];
    for axis in 0..2 {
        let start = line[axis];
        let end = line[axis + 2];
        let min = (em / 4).max(1);
        let clipped = ink[axis].max(start);
        let extent = ink[axis + 2].min(end).saturating_sub(clipped).max(0);
        let size = if axis == 0 {
            extent.max(min)
        } else {
            extent.max(min).min(end.saturating_sub(start).max(1))
        };
        let origin = if extent >= size {
            clipped
        } else {
            center[axis]
                .saturating_sub(size / 2)
                .clamp(start, end.saturating_sub(size).max(start))
        };
        result[axis] = origin;
        result[axis + 2] = origin.saturating_add(size);
    }
    result
}

fn rounded([l, t, r, b]: [f64; 4]) -> Bounds {
    [
        l.floor() as i32,
        t.floor() as i32,
        r.ceil() as i32,
        b.ceil() as i32,
    ]
}

#[test]
fn markers_survive_displacement_and_frame_rounding() {
    assert_eq!(rounded([0.9, 0.9, 1.1, 1.1]), [0, 0, 2, 2]);
    assert_eq!(rounded([-1.1, -1.1, -0.9, -0.9]), [-2, -2, 0, 0]);
    assert_eq!(
        marker([0, -40, 1, -20], [0, 2, 0, 4], [0, -30], 16),
        [0, 2, 4, 4]
    );
    assert_eq!(marker([3, 5, 4, 6], [1, 1, 7, 7], [6, 6], 16), [3, 3, 7, 7]);
    assert_eq!(
        marker([1, 1, 10, 10], [3, 2, 9, 7], [6, 6], 16),
        [3, 2, 9, 7]
    );
}
