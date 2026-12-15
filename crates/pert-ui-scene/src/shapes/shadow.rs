//! Preparation and reference coverage for analytic box shadows.
//!
//! A [`Shadow`] is prepared once per frame into a [`PreparedShadow`]: mapped
//! to physical pixels, clipped to an integer span of frame pixels and expressed
//! relative to that span's origin in `f64`, then narrowed to `f32`
//! [`ShadowParameters`]. [`PreparedShadow::coverage`] evaluates those
//! parameters per pixel center and is the reference that both CPU and GPU
//! renderers reproduce.
use super::prepare::{
    Boundary, CornerKind, CornerPosition, FrameMapping, PreparedCorner, Shape, ShapePrepareError,
    Span, narrow, ramp,
};
use crate::{GeometryError, Length, Point, Rect, Viewport};
use std::f32::consts::FRAC_1_SQRT_2;

pub(crate) mod coverage;

/// Minimum Gaussian standard deviation mixed in quadrature for positive blur
/// radii, in physical pixels, preventing aliasing at tiny positive blurs while
/// altering ordinary blurs (`sigma >= 4` physical pixels, e.g.
/// `blur_radius >= 8` at scale 1) by less than 0.4%.
const SIGMA_AA: f64 = 0.35;

/// `1 / sqrt(2 * pi)` in `f32`, shared with `shadows.wgsl`.
const INV_SQRT_2PI: f32 = 0.398_942_3;

/// 8-point Gauss-Legendre abscissae on `[-1, 1]`, shared with `shadows.wgsl`.
const GL8_X: [f32; 8] = [
    -0.960_289_86,
    -0.796_666_5,
    -0.525_532_4,
    -0.183_434_64,
    0.183_434_64,
    0.525_532_4,
    0.796_666_5,
    0.960_289_86,
];

/// 8-point Gauss-Legendre weights on `[-1, 1]`, shared with `shadows.wgsl`.
const GL8_W: [f32; 8] = [
    0.101_228_54,
    0.222_381_03,
    0.313_706_64,
    0.362_683_78,
    0.362_683_78,
    0.313_706_64,
    0.222_381_03,
    0.101_228_54,
];

/// Geometry of a shadow in logical pixels: blur radius, offset and signed
/// spread, cast from a box or from coverage.
///
/// One value describes every shadow: `Painter::shadow_shape` and
/// `Container::shadow` cast it from a shape, `Painter::inner_shadow_shape`
/// shades the inside of a shape,
/// `Painter::shadow_mask` from a coverage mask, `Painter::shadow_path`
/// from a filled or stroked path and
/// `TextLayout::paint_shadow` and
/// `Label::shadow` from text. Its parameters give the
/// common effects:
///
/// - a **drop shadow**: an offset and a blur;
/// - a **glow**: a blur and a positive spread, with no offset;
/// - an **outline**: a positive spread alone, a crisp band around the caster;
/// - an **inset silhouette**: a negative spread, which shrinks the caster.
///
/// The blur radius is twice the Gaussian's standard deviation, the same for
/// every caster, so equal radii look equally soft. A shape's spread keeps its
/// corners' kind, so a square corner stays square; a coverage caster's spread
/// grows its edges by the same distance in every direction, so it rounds
/// them. An unblurred shadow cast from a mask moves by whole frame pixels,
/// keeping it as crisp as its mask; one cast from a path is covered again at
/// its offset, so it is as crisp as the path wherever it lands. Separate from
/// color, matching
/// `Painter::stroke_shape`, so one geometry pairs with a literal
/// [`Color`](crate::Color) or a theme `ColorRole`.
///
/// ```
/// # use pert_ui_scene as pert_ui;
/// use pert_ui::{Shadow, Length, Point};
/// let drop = Shadow::new(Length::new(4.0)?).with_offset(Point::new(1.0, 2.0)?);
/// let glow = Shadow::new(Length::new(8.0)?).with_spread(1.0)?;
/// let outline = Shadow::new(Length::new(0.0)?).with_spread(1.5)?;
/// let inset = Shadow::new(Length::new(12.0)?)
///     .with_offset(Point::new(0.0, 4.0)?)
///     .with_spread(-1.0)?;
/// assert_eq!(inset.blur_radius().get(), 12.0);
/// assert_eq!(inset.offset(), Point::new(0.0, 4.0)?);
/// assert_eq!(inset.spread(), -1.0);
/// # let _ = (drop, glow, outline);
/// # Ok::<(), pert_ui::GeometryError>(())
/// ```
///
/// `Painter::shadow_shape`: crate::Painter::shadow_shape
/// `Painter::shadow_mask`: crate::Painter::shadow_mask
/// `Painter::shadow_path`: crate::Painter::shadow_path
/// `Painter::stroke_shape`: crate::Painter::stroke_shape
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    blur_radius: Length,
    offset: Point,
    spread: f32,
}

impl Shadow {
    /// Elevation shadow used by built-in transient popups: menus, dropdown
    /// lists, popovers, non-modal quick picks and toolbar overflow panels.
    pub const POPUP: Self = Self::new(Length::trusted(12.0)).with_offset(Point::trusted(0.0, 4.0));

    /// Larger elevation shadow used by modal dialogs, decorated floating
    /// windows and floating tool-window frames.
    pub const DIALOG: Self = Self::new(Length::trusted(24.0)).with_offset(Point::trusted(0.0, 8.0));

    /// A shadow of `blur_radius` logical pixels, zero offset and zero spread.
    /// A zero blur radius produces a crisp unblurred silhouette of its caster,
    /// aligned with `Painter::draw_shape` for a
    /// shape.
    #[must_use]
    pub const fn new(blur_radius: Length) -> Self {
        Self {
            blur_radius,
            offset: Point::ZERO,
            spread: 0.0,
        }
    }

    /// Replaces the shadow offset in logical pixels (`+x` right, `+y` down).
    #[must_use]
    pub const fn with_offset(mut self, offset: Point) -> Self {
        self.offset = offset;
        self
    }

    /// Replaces the signed spread in logical pixels. Positive values grow the
    /// caster outward before it is blurred and negative values shrink it.
    /// For an inner shadow positive spread shrinks the hole and thickens
    /// the rim. Negative spread expands the hole.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] for `NaN` or infinite input.
    pub fn with_spread(mut self, spread: f32) -> Result<Self, GeometryError> {
        if !spread.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        self.spread = spread;
        Ok(self)
    }

    /// Blur radius in logical pixels.
    #[must_use]
    pub const fn blur_radius(self) -> Length {
        self.blur_radius
    }

    /// Shadow offset in logical pixels.
    #[must_use]
    pub const fn offset(self) -> Point {
        self.offset
    }

    /// Signed spread in logical pixels.
    #[must_use]
    pub const fn spread(self) -> f32 {
        self.spread
    }

    /// Gaussian standard deviation in frame pixels at `scale` physical pixels
    /// per logical pixel: `hypot(blur_radius · scale · 0.5, 0.35)` for a
    /// positive blur, `0` for a zero blur. Every caster blurs with it, so
    /// equal blur radii look equally soft.
    pub(crate) fn sigma(self, scale: f64) -> f64 {
        let blur = f64::from(self.blur_radius.get());
        if blur == 0.0 {
            0.0
        } else {
            (blur * scale * 0.5).hypot(SIGMA_AA)
        }
    }

    /// How far from a region, in frame pixels at `scale`, coverage still
    /// shapes the shadow inside it: the size of the spread (a shrinking
    /// spread moves edges in from that far), four standard deviations of blur
    /// and one pixel of antialiasing.
    pub(crate) fn reach(self, scale: f64) -> f64 {
        f64::from(self.spread.abs()) * scale + 4.0 * self.sigma(scale) + 1.0
    }

    /// Where the shadow of a `size` mask drawn over `rect` turned by `turn`
    /// is drawn, with the frame's `factors` (`[sx, sy, scale]`), and the
    /// derivation that makes its mask: `None` when it is the caster's own
    /// mask moved by the offset, which an unblurred shadow moves by whole
    /// frame pixels. The rectangle is exact: the derived mask holds every
    /// pixel of coverage, so nothing is drawn outside it.
    ///
    /// # Errors
    /// `CoverageTooLarge` when the padding overflows, and geometry errors for
    /// non-finite results.
    /// Logical destination rectangle of a shadow cast by a `size` coverage mask
    /// drawn over `rect` turned by `turn` under frame mapping `factors`.
    ///
    /// # Errors
    /// Returns [`crate::SceneError`] if the shifted or padded bounds are invalid.
    pub fn mask_bounds(
        self,
        rect: Rect,
        size: (u32, u32),
        turn: crate::QuarterTurn,
        factors: [f64; 3],
    ) -> Result<Rect, crate::SceneError> {
        self.mask_rect(rect, size, turn, factors).map(|(r, _)| r)
    }

