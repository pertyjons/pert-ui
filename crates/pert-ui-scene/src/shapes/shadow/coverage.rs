//! Shadow coverage derived from a coverage mask: grown or shrunk by a spread
//! and blurred, the reference both renderers draw for every shadow caster
//! other than an analytic box.
//!
//! Distances are in frame pixels. `step` gives the size of one source pixel
//! in frame pixels along each source axis, so a mask drawn larger or smaller
//! than its pixels is derived with the right reach. A quarter turn that
//! swaps axes maps source width to frame height and vice versa.
use crate::{GeometryError, MaskImage, SceneError};

/// The largest blur standard deviation, in source pixels, that one pass
/// applies as a direct kernel; above it the pass works on a reduced copy.
const DIRECT_SIGMA: f64 = 4.0;

/// What [`derive`] does to a mask, in frame pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Derivation {
    /// Gaussian standard deviation; `0.0` leaves the coverage unblurred.
    pub(crate) sigma: f64,
    /// Signed growth of the coverage; `0.0` leaves its edges in place.
    pub(crate) spread: f64,
    /// Size of one source pixel in frame pixels, along source x and y.
    pub(crate) step: [f64; 2],
}

impl Derivation {
    /// Source pixels added on each side of the source along x and y: enough
    /// for the grown edge, its one-pixel ramp and four standard deviations of
    /// blur. Zero when the result cannot extend past the source.
    ///
    /// # Errors
    /// As [`derive`] for parameters it refuses, and `CoverageTooLarge` when
    /// the padding overflows.
    pub(crate) fn padding(self) -> Result<[u32; 2], SceneError> {
        self.validate()?;
        let ramp = self.step[0].min(self.step[1]);
        let extent =
            self.spread.max(0.0) + if self.spread > 0.0 { ramp } else { 0.0 } + 4.0 * self.sigma;
        if !(extent.is_finite()) {
            return Err(GeometryError::NonFinite.into());
        }
        if extent <= 0.0 {
            return Ok([0, 0]);
        }
        let pad = |step: f64| -> Result<u32, SceneError> {
            let pad = (extent / step).ceil() + 1.0;
            if !pad.is_finite() || pad > f64::from(u32::MAX) {
                return Err(SceneError::CoverageTooLarge);
            }
            Ok(pad as u32)
        };
        Ok([pad(self.step[0])?, pad(self.step[1])?])
    }

    /// Checks the parameters, including that the spread's `f32` distances
    /// hold them: a step or spread beyond [`Self::LIMIT`] frame pixels is
    /// refused as too large, and a step below its inverse as not positive.
    fn validate(self) -> Result<(), SceneError> {
        let finite = self.sigma.is_finite()
            && self.spread.is_finite()
            && self.step.iter().all(|s| s.is_finite());
        if !finite {
            return Err(GeometryError::NonFinite.into());
        }
        if self.sigma < 0.0 || self.step.iter().any(|s| *s < 1.0 / Self::LIMIT) {
            return Err(GeometryError::NonPositiveScale.into());
        }
        if self.spread.abs() > Self::LIMIT || self.step.iter().any(|s| *s > Self::LIMIT) {
            return Err(SceneError::CoverageTooLarge);
        }
        Ok(())
    }

    /// The largest step or spread, in frame pixels, a derivation accepts,
    /// far beyond any frame and well within `f32`.
    const LIMIT: f64 = 1.0e6;
}

