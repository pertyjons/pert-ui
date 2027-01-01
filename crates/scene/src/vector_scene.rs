//! Preserved vector resources and an explicit renderer-side coverage fallback.
use crate::{resources::hash_f32, *};
use std::collections::{HashMap, hash_map::DefaultHasher};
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
        let mut hash = DefaultHasher::new();
        for element in path.elements() {
            std::mem::discriminant(element).hash(&mut hash);
            let points: &[Point] = match element {
                PathElement::Move(a) | PathElement::Line(a) => &[*a],
                PathElement::Quad(a, b) => &[*a, *b],
                PathElement::Cubic(a, b, c) => &[*a, *b, *c],
                PathElement::Close => &[],
            };
            for p in points {
                hash_f32(p.x(), &mut hash);
                hash_f32(p.y(), &mut hash);
            }
        }
        std::mem::discriminant(&style).hash(&mut hash);
        match style {
            VectorStyle::Fill(rule) => rule.hash(&mut hash),
            VectorStyle::Stroke(stroke) => {
                hash_f32(stroke.width().get(), &mut hash);
                stroke.cap().hash(&mut hash);
                stroke.join().hash(&mut hash);
                hash_f32(stroke.miter_limit(), &mut hash);
            }
        }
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
    /// Process-local cache bucket key combining the path and style. Confirm
    /// hits with equality; hash collisions are possible. Never persist it.
    pub const fn content_key(&self) -> u64 {
        self.key
    }
}
impl crate::resources::SceneResource for VectorGeometry {
    fn content_key(&self) -> u64 {
        self.key
    }
}
// What a fill's coverage was rasterized from. The coverage is in the
// geometry's own units, on the pixel grid `phase` places, and positioned by
// its command.
#[derive(Clone, PartialEq)]
struct FillKey {
    vector: VectorGeometry,
    scale: f64,
    clip: Rect,
    phase: [f64; 2],
}
// What a vector's coverage was prepared from. A stroke's is in window
// coordinates, so every input of its preparation is part of the key.
#[derive(Clone, PartialEq)]
enum Key {
    Fill(FillKey),
    Stroke {
        vector: VectorGeometry,
        origin: Point,
        scale: f32,
        factors: [f64; 3],
        cut: [f64; 4],
    },
}
impl Key {
    fn bucket(&self) -> u64 {
        match self {
            Self::Fill(FillKey { vector, .. }) | Self::Stroke { vector, .. } => {
                vector.content_key()
            }
        }
    }
}
/// Where a vector's coverage lies: its rectangle, its size in pixels and, for
/// a fill, the rectangle's first corner in the geometry's units before
/// narrowing.
#[derive(Clone, Copy)]
struct Placement {
    rect: Rect,
    corner: Option<(f64, f64)>,
    size: (u32, u32),
}
/// A vector's mask and its placement, or `None` when nothing is covered.
type Coverage = Option<(MaskImage, Placement)>;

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
    derivation: shapes::Derivation,
}
impl ShadowKey {
    fn bucket(&self) -> u64 {
        match &self.source {
            ShadowSource::Mask(mask) => mask.content_key(),
            ShadowSource::Vector { key, .. } => key.bucket(),
        }
    }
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

/// Prepared values in buckets of a digest of their keys.
type Cache<K, V> = HashMap<u64, Vec<(K, V)>>;

/// The value for `key` from this preparation (`next`) or the last successful
/// one, or else from `prepare`. It is kept in `next`.
fn cached<K: PartialEq, V: Clone>(
    last: &Cache<K, V>,
    next: &mut Cache<K, V>,
    bucket: u64,
    key: K,
    prepare: impl FnOnce() -> Result<V, SceneError>,
) -> Result<V, SceneError> {
    let find = |cache: &Cache<K, V>| {
        let (_, value) = cache.get(&bucket)?.iter().find(|(k, _)| *k == key)?;
        Some(value.clone())
    };
    if let Some(value) = find(next) {
        return Ok(value);
    }
    let value = match find(last) {
        Some(value) => value,
        None => prepare()?,
    };
    next.entry(bucket).or_default().push((key, value.clone()));
    Ok(value)
}

/// Refuses a command's scale that is not finite and positive.
pub(crate) fn check_scale(scale: f32) -> Result<(), GeometryError> {
    if !scale.is_finite() {
        return Err(GeometryError::NonFinite);
    }
    if scale <= 0.0 {
        return Err(GeometryError::NonPositiveScale);
    }
    Ok(())
}

/// The cache key of a stroke's coverage over the frame `mapping` describes.
fn stroke_key(
    vector: &VectorGeometry,
    origin: Point,
    scale: f32,
    clip: Option<Rect>,
    mapping: &FrameMapping,
) -> Key {
    Key::Stroke {
        vector: vector.clone(),
        origin,
        scale,
        factors: mapping.factors(),
        cut: mapping.cut(clip),
    }
}

/// A stroke's mask sampled from its reference coverage, one texel per frame
/// pixel of its span, and the span in window coordinates.
fn stroke_coverage(
    vector: &VectorGeometry,
    origin: Point,
    scale: f32,
    clip: Option<Rect>,
    mapping: &FrameMapping,
) -> Result<Coverage, SceneError> {
    let Some(stroke) = PreparedStroke::new(vector, origin, scale, clip, mapping)? else {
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
    let size = (width as u32, height as u32);
    let placement = Placement {
        rect,
        corner: None,
        size,
    };
    Ok(Some((MaskImage::new(size.0, size.1, pixels)?, placement)))
}

/// The cache key of a fill's coverage over the window region `clip`, and
/// the frame's position factors and window scale when the coverage lies on
/// the frame's pixels.
fn fill_key(
    vector: &VectorGeometry,
    origin: Point,
    scale: f32,
    clip: Rect,
    mapping: Option<&FrameMapping>,
    window: f64,
) -> Result<(FillKey, Option<[f64; 3]>), SceneError> {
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
    let raster_scale = Viewport::raster_scale(window, scale);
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
    let clip = path::coverage_bounds(vector.path(), raster_scale)
        .map_or(local, |bounds| local.intersection(bounds));
    Ok((
        FillKey {
            vector: vector.clone(),
            scale: raster_scale,
            clip,
            phase,
        },
        frame,
    ))
}

/// Rasterizes the fill `key` describes.
fn fill_coverage(key: &FillKey, rule: FillRule) -> Result<Coverage, SceneError> {
    let coverage = path::rasterize_fill(
        key.vector.path(),
        rule,
        key.scale,
        Some(key.clip),
        (key.phase[0], key.phase[1]),
    )?;
    Ok(coverage.map(|(mask, rect, corner)| {
        let size = (mask.width(), mask.height());
        let placement = Placement {
            rect,
            corner: Some(corner),
            size,
        };
        (mask, placement)
    }))
}

/// The window rectangle of a fill's coverage placed by `origin` and `scale`:
/// on the frame's pixels when `frame` says it was rasterized on them,
/// stretched as given otherwise.
fn place_fill(
    Placement { rect, corner, size }: Placement,
    origin: Point,
    scale: f32,
    frame: Option<[f64; 3]>,
) -> Result<Rect, GeometryError> {
    let on_frame = frame
        .zip(corner)
        .and_then(|(frame, corner)| fill_on_pixels(corner, origin, scale, size, frame));
    match on_frame {
        Some(rect) => Ok(rect),
        None => Rect::new(
            rect.x() * scale + origin.x(),
            rect.y() * scale + origin.y(),
            rect.width() * scale,
            rect.height() * scale,
        ),
    }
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
fn on_pixels(rect: Rect, mapping: &FrameMapping) -> bool {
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
    cache: Cache<Key, Coverage>,
    shadows: Cache<ShadowKey, Option<DerivedShadow>>,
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
    pub const MAX_FLATTENED_POINTS: usize = crate::path::MAX_EDGES;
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
        let extent = scene.viewport.frame_extent();
        let mut lowering = Lowering {
            scene,
            keep_strokes,
            window: Rect::new(0.0, 0.0, scene.viewport.width(), scene.viewport.height())?,
            mapping: FrameMapping::new(extent.width(), extent.height(), scene.viewport).ok(),
            last: self,
            next: Self::default(),
            result: DisplayList {
                gradients: scene.gradients.clone(),
                background: scene.background,
                viewport: scene.viewport,
                ..Default::default()
            },
        };
        for command in scene.commands() {
            if let Some(command) = lowering.command(*command)? {
                lowering.result.push(command);
            }
        }
        let Lowering { next, result, .. } = lowering;
        *self = next;
        Ok(result)
    }
}

/// One scene being lowered.
struct Lowering<'a> {
    scene: &'a DisplayList,
    /// Whether strokes stay vectors, for a renderer that covers them itself.
    keep_strokes: bool,
    /// The window's area.
    window: Rect,
    /// `None` for a frame without pixels, where no stroke or coverage shadow
    /// has anything to cover.
    mapping: Option<FrameMapping>,
    /// The last successful preparation's coverage.
    last: &'a VectorRasterizer,
    /// The coverage this preparation uses, for the next one.
    next: VectorRasterizer,
    /// The lowered scene, whose resource tables the commands refer to.
    result: DisplayList,
}

impl Lowering<'_> {
    /// What `command` becomes in the lowered scene, or `None` when it draws
    /// nothing.
    fn command(&mut self, command: DrawCommand) -> Result<Option<DrawCommand>, SceneError> {
        let scene = self.scene;
        let lowered = match command {
            DrawCommand::DrawVector {
                vector,
                origin,
                scale,
                paint,
                clip,
            } => return self.vector(vector, origin, scale, paint, clip),
            DrawCommand::DrawShadow {
                caster,
                shadow,
                color,
                clip,
            } => return self.shadow(caster, shadow, color, clip),
            DrawCommand::DrawMask {
                mask,
                rect,
                paint,
                turn,
                blend,
                clip,
            } => {
                self.check_paint(paint)?;
                let mask = scene.mask(mask).ok_or(SceneError::MissingMask(mask))?;
                DrawCommand::DrawMask {
                    mask: self.result.intern_mask(mask),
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
            } => {
                let image = scene.image(image).ok_or(SceneError::MissingImage(image))?;
                DrawCommand::DrawImage {
                    image: self.result.intern_image(image),
                    rect,
                    tint,
                    sampling,
                    turn,
                    clip,
                }
            }
            other => other,
        };
        Ok(Some(lowered))
    }

    /// Checks that a gradient paint is in the scene.
    fn check_paint(&self, paint: RecordedPaint) -> Result<(), SceneError> {
        if let Paint::Gradient(id) = paint {
            self.scene
                .gradient(id)
                .ok_or(SceneError::MissingGradient(id))?;
        }
        Ok(())
    }

    /// The part of the window `clip` leaves visible.
    fn visible(&self, clip: Option<Rect>) -> Rect {
        clip.map_or(self.window, |clip| clip.intersection(self.window))
    }

    fn vector(
        &mut self,
        id: VectorId,
        origin: Point,
        scale: f32,
        paint: RecordedPaint,
        clip: Option<Rect>,
    ) -> Result<Option<DrawCommand>, SceneError> {
        let vector = self.scene.vector(id).ok_or(SceneError::MissingVector(id))?;
        self.check_paint(paint)?;
        if self.keep_strokes && PreparedStroke::accepts(vector) {
            return Ok(Some(DrawCommand::DrawVector {
                vector: self.result.intern_vector(vector),
                origin,
                scale,
                paint,
                clip,
            }));
        }
        let visible = self.visible(clip);
        if visible.is_empty() || matches!(paint, Paint::Solid(c) if c.alpha() == 0.0) {
            return Ok(None);
        }
        check_scale(scale)?;
        let (mask, rect, clip) = match vector.style() {
            VectorStyle::Stroke(_) => {
                let Some(mapping) = self.mapping else {
                    return Ok(None);
                };
                let key = stroke_key(vector, origin, scale, clip, &mapping);
                let coverage = self.coverage(key, || {
                    stroke_coverage(vector, origin, scale, clip, &mapping)
                })?;
                let Some((mask, Placement { rect, .. })) = coverage else {
                    return Ok(None);
                };
                // The mask is the stroke's span, already cut to the clip on the
                // frame's pixels; clipping it again would apply a renderer's own
                // rounding of the clip's edges, which can differ by a row where
                // an edge lies on pixel centers. A mask whose placement left the
                // pixel edges, in a frame beyond 16 384 pixels, keeps the clip,
                // so that it never draws outside it.
                let clip = if on_pixels(rect, &mapping) {
                    None
                } else {
                    clip
                };
                (mask, rect, clip)
            }
            VectorStyle::Fill(rule) => {
                let window = self.scene.viewport.scale();
                let (key, frame) = fill_key(
                    vector,
                    origin,
                    scale,
                    visible,
                    self.mapping.as_ref(),
                    window,
                )?;
                let coverage =
                    self.coverage(Key::Fill(key.clone()), || fill_coverage(&key, rule))?;
                let Some((mask, placement)) = coverage else {
                    return Ok(None);
                };
                // The coverage is in the geometry's own units, placed here and
                // clipped by its command's clip; rasterized on the frame's
                // pixels, it is placed on them exactly.
                (mask, place_fill(placement, origin, scale, frame)?, clip)
            }
        };
        Ok(Some(DrawCommand::DrawMask {
            mask: self.result.intern_mask(&mask),
            rect,
            paint,
            turn: QuarterTurn::None,
            blend: MaskBlend::Linear,
            clip,
        }))
    }

    /// The coverage `key` describes, from `prepare` when no cache holds it.
    fn coverage(
        &mut self,
        key: Key,
        prepare: impl FnOnce() -> Result<Coverage, SceneError>,
    ) -> Result<Coverage, SceneError> {
        cached(
            &self.last.cache,
            &mut self.next.cache,
            key.bucket(),
            key,
            prepare,
        )
    }

    /// Lowers a shadow cast from coverage to a mask with the shadow's color, or
    /// to the moved vector when it is neither blurred nor spread. The renderer
    /// evaluates a box shadow itself, so it stays.
    fn shadow(
        &mut self,
        caster: ShadowCaster,
        shadow: Shadow,
        color: Color,
        clip: Option<Rect>,
    ) -> Result<Option<DrawCommand>, SceneError> {
        let scene = self.scene;
        let region = self.visible(clip);
        let mapping = self
            .mapping
            .filter(|_| color.alpha() != 0.0 && !region.is_empty());
        // References and scales are checked before anything is skipped.
        let (mask, rect, turn) = match caster {
            ShadowCaster::Shape { .. } | ShadowCaster::InnerShape { .. } => {
                return Ok(Some(DrawCommand::DrawShadow {
                    caster,
                    shadow,
                    color,
                    clip,
                }));
            }
            ShadowCaster::Mask { rect, mask, turn } => {
                let mask = scene.mask(mask).ok_or(SceneError::MissingMask(mask))?;
                let Some(mapping) = mapping else {
                    return Ok(None);
                };
                let Some((mask, rect)) =
                    self.mask_shadow(mask, rect, turn, shadow, region, &mapping)?
                else {
                    return Ok(None);
                };
                (mask, rect, turn)
            }
            ShadowCaster::Vector {
                vector: id,
                origin,
                scale,
            } => {
                let vector = scene.vector(id).ok_or(SceneError::MissingVector(id))?;
                check_scale(scale)?;
                let Some(mapping) = mapping else {
                    return Ok(None);
                };
                let offset = shadow.offset();
                let origin = Point::new(origin.x() + offset.x(), origin.y() + offset.y())?;
                let [_, _, frame_scale] = mapping.factors();
                if shadow.sigma(frame_scale) == 0.0
                    && f64::from(shadow.spread()) * frame_scale == 0.0
                {
                    return self.vector(id, origin, scale, Paint::Solid(color), clip);
                }
                let Some((mask, rect)) =
                    self.vector_shadow(vector, origin, scale, shadow, region, &mapping)?
                else {
                    return Ok(None);
                };
                (mask, rect, QuarterTurn::None)
            }
        };
        Ok(Some(DrawCommand::DrawMask {
            mask: self.result.intern_mask(&mask),
            rect,
            paint: Paint::Solid(color),
            turn,
            blend: if shadow.blur_radius().get() > 0.0 {
                MaskBlend::Squared
            } else {
                MaskBlend::Linear
            },
            clip,
        }))
    }

    /// The mask of the shadow `mask` casts where it is drawn over `rect`, and
    /// the shadow's rectangle; `None` when it misses the visible `region`.
    fn mask_shadow(
        &mut self,
        mask: &MaskImage,
        rect: Rect,
        turn: QuarterTurn,
        shadow: Shadow,
        region: Rect,
        mapping: &FrameMapping,
    ) -> Result<Option<(MaskImage, Rect)>, SceneError> {
        if rect.is_empty() {
            return Ok(None);
        }
        let size = (mask.width(), mask.height());
        let (rect, derivation) = shadow.mask_rect(rect, size, turn, mapping.factors())?;
        // Checked before anything is derived.
        if rect.intersection(region).is_empty() {
            return Ok(None);
        }
        let Some(derivation) = derivation else {
            return Ok(Some((mask.clone(), rect)));
        };
        let key = ShadowKey {
            source: ShadowSource::Mask(mask.clone()),
            derivation,
        };
        let derived = self.derive(key, || Ok(Some((mask.clone(), None))))?;
        Ok(derived.map(|derived| (derived.mask, rect)))
    }

    /// The mask of the blurred or spread shadow `vector` casts, and the
    /// shadow's rectangle; `None` when it misses the visible `region`. `origin`
    /// includes the shadow's offset.
    fn vector_shadow(
        &mut self,
        vector: &VectorGeometry,
        origin: Point,
        scale: f32,
        shadow: Shadow,
        region: Rect,
        mapping: &FrameMapping,
    ) -> Result<Option<(MaskImage, Rect)>, SceneError> {
        let [sx, sy, frame_scale] = mapping.factors();
        // A stroke is sampled on the frame's pixels; a fill on them at its
        // displayed size, and on larger pixels when a magnifying view holds it
        // below that size.
        let window = self.scene.viewport.scale();
        let step = match vector.style() {
            VectorStyle::Fill(_) => {
                let held = f64::from(scale) / Viewport::raster_scale(window, scale);
                [sx * held, sy * held]
            }
            VectorStyle::Stroke(_) => [1.0, 1.0],
        };
        let derivation = shapes::Derivation {
            sigma: shadow.sigma(frame_scale),
            spread: f64::from(shadow.spread()) * frame_scale,
            step,
        };
        // Refused before anything is covered, as for a mask caster.
        derivation.padding()?;
        // Geometry within the shadow's reach of the visible region casts into
        // it, inside the window or not. Two more coverage pixels, larger than
        // the frame's where a magnifying view holds a fill below its displayed
        // size, keep the raster's cut and the stretched mask's sampling outside
        // that reach.
        let reach = shadow.reach(frame_scale).ceil() + 1.0;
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
        // The derived mask, and the source coverage's size and window rectangle.
        let (derived, size, placed) = match vector.style() {
            VectorStyle::Fill(rule) => {
                let (key, frame) = fill_key(vector, origin, scale, around, Some(mapping), window)?;
                let source = Key::Fill(key.clone());
                let Some((derived, placement)) =
                    self.derive_vector(source, 0, derivation, || fill_coverage(&key, rule))?
                else {
                    return Ok(None);
                };
                let placed = place_fill(placement, origin, scale, frame)?;
                (derived, placement.size, placed)
            }
            VectorStyle::Stroke(_) => {
                // Over a frame padded by the reach, so the stroke's span is not
                // cut at the window's edges.
                let pad = reach as u32;
                let padded = mapping.padded(pad).ok_or(SceneError::CoverageTooLarge)?;
                let (px, py) = (f64::from(pad) / sx, f64::from(pad) / sy);
                let origin = Point::new(origin.x() + px as f32, origin.y() + py as f32)?;
                let around = Rect::new(
                    around.x() + px as f32,
                    around.y() + py as f32,
                    around.width(),
                    around.height(),
                )?;
                let source = stroke_key(vector, origin, scale, Some(around), &padded);
                let Some((derived, Placement { rect, size, .. })) =
                    self.derive_vector(source, pad, derivation, || {
                        stroke_coverage(vector, origin, scale, Some(around), &padded)
                    })?
                else {
                    return Ok(None);
                };
                // Moved back from the padded frame.
                let placed = Rect::new(
                    (f64::from(rect.x()) - px) as f32,
                    (f64::from(rect.y()) - py) as f32,
                    rect.width(),
                    rect.height(),
                )?;
                (derived, size, placed)
            }
        };
        let rect = shapes::padded_rect(placed, size, derived.pad, QuarterTurn::None)?;
        Ok((!rect.intersection(region).is_empty()).then_some((derived.mask, rect)))
    }

    /// As [`Self::derive`], from a vector's coverage, with its placement.
    fn derive_vector(
        &mut self,
        key: Key,
        pad: u32,
        derivation: shapes::Derivation,
        coverage: impl FnOnce() -> Result<Coverage, SceneError>,
    ) -> Result<Option<(DerivedShadow, Placement)>, SceneError> {
        let key = ShadowKey {
            source: ShadowSource::Vector { key, pad },
            derivation,
        };
        let derived = self.derive(key, || {
            Ok(coverage()?.map(|(mask, placement)| (mask, Some(placement))))
        })?;
        Ok(derived.and_then(|derived| {
            let placement = derived.placement?;
            Some((derived, placement))
        }))
    }

    /// The shadow `key` describes, derived from the mask `source` returns when
    /// no cache holds it.
    fn derive(
        &mut self,
        key: ShadowKey,
        source: impl FnOnce() -> Result<ShadowSourceMask, SceneError>,
    ) -> Result<Option<DerivedShadow>, SceneError> {
        let derivation = key.derivation;
        cached(
            &self.last.shadows,
            &mut self.next.shadows,
            key.bucket(),
            key,
            || {
                let Some((mask, placement)) = source()? else {
                    return Ok(None);
                };
                let derived = shapes::derive(&mask, derivation)?;
                Ok(derived.map(|(mask, pad)| DerivedShadow {
                    mask,
                    pad,
                    placement,
                }))
            },
        )
    }
}

#[cfg(test)]
mod tests;