    pub(crate) fn mask_rect(
        self,
        rect: Rect,
        size: (u32, u32),
        turn: crate::QuarterTurn,
        [sx, sy, scale]: [f64; 3],
    ) -> Result<(Rect, Option<coverage::Derivation>), crate::SceneError> {
        let sigma = self.sigma(scale);
        let spread = f64::from(self.spread) * scale;
        let (dx, dy) = if sigma == 0.0 {
            (
                ((f64::from(self.offset.x()) * sx).round() / sx) as f32,
                ((f64::from(self.offset.y()) * sy).round() / sy) as f32,
            )
        } else {
            (self.offset.x(), self.offset.y())
        };
        let moved = Rect::new(rect.x() + dx, rect.y() + dy, rect.width(), rect.height())?;
        if sigma == 0.0 && spread == 0.0 {
            return Ok((moved, None));
        }
        let derivation = coverage::Derivation {
            sigma,
            spread,
            step: texel_steps(moved, size, turn, [sx, sy]),
        };
        let pad = derivation.padding()?;
        Ok((padded_rect(moved, size, pad, turn)?, Some(derivation)))
    }

    /// Scales offset, blur radius and spread by a view transform's `factor`.
    /// The shadow with its offset, blur radius and spread multiplied by `factor`.
    ///
    /// # Errors
    /// Returns [`GeometryError`] if a scaled parameter is non-finite or invalid.
    pub fn scaled(self, factor: f32) -> Result<Self, GeometryError> {
        let blur_radius = Length::new(self.blur_radius.get() * factor)?;
        let offset = Point::new(self.offset.x() * factor, self.offset.y() * factor)?;
        let spread = self.spread * factor;
        if !spread.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        Ok(Self {
            blur_radius,
            offset,
            spread,
        })
    }

    /// Conservative logical bounding box of a shadow cast by `rect` in
    /// `viewport`: `Some(Some([x0, y0, x1, y1]))` when finite and non-empty,
    /// `Some(None)` when the spread collapses the shadow to an empty box, and
    /// `None` when non-finite or the viewport has zero extent.
    /// Conservative logical bounds `[x0, y0, x1, y1]` of a shape shadow in
    /// `viewport`, `Some(None)` when spread collapses the shape to nothing, or
    /// `None` when non-finite.
    #[must_use]
    pub fn conservative_bounds(self, rect: Rect, viewport: Viewport) -> Option<Option<[f64; 4]>> {
        let [rx, ry, rw, rh] = rect.values().map(f64::from);
        let dx = f64::from(self.offset.x());
        let dy = f64::from(self.offset.y());
        let spread = f64::from(self.spread);
        let lx0 = rx + dx - spread;
        let ly0 = ry + dy - spread;
        let lx1 = rx + rw + dx + spread;
        let ly1 = ry + rh + dy + spread;
        if !(lx0.is_finite() && ly0.is_finite() && lx1.is_finite() && ly1.is_finite()) {
            return None;
        }
        if !(lx1 > lx0 && ly1 > ly0) {
            return Some(None);
        }
        let extent = viewport.frame_extent();
        if extent.width() == 0 || extent.height() == 0 {
            return None;
        }
        let sigma = self.sigma(viewport.scale());
        if !sigma.is_finite() {
            return None;
        }
        let margin_px = if sigma == 0.0 {
            1.0
        } else {
            (4.0 * sigma).ceil() + 1.0
        };
        let stretch_x = f64::from(viewport.width()) / f64::from(extent.width());
        let stretch_y = f64::from(viewport.height()) / f64::from(extent.height());
        let mx = margin_px * stretch_x;
        let my = margin_px * stretch_y;
        let bounds = [lx0 - mx, ly0 - my, lx1 + mx, ly1 + my];
        bounds.iter().all(|v| v.is_finite()).then_some(Some(bounds))
    }

    /// Conservative logical bounds `[x0, y0, x1, y1]` of a shadow cast from
    /// a vector's coverage within `bounds` in `viewport`, whose coverage
    /// pixels are `texel` frame pixels wide: moved by the offset and grown by
    /// the positive part of the spread, four standard deviations of blur and
    /// the derived mask's padding of whole coverage pixels, all in frame
    /// pixels as the lowering derives them. `None` when not finite or the
    /// viewport's frame has no pixels.
    #[must_use]
    pub fn coverage_bounds(
        self,
        bounds: [f64; 4],
        viewport: Viewport,
        texel: f64,
    ) -> Option<[f64; 4]> {
        let extent = viewport.frame_extent();
        if extent.width() == 0 || extent.height() == 0 {
            return None;
        }
        let scale = viewport.scale();
        // The derived mask is padded by whole source pixels `texel` frame
        // pixels wide, one more than the blur and the spread's ramp need, and
        // the source coverage has a pixel of antialiasing.
        let margin_px =
            f64::from(self.spread.max(0.0)) * scale + 4.0 * self.sigma(scale) + 4.0 * texel + 1.0;
        let mx = margin_px * f64::from(viewport.width()) / f64::from(extent.width());
        let my = margin_px * f64::from(viewport.height()) / f64::from(extent.height());
        let (dx, dy) = (f64::from(self.offset.x()), f64::from(self.offset.y()));
        let out = [
            bounds[0] + dx - mx,
            bounds[1] + dy - my,
            bounds[2] + dx + mx,
            bounds[3] + dy + my,
        ];
        out.iter().all(|v| v.is_finite()).then_some(out)
    }

    /// Whether a shadow cast from coverage within `bounds` cannot touch a
    /// pixel of `clip`; see [`Self::coverage_bounds`]. Unknown bounds never
    /// miss.
    #[must_use]
    pub fn coverage_misses(
        self,
        bounds: [f64; 4],
        clip: Rect,
        viewport: Viewport,
        texel: f64,
    ) -> bool {
        let Some([x0, y0, x1, y1]) = self.coverage_bounds(bounds, viewport, texel) else {
            return false;
        };
        let [cx, cy, cw, ch] = clip.values().map(f64::from);
        x1 <= cx || x0 >= cx + cw || y1 <= cy || y0 >= cy + ch
    }

    /// Whether a shadow cast by `rect` cannot touch a pixel of `clip` in a
    /// frame of `viewport`'s own extent. Uses the effective standard deviation
    /// plus a conservative one-pixel margin so tiny positive blurs are never
    /// culled while covering visible pixels.
    #[must_use]
    pub fn misses(self, rect: Rect, clip: Rect, viewport: Viewport) -> bool {
        let Some(bounds) = self.conservative_bounds(rect, viewport) else {
            return false;
        };
        let Some([x0, y0, x1, y1]) = bounds else {
            return true;
        };
        let [cx, cy, cw, ch] = clip.values().map(f64::from);
        x1 <= cx || x0 >= cx + cw || y1 <= cy || y0 >= cy + ch
    }
}

/// The size in frame pixels of one source pixel of a `size` mask drawn over
/// `rect` turned by `turn`, along the source's x and y.
pub(crate) fn texel_steps(
    rect: Rect,
    size: (u32, u32),
    turn: crate::QuarterTurn,
    [sx, sy]: [f64; 2],
) -> [f64; 2] {
    let (across, down) = (f64::from(rect.width()) * sx, f64::from(rect.height()) * sy);
    let (along_x, along_y) = if turn.swaps_axes() {
        (down, across)
    } else {
        (across, down)
    };
    [along_x / f64::from(size.0), along_y / f64::from(size.1)]
}

/// `rect`, where a `size` mask turned by `turn` is drawn, grown to hold the
/// mask padded by `pad` source pixels on each side.
pub(crate) fn padded_rect(
    rect: Rect,
    size: (u32, u32),
    pad: [u32; 2],
    turn: crate::QuarterTurn,
) -> Result<Rect, GeometryError> {
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    let (px, py) = (f64::from(pad[0]), f64::from(pad[1]));
    // Source x runs along the destination's height under a quarter turn.
    let ((across, pad_across), (down, pad_down)) = if turn.swaps_axes() {
        ((h, py), (w, px))
    } else {
        ((w, px), (h, py))
    };
    let [x, y, width, height] = rect.values().map(f64::from);
    let grow_x = width * pad_across / across;
    let grow_y = height * pad_down / down;
    Rect::new(
        (x - grow_x) as f32,
        (y - grow_y) as f32,
        (width + 2.0 * grow_x) as f32,
        (height + 2.0 * grow_y) as f32,
    )
}

