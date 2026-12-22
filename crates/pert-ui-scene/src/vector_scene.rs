//! Preserved vector resources and an explicit renderer-side coverage fallback.
use crate::*;
use std::hash::{Hash, Hasher};

/// Opaque scene-local index; never persist or reuse with another display list.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct VectorId(pub(crate) usize);
impl VectorId {
    /// Index into [`DisplayList::vectors`] for this scene.
    pub const fn index(self) -> usize {
        self.0
    }
}
/// How an immutable path covers pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VectorStyle {
    /// Fill implicitly closed subpaths with this winding rule.
    Fill(FillRule),
    /// Stroke with validated width, caps and joins.
    Stroke(StrokeStyle),
}
/// Immutable renderer-independent vector data, shared by cloned scenes.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorGeometry {
    path: Path,
    style: VectorStyle,
    key: u64,
}
impl VectorGeometry {
    /// Creates immutable vector geometry from a path and fill/stroke style.
    #[must_use]
    pub fn new(path: Path, style: VectorStyle) -> Self {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for element in path.elements() {
            std::mem::discriminant(element).hash(&mut hash);
            let points: &[Point] = match element {
                PathElement::Move(a) | PathElement::Line(a) => std::slice::from_ref(a),
                _ => &[],
            };
            let point = |p: &Point, hash: &mut std::collections::hash_map::DefaultHasher| {
                // Equal positive/negative zeros must hash equally.
                for v in [p.x(), p.y()] {
                    (if v == 0.0 { 0 } else { v.to_bits() }).hash(hash);
                }
            };
            for p in points {
                point(p, &mut hash);
            }
            match element {
                PathElement::Quad(a, b) => {
                    point(a, &mut hash);
                    point(b, &mut hash);
                }
                PathElement::Cubic(a, b, c) => {
                    point(a, &mut hash);
                    point(b, &mut hash);
                    point(c, &mut hash);
                }
                _ => {}
            }
        }
        // Style equality is checked on each hit; the path digest selects a bucket.
        Self {
            path,
            style,
            key: hash.finish(),
        }
    }
    /// Original validated path, including curves and subpath closure.
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Fill rule or complete stroke style.
    pub const fn style(&self) -> VectorStyle {
        self.style
    }
    /// Process-local cache bucket key. Confirm hits with equality; collisions and
    /// different styles sharing a path are possible. Never persist it.
    pub const fn content_key(&self) -> u64 {
        self.key
    }
}
impl crate::resources::SceneResource for VectorGeometry {
    fn content_key(&self) -> u64 {
        self.key
    }
}
// What a vector's coverage was prepared from. A fill's coverage is in the
// geometry's own units, on the pixel grid `phase` places, and positioned by
// its command; a stroke's is in window coordinates, so every input of its
// preparation is part of the key.
#[derive(Clone, PartialEq)]
enum Key {
    Fill {
        vector: VectorGeometry,
        scale: f64,
        clip: Rect,
        phase: [f64; 2],
    },
    Stroke {
        vector: VectorGeometry,
        origin: Point,
        scale: f32,
        factors: [f64; 3],
        cut: [f64; 4],
    },
}
// The mask, its rectangle and, for a fill, the rectangle's first corner in
// the geometry's units before narrowing.
type Coverage = Option<(MaskImage, Rect, Option<(f64, f64)>)>;
type Cache = std::collections::HashMap<u64, Vec<(Key, Coverage)>>;

// What a coverage shadow was derived from: a mask, or a vector's coverage as
// its key describes it, rasterized for a stroke over a frame padded by
// `pad` pixels.
#[derive(Clone, PartialEq)]
enum ShadowSource {
    Mask(MaskImage),
    Vector { key: Key, pad: u32 },
}
#[derive(Clone, PartialEq)]
struct ShadowKey {
    source: ShadowSource,
    derivation: crate::shapes::Derivation,
}
/// Where a vector's source coverage lies: its rectangle and, for a fill, its
/// first corner, as [`Coverage`] holds them, with its size in pixels.
#[derive(Clone, Copy)]
struct Placement {
    rect: Rect,
    corner: Option<(f64, f64)>,
    size: (u32, u32),
}
/// A shadow's source coverage, with its placement for a vector.
type ShadowSourceMask = Option<(MaskImage, Option<Placement>)>;
/// The derived mask with the source pixels it added on each side, and the
/// source's placement for a vector.
#[derive(Clone)]
struct DerivedShadow {
    mask: MaskImage,
    pad: [u32; 2],
    placement: Option<Placement>,
}
type ShadowCache = std::collections::HashMap<u64, Vec<(ShadowKey, Option<DerivedShadow>)>>;

impl ShadowKey {
    fn bucket(&self) -> u64 {
        match &self.source {
            ShadowSource::Mask(mask) => mask.content_key(),
            ShadowSource::Vector {
                key: Key::Fill { vector, .. } | Key::Stroke { vector, .. },
                ..
            } => vector.content_key(),
        }
    }
}

