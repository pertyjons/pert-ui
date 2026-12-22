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

#[cfg(test)]
mod tests;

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