/// What casts a [`DrawCommand::DrawShadow`](crate::DrawCommand::DrawShadow),
/// placed as the drawing command of the same kind places it.
///
/// A box is evaluated analytically by the renderers. A mask and a vector
/// cast from their coverage, which
/// [`VectorRasterizer::prepare`](crate::VectorRasterizer::prepare) grows by
/// the shadow's spread and blurs with its blur radius into a coverage mask.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ShadowCaster {
    /// An axis-aligned rectangle with its corner silhouette, as
    /// `Painter::shadow_shape` records it.
    #[non_exhaustive]
    Shape {
        /// Casting rectangle, before offset and spread.
        rect: Rect,
        /// Corner silhouette of the casting rectangle.
        shape: Shape,
    },
    /// Shadow inside a stationary shape, prepared by [`PreparedShadow::inner`].
    #[non_exhaustive]
    InnerShape {
        /// Unshifted clipping rectangle in logical pixels.
        rect: Rect,
        /// Corner silhouette of the receiving shape.
        shape: Shape,
    },
    /// A coverage mask drawn over `rect` turned by `turn`, as
    /// [`DrawCommand::DrawMask`](crate::DrawCommand::DrawMask) places it.
    #[non_exhaustive]
    Mask {
        /// Destination of the whole mask, before offset and spread.
        rect: Rect,
        /// Resource in this display list's mask table.
        mask: crate::MaskId,
        /// Quarter turn of the mask inside `rect`.
        turn: crate::QuarterTurn,
    },
    /// Vector geometry placed by `origin` and `scale`, as
    /// [`DrawCommand::DrawVector`](crate::DrawCommand::DrawVector) places it.
    #[non_exhaustive]
    Vector {
        /// Resource in this display list's vector table.
        vector: crate::VectorId,
        /// Translation from geometry-local coordinates into the window,
        /// before the shadow's offset.
        origin: Point,
        /// Uniform magnification of the geometry about `origin`.
        scale: f32,
    },
}

/// Prepared physical-pixel parameters of a [`PreparedShadow`], relative to its
/// span's origin. Output of [`PreparedShadow::new`] for a renderer to read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowParameters {
    boundary: Boundary,
    sigma: f32,
}

impl ShadowParameters {
    /// Prepared shadow-box edges and corners in physical pixels relative to
    /// the span's origin.
    #[must_use]
    pub const fn boundary(self) -> Boundary {
        self.boundary
    }

    /// Effective Gaussian standard deviation in physical pixels; `0.0` for an
    /// unblurred shadow (`blur_radius == 0`).
    #[must_use]
    pub const fn sigma(self) -> f32 {
        self.sigma
    }
}

impl ShadowCaster {
    /// Creates a shape shadow caster.
    #[must_use]
    pub const fn shape(rect: Rect, shape: crate::Shape) -> Self {
        Self::Shape { rect, shape }
    }
    /// Creates an inner shadow for a stationary shape.
    #[must_use]
    pub const fn inner_shape(rect: Rect, shape: Shape) -> Self {
        Self::InnerShape { rect, shape }
    }
    /// Creates a coverage-mask shadow caster.
    #[must_use]
    pub const fn mask(rect: Rect, mask: crate::MaskId, turn: crate::QuarterTurn) -> Self {
        Self::Mask { rect, mask, turn }
    }
    /// Creates a vector-path shadow caster.
    #[must_use]
    pub const fn vector(vector: crate::VectorId, origin: Point, scale: f32) -> Self {
        Self::Vector {
            vector,
            origin,
            scale,
        }
    }
}

/// A [`DrawCommand::DrawShadow`](crate::DrawCommand::DrawShadow) prepared for
/// one frame: its integer pixel span, prepared parameters and per-pixel
/// reference coverage.
///
/// For `sigma == 0.0`, edges snap to whole physical pixels and coverage uses
/// the exact same one-pixel distance ramp as [`PreparedShape`](crate::PreparedShape).
/// For `sigma > 0.0`, edges stay unsnapped, `sigma = hypot(blur_radius * scale
/// * 0.5, 0.35)`, and coverage integrates the 2D Gaussian over the shadow's
/// exact per-corner [`Shape`] using closed-form `erf` on flat regions and
/// 8-point Gauss-Legendre quadrature on corner bands within `4σ` of a curved or
/// cut corner. Pixels inside [`Self::solid_box`] have coverage `1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreparedShadow {
    span: [u32; 4],
    parameters: ShadowParameters,
    solid_box: Option<[u32; 4]>,
    receiver: Option<Boundary>,
}

impl PreparedShadow {
    /// Prepares a shadow cast by `rect` and `shape` with `shadow` and optional
    /// window-coordinate `clip` for the frame described by `mapping`.
    ///
    /// Returns `Ok(None)` when the spread-adjusted shadow box collapses or the
    /// clipped pixel span is empty.
    ///
    /// # Errors
    /// Returns [`ShapePrepareError::OutOfRange`] when the span, prepared
    /// parameters or evaluation distances exceed the 65 536-pixel `f32`
    /// evaluation domain.
    pub fn new(
        rect: Rect,
        shape: Shape,
        shadow: Shadow,
        clip: Option<Rect>,
        mapping: &FrameMapping,
    ) -> Result<Option<Self>, ShapePrepareError> {
        Self::prepare(rect, shape, shadow, clip, mapping, None)
    }

    /// Prepares an inner shadow in the snapped, unshifted shape. Positive
    /// spread shrinks the hole. Its offset moves the hole, exposing the
    /// opposite edge. An absent hole shades the entire receiver.
    ///
    /// Returns `None` if the receiving shape has no visible span or the
    /// sharp hole coincides with it.
    ///
    /// # Errors
    /// As for [`Self::new`], both boundaries must fit the evaluation domain.
    pub fn inner(
        rect: Rect,
        shape: Shape,
        shadow: Shadow,
        clip: Option<Rect>,
        mapping: &FrameMapping,
    ) -> Result<Option<Self>, ShapePrepareError> {
        let Some(base) = Self::new(rect, shape, Shadow::new(Length::ZERO), clip, mapping)? else {
            return Ok(None);
        };
        let hole = Shadow {
            spread: -shadow.spread,
            ..shadow
        };
        let Some(mut prepared) = Self::prepare(rect, shape, hole, clip, mapping, Some(base.span))?
        else {
            return Ok(Some(base));
        };
        if prepared.parameters == base.parameters {
            return Ok(None);
        }
        prepared.receiver = Some(base.parameters.boundary);
        // The hole's uniform interior is transparent, never a solid color run.
        prepared.solid_box = None;
        Ok(Some(prepared))
    }

    /// When present, [`Self::parameters`] describe a hole relative to the
    /// same span as this sharp receiving boundary. With zero blur subtract
    /// hole coverage from receiver coverage, floored at zero. With blur
    /// multiply receiver coverage by one minus the hole's coverage. A
    /// blurred hole uses vertical quadrature weights normalized to the
    /// Gaussian integral over each corner band. A collapsed or invisible
    /// hole is lowered to an ordinary sharp fill.
    #[must_use]
    pub const fn receiver(&self) -> Option<Boundary> {
        self.receiver
    }