/// The derived shadow for `key` in this preparation or the last successful
/// one.
fn find_shadow(
    cache: &ShadowCache,
    next: &ShadowCache,
    key: &ShadowKey,
) -> Option<Option<DerivedShadow>> {
    let bucket = key.bucket();
    next.get(&bucket)
        .into_iter()
        .flatten()
        .chain(cache.get(&bucket).into_iter().flatten())
        .find(|(k, _)| k == key)
        .map(|(_, derived)| derived.clone())
}

/// The coverage prepared for `key` in this preparation or the last
/// successful one.
fn find(cache: &Cache, next: &Cache, key: &Key) -> Option<Coverage> {
    let bucket = match key {
        Key::Fill { vector, .. } | Key::Stroke { vector, .. } => vector.content_key(),
    };
    next.get(&bucket)
        .into_iter()
        .flatten()
        .chain(cache.get(&bucket).into_iter().flatten())
        .find(|(k, _)| k == key)
        .map(|(_, coverage)| coverage.clone())
}

/// A stroke's mask sampled from its reference coverage, one texel per frame
/// pixel of its span, and the span in window coordinates.
fn stroke_coverage(
    vector: &VectorGeometry,
    origin: Point,
    scale: f32,
    clip: Option<Rect>,
    mapping: &crate::FrameMapping,
) -> Result<Coverage, SceneError> {
    let Some(stroke) = crate::PreparedStroke::new(vector, origin, scale, clip, mapping)? else {
        return Ok(None);
    };
    let [x0, y0, x1, y1] = stroke.span();
    let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if width.saturating_mul(height) > MaskImage::MAX_PIXELS {
        return Err(SceneError::CoverageTooLarge);
    }
    let mut pixels = vec![0u8; width * height];
    let mut any = false;
    stroke.for_each_covered(|x, y, coverage| {
        let value = (coverage * 255.0).round() as u8;
        any |= value > 0;
        pixels[(y - y0) as usize * width + (x - x0) as usize] = value;
    });
    if !any {
        return Ok(None);
    }
    let [sx, sy, _] = mapping.factors();
    let rect = Rect::new(
        (f64::from(x0) / sx) as f32,
        (f64::from(y0) / sy) as f32,
        (f64::from(x1 - x0) / sx) as f32,
        (f64::from(y1 - y0) / sy) as f32,
    )?;
    Ok(Some((
        MaskImage::new(width as u32, height as u32, pixels)?,
        rect,
        None,
    )))
}
/// The cache key of a fill's coverage over the window region `clip`, and
/// the frame's position factors and window scale when the coverage lies on
/// the frame's pixels.
fn fill_key(
    vector: &VectorGeometry,
    origin: Point,
    scale: f32,
    clip: Rect,
    mapping: Option<&crate::FrameMapping>,
    window: f64,
) -> Result<(Key, Option<[f64; 3]>), SceneError> {
    // The clip in the geometry's own units, which a view transform
    // magnifies by `scale` on the way to the window.
    let local = Rect::new(
        (clip.x() - origin.x()) / scale,
        (clip.y() - origin.y()) / scale,
        clip.width() / scale,
        clip.height() / scale,
    )?;
    // Prepared at the displayed size up to the ceiling every magnifying view
    // shares; the destination still uses the full factor, so coverage beyond
    // it is stretched.
    let raster_scale = crate::Viewport::raster_scale(window, scale);
    // At the displayed size the coverage is rasterized on the frame's own
    // pixels: the grid takes the origin's position within a pixel. Coverage
    // held below that size is stretched wherever it lies, so it keeps one
    // phase and its reuse while the view moves.
    let mut phase = [0.0; 2];
    let mut frame = None;
    if let Some(mapping) = mapping
        && raster_scale == window * f64::from(scale)
    {
        let [sx, sy, _] = mapping.factors();
        phase = [
            (f64::from(origin.x()) * sx).rem_euclid(1.0),
            (f64::from(origin.y()) * sy).rem_euclid(1.0),
        ];
        frame = Some([sx, sy, window]);
    }
    // Only the visible part of the coverage matters, so a clip change that
    // leaves it whole (a window resize) still hits.
    let clip = crate::geometry::coverage_bounds(vector.path(), raster_scale)
        .map_or(local, |bounds| local.intersection(bounds));
    Ok((
        Key::Fill {
            vector: vector.clone(),
            scale: raster_scale,
            clip,
            phase,
        },
        frame,
    ))
}

/// Rasterizes the fill a [`Key::Fill`] describes.
fn rasterize_fill_key(key: &Key, rule: FillRule) -> Result<Coverage, SceneError> {
    let Key::Fill {
        vector,
        scale,
        clip,
        phase,
    } = key
    else {
        return Ok(None);
    };
    Ok(crate::geometry::rasterize_fill(
        vector.path(),
        rule,
        *scale,
        Some(*clip),
        (phase[0], phase[1]),
    )?
    .map(|(mask, rect, corner)| (mask, rect, Some(corner))))
}