/// The shadow coverage `derivation` makes of `source`, with the source
/// pixels it added on each side along x and y; `None` when nothing is left.
/// Blurred results require [`crate::MaskBlend::Squared`] after sampling.
///
/// # Errors
/// [`SceneError::CoverageTooLarge`] when the padded result, or the spread's
/// distances with their border, exceed [`MaskImage::MAX_PIXELS`], which keeps
/// the working buffers near two `f32` values a pixel of that limit (about
/// 130 MiB), or for a step or spread beyond [`Derivation::LIMIT`];
/// [`SceneError::Geometry`] holding [`GeometryError::NonFinite`] or
/// [`GeometryError::NonPositiveScale`] for a parameter that is not finite, a
/// negative blur or a step below the inverse of that limit.
pub(crate) fn derive(
    source: &MaskImage,
    derivation: Derivation,
) -> Result<Option<(MaskImage, [u32; 2])>, SceneError> {
    derivation.validate()?;
    let [px, py] = derivation.padding()?;
    let width = u64::from(source.width()) + 2 * u64::from(px);
    let height = u64::from(source.height()) + 2 * u64::from(py);
    if width.saturating_mul(height) > MaskImage::MAX_PIXELS as u64 {
        return Err(SceneError::CoverageTooLarge);
    }
    let (width, height) = (width as usize, height as usize);
    // Spread on the smallest buffer that holds the grown coverage, then
    // place it inside the buffer the blur needs.
    let [sx, sy] = Derivation {
        sigma: 0.0,
        ..derivation
    }
    .padding()?
    .map(|pad| pad as usize);
    let (src_width, src_height) = (source.width() as usize, source.height() as usize);
    let spread_width = src_width + 2 * sx;
    // The spread's distances carry a border of two pixels on every side; a
    // skinny mask must not make them several times its own size.
    let border = 2 * GROW_BORDER as u64;
    if derivation.spread != 0.0
        && (spread_width as u64 + border).saturating_mul((src_height + 2 * sy) as u64 + border)
            > MaskImage::MAX_PIXELS as u64
    {
        return Err(SceneError::CoverageTooLarge);
    }
    let mut grown = vec![0f32; spread_width * (src_height + 2 * sy)];
    for (row, line) in source.pixels().chunks_exact(src_width).enumerate() {
        let start = (row + sy) * spread_width + sx;
        for (dest, &value) in grown[start..start + src_width].iter_mut().zip(line) {
            *dest = f32::from(value) / 255.0;
        }
    }
    if derivation.spread != 0.0 {
        spread(&mut grown, spread_width, derivation.spread, derivation.step);
    }
    let mut coverage = vec![0f32; width * height];
    let (ox, oy) = (px as usize - sx, py as usize - sy);
    for (row, line) in grown.chunks_exact(spread_width).enumerate() {
        let start = (row + oy) * width + ox;
        coverage[start..start + spread_width].copy_from_slice(line);
    }
    drop(grown);
    if derivation.sigma > 0.0 {
        // Down the columns, all rows at once; then along each row.
        blur_lanes(&mut coverage, width, derivation.sigma / derivation.step[1]);
        blur_rows(&mut coverage, width, derivation.sigma / derivation.step[0]);
        // Give faint glows more of the byte range. Leave hard edges linear
        // so their interpolation still agrees with the unblurred source.
        for value in &mut coverage {
            *value = value.sqrt();
        }
    }
    let pixels: Vec<u8> = coverage
        .iter()
        // Rounds half up; `f32::round` is a library call on baseline x86-64.
        .map(|a| (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
        .collect();
    if pixels.iter().all(|a| *a == 0) {
        return Ok(None);
    }
    Ok(Some((
        MaskImage::new(width as u32, height as u32, pixels)?,
        [px, py],
    )))
}

/// Grows (`spread > 0`) or shrinks the coverage in place by `spread` frame
/// pixels, with round joins, keeping a one-source-pixel antialiased edge.
fn spread(coverage: &mut [f32], width: usize, spread: f64, step: [f64; 2]) {
    if spread < 0.0 {
        coverage.iter_mut().for_each(|a| *a = 1.0 - *a);
    }
    // Outside the mask there is no coverage, which the inversion covers: a
    // shrinking spread erodes from the mask's edges too.
    grow(coverage, width, spread.abs(), step, spread < 0.0);
    if spread < 0.0 {
        coverage.iter_mut().for_each(|a| *a = 1.0 - *a);
    }
}

/// The unreachable border around the distances [`grow`] computes, so that
/// every neighbor of an inner pixel exists.
const GROW_BORDER: usize = 2;

/// Grows the coverage by `amount` frame pixels: a two-pass 5×5 chamfer
/// transform of the distance to the coverage edge, where a pixel of coverage
/// `a` places the edge `(0.5 − a)` of a pixel from its center, and a ramp of
/// one source pixel at the grown edge. With `outside` the area beyond the
/// buffer counts as covered.
fn grow(coverage: &mut [f32], width: usize, amount: f64, [wx, wy]: [f64; 2], outside: bool) {
    const BORDER: usize = GROW_BORDER;
    let height = coverage.len() / width;
    let ramp = wx.min(wy);
    // Distances in a buffer with a border two pixels wide, so every neighbor
    // of an inner pixel exists: unreachable, or fully covered with `outside`.
    let stride = width + 2 * BORDER;
    let border = if outside {
        (-0.5 * ramp) as f32
    } else {
        f32::INFINITY
    };
    let mut distance = vec![border; stride * (height + 2 * BORDER)];
    for (row, line) in coverage.chunks_exact(width).enumerate() {
        let start = (row + BORDER) * stride + BORDER;
        for (d, &a) in distance[start..start + width].iter_mut().zip(line) {
            *d = if a > 0.0 {
                ((0.5 - f64::from(a)) * ramp) as f32
            } else {
                f32::INFINITY
            };
        }
    }
    // The neighbors before a pixel in raster order on earlier rows, as index
    // offsets, with their exact distances. The neighbor just before it on
    // its own row is relaxed in a separate scan, so the rows above are
    // taken for a whole row at once.
    let steps: [(isize, isize); 7] = [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-2, -1),
        (2, -1),
        (-1, -2),
        (1, -2),
    ];
    let stride_i = stride as isize;
    let offsets = steps.map(|(dx, dy)| dy * stride_i + dx);
    let weights = steps.map(|(dx, dy)| (dx as f64 * wx).hypot(dy as f64 * wy) as f32);
    let across = wx as f32;
    let index = |x: usize, y: usize| (y + BORDER) * stride + x + BORDER;
    let mut row = vec![0f32; width];
    for y in 0..height {
        let start = index(0, y);
        row.copy_from_slice(&distance[start..start + width]);
        for (offset, weight) in offsets.iter().zip(weights) {
            let from = start.wrapping_add_signed(*offset);
            for (d, n) in row.iter_mut().zip(&distance[from..from + width]) {
                *d = d.min(n + weight);
            }
        }
        let mut before = distance[start - 1];
        for d in &mut row {
            *d = d.min(before + across);
            before = *d;
        }
        distance[start..start + width].copy_from_slice(&row);
    }
    for y in (0..height).rev() {
        let start = index(0, y);
        row.copy_from_slice(&distance[start..start + width]);
        for (offset, weight) in offsets.iter().zip(weights) {
            let from = start.wrapping_add_signed(-*offset);
            for (d, n) in row.iter_mut().zip(&distance[from..from + width]) {
                *d = d.min(n + weight);
            }
        }
        let mut after = distance[start + width];
        for d in row.iter_mut().rev() {
            *d = d.min(after + across);
            after = *d;
        }
        distance[start..start + width].copy_from_slice(&row);
    }
    let (amount, ramp) = (amount as f32, ramp as f32);
    for (row, line) in coverage.chunks_exact_mut(width).enumerate() {
        let start = index(0, row);
        for (a, d) in line.iter_mut().zip(&distance[start..start + width]) {
            *a = (0.5 + (amount - d) / ramp).clamp(0.0, 1.0);
        }
    }
}

/// How one blur pass treats a line of samples with a Gaussian of `sigma`
/// samples: directly, or averaged down by `factor`, blurred with what is
/// left of the variance and interpolated back.
struct Pass {
    factor: usize,
    kernel: Vec<f32>,
    /// For each position within a group of `factor` samples: the reduced
    /// sample before it, relative to the group, and the weight of the next.
    interpolation: Vec<(isize, f32)>,
}

impl Pass {
    fn new(sigma: f64) -> Self {
        if sigma <= DIRECT_SIGMA {
            return Self {
                factor: 1,
                kernel: kernel(sigma),
                interpolation: Vec::new(),
            };
        }
        // The box average and the linear interpolation back supply
        // `(2f² + 1) / 12` of the variance.
        let factor = (sigma / DIRECT_SIGMA).ceil() as usize;
        let f = factor as f64;
        let low = ((sigma * sigma - (2.0 * f * f + 1.0) / 12.0) / (f * f)).sqrt();
        // Reduced sample `j` is centered on position `j·f + (f − 1)/2`.
        let interpolation = (0..factor)
            .map(|q| {
                let t = (q as f64 - (f - 1.0) / 2.0) / f;
                let before = t.floor();
                (before as isize, (t - before) as f32)
            })
            .collect();
        Self {
            factor,
            kernel: kernel(low),
            interpolation,
        }
    }
}

/// A normalized sampled Gaussian of `sigma` samples, `ceil(4σ)` on each side.
fn kernel(sigma: f64) -> Vec<f32> {
    let radius = (4.0 * sigma).ceil() as usize;
    let weights: Vec<f64> = (0..=2 * radius)
        .map(|i| {
            let d = i as f64 - radius as f64;
            (-d * d / (2.0 * sigma * sigma)).exp()
        })
        .collect();
    let total: f64 = weights.iter().sum();
    weights.iter().map(|w| (w / total) as f32).collect()
}

/// Blurs `buffer`, a column of samples each `lanes` values wide, along the
/// column with a Gaussian of `sigma` samples; outside it is zero.
fn blur_lanes(buffer: &mut [f32], lanes: usize, sigma: f64) {
    let pass = Pass::new(sigma);
    if pass.factor == 1 {
        let out = convolve_lanes(buffer, lanes, &pass.kernel);
        buffer.copy_from_slice(&out);
        return;
    }
    let count = buffer.len() / lanes;
    let factor = pass.factor;
    let scale = 1.0 / factor as f32;
    let mut reduced = vec![0f32; count.div_ceil(factor) * lanes];
    for (i, sample) in buffer.chunks_exact(lanes).enumerate() {
        let target = &mut reduced[(i / factor) * lanes..][..lanes];
        for (r, v) in target.iter_mut().zip(sample) {
            *r += v * scale;
        }
    }
    let blurred = convolve_lanes(&reduced, lanes, &pass.kernel);
    let reduced_count = blurred.len() / lanes;
    for (i, sample) in buffer.chunks_exact_mut(lanes).enumerate() {
        let (before, next) = pass.interpolation[i % factor];
        let j = (i / factor) as isize + before;
        let at = |j: isize| {
            usize::try_from(j)
                .ok()
                .filter(|j| *j < reduced_count)
                .map(|j| &blurred[j * lanes..][..lanes])
        };
        sample.fill(0.0);
        if let Some(a) = at(j) {
            for (s, v) in sample.iter_mut().zip(a) {
                *s += v * (1.0 - next);
            }
        }
        if let Some(b) = at(j + 1) {
            for (s, v) in sample.iter_mut().zip(b) {
                *s += v * next;
            }
        }
    }
}

/// Convolves a column of samples, each `lanes` values wide, with `kernel`
/// (odd length, centered), treating samples outside it as zero.
fn convolve_lanes(input: &[f32], lanes: usize, kernel: &[f32]) -> Vec<f32> {
    let count = input.len() / lanes;
    let radius = kernel.len() / 2;
    let mut out = vec![0f32; input.len()];
    for (i, sample) in out.chunks_exact_mut(lanes).enumerate() {
        let first = radius.saturating_sub(i);
        let last = (count + radius - i).min(kernel.len());
        for (tap, &weight) in kernel.iter().enumerate().take(last).skip(first) {
            let source = &input[(i + tap - radius) * lanes..][..lanes];
            for (s, v) in sample.iter_mut().zip(source) {
                *s += weight * v;
            }
        }
    }
    out
}

/// Blurs every row of `width` samples of `buffer` along the row with a
/// Gaussian of `sigma` samples; outside a row it is zero.
fn blur_rows(buffer: &mut [f32], width: usize, sigma: f64) {
    let pass = Pass::new(sigma);
    let factor = pass.factor;
    let mut out = vec![0f32; width];
    let mut reduced = vec![0f32; width.div_ceil(factor)];
    let mut blurred = vec![0f32; reduced.len()];
    for row in buffer.chunks_exact_mut(width) {
        if factor == 1 {
            convolve_row(row, &mut out, &pass.kernel);
            row.copy_from_slice(&out);
            continue;
        }
        let scale = 1.0 / factor as f32;
        for (r, chunk) in reduced.iter_mut().zip(row.chunks(factor)) {
            *r = chunk.iter().sum::<f32>() * scale;
        }
        convolve_row(&reduced, &mut blurred, &pass.kernel);
        let at = |j: isize| {
            usize::try_from(j)
                .ok()
                .and_then(|j| blurred.get(j))
                .copied()
                .unwrap_or(0.0)
        };
        for (group, values) in row.chunks_mut(factor).enumerate() {
            for (value, &(before, next)) in values.iter_mut().zip(&pass.interpolation) {
                let j = group as isize + before;
                *value = at(j) * (1.0 - next) + at(j + 1) * next;
            }
        }
    }
}

/// Convolves one line with `kernel` (odd length, centered) into `out` of
/// the same length, treating samples outside it as zero.
fn convolve_row(input: &[f32], out: &mut [f32], kernel: &[f32]) {
    let n = input.len();
    let radius = kernel.len() / 2;
    out.fill(0.0);
    for (tap, &weight) in kernel.iter().enumerate() {
        // out[i] += weight · input[i + tap − radius] for every valid i.
        let (start, from) = if tap < radius {
            (radius - tap, 0)
        } else {
            (0, tap - radius)
        };
        if start >= n || from >= n {
            continue;
        }
        let len = (n - start).min(n - from);
        for (dest, value) in out[start..start + len]
            .iter_mut()
            .zip(&input[from..from + len])
        {
            *dest += weight * value;
        }
    }
}

/// Blurs `input` with a Gaussian of `sigma` samples into `out`, treating
/// samples outside it as zero: one line, as [`blur_rows`] blurs each row.
#[cfg(test)]
fn blur(input: &[f32], out: &mut Vec<f32>, sigma: f64) {
    out.clear();
    out.extend_from_slice(input);
    blur_rows(out, input.len(), sigma);
}

#[cfg(test)]
mod tests;