    fn prepare(
        rect: Rect,
        shape: Shape,
        shadow: Shadow,
        clip: Option<Rect>,
        mapping: &FrameMapping,
        receiver_span: Option<[u32; 4]>,
    ) -> Result<Option<Self>, ShapePrepareError> {
        let [rx, ry, rw, rh] = rect.values().map(f64::from);
        let dx = f64::from(shadow.offset.x());
        let dy = f64::from(shadow.offset.y());
        let spread = f64::from(shadow.spread);
        let lx0 = rx + dx - spread;
        let ly0 = ry + dy - spread;
        let lx1 = rx + rw + dx + spread;
        let ly1 = ry + rh + dy + spread;
        if !(lx0.is_finite() && ly0.is_finite() && lx1.is_finite() && ly1.is_finite()) {
            return Err(ShapePrepareError::OutOfRange);
        }
        if !(lx1 > lx0 && ly1 > ly0) {
            return Ok(None);
        }

        let blur = f64::from(shadow.blur_radius.get());
        let (edges, sigma, margin) = if blur == 0.0 {
            let edges = [
                mapping.snap_x(lx0),
                mapping.snap_y(ly0),
                mapping.snap_x(lx1),
                mapping.snap_y(ly1),
            ];
            (edges, 0.0f64, 1.0f64)
        } else {
            let edges = [
                lx0 * mapping.sx,
                ly0 * mapping.sy,
                lx1 * mapping.sx,
                ly1 * mapping.sy,
            ];
            let sigma = shadow.sigma(mapping.scale);
            if !sigma.is_finite() {
                return Err(ShapePrepareError::OutOfRange);
            }
            (edges, sigma, (4.0 * sigma).ceil())
        };
        if edges.iter().any(|v| !v.is_finite()) {
            return Err(ShapePrepareError::OutOfRange);
        }
        let (width, height) = (edges[2] - edges[0], edges[3] - edges[1]);
        if !(width.is_finite() && height.is_finite()) {
            return Err(ShapePrepareError::OutOfRange);
        }
        if !(width > 0.0 && height > 0.0) {
            return Ok(None);
        }

        // Corner adjustment under spread: square corners stay square; round
        // corners grow/shrink by `spread_px`; 45° cut corners grow/shrink by
        // `(2 - sqrt(2)) * spread_px`, matching `PreparedShape::rect`.
        let spread_px = spread * mapping.scale;
        if !spread_px.is_finite() {
            return Err(ShapePrepareError::OutOfRange);
        }
        let corners = shape.corners();
        let mut sizes = corners.map(|corner| {
            let raw = f64::from(corner.size().get());
            if raw == 0.0 {
                return 0.0;
            }
            match corner.kind() {
                CornerKind::Square => 0.0,
                CornerKind::Round => (raw * mapping.scale + spread_px).max(0.0),
                CornerKind::Cut => {
                    (raw * mapping.scale + (2.0 - std::f64::consts::SQRT_2) * spread_px).max(0.0)
                }
            }
        });
        if sizes.iter().any(|v| !v.is_finite()) {
            return Err(ShapePrepareError::OutOfRange);
        }
        // CSS proportional overlap scaling across all four sides.
        let sides = [(0, 1, width), (1, 2, height), (2, 3, width), (3, 0, height)];
        let factor = sides
            .iter()
            .filter_map(|&(a, b, length)| {
                let sum = sizes[a] + sizes[b];
                (sum > 0.0).then(|| length / sum)
            })
            .fold(1.0f64, f64::min);
        if factor < 1.0 {
            sizes = sizes.map(|size| size * factor);
        }
        let kinds: [CornerKind; 4] = std::array::from_fn(|i| {
            if sizes[i] <= 0.0 {
                CornerKind::Square
            } else {
                corners[i].kind()
            }
        });

        let bounds = [
            (edges[0] - margin).floor(),
            (edges[1] - margin).floor(),
            (edges[2] + margin).ceil(),
            (edges[3] + margin).ceil(),
        ];
        // Only the already clipped receiver needs evaluation. A large
        // hole can exceed the span limit even on a tiny receiver.
        let span = if let Some(pixels) = receiver_span {
            let [x0, y0, x1, y1] = pixels.map(f64::from);
            let [a, b, c, d] = bounds;
            if a >= x1 || b >= y1 || c <= x0 || d <= y0 {
                return Ok(None);
            }
            Span { x0, y0, x1, y1 }
        } else {
            let Some(span) = Span::new(bounds, clip, mapping)? else {
                return Ok(None);
            };
            span
        };

        let max_corner = sizes.iter().fold(0.0f64, |a, b| a.max(*b));
        let clamp_margin = max_corner + margin + 2.0;
        let relative = [
            (edges[0] - span.x0).max(-clamp_margin),
            (edges[1] - span.y0).max(-clamp_margin),
            (edges[2] - span.x0).min(span.x1 - span.x0 + clamp_margin),
            (edges[3] - span.y0).min(span.y1 - span.y0 + clamp_margin),
        ];
        let edges_f32 = narrow(relative)?;
        let sizes_f32 = narrow(sizes)?;
        let [sigma_f32] = narrow([sigma])?;
        narrow(span.reach(relative[0], relative[1]))?;
        narrow(span.reach(relative[2], relative[3]))?;
        for (index, &size) in sizes_f32.iter().enumerate() {
            let s = f64::from(size);
            let (cx, cy) = match index {
                0 => (relative[0] + s, relative[1] + s),
                1 => (relative[2] - s, relative[1] + s),
                2 => (relative[2] - s, relative[3] - s),
                _ => (relative[0] + s, relative[3] - s),
            };
            narrow(span.reach(cx, cy))?;
        }

        let boundary = Boundary::new(
            edges_f32,
            std::array::from_fn(|i| PreparedCorner::new(kinds[i], sizes_f32[i])),
        );
        let span_px = span.pixels();
        let solid_box = compute_solid_box(span_px, boundary, sigma_f32);
        Ok(Some(Self {
            span: span_px,
            parameters: ShadowParameters {
                boundary,
                sigma: sigma_f32,
            },
            solid_box,
            receiver: None,
        }))
    }

    /// Half-open physical pixel span `[x0, y0, x1, y1]` inside the frame.
    #[must_use]
    pub const fn span(&self) -> [u32; 4] {
        self.span
    }

    /// Prepared physical-pixel parameters relative to the span's origin.
    #[must_use]
    pub const fn parameters(&self) -> ShadowParameters {
        self.parameters
    }

    /// Conservative whole-pixel interior box `[x0, y0, x1, y1]` inside
    /// [`Self::span`] where [`Self::coverage`] is guaranteed to be `1.0`.
    ///
    /// A renderer may paint this box as one uniform rectangle and evaluate
    /// only the perimeter strips of [`Self::span`].
    #[must_use]
    pub const fn solid_box(&self) -> Option<[u32; 4]> {
        self.solid_box
    }

    /// Reference coverage in `0..=1` at frame pixel `(x, y)`.
    ///
    /// Returns `0.0` outside [`Self::span`] and `1.0` inside
    /// [`Self::solid_box`].
    #[must_use]
    pub fn coverage(&self, x: u32, y: u32) -> f32 {
        let [x0, y0, x1, y1] = self.span;
        if x < x0 || x >= x1 || y < y0 || y >= y1 {
            return 0.0;
        }
        if let Some([sx0, sy0, sx1, sy1]) = self.solid_box
            && x >= sx0
            && x < sx1
            && y >= sy0
            && y < sy1
        {
            return 1.0;
        }
        let px = (x - x0) as f32 + 0.5;
        let py = (y - y0) as f32 + 0.5;
        self.composite(px, py, self.box_coverage(px, py))
    }

    fn composite(&self, px: f32, py: f32, coverage: f32) -> f32 {
        let Some(receiver) = self.receiver else {
            return coverage;
        };
        // A fully covered hole leaves no color even at a partially covered
        // receiver edge. Skip the second distance calculation in its interior.
        if coverage == 1.0 {
            return 0.0;
        }
        let outer = ramp(receiver.distance([px, py]).0);
        if self.parameters.sigma == 0. {
            (outer - coverage).max(0.)
        } else {
            outer * (1. - coverage)
        }
    }

    fn box_coverage(&self, px: f32, py: f32) -> f32 {
        let sigma = self.parameters.sigma;
        if sigma == 0.0 {
            let (distance, _) = self.parameters.boundary.distance([px, py]);
            return ramp(distance);
        }
        let inv_sigma = 1.0 / sigma;
        let inv_s2 = inv_sigma * FRAC_1_SQRT_2;
        let gx = gauss_interval(
            px,
            self.parameters.boundary.edges()[0],
            self.parameters.boundary.edges()[2],
            inv_s2,
        );
        self.eval_blurred(px, py, gx, inv_sigma, inv_s2)
    }