/// The window rectangle of a fill's coverage `rect` (in the geometry's
/// units, with its unnarrowed first corner `corner`) placed by `origin` and
/// `scale`: on the frame's pixels when `frame` says it was rasterized on
/// them, stretched as given otherwise.
fn place_fill(
    size: (u32, u32),
    rect: Rect,
    corner: Option<(f64, f64)>,
    origin: Point,
    scale: f32,
    frame: Option<[f64; 3]>,
) -> Result<Rect, SceneError> {
    let on_frame = frame
        .zip(corner)
        .and_then(|(frame, corner)| fill_on_pixels(corner, origin, scale, size, frame));
    Ok(match on_frame {
        Some(rect) => rect,
        None => Rect::new(
            rect.x() * scale + origin.x(),
            rect.y() * scale + origin.y(),
            rect.width() * scale,
            rect.height() * scale,
        )?,
    })
}

/// The window rectangle of a fill's coverage that was rasterized on the
/// frame's pixels: its first corner `corner`, in the geometry's units and
/// not yet narrowed, placed by `origin` and `scale` and moved onto the whole
/// pixels it was computed for, one texel per pixel. `frame` is the frame's
/// position factors and the window scale.
///
/// `None` when the coverage does not lie on the frame's pixels, and is then
/// placed and stretched as given: where the frame maps positions and lengths
/// apart by more than 1/64 pixel over the mask (a logical size that is not a
/// whole number of pixels), or where even `f64` lost the grid to rounding.
fn fill_on_pixels(
    corner: (f64, f64),
    origin: Point,
    scale: f32,
    (width, height): (u32, u32),
    [sx, sy, window]: [f64; 3],
) -> Option<Rect> {
    const TOLERANCE: f64 = 1.0 / 64.0;
    let scale = f64::from(scale);
    let x = (corner.0 * scale + f64::from(origin.x())) * sx;
    let y = (corner.1 * scale + f64::from(origin.y())) * sy;
    let (width, height) = (f64::from(width), f64::from(height));
    let drift = (width * (sx / window - 1.0))
        .abs()
        .max((height * (sy / window - 1.0)).abs());
    let off = (x - x.round()).abs().max((y - y.round()).abs());
    // A NaN fails the comparison and keeps the given placement.
    if !(drift <= TOLERANCE && off <= TOLERANCE) {
        return None;
    }
    Rect::new(
        (x.round() / sx) as f32,
        (y.round() / sy) as f32,
        (width / sx) as f32,
        (height / sy) as f32,
    )
    .ok()
}
/// Whether every edge of `rect`, a stroke mask's placement, lies within 2⁻⁸
/// of a frame pixel edge, as it does in a frame up to 16 384 pixels per
/// axis. Beyond that, narrowing to `f32` can move an edge across a pixel
/// center.
fn on_pixels(rect: Rect, mapping: &crate::FrameMapping) -> bool {
    let [sx, sy, _] = mapping.factors();
    let [x, y, w, h] = rect.values().map(f64::from);
    [x * sx, y * sy, (x + w) * sx, (y + h) * sy]
        .iter()
        .all(|edge| (edge - edge.round()).abs() <= 2f64.powi(-8))
}

/// CPU vector fallback for graphics adapters. Retain one per scene stream.
///
/// Lowers vectors to coverage masks. A fill is scan-converted on four
/// sub-scanlines per physical pixel row, with exact horizontal overlap. At
/// its displayed size it is rasterized on the pixels of the frame the
/// scene's viewport maps to: the grid takes the command's position within a
/// pixel, and the mask's rectangle lies on whole frame pixels with one texel
/// each, so a renderer reads every texel at its center and no edge of the
/// rectangle falls beside a pixel center. Two cases keep a mask that is
/// stretched where it is drawn: coverage a magnifying view holds below the
/// displayed size, and a frame whose position factors differ from the
/// viewport's scale, as a logical size that is not a whole number of pixels
/// gives, by more than 1/64 pixel over the mask. A
/// stroke is sampled from its reference coverage,
/// [`PreparedStroke`](crate::PreparedStroke), at the pixel centers of the
/// frame the scene's viewport maps to
/// ([`Viewport::frame_extent`](crate::Viewport::frame_extent)), and quantized
/// to eight bits: a renderer that draws its mask over that frame gets the
/// coverage pert-ui's renderers draw. The mask's rectangle is the stroke's
/// span of whole frame pixels, stored as `f32` logical coordinates, so each
/// texel center lies within 2⁻⁸ physical pixel of its frame pixel's center
/// in a frame up to 16 384 pixels per axis; a renderer that samples the mask
/// bilinearly blends at most that fraction of a neighboring texel. The
/// span is already cut to the command's clip, so such a mask carries no
/// clip; in a larger frame, where narrowing can move an edge of the
/// rectangle by more, the mask keeps the command's clip. A renderer whose
/// frame has another size stretches the mask as it would any other.
///
/// Keeps coverage only for resources used by the last successful preparation.
/// A fill with equal geometry and effective scale reuses its coverage
/// regardless of tint, and at any position that lies at the same place within
/// a frame pixel, when the clip leaves the same part of the geometry visible:
/// a window resize that keeps a fill wholly visible, or a move by whole
/// pixels, does not rasterize it again, while a move by a fraction of a pixel
/// does. Coverage held below the displayed size keeps its reuse wherever it
/// lies. A stroke reuses its mask when every input of its
/// preparation is equal: the geometry, the command's origin, scale and clip
/// as it cuts the frame's pixels, and the viewport's mapping; a moved stroke
/// or a resized window prepares it again. Work and allocations happen after
/// scene recording, outside time-critical callbacks. The cache is bounded by
/// the current/previous scene, not its history. Coverage derived for a
/// shadow cast from a mask or vector is kept the same way, keyed by its
/// source and the shadow's parameters but not its tint.
///
/// Curve subdivision targets a maximum chord deviation of 0.2 physical pixels.
/// Flattening admits at most [`Self::MAX_FLATTENED_POINTS`] generated points
/// per vector, including subpath starts. If the requested subdivision cannot
/// fit, preparation returns [`SceneError::Path`] holding
/// [`PathError::TooLarge`](crate::PathError::TooLarge) instead of silently
/// reducing the subdivision count. A stroke has the limits of
/// [`PreparedStroke::new`](crate::PreparedStroke::new) besides.
///
/// This is a fallback for vectors within a graphics backend, not a software
/// window renderer. Backends can instead consume the original geometry directly.
#[derive(Default)]
pub struct VectorRasterizer {
    cache: Cache,
    shadows: ShadowCache,
}

/// Shows the rasterizer without its cached coverage.
impl std::fmt::Debug for VectorRasterizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VectorRasterizer").finish_non_exhaustive()
    }
}
impl VectorRasterizer {
    /// The most points flattening may generate for one vector, subpath starts
    /// included: 1,048,576 (2^20). A vector whose curves need more at the
    /// 0.2-pixel tolerance is rejected with [`SceneError::Path`] holding
    /// [`PathError::TooLarge`](crate::PathError::TooLarge) rather than
    /// flattened more coarsely.
    pub const MAX_FLATTENED_POINTS: usize = crate::geometry::MAX_EDGES;
    /// The most sub-scanline steps covering one fill may take: 16,777,216
    /// (2^24). Coverage is sampled on four sub-scanlines per physical pixel
    /// row, and each edge of a fill's outline costs one step for every
    /// sub-scanline it crosses inside the cropped mask. A fill over the
    /// budget is rejected with [`SceneError::TooComplex`] before any coverage
    /// work, which bounds preparation time. A fill of thousands of points
    /// that crosses a few hundred pixels per point stays well inside it.
    /// Strokes do not count toward it: they have the budgets of
    /// [`PreparedStroke::new`](crate::PreparedStroke::new).
    pub const MAX_COVERAGE_WORK: usize = 1 << 24;

    /// Resolves vectors to masks while preserving command order and clipping.
    ///
    /// A fill is rasterized at the scene's scale times its command's own
    /// `scale`, on the frame's pixels as the type describes, and held at
    /// eight physical pixels per geometry unit when a view magnifies further
    /// (coverage is stretched beyond that). A stroke is
    /// prepared at its displayed size, without that ceiling, and its mask
    /// never extends past the frame. A stroke in a viewport whose frame
    /// extent has no pixels is skipped. On failure both the input and the
    /// last successful cache remain usable.
    ///
    /// # Errors
    /// Returns [`SceneError::MissingVector`], [`SceneError::MissingMask`] or
    /// [`SceneError::MissingImage`] for a reference that is not in `scene`,
    /// [`SceneError::CoverageTooLarge`] for cropped coverage above
    /// [`MaskImage::MAX_PIXELS`](crate::MaskImage::MAX_PIXELS); [`SceneError::Path`] with
    /// [`PathError::TooLarge`](crate::PathError::TooLarge) when flattening exceeds its
    /// segment budget; [`SceneError::TooComplex`] when covering a fill exceeds
    /// [`Self::MAX_COVERAGE_WORK`] or a stroke exceeds a budget of
    /// [`PreparedStroke`](crate::PreparedStroke); [`SceneError::Stroke`] holding
    /// [`StrokePrepareError::OutOfRange`](crate::StrokePrepareError::OutOfRange)
    /// for a stroke beyond the range it is evaluated in; and [`SceneError::Geometry`] with
    /// [`GeometryError::NonFinite`](crate::GeometryError::NonFinite) for a NaN or infinite
    /// command scale or a derived coordinate that is not finite, and with
    /// [`GeometryError::NonPositiveScale`](crate::GeometryError::NonPositiveScale) for a
    /// finite command scale that is zero or negative. A vector command that is
    /// wholly clipped or fully transparent is skipped before its scale is
    /// checked; a shadow cast from a vector or mask has its reference and
    /// scale checked first.
    ///
    /// A [`DrawCommand::DrawShadow`] cast from a
    /// [`ShadowCaster::Mask`](crate::ShadowCaster::Mask) or
    /// [`ShadowCaster::Vector`](crate::ShadowCaster::Vector) becomes a
    /// [`DrawCommand::DrawMask`] of its derived coverage, or nothing when it
    /// misses the clip; the derivation fails with
    /// [`SceneError::CoverageTooLarge`] beyond the limits of
    /// `Painter::shadow_mask`. One cast from a
    /// [`ShadowCaster::Shape`](crate::ShadowCaster::Shape) or
    /// [`ShadowCaster::InnerShape`](crate::ShadowCaster::InnerShape) stays for the
    /// renderer. Blurred masks use [`crate::MaskBlend::Squared`].
    /// Derived coverage is kept, like a fill's, for the scenes that
    /// still use it.
    pub fn prepare(&mut self, scene: &DisplayList) -> Result<DisplayList, SceneError> {
        self.lower(scene, false)
    }