    /// Evaluates every pixel of [`Self::span`] outside [`Self::solid_box`],
    /// calling `visit(y, x_start, coverages)` for each contiguous horizontal
    /// slice in scanline order.
    ///
    /// Intended for CPU scanline rasterizers: precomputes a 1D separable
    /// horizontal Gaussian profile across the span width and caches full-band
    /// corner-quadrature profiles once per call so every row reduces to cheap
    /// multiplications and dot products, producing values bit-identical to
    /// [`Self::coverage`]. Allocates span-width scratch buffers per call.
    pub fn for_each_row(&self, mut visit: impl FnMut(u32, u32, &[f32])) {
        let [sx0, sy0, sx1, sy1] = self.span;
        let width = (sx1 - sx0) as usize;
        if width == 0 {
            return;
        }
        let sigma = self.parameters.sigma;
        let mut row = vec![0.0f32; width];
        let gx = if sigma > 0.0 {
            let inv_s2 = (1.0 / sigma) * FRAC_1_SQRT_2;
            let [bx0, _, bx1, _] = self.parameters.boundary.edges();
            (0..width)
                .map(|i| gauss_interval(i as f32 + 0.5, bx0, bx1, inv_s2))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let inv_sigma = if sigma > 0.0 { 1.0 / sigma } else { 0.0 };
        let inv_s2 = inv_sigma * FRAC_1_SQRT_2;
        let mut caches = BandCaches::default();

        for y in sy0..sy1 {
            let py = (y - sy0) as f32 + 0.5;
            let (left_end, right_start) = match self.solid_box {
                Some([bx0, by0, bx1, by1]) if y >= by0 && y < by1 => {
                    ((bx0 - sx0) as usize, (bx1 - sx0) as usize)
                }
                _ => (width, width),
            };
            if left_end > 0 {
                self.fill_segment(
                    py,
                    0,
                    left_end,
                    width,
                    &gx,
                    inv_sigma,
                    inv_s2,
                    &mut caches,
                    &mut row[..left_end],
                );
                if self.receiver.is_some() {
                    // Inner shadows always evaluate the full row.
                    for (i, cov) in row[..left_end].iter_mut().enumerate() {
                        *cov = self.composite(i as f32 + 0.5, py, *cov);
                    }
                }
                visit(y, sx0, &row[..left_end]);
            }
            if right_start < width {
                self.fill_segment(
                    py,
                    right_start,
                    width,
                    width,
                    &gx,
                    inv_sigma,
                    inv_s2,
                    &mut caches,
                    &mut row[right_start..width],
                );
                visit(y, sx0 + right_start as u32, &row[right_start..width]);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_segment(
        &self,
        py: f32,
        start: usize,
        end: usize,
        width: usize,
        gx: &[f32],
        inv_sigma: f32,
        inv_s2: f32,
        caches: &mut BandCaches,
        out: &mut [f32],
    ) {
        let sigma = self.parameters.sigma;
        if sigma == 0.0 {
            for (slot, ix) in out.iter_mut().zip(start..end) {
                let (distance, _) = self.parameters.boundary.distance([ix as f32 + 0.5, py]);
                *slot = ramp(distance);
            }
            return;
        }
        let [x0, y0, x1, y1] = self.parameters.boundary.edges();
        let corners = self.parameters.boundary.corners();
        let r_top = corners[0].size().max(corners[1].size());
        let r_bot = corners[2].size().max(corners[3].size());
        let mid_lo = y0 + r_top;
        let mid_hi = y1 - r_bot;
        let m = 4.0 * sigma;

        if mid_lo < mid_hi {
            let gy_mid = gauss_interval(py, mid_lo, mid_hi, inv_s2);
            let top_lo = y0.max(py - m);
            let top_hi = mid_lo.min(py + m);
            let has_top = r_top > 0.0 && top_hi > top_lo;
            let gy_top = if has_top {
                gauss_interval(py, top_lo, top_hi, inv_s2)
            } else {
                0.0
            };
            let bot_lo = mid_hi.max(py - m);
            let bot_hi = y1.min(py + m);
            let has_bot = r_bot > 0.0 && bot_hi > bot_lo;
            let gy_bot = if has_bot {
                gauss_interval(py, bot_lo, bot_hi, inv_s2)
            } else {
                0.0
            };

            if !has_top && !has_bot {
                for (slot, ix) in out.iter_mut().zip(start..end) {
                    *slot = (gy_mid * gx[ix]).clamp(0.0, 1.0);
                }
                return;
            }

            let top_left_lim = x0 + corners[0].size() + m;
            let top_right_lim = x1 - corners[1].size() - m;
            let bot_left_lim = x0 + corners[3].size() + m;
            let bot_right_lim = x1 - corners[2].size() - m;

            let top_nodes = has_top.then(|| {
                BandNodes::new(
                    py,
                    x0,
                    y0,
                    x1,
                    y1,
                    corners,
                    top_lo,
                    top_hi,
                    BandEnds::Top,
                    inv_sigma,
                    self.receiver.is_some(),
                )
            });
            let top_cache = if let Some(nodes) = top_nodes.as_ref()
                && top_lo == y0
                && top_hi == mid_lo
            {
                Some(caches.top.get_or_insert_with(|| {
                    FullBandCache::new(
                        width,
                        corners[0].size() > 0.0,
                        top_left_lim,
                        corners[1].size() > 0.0,
                        top_right_lim,
                        nodes,
                        inv_s2,
                    )
                }))
            } else {
                None
            };

            let bot_nodes = has_bot.then(|| {
                BandNodes::new(
                    py,
                    x0,
                    y0,
                    x1,
                    y1,
                    corners,
                    bot_lo,
                    bot_hi,
                    BandEnds::Bottom,
                    inv_sigma,
                    self.receiver.is_some(),
                )
            });
            let bot_cache = if let Some(nodes) = bot_nodes.as_ref()
                && bot_lo == mid_hi
                && bot_hi == y1
            {
                Some(caches.bot.get_or_insert_with(|| {
                    FullBandCache::new(
                        width,
                        corners[3].size() > 0.0,
                        bot_left_lim,
                        corners[2].size() > 0.0,
                        bot_right_lim,
                        nodes,
                        inv_s2,
                    )
                }))
            } else {
                None
            };

            for (slot, ix) in out.iter_mut().zip(start..end) {
                let px = ix as f32 + 0.5;
                let gx_i = gx[ix];
                let mut total = gy_mid * gx_i;
                if let Some(nodes) = top_nodes.as_ref() {
                    let need_x = (corners[0].size() > 0.0 && px < top_left_lim)
                        || (corners[1].size() > 0.0 && px > top_right_lim);
                    total += if need_x {
                        match top_cache.as_deref() {
                            Some(cache) => cache.dot(ix, nodes),
                            None => nodes.eval(px, inv_s2),
                        }
                    } else {
                        gy_top * gx_i
                    };
                }
                if let Some(nodes) = bot_nodes.as_ref() {
                    let need_x = (corners[3].size() > 0.0 && px < bot_left_lim)
                        || (corners[2].size() > 0.0 && px > bot_right_lim);
                    total += if need_x {
                        match bot_cache.as_deref() {
                            Some(cache) => cache.dot(ix, nodes),
                            None => nodes.eval(px, inv_s2),
                        }
                    } else {
                        gy_bot * gx_i
                    };
                }
                *slot = total.clamp(0.0, 1.0);
            }
        } else {
            let a = y0.max(py - m);
            let b = y1.min(py + m);
            if b <= a {
                out.fill(0.0);
                return;
            }
            let gy = gauss_interval(py, a, b, inv_s2);
            let left_r = corners[0].size().max(corners[3].size());
            let right_r = corners[1].size().max(corners[2].size());
            let left_lim = x0 + left_r + m;
            let right_lim = x1 - right_r - m;
            let nodes = BandNodes::new(
                py,
                x0,
                y0,
                x1,
                y1,
                corners,
                a,
                b,
                BandEnds::Both,
                inv_sigma,
                self.receiver.is_some(),
            );
            let both_cache = if a == y0 && b == y1 {
                Some(caches.both.get_or_insert_with(|| {
                    FullBandCache::new(
                        width,
                        left_r > 0.0,
                        left_lim,
                        right_r > 0.0,
                        right_lim,
                        &nodes,
                        inv_s2,
                    )
                }))
            } else {
                None
            };
            for (slot, ix) in out.iter_mut().zip(start..end) {
                let px = ix as f32 + 0.5;
                let need_x = (left_r > 0.0 && px < left_lim) || (right_r > 0.0 && px > right_lim);
                let total = if need_x {
                    match both_cache.as_deref() {
                        Some(cache) => cache.dot(ix, &nodes),
                        None => nodes.eval(px, inv_s2),
                    }
                } else {
                    gy * gx[ix]
                };
                *slot = total.clamp(0.0, 1.0);
            }
        }
    }

    fn eval_blurred(&self, px: f32, py: f32, gx: f32, inv_sigma: f32, inv_s2: f32) -> f32 {
        let [x0, y0, x1, y1] = self.parameters.boundary.edges();
        let corners = self.parameters.boundary.corners();
        let r_top = corners[0].size().max(corners[1].size());
        let r_bot = corners[2].size().max(corners[3].size());
        let mid_lo = y0 + r_top;
        let mid_hi = y1 - r_bot;
        let m = 4.0 * self.parameters.sigma;

        if mid_lo < mid_hi {
            let mut total = gauss_interval(py, mid_lo, mid_hi, inv_s2) * gx;
            if r_top > 0.0 {
                let a = y0.max(py - m);
                let b = mid_lo.min(py + m);
                if b > a {
                    let need_x = (corners[0].size() > 0.0 && px < x0 + corners[0].size() + m)
                        || (corners[1].size() > 0.0 && px > x1 - corners[1].size() - m);
                    total += if need_x {
                        integrate_band(
                            px,
                            py,
                            x0,
                            y0,
                            x1,
                            y1,
                            corners,
                            a,
                            b,
                            BandEnds::Top,
                            inv_sigma,
                            self.receiver.is_some(),
                            inv_s2,
                        )
                    } else {
                        gauss_interval(py, a, b, inv_s2) * gx
                    };
                }
            }
            if r_bot > 0.0 {
                let a = mid_hi.max(py - m);
                let b = y1.min(py + m);
                if b > a {
                    let need_x = (corners[3].size() > 0.0 && px < x0 + corners[3].size() + m)
                        || (corners[2].size() > 0.0 && px > x1 - corners[2].size() - m);
                    total += if need_x {
                        integrate_band(
                            px,
                            py,
                            x0,
                            y0,
                            x1,
                            y1,
                            corners,
                            a,
                            b,
                            BandEnds::Bottom,
                            inv_sigma,
                            self.receiver.is_some(),
                            inv_s2,
                        )
                    } else {
                        gauss_interval(py, a, b, inv_s2) * gx
                    };
                }
            }
            total.clamp(0.0, 1.0)
        } else {
            let a = y0.max(py - m);
            let b = y1.min(py + m);
            if b <= a {
                return 0.0;
            }
            let left_r = corners[0].size().max(corners[3].size());
            let right_r = corners[1].size().max(corners[2].size());
            let need_x =
                (left_r > 0.0 && px < x0 + left_r + m) || (right_r > 0.0 && px > x1 - right_r - m);
            let total = if need_x {
                integrate_band(
                    px,
                    py,
                    x0,
                    y0,
                    x1,
                    y1,
                    corners,
                    a,
                    b,
                    BandEnds::Both,
                    inv_sigma,
                    self.receiver.is_some(),
                    inv_s2,
                )
            } else {
                gauss_interval(py, a, b, inv_s2) * gx
            };
            total.clamp(0.0, 1.0)
        }
    }
}

#[derive(Default)]
struct BandCaches {
    top: Option<FullBandCache>,
    bot: Option<FullBandCache>,
    both: Option<FullBandCache>,
}

/// Precomputed 8-node Gauss-Legendre vertical geometry and weights for one row.
struct BandNodes {
    factor: f32,
    xl: [f32; 8],
    xr: [f32; 8],
    w_gy: [f32; 8],
}

impl BandNodes {
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: f32,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        corners: [PreparedCorner; 4],
        a: f32,
        b: f32,
        ends: BandEnds,
        inv_sigma: f32,
        inner: bool,
    ) -> Self {
        let mid = 0.5 * (a + b);
        let half = 0.5 * (b - a);
        let mut xl = [0.0f32; 8];
        let mut xr = [0.0f32; 8];
        let mut w_gy = [0.0f32; 8];
        for i in 0..8 {
            let y = mid + half * GL8_X[i];
            let (il, ir) = match ends {
                BandEnds::Top => (
                    corner_inset(y - y0, corners[0]),
                    corner_inset(y - y0, corners[1]),
                ),
                BandEnds::Bottom => (
                    corner_inset(y1 - y, corners[3]),
                    corner_inset(y1 - y, corners[2]),
                ),
                BandEnds::Both => (
                    corner_inset(y - y0, corners[0]).max(corner_inset(y1 - y, corners[3])),
                    corner_inset(y - y0, corners[1]).max(corner_inset(y1 - y, corners[2])),
                ),
            };
            xl[i] = x0 + il;
            xr[i] = x1 - ir;
            let dy = (py - y) * inv_sigma;
            let gy = (-0.5 * dy * dy).exp() * (INV_SQRT_2PI * inv_sigma);
            w_gy[i] = GL8_W[i] * gy;
        }
        // Inverting a near-opaque hole makes a small integration error
        // visible against black. Match the exact vertical integral wherever
        // the horizontal profile is constant, including at the band cutoff.
        let factor = if inner {
            let weight: f32 = w_gy.iter().sum();
            if weight > 0. {
                gauss_interval(py, a, b, inv_sigma * FRAC_1_SQRT_2) / weight
            } else {
                0.
            }
        } else {
            half
        };
        Self {
            factor,
            xl,
            xr,
            w_gy,
        }
    }

    fn eval(&self, px: f32, inv_s2: f32) -> f32 {
        let mut acc = 0.0f32;
        for i in 0..8 {
            if self.xr[i] > self.xl[i] {
                acc += self.w_gy[i] * gauss_interval(px, self.xl[i], self.xr[i], inv_s2);
            }
        }
        acc * self.factor
    }
}

/// Cached horizontal Gaussian integrals `[f32; 8]` for the corner columns of an
/// unclipped vertical corner band, reused across every row that sees the full
/// band.
struct FullBandCache {
    left_end: usize,
    right_start: usize,
    left: Vec<[f32; 8]>,
    right: Vec<[f32; 8]>,
}

impl FullBandCache {
    fn new(
        width: usize,
        has_left: bool,
        left_lim: f32,
        has_right: bool,
        right_lim: f32,
        nodes: &BandNodes,
        inv_s2: f32,
    ) -> Self {
        let left_end = if has_left {
            (((left_lim - 0.5).ceil() + 1.0).clamp(0.0, width as f32) as usize).min(width)
        } else {
            0
        };
        let right_start = if has_right {
            (((right_lim - 0.5).floor() - 1.0).clamp(0.0, width as f32) as usize)
                .max(left_end)
                .min(width)
        } else {
            width
        };
        let eval_col = |ix: usize| {
            let px = ix as f32 + 0.5;
            let mut ex = [0.0f32; 8];
            for i in 0..8 {
                if nodes.xr[i] > nodes.xl[i] {
                    ex[i] = gauss_interval(px, nodes.xl[i], nodes.xr[i], inv_s2);
                }
            }
            ex
        };
        let left = (0..left_end).map(eval_col).collect();
        let right = (right_start..width).map(eval_col).collect();
        Self {
            left_end,
            right_start,
            left,
            right,
        }
    }

    fn dot(&self, ix: usize, nodes: &BandNodes) -> f32 {
        let ex = if ix < self.left_end {
            &self.left[ix]
        } else {
            &self.right[ix - self.right_start]
        };
        let mut acc = 0.0f32;
        for i in 0..8 {
            if nodes.xr[i] > nodes.xl[i] {
                acc += nodes.w_gy[i] * ex[i];
            }
        }
        acc * nodes.factor
    }
}

#[derive(Clone, Copy)]
enum BandEnds {
    Top,
    Bottom,
    Both,
}

#[allow(clippy::too_many_arguments)]
fn integrate_band(
    px: f32,
    py: f32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    corners: [PreparedCorner; 4],
    a: f32,
    b: f32,
    ends: BandEnds,
    inv_sigma: f32,
    inner: bool,
    inv_s2: f32,
) -> f32 {
    BandNodes::new(py, x0, y0, x1, y1, corners, a, b, ends, inv_sigma, inner).eval(px, inv_s2)
}

/// Horizontal inset from a vertical edge for a corner at vertical distance `d`
/// inward from its horizontal edge. Uses `d * (2 * r - d)` for round corners to
/// avoid catastrophic cancellation and FMA divergence between CPU and GPU.
fn corner_inset(d: f32, corner: PreparedCorner) -> f32 {
    let r = corner.size();
    if r <= 0.0 || d >= r {
        return 0.0;
    }
    let d = d.max(0.0);
    match corner.kind() {
        CornerKind::Square => 0.0,
        CornerKind::Round => r - (d * (2.0 * r - d)).max(0.0).sqrt(),
        CornerKind::Cut => r - d,
    }
}

/// Integral of the 1D Gaussian `G_sigma(p - u)` over `u in [a, b]`.
fn gauss_interval(p: f32, a: f32, b: f32, inv_s2: f32) -> f32 {
    0.5 * (erf_f32((p - a) * inv_s2) - erf_f32((p - b) * inv_s2))
}

/// Abramowitz & Stegun 7.1.26 approximation to `erf(x)` (max error `1.5e-7`),
/// mirrored identically in `shadows.wgsl`.
fn erf_f32(x: f32) -> f32 {
    let a = x.abs();
    // For |x| >= 5.0, exp(-x^2) <= 1.4e-11, so 1.0 - poly * exp rounds to 1.0
    // bit-identically in f32 without calling libm expf.
    if a >= 5.0 {
        return if x < 0.0 { -1.0 } else { 1.0 };
    }
    let t = 1.0 / (1.0 + 0.327_591_1 * a);
    let poly = ((((1.061_405_4 * t - 1.453_152) * t + 1.421_413_7) * t - 0.284_496_72) * t
        + 0.254_829_6)
        * t;
    let y = 1.0 - poly * (-a * a).exp();
    if x < 0.0 { -y } else { y }
}

fn compute_solid_box(span: [u32; 4], boundary: Boundary, sigma: f32) -> Option<[u32; 4]> {
    let [sx0, sy0, sx1, sy1] = span;
    let [x0, y0, x1, y1] = boundary.edges();
    let corners = boundary.corners();
    let (left, top, right, bottom) = if sigma == 0.0 {
        let reach = |pos: CornerPosition| {
            let c = corners[match pos {
                CornerPosition::TopLeft => 0,
                CornerPosition::TopRight => 1,
                CornerPosition::BottomRight => 2,
                CornerPosition::BottomLeft => 3,
            }];
            match c.kind() {
                CornerKind::Round if c.size() > 0.0 => c.size(),
                CornerKind::Cut if c.size() > 0.0 => c.size() + 1.0,
                _ => 0.0,
            }
        };
        let r_top = reach(CornerPosition::TopLeft).max(reach(CornerPosition::TopRight));
        let r_bot = reach(CornerPosition::BottomLeft).max(reach(CornerPosition::BottomRight));
        (
            x0.ceil(),
            (y0 + r_top).ceil(),
            x1.floor(),
            (y1 - r_bot).floor(),
        )
    } else {
        let m = 4.0 * sigma;
        let r_top = corners[0].size().max(corners[1].size());
        let r_bot = corners[2].size().max(corners[3].size());
        (
            (x0 + m).ceil(),
            (y0 + r_top + m).ceil(),
            (x1 - m).floor(),
            (y1 - r_bot - m).floor(),
        )
    };
    let width = (sx1 - sx0) as f32;
    let height = (sy1 - sy0) as f32;
    let first = left.clamp(0.0, width);
    let past = right.clamp(0.0, width);
    let above = top.clamp(0.0, height);
    let below = bottom.clamp(0.0, height);
    (past > first && below > above).then(|| {
        [
            sx0 + first as u32,
            sy0 + above as u32,
            sx0 + past as u32,
            sy0 + below as u32,
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Corner, PreparedShape, ShapeGeometry};

    fn unit_mapping(w: u32, h: u32) -> FrameMapping {
        FrameMapping::new(w, h, Viewport::new(w as f32, h as f32, 1.0).unwrap()).unwrap()
    }

    #[test]
    fn wide_hole_uses_only_the_receiver_span() {
        let map = unit_mapping(100_000, 40);
        let rim = PreparedShadow::inner(
            Rect::new(50_000., 10., 20., 20.).unwrap(),
            Shape::RECTANGLE,
            Shadow::new(Length::from(2)).with_spread(-50_000.).unwrap(),
            None,
            &map,
        )
        .unwrap()
        .unwrap();
        assert_eq!(rim.span(), [49_999, 9, 50_021, 31]);
        assert!(rim.coverage(50_010, 20) < 1e-5);
    }

    #[test]
    fn inner_rim_follows_the_stationary_shape_and_scanlines_match() {
        let map = unit_mapping(160, 160);
        let rect = Rect::new(10., 10., 140., 140.).unwrap();
        let shape = Shape::rounded(Length::from(30));
        let inner = |shadow, clip| {
            PreparedShadow::inner(rect, shape, shadow, clip, &map)
                .unwrap()
                .unwrap()
        };
        let sharp = Shadow::new(Length::ZERO);
        assert!(
            PreparedShadow::inner(rect, shape, sharp, None, &map)
                .unwrap()
                .is_none()
        );
        let rim = inner(Shadow::new(Length::from(8)), None);
        assert_eq!(rim.coverage(10, 10), 0.);
        for (x, y) in [(10, 80), (149, 80), (80, 10), (80, 149)] {
            assert!(rim.coverage(x, y) > 0.35);
        }
        assert!(rim.coverage(80, 80) < 1e-5);
        assert!(rim.coverage(10, 80) > rim.coverage(14, 80));
        rim.for_each_row(|y, start, row| {
            for (i, &coverage) in row.iter().enumerate() {
                let x = start + i as u32;
                assert_eq!(coverage, rim.coverage(x, y));
            }
        });
        let clip = Some(Rect::new(11., 40., 10., 50.).unwrap());
        for shadow in [
            sharp.with_spread(80.).unwrap(),
            sharp.with_offset(Point::new(300., 0.).unwrap()),
            sharp.with_offset(Point::new(30., 0.).unwrap()),
        ] {
            let full = inner(shadow, clip);
            assert_eq!(full.coverage(12, 60), 1.);
            assert_eq!(full.coverage(24, 60), 0.);
        }
    }

    #[test]
    fn large_inner_corners_leave_no_haze_at_the_band_boundary() {
        let map = unit_mapping(300, 300);
        let rim = PreparedShadow::inner(
            Rect::new(0., 0., 300., 300.).unwrap(),
            Shape::rounded(Length::from(60)),
            Shadow::new(Length::from(10)),
            None,
            &map,
        )
        .unwrap()
        .unwrap();
        for x in 70..90 {
            let c = rim.coverage(x, 30);
            assert!(c < 0.0001, "unexpected coverage at {x}: {c}");
        }
        rim.for_each_row(|y, start, row| {
            if y == 30 {
                for x in 70..90 {
                    assert_eq!(row[(x - start) as usize], rim.coverage(x, y));
                }
            }
        });
    }

    #[test]
    fn box_shadow_validates_spread() {
        let s = Shadow::new(Length::new(8.0).unwrap());
        assert_eq!(s.blur_radius().get(), 8.0);
        assert_eq!(s.offset(), Point::ZERO);
        assert_eq!(s.spread(), 0.0);
        assert_eq!(s.with_spread(f32::NAN), Err(GeometryError::NonFinite));
        assert_eq!(s.with_spread(f32::INFINITY), Err(GeometryError::NonFinite));
        assert_eq!(
            s.with_spread(f32::NEG_INFINITY),
            Err(GeometryError::NonFinite)
        );
        let s = s
            .with_offset(Point::new(-3.0, 6.0).unwrap())
            .with_spread(-2.0)
            .unwrap();
        assert_eq!(s.offset(), Point::new(-3.0, 6.0).unwrap());
        assert_eq!(s.spread(), -2.0);
    }

    #[test]
    fn collapsed_spread_returns_none() {
        let mapping = unit_mapping(100, 100);
        let rect = Rect::new(20.0, 20.0, 10.0, 10.0).unwrap();
        let shadow = Shadow::new(Length::new(8.0).unwrap())
            .with_spread(-5.0)
            .unwrap();
        assert_eq!(
            PreparedShadow::new(rect, Shape::RECTANGLE, shadow, None, &mapping).unwrap(),
            None
        );
    }

    #[test]
    fn zero_blur_matches_prepared_shape_pixel_for_pixel() {
        let mapping = unit_mapping(120, 120);
        let rect = Rect::new(20.0, 25.0, 60.0, 45.0).unwrap();
        let shape = Shape::rounded(Length::new(10.0).unwrap())
            .with_corner(
                CornerPosition::TopRight,
                Corner::cut(Length::new(14.0).unwrap()),
            )
            .with_corner(CornerPosition::BottomLeft, Corner::SQUARE);
        let shadow = Shadow::new(Length::new(0.0).unwrap());
        let ps = PreparedShadow::new(rect, shape, shadow, None, &mapping)
            .unwrap()
            .unwrap();
        let shape_prep =
            PreparedShape::new(&ShapeGeometry::Rect { rect, shape }, None, None, &mapping)
                .unwrap()
                .unwrap();
        assert_eq!(ps.span(), shape_prep.span());
        let [x0, y0, x1, y1] = ps.span();
        for y in y0..y1 {
            for x in x0..x1 {
                assert_eq!(
                    ps.coverage(x, y),
                    shape_prep.coverage(x, y).outer(),
                    "mismatch at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn spread_adjusts_round_and_cut_corners_and_keeps_square_square() {
        let mapping = unit_mapping(200, 200);
        let rect = Rect::new(50.0, 50.0, 60.0, 60.0).unwrap();
        let shape = Shape::RECTANGLE
            .with_corner(
                CornerPosition::TopLeft,
                Corner::round(Length::new(10.0).unwrap()),
            )
            .with_corner(
                CornerPosition::TopRight,
                Corner::cut(Length::new(10.0).unwrap()),
            );
        let expanded = Shadow::new(Length::new(0.0).unwrap())
            .with_spread(4.0)
            .unwrap();
        let ps = PreparedShadow::new(rect, shape, expanded, None, &mapping)
            .unwrap()
            .unwrap();
        let c = ps.parameters().boundary().corners();
        assert_eq!(c[0].kind(), CornerKind::Round);
        assert!((c[0].size() - 14.0).abs() < 1e-4);
        assert_eq!(c[1].kind(), CornerKind::Cut);
        let expected_cut = 10.0 + (2.0 - std::f32::consts::SQRT_2) * 4.0;
        assert!((c[1].size() - expected_cut).abs() < 1e-4);
        assert_eq!(c[2].kind(), CornerKind::Square);
        assert_eq!(c[2].size(), 0.0);
        assert_eq!(c[3].kind(), CornerKind::Square);
        assert_eq!(c[3].size(), 0.0);
    }

    #[test]
    fn four_sigma_span_has_no_visible_srgb_glow_seam() {
        let mapping = unit_mapping(200, 200);
        let rect = Rect::new(80.0, 80.0, 40.0, 40.0).unwrap();
        let shadow = Shadow::new(Length::new(16.0).unwrap());
        let ps = PreparedShadow::new(rect, Shape::RECTANGLE, shadow, None, &mapping)
            .unwrap()
            .unwrap();
        let [x0, y0, x1, y1] = ps.span();
        // Check perimeter pixels of the span: even encoded as sRGB white-on-black
        // (12.92 * c * 255), coverage at the boundary must stay below 0.5/255.
        for x in x0..x1 {
            for y in [y0, y1 - 1] {
                let c = ps.coverage(x, y);
                let srgb_byte = 12.92 * c * 255.0;
                assert!(
                    srgb_byte < 0.5,
                    "visible glow seam at ({x}, {y}): linear={c}, srgb={srgb_byte}"
                );
            }
        }
    }

    #[test]
    fn solid_box_matches_formula_for_round_and_cut_corners() {
        let mapping = unit_mapping(260, 260);
        let rect = Rect::new(30.0, 30.0, 200.0, 200.0).unwrap();
        for shape in [
            Shape::rounded(Length::new(40.0).unwrap()),
            Shape::RECTANGLE
                .with_corner(
                    CornerPosition::TopLeft,
                    Corner::cut(Length::new(35.0).unwrap()),
                )
                .with_corner(
                    CornerPosition::BottomRight,
                    Corner::round(Length::new(30.0).unwrap()),
                ),
        ] {
            for blur in [0.0f32, 2.0, 8.0, 16.0] {
                let shadow = Shadow::new(Length::new(blur).unwrap());
                let ps = PreparedShadow::new(rect, shape, shadow, None, &mapping)
                    .unwrap()
                    .unwrap();
                let Some([bx0, by0, bx1, by1]) = ps.solid_box() else {
                    continue;
                };
                // Verify directly against the non-shortcut evaluation at corners of solid_box.
                let sigma = ps.parameters().sigma();
                for y in [by0, by1 - 1] {
                    for x in [bx0, bx1 - 1] {
                        assert_eq!(ps.coverage(x, y), 1.0);
                        let px = (x - ps.span()[0]) as f32 + 0.5;
                        let py = (y - ps.span()[1]) as f32 + 0.5;
                        let direct = if sigma == 0.0 {
                            ramp(ps.parameters().boundary().distance([px, py]).0)
                        } else {
                            let inv_s = 1.0 / sigma;
                            let inv_s2 = inv_s * FRAC_1_SQRT_2;
                            let gx = gauss_interval(
                                px,
                                ps.parameters().boundary().edges()[0],
                                ps.parameters().boundary().edges()[2],
                                inv_s2,
                            );
                            ps.eval_blurred(px, py, gx, inv_s, inv_s2)
                        };
                        assert!(
                            direct >= 0.999,
                            "solid_box leak at ({x}, {y}) blur={blur}: direct={direct}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn for_each_row_matches_coverage_bit_for_bit() {
        let mapping = unit_mapping(160, 160);
        let rect = Rect::new(30.0, 30.0, 100.0, 100.0).unwrap();
        let shapes = [
            Shape::RECTANGLE,
            Shape::rounded(Length::new(14.0).unwrap()),
            Shape::RECTANGLE
                .with_corner(
                    CornerPosition::TopLeft,
                    Corner::round(Length::new(70.0).unwrap()),
                )
                .with_corner(
                    CornerPosition::BottomRight,
                    Corner::round(Length::new(70.0).unwrap()),
                ),
            Shape::RECTANGLE
                .with_corner(
                    CornerPosition::TopLeft,
                    Corner::cut(Length::new(20.0).unwrap()),
                )
                .with_corner(
                    CornerPosition::BottomLeft,
                    Corner::round(Length::new(12.0).unwrap()),
                ),
        ];
        for shape in shapes {
            for blur in [0.0f32, 0.25, 4.0, 12.0] {
                let shadow = Shadow::new(Length::new(blur).unwrap())
                    .with_offset(Point::new(1.5, 3.25).unwrap());
                let ps = PreparedShadow::new(rect, shape, shadow, None, &mapping)
                    .unwrap()
                    .unwrap();
                let mut visited = 0usize;
                ps.for_each_row(|y, x_start, slice| {
                    for (i, &cov) in slice.iter().enumerate() {
                        let x = x_start + i as u32;
                        assert_eq!(
                            cov.to_bits(),
                            ps.coverage(x, y).to_bits(),
                            "row mismatch at ({x}, {y}) blur={blur}"
                        );
                        visited += 1;
                    }
                });
                let [x0, y0, x1, y1] = ps.span();
                let total = ((x1 - x0) * (y1 - y0)) as usize;
                let solid = ps
                    .solid_box()
                    .map_or(0, |[a, b, c, d]| ((c - a) * (d - b)) as usize);
                assert_eq!(visited + solid, total);
            }
        }
    }

    #[test]
    fn misses_does_not_cull_tiny_positive_blur() {
        let viewport = Viewport::new(100.0, 100.0, 1.0).unwrap();
        let rect = Rect::new(50.0, 20.0, 20.0, 20.0).unwrap();
        // Clip ends 1.0 px left of rect: blur=0.01 has sigma_eff ~ 0.35, 4*sigma ~ 1.4 px.
        let clip = Rect::new(0.0, 0.0, 49.0, 100.0).unwrap();
        let shadow = Shadow::new(Length::new(0.01).unwrap());
        assert!(!shadow.misses(rect, clip, viewport));
        // Far away clip does miss.
        let far = Rect::new(0.0, 0.0, 30.0, 100.0).unwrap();
        assert!(shadow.misses(rect, far, viewport));
    }

    #[test]
    fn out_of_range_blur_rejected() {
        let mapping = unit_mapping(100, 100);
        let rect = Rect::new(10.0, 10.0, 20.0, 20.0).unwrap();
        let shadow = Shadow::new(Length::new(200_000.0).unwrap());
        assert_eq!(
            PreparedShadow::new(rect, Shape::RECTANGLE, shadow, None, &mapping),
            Err(ShapePrepareError::OutOfRange)
        );
    }
}