    /// As [`Self::prepare`], but leaves in the scene every stroke, for a
    /// renderer that covers strokes itself: a [`DrawCommand::DrawVector`]
    /// whose vector
    /// [`PreparedStroke::accepts`](crate::PreparedStroke::accepts). Fills
    /// become masks as in [`Self::prepare`]. The renderer prepares each remaining
    /// stroke with [`PreparedStroke::new`](crate::PreparedStroke::new),
    /// which checks its scale and reports its own errors; this method
    /// checks only that its vector is in `scene`.
    ///
    /// Such a stroke needs no mask. Blurred or spread shadows cast from
    /// masks and vectors, strokes included, are derived into masks as in
    /// [`Self::prepare`]; an unblurred, unspread shadow of a stroke becomes
    /// a [`DrawCommand::DrawVector`] of the moved stroke, which stays for the
    /// renderer like any other stroke.
    ///
    /// # Errors
    /// As for [`Self::prepare`], for the vectors that become masks, and
    /// [`SceneError::MissingVector`] for any vector missing from `scene`.
    pub fn prepare_fills(&mut self, scene: &DisplayList) -> Result<DisplayList, SceneError> {
        self.lower(scene, true)
    }

    fn lower(
        &mut self,
        scene: &DisplayList,
        keep_strokes: bool,
    ) -> Result<DisplayList, SceneError> {
        let mut result = DisplayList {
            gradients: scene.gradients.clone(),
            background: scene.background,
            viewport: scene.viewport,
            ..Default::default()
        };
        let mut next = Cache::new();
        let mut next_shadows = ShadowCache::new();
        let viewport = Rect::new(0.0, 0.0, scene.viewport.width(), scene.viewport.height())?;
        let mut mapping: Option<crate::FrameMapping> = None;
        for command in scene.commands() {
            let mut command = *command;
            if let DrawCommand::DrawShadow {
                caster,
                shadow,
                color,
                clip,
            } = command
            {
                if mapping.is_none() {
                    let extent = scene.viewport.frame_extent();
                    mapping =
                        crate::FrameMapping::new(extent.width(), extent.height(), scene.viewport)
                            .ok();
                }
                let lowered = ShadowLowering {
                    scene,
                    cache: &self.shadows,
                    next: &mut next_shadows,
                    mapping: mapping.as_ref(),
                    viewport,
                }
                .lower(caster, shadow, color, clip)?;
                match lowered {
                    Lowered::Keep => {
                        result.fills.push(command);
                        continue;
                    }
                    Lowered::Nothing => continue,
                    Lowered::Mask { mask, rect, turn } => {
                        result.fills.push(DrawCommand::DrawMask {
                            mask: MaskId(result.masks.intern(&mask)),
                            rect,
                            paint: Paint::Solid(color),
                            turn,
                            blend: if shadow.blur_radius().get() > 0.0 {
                                crate::MaskBlend::Squared
                            } else {
                                crate::MaskBlend::Linear
                            },
                            clip,
                        });
                        continue;
                    }
                    Lowered::Vector(vector) => command = vector,
                }
            }
            let command = match command {
                DrawCommand::DrawVector {
                    vector,
                    origin,
                    scale,
                    paint,
                    clip,
                } => {
                    let vector = scene
                        .vector(vector)
                        .ok_or(SceneError::MissingVector(vector))?;
                    if let Paint::Gradient(id) = paint {
                        scene.gradient(id).ok_or(SceneError::MissingGradient(id))?;
                    }
                    if keep_strokes && crate::PreparedStroke::accepts(vector) {
                        result.fills.push(DrawCommand::DrawVector {
                            vector: VectorId(result.vectors.intern(vector)),
                            origin,
                            scale,
                            paint,
                            clip,
                        });
                        continue;
                    }
                    let command_clip = clip;
                    let clip = clip.map_or(viewport, |c| c.intersection(viewport));
                    if clip.is_empty() || matches!(paint, Paint::Solid(c) if c.alpha() == 0.0) {
                        continue;
                    }
                    if !scale.is_finite() {
                        return Err(crate::GeometryError::NonFinite.into());
                    }
                    if scale <= 0.0 {
                        return Err(crate::GeometryError::NonPositiveScale.into());
                    }
                    let mut placed = None;
                    let mut frame = None;
                    // Built at the first vector; a frame without pixels has
                    // nothing to cover.
                    if mapping.is_none() {
                        let extent = scene.viewport.frame_extent();
                        mapping = crate::FrameMapping::new(
                            extent.width(),
                            extent.height(),
                            scene.viewport,
                        )
                        .ok();
                    }
                    let (key, coverage) = match vector.style() {
                        VectorStyle::Stroke(_) => {
                            let Some(mapping) = &mapping else {
                                continue;
                            };
                            let key = Key::Stroke {
                                vector: vector.clone(),
                                origin,
                                scale,
                                factors: mapping.factors(),
                                cut: mapping.cut(command_clip),
                            };
                            let coverage = match find(&self.cache, &next, &key) {
                                Some(coverage) => coverage,
                                None => {
                                    stroke_coverage(vector, origin, scale, command_clip, mapping)?
                                }
                            };
                            placed = coverage
                                .as_ref()
                                .map(|(_, rect, _)| on_pixels(*rect, mapping));
                            (key, coverage)
                        }
                        VectorStyle::Fill(rule) => {
                            let (key, on_frame) = fill_key(
                                vector,
                                origin,
                                scale,
                                clip,
                                mapping.as_ref(),
                                scene.viewport.scale(),
                            )?;
                            frame = on_frame;
                            let coverage = match find(&self.cache, &next, &key) {
                                Some(coverage) => coverage,
                                None => rasterize_fill_key(&key, rule)?,
                            };
                            (key, coverage)
                        }
                    };
                    let key_is_fill = matches!(key, Key::Fill { .. });
                    let entries = next.entry(vector.content_key()).or_default();
                    if !entries.iter().any(|(k, _)| k == &key) {
                        entries.push((key, coverage.clone()));
                    }
                    let Some((mask, rect, corner)) = coverage else {
                        continue;
                    };
                    // A fill's coverage is in its own units, placed here and
                    // clipped by its command's clip; rasterized on the frame's
                    // pixels, it is placed on them exactly. A stroke's mask is its
                    // span, already cut to the clip on the frame's pixels;
                    // clipping it again would apply a renderer's own rounding
                    // of the clip's edges, which can differ by a row where an
                    // edge lies on pixel centers. A mask whose placement left
                    // the pixel edges, in a frame beyond 16 384 pixels, keeps
                    // the clip, so that it never draws outside it.
                    let (rect, clip) = if key_is_fill {
                        (
                            place_fill(
                                (mask.width(), mask.height()),
                                rect,
                                corner,
                                origin,
                                scale,
                                frame,
                            )?,
                            command_clip,
                        )
                    } else if placed == Some(true) {
                        (rect, None)
                    } else {
                        (rect, command_clip)
                    };
                    DrawCommand::DrawMask {
                        mask: MaskId(result.masks.intern(&mask)),
                        rect,
                        paint,
                        turn: crate::QuarterTurn::None,
                        blend: crate::MaskBlend::Linear,
                        clip,
                    }
                }
                DrawCommand::DrawMask {
                    mask,
                    rect,
                    paint,
                    turn,
                    blend,
                    clip,
                } => {
                    if let Paint::Gradient(id) = paint {
                        scene.gradient(id).ok_or(SceneError::MissingGradient(id))?;
                    }
                    DrawCommand::DrawMask {
                        mask: MaskId(
                            result
                                .masks
                                .intern(scene.mask(mask).ok_or(SceneError::MissingMask(mask))?),
                        ),
                        rect,
                        paint,
                        turn,
                        blend,
                        clip,
                    }
                }
                DrawCommand::DrawImage {
                    image,
                    rect,
                    tint,
                    sampling,
                    turn,
                    clip,
                } => DrawCommand::DrawImage {
                    image: ImageId(
                        result
                            .images
                            .intern(scene.image(image).ok_or(SceneError::MissingImage(image))?),
                    ),
                    rect,
                    tint,
                    sampling,
                    turn,
                    clip,
                },
                other => other,
            };
            result.fills.push(command);
        }
        self.cache = next;
        self.shadows = next_shadows;
        Ok(result)
    }
}

/// What a [`DrawCommand::DrawShadow`] becomes in a lowered scene.
enum Lowered {
    /// A box shadow, which the renderer evaluates itself.
    Keep,
    /// Nothing to draw.
    Nothing,
    /// A coverage mask to draw with the shadow's color.
    Mask {
        mask: MaskImage,
        rect: Rect,
        turn: crate::QuarterTurn,
    },
    /// An unblurred, unspread vector shadow: the geometry at the offset,
    /// lowered as any other vector.
    Vector(DrawCommand),
}

/// One scene's lowering of coverage shadows.
struct ShadowLowering<'a> {
    scene: &'a DisplayList,
    cache: &'a ShadowCache,
    next: &'a mut ShadowCache,
    mapping: Option<&'a crate::FrameMapping>,
    viewport: Rect,
}

impl ShadowLowering<'_> {
    fn lower(
        &mut self,
        caster: crate::ShadowCaster,
        shadow: crate::Shadow,
        color: Color,
        clip: Option<Rect>,
    ) -> Result<Lowered, SceneError> {
        // References are checked before anything is skipped.
        let source = match caster {
            crate::ShadowCaster::Shape { .. } | crate::ShadowCaster::InnerShape { .. } => {
                return Ok(Lowered::Keep);
            }
            crate::ShadowCaster::Mask { mask, .. } => {
                Ok(self.scene.mask(mask).ok_or(SceneError::MissingMask(mask))?)
            }
            crate::ShadowCaster::Vector { vector, scale, .. } => {
                let vector = self
                    .scene
                    .vector(vector)
                    .ok_or(SceneError::MissingVector(vector))?;
                if !scale.is_finite() {
                    return Err(crate::GeometryError::NonFinite.into());
                }
                if scale <= 0.0 {
                    return Err(crate::GeometryError::NonPositiveScale.into());
                }
                Err(vector)
            }
        };
        let region = clip.map_or(self.viewport, |c| c.intersection(self.viewport));
        let Some(mapping) = self.mapping else {
            return Ok(Lowered::Nothing);
        };
        if color.alpha() == 0.0 || region.is_empty() {
            return Ok(Lowered::Nothing);
        }
        let [sx, sy, scale] = mapping.factors();
        let sigma = shadow.sigma(scale);
        let spread = f64::from(shadow.spread()) * scale;
        let offset = shadow.offset();
        match (caster, source) {
            (crate::ShadowCaster::Mask { rect, turn, .. }, Ok(mask)) => {
                if rect.is_empty() {
                    return Ok(Lowered::Nothing);
                }
                let size = (mask.width(), mask.height());
                let (rect, derivation) = shadow.mask_rect(rect, size, turn, mapping.factors())?;
                // Checked before anything is derived or drawn.
                if rect.intersection(region).is_empty() {
                    return Ok(Lowered::Nothing);
                }
                let Some(derivation) = derivation else {
                    return Ok(Lowered::Mask {
                        mask: mask.clone(),
                        rect,
                        turn,
                    });
                };
                let key = ShadowKey {
                    source: ShadowSource::Mask(mask.clone()),
                    derivation,
                };
                let Some(derived) = self.derive(key, || Ok(Some((mask.clone(), None))))? else {
                    return Ok(Lowered::Nothing);
                };
                Ok(drawn(derived.mask, rect, turn, region))
            }
            (
                crate::ShadowCaster::Vector {
                    vector: id,
                    origin,
                    scale: vector_scale,
                },
                Err(vector),
            ) => {
                let origin = Point::new(origin.x() + offset.x(), origin.y() + offset.y())?;
                if sigma == 0.0 && spread == 0.0 {
                    return Ok(Lowered::Vector(DrawCommand::DrawVector {
                        vector: id,
                        origin,
                        scale: vector_scale,
                        paint: Paint::Solid(color),
                        clip,
                    }));
                }
                // A stroke is sampled on the frame's pixels; a fill on them at
                // its displayed size, and on larger pixels when a magnifying
                // view holds it below that size.
                let window = self.scene.viewport.scale();
                let step = match vector.style() {
                    VectorStyle::Fill(_) => {
                        let held = f64::from(vector_scale)
                            / crate::Viewport::raster_scale(window, vector_scale);
                        [sx * held, sy * held]
                    }
                    VectorStyle::Stroke(_) => [1.0, 1.0],
                };
                let derivation = crate::shapes::Derivation {
                    sigma,
                    spread,
                    step,
                };
                // Refused before anything is covered, as for a mask caster.
                derivation.padding()?;
                // Geometry within the shadow's reach of the visible region
                // casts into it, inside the window or not. Two more coverage
                // pixels, larger than the frame's where a magnifying view
                // holds a fill below its displayed size, keep the raster's
                // cut and the stretched mask's sampling outside that reach.
                let reach = shadow.reach(scale).ceil() + 1.0;
                let (rx, ry) = (
                    (reach + 2.0 * step[0].max(1.0)) / sx,
                    (reach + 2.0 * step[1].max(1.0)) / sy,
                );
                let around = Rect::new(
                    region.x() - rx as f32,
                    region.y() - ry as f32,
                    region.width() + (2.0 * rx) as f32,
                    region.height() + (2.0 * ry) as f32,
                )?;
                let (key, frame, pad, around) = match vector.style() {
                    VectorStyle::Fill(_) => {
                        let (key, frame) =
                            fill_key(vector, origin, vector_scale, around, Some(mapping), window)?;
                        (key, frame, 0, around)
                    }
                    VectorStyle::Stroke(_) => {
                        // Over a frame padded by the reach, so the stroke's
                        // span is not cut at the window's edges.
                        let pad = reach as u32;
                        let padded = mapping.padded(pad).ok_or(SceneError::CoverageTooLarge)?;
                        let (px, py) = ((f64::from(pad) / sx) as f32, (f64::from(pad) / sy) as f32);
                        let shifted = Point::new(origin.x() + px, origin.y() + py)?;
                        let around = Rect::new(
                            around.x() + px,
                            around.y() + py,
                            around.width(),
                            around.height(),
                        )?;
                        (
                            Key::Stroke {
                                vector: vector.clone(),
                                origin: shifted,
                                scale: vector_scale,
                                factors: padded.factors(),
                                cut: padded.cut(Some(around)),
                            },
                            None,
                            pad,
                            around,
                        )
                    }
                };
                let shadow_key = ShadowKey {
                    source: ShadowSource::Vector {
                        key: key.clone(),
                        pad,
                    },
                    derivation,
                };
                let source = || -> Result<ShadowSourceMask, SceneError> {
                    let coverage = match (&key, vector.style()) {
                        (Key::Fill { .. }, VectorStyle::Fill(rule)) => {
                            rasterize_fill_key(&key, rule)?
                        }
                        (Key::Stroke { origin, .. }, _) => {
                            let padded = mapping.padded(pad).ok_or(SceneError::CoverageTooLarge)?;
                            stroke_coverage(vector, *origin, vector_scale, Some(around), &padded)?
                        }
                        _ => None,
                    };
                    Ok(coverage.map(|(mask, rect, corner)| {
                        let size = (mask.width(), mask.height());
                        (mask, Some(Placement { rect, corner, size }))
                    }))
                };
                let Some(derived) = self.derive(shadow_key, source)? else {
                    return Ok(Lowered::Nothing);
                };
                let Some(Placement { rect, corner, size }) = derived.placement else {
                    return Ok(Lowered::Nothing);
                };
                // The source coverage's window rectangle: a fill placed by its
                // command, a stroke moved back from the padded frame.
                let placed = match key {
                    Key::Fill { .. } => {
                        place_fill(size, rect, corner, origin, vector_scale, frame)?
                    }
                    Key::Stroke { .. } => Rect::new(
                        (f64::from(rect.x()) - f64::from(pad) / sx) as f32,
                        (f64::from(rect.y()) - f64::from(pad) / sy) as f32,
                        rect.width(),
                        rect.height(),
                    )?,
                };
                let rect = crate::shapes::padded_rect(
                    placed,
                    size,
                    derived.pad,
                    crate::QuarterTurn::None,
                )?;
                Ok(drawn(derived.mask, rect, crate::QuarterTurn::None, region))
            }
            _ => Ok(Lowered::Nothing),
        }
    }

    /// The shadow `key` describes, derived from the mask `source` returns,
    /// through this preparation's and the last successful one's cache.
    fn derive(
        &mut self,
        key: ShadowKey,
        source: impl FnOnce() -> Result<ShadowSourceMask, SceneError>,
    ) -> Result<Option<DerivedShadow>, SceneError> {
        let derived = match find_shadow(self.cache, self.next, &key) {
            Some(derived) => derived,
            None => match source()? {
                None => None,
                Some((mask, placement)) => {
                    crate::shapes::derive(&mask, key.derivation)?.map(|(mask, pad)| DerivedShadow {
                        mask,
                        pad,
                        placement,
                    })
                }
            },
        };
        let entries = self.next.entry(key.bucket()).or_default();
        if !entries.iter().any(|(k, _)| k == &key) {
            entries.push((key, derived.clone()));
        }
        Ok(derived)
    }
}

/// The derived `mask` drawn over `rect`, or nothing where `rect` misses the
/// visible `region`.
fn drawn(mask: MaskImage, rect: Rect, turn: crate::QuarterTurn, region: Rect) -> Lowered {
    if rect.intersection(region).is_empty() {
        Lowered::Nothing
    } else {
        Lowered::Mask { mask, rect, turn }
    }
}

#[cfg(test)]
mod tests;
