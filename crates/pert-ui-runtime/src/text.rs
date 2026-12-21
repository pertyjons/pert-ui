//! Runtime-owned font shaping and retained coverage, without window/GPU services.

mod decorations;
mod discovery;
#[cfg(test)]
mod discovery_tests;
mod fallback;
mod fit;
pub(crate) mod fonts;
mod format;
mod icons;
mod prepared;
mod raster;
pub use discovery::{
    DiscoveredFamily, FallbackDiscovery, FontDiscovery, FontDiscoveryError, FontDiscoveryRequest,
};
pub use raster::tiles::{ParagraphDirection, ParagraphLayout};
mod registry;
mod rich;
mod tabs;
use crate::{Color, DrawError, MaskImage, Painter, Rect, RuntimeError, Size};
pub use fit::{FittedText, HighlightError, TextOverflow};
pub(crate) use fonts::FONT_ROLES;
pub use fonts::{FontData, FontError, FontFamilyId, FontId, FontRole, FontSource, IconGlyph};
pub use format::{FontStyle, FontWeight, TextFormat};
pub use icons::{Icon, IconSource};
pub use rich::{RichText, TextColor, TextSpan};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, VecDeque},
    rc::Rc,
    sync::Arc,
};
use tabs::TextBrush;

/// [`TextLimit::MAX_RASTER_SIDE`] in the signed arithmetic of canvas bounds.
const MAX_SIDE: i64 = TextLimit::MAX_RASTER_SIDE as i64;
/// The raster work of one prepared text: the glyph bitmaps it reads and the mask
/// pixels it writes are each bounded by this many bytes, the same as one mask.
const RASTER_BYTES: usize = MaskImage::MAX_PIXELS;
/// The prepared-text cache budget in bytes, a policy separate from mask size.
const CACHE_BYTES: usize = 16 * 1024 * 1024;
/// Keep enough phase-specific lines for several scrolling frames while the
/// coverage budget remains the primary memory limit.
const PHASE_LINE_ENTRIES: usize = 2048;
/// [`TextError::MAX_FONT_PIXELS`] in the floating-point arithmetic of scales.
pub(crate) const MAX_FONT_PIXELS: f64 = TextError::MAX_FONT_PIXELS as f64;

/// `scale`, lowered so the largest of `sizes` (logical pixels) is rasterized at
/// no more than [`MAX_FONT_PIXELS`]. The same sizes give the same scale, so
/// cache keys stay stable.
fn effective_scale(scale: f64, sizes: impl IntoIterator<Item = f32>) -> f64 {
    if !scale.is_finite() {
        return scale;
    }
    let largest = f64::from(sizes.into_iter().fold(0.0, f32::max));
    if largest > 0.0 && scale * largest > MAX_FONT_PIXELS {
        MAX_FONT_PIXELS / largest
    } else {
        scale
    }
}

/// A bounded text request could not be prepared.
///
/// Text longer than
/// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES) is
/// rejected before preparation with
/// [`TextEditError::TooLarge`](crate::TextEditError::TooLarge), the one error of
/// that limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TextError {
    /// A configured or discovered font used during rasterization could not be read.
    #[error("font could not be read")]
    Font,
    /// No font is available for the requested text role.
    #[error("no font is available for the requested text role")]
    NoFont,
    /// Preparing the text would exceed the named limit.
    ///
    /// Font size is not limited here: text whose size times the effective scale
    /// (DPI scale, UI zoom and any view magnification) exceeds
    /// [`Self::MAX_FONT_PIXELS`] physical pixels is rasterized at that size and
    /// its coverage stretched, so it is softer but never rejected for its size
    /// alone. The other limits are not lowered that way: see [`TextLimit`].
    #[error("text preparation exceeds its limit of {0}")]
    TooLarge(TextLimit),
    /// Width/scale is invalid, font size is zero, or geometry is not finite.
    #[error("invalid text geometry")]
    Geometry,
    /// Font weight is non-finite or outside [`FontWeight::MIN`]`..=`[`FontWeight::MAX`].
    #[error("font weight must be finite and in 1..=1000")]
    InvalidWeight,
}
impl TextError {
    /// The largest font size, in physical pixels, that text and icons are
    /// rasterized at: 256.
    ///
    /// A larger size times effective scale is not an error. Preparation lowers
    /// the raster scale so the largest size in the text reaches exactly this
    /// value and the coverage is stretched where it is drawn, so the result is
    /// softer. [`TextLayout`] records the scale it used.
    ///
    /// It lives on this error because it is a rendering cap, not an input
    /// limit: no variant reports it, and [`Self::TooLarge`] names it as the
    /// case that is not an error. It bounds icon rasterization as well as text.
    pub const MAX_FONT_PIXELS: u32 = 256;
}
/// A preparation limit that [`TextError::TooLarge`] names.
///
/// `Display` writes the limit with its value, such as `1024 rich-text segments`.
///
/// [`TextLimit::RasterSide`] and [`TextLimit::Coverage`] are measured in
/// physical pixels, on text laid out at the effective scale: the DPI scale times
/// the UI zoom times any view magnification. Unlike a font size above
/// [`TextError::MAX_FONT_PIXELS`], crossing them does not lower the scale, so
/// text that fits at 100% zoom or at a low DPI, such as a long unwrapped label,
/// can be rejected at a higher zoom or DPI. Wrap long text with a width, or keep
/// it short enough to fit at the largest zoom offered.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum TextLimit {
    /// More than [`RichText::MAX_SEGMENTS`] segments in one rich text.
    Segments,
    /// A prepared text wider or taller than [`Self::MAX_RASTER_SIDE`] physical
    /// pixels, including an inline gap wider than that.
    RasterSide,
    /// More than [`MaskImage::MAX_PIXELS`] bytes (16 MiB) of coverage, or of the
    /// temporary glyph rasters read to compose it.
    Coverage,
}
impl TextLimit {
    /// The widest and tallest one prepared text may be, in physical pixels at
    /// its effective scale: 8192. Exceeding it is [`TextLimit::RasterSide`].
    ///
    /// It lives on this type because [`TextLimit::RasterSide`] is the one
    /// variant that reports it, for every path that prepares text.
    pub const MAX_RASTER_SIDE: u32 = 8192;
}
impl std::fmt::Display for TextLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Segments => write!(f, "{} rich-text segments", RichText::MAX_SEGMENTS),
            Self::RasterSide => write!(f, "{} physical pixels per side", Self::MAX_RASTER_SIDE),
            Self::Coverage => write!(f, "{} MiB of coverage", RASTER_BYTES / (1024 * 1024)),
        }
    }
}

/// Semantic typography choices; ordinary labels use `Body`. ThemeMetrics owns
/// their logical font sizes. All three densities share the same default sizes;
/// DPI and UI zoom scale them together. Line spacing remains 1.4.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum TextStyle {
    /// BodySize theme role, default 14 logical pixels.
    #[default]
    Body,
    /// HeadingSize theme role, default 18 logical pixels.
    Heading,
    /// CaptionSize theme role, default 12 logical pixels.
    Caption,
    /// MonospaceSize theme role, default 14 logical pixels, using
    /// [`FontRole::Monospace`] from the runtime's [`FontSource`] (discovered
    /// monospace family by default under `App::new`, or an explicit fixed font
    /// such as `pert-ui-noto`), for aligned values, tables and code.
    /// `FontRole::Monospace` can override the source default; fixed and empty
    /// sources perform no system discovery. With a monospace font, supported
    /// ordinary letters, digits and spaces have equal advances; combining marks
    /// and complex scripts are shaped normally, not forced into character cells.
    /// A literal tab draws no ink and uses the font's shaped advance for it
    /// (one cell wide in Noto Sans Mono); there are no aligned tab stops, so
    /// tabs do not line up columns of unequal text. A registered font that
    /// ligates a tab with printable text keeps that glyph, as [`TextLayout`]
    /// describes.
    Monospace,
    /// Small body text for dense panels, using MicroSize (10 logical pixels by default).
    Micro,
    /// Small numeric text using the monospace font role and MicroSize.
    MonospaceMicro,
    /// Secondary monospaced text: [`FontRole::Monospace`] at CaptionSize
    /// (12 logical pixels by default). Digits, signs, decimal points and spaces
    /// have equal advances in monospace fonts; ordinary shaping and bounded
    /// coverage still apply.
    MonospaceCaption,
}
impl TextStyle {
    /// The theme metric that sets this style's default font size in logical
    /// pixels. Resolve it during measurement or painting to follow theme changes.
    ///
    /// ```
    /// use pert_ui_runtime::{MetricRole, TextStyle};
    /// const SIZE: MetricRole = TextStyle::MonospaceCaption.metric();
    /// assert_eq!(SIZE, MetricRole::CaptionSize);
    /// ```
    #[must_use]
    pub const fn metric(self) -> crate::MetricRole {
        match self {
            Self::Micro | Self::MonospaceMicro => crate::MetricRole::MicroSize,
            Self::Body => crate::MetricRole::BodySize,
            Self::Heading => crate::MetricRole::HeadingSize,
            Self::Caption | Self::MonospaceCaption => crate::MetricRole::CaptionSize,
            Self::Monospace => crate::MetricRole::MonospaceSize,
        }
    }

    #[cfg(test)]
    fn pixels(self) -> f32 {
        match self {
            Self::Micro | Self::MonospaceMicro => 10.0,
            Self::Body | Self::Monospace => 14.0,
            Self::Heading => 18.0,
            Self::Caption | Self::MonospaceCaption => 12.0,
        }
    }
    pub(crate) fn font_role(self) -> crate::FontRole {
        match self {
            Self::Heading => crate::FontRole::Heading,
            Self::Monospace | Self::MonospaceCaption | Self::MonospaceMicro => {
                crate::FontRole::Monospace
            }
            _ => crate::FontRole::Body,
        }
    }
}

/// Owned measured text and immutable coverage, independent of its renderer.
/// Produced by public text/rich-text preparation. Preparation shapes the text
/// and places its glyphs; their coverage is rasterized when the layout is first
/// painted, so text that is only measured costs no rasterizing. Clones share
/// masks and shaped geometry, and can outlive cache eviction. Reprepare after content, width, scale,
/// font defaults or style changes; component measurement tracks these dependencies.
/// Rich span colors are resolved at paint time. Text fallback uses the runtime's
/// source families (initial body and monospace under [`FontSource::fixed`],
/// none under [`FontSource::none`], or lazily discovered drawable families under
/// [`FontSource::with_discovery`]); registering custom fonts or assigning role
/// defaults does not change the fallback list. Missing characters with no
/// drawable fallback use the missing-glyph mark. Icons have an exact font
/// mapping.
///
/// A literal tab (U+0009) is non-printing. It is shaped and measured with the
/// text, keeping its caret stops, word and bidi boundaries and line breaking,
/// but draws no ink. Its width is the font's shaped advance for it, not an
/// aligned tab stop. A registered font that joins a tab and printable text into
/// one ligature keeps that glyph's ink rather than erasing the printable text.
///
/// [`Self::size`] is the layout box joined with the raster bounds of the drawn
/// glyphs and any underline or strikethrough decoration rectangles, and the
/// painted origin is its top-left corner. An undecorated glyph whose raster
/// has no area, such as an empty space glyph or another blank outline, draws
/// nothing and adds no bounds, like an undecorated hidden tab; undecorated text
/// of such glyphs alone draws nothing at all.
/// Inside a decorated span, non-hanging spaces and hidden tabs still draw
/// their underline or strikethrough line and contribute those decoration
/// bounds. The bounds are whole raster rectangles, not an exact union of
/// visible ink. The layout box leaves out whitespace hanging past the end of a
/// wrapped line, and decorations stop before hanging whitespace, so caret,
/// selection and pointer geometry at hanging spaces and tabs may lie outside
/// the size: beyond its right edge in left-to-right text and at negative x in
/// right-to-left text. A hanging space with a zero-area raster and a hidden
/// tab give the same size, origin and public coordinates when their shaped
/// advances, line breaking and other glyphs match. A registered font's space
/// with positive-area ink still contributes its raster bounds. A positive-area
/// raster with zero coverage can also remain in phase-specific masks: this
/// rule checks dimensions, without scanning pixels. Phase-mask extents and
/// partitions can differ without changing the default size or painted origin.
#[derive(Clone, Debug)]
pub struct TextLayout {
    size: Size,
    /// Coverage, rasterized on first use and shared by clones and by layouts
    /// of equal raster signature.
    parts: Arc<Coverage>,
    /// The physical raster bounds `[left, top, right, bottom]` the coverage
    /// is composited into.
    canvas: [i64; 4],
    /// The bytes the composited coverage takes, known before it is rendered.
    coverage_bytes: usize,
    colors: Arc<[TextColor]>,
    decorations: Arc<[decorations::DecorationLine]>,
    ink: Option<[f32; 4]>,
    pub(crate) shaped: Arc<parley::Layout<TextBrush>>,
    pub(crate) scale: f32,
    pub(crate) origin: [f32; 2],
    signature: Arc<RasterSignature>,
}
/// A layout's composited coverage, rendered when first painted.
#[derive(Debug, Default)]
struct Coverage(std::sync::OnceLock<Arc<[MaskPart]>>);
/// Tests read prepared coverage directly; preparation renders it eagerly there.
#[cfg(test)]
impl std::ops::Deref for Coverage {
    type Target = [MaskPart];
    fn deref(&self) -> &[MaskPart] {
        self.0.get().map_or(&[], |parts| parts)
    }
}
/// How [`TextService::rasterize_glyphs`] treats each glyph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RasterPass {
    /// Placements only, from outline bounds; nothing is rendered.
    Bounds,
    /// Rendered coverage at the layout's own subpixel positions.
    Coverage,
    /// Rendered coverage at a quarter-pixel phase, through the glyph cache.
    Phase([u8; 2]),
}
#[derive(Clone, Debug)]
struct MaskPart {
    image: MaskImage,
    offset: [f32; 2],
    offset_px: [i64; 2],
    brush: usize,
}
impl TextLayout {
    /// Logical extent of the painted text: the layout box joined with the drawn
    /// glyphs' raster bounds and any underline or strikethrough decoration
    /// rectangles, overhangs included, rounded out to whole physical pixels.
    /// An undecorated raster without area, such as an empty space glyph, and an
    /// undecorated hidden tab add nothing, while decorated non-hanging spaces
    /// and tabs contribute their decoration bounds, as the
    /// [type documentation](Self) describes. Whitespace hanging past the end of
    /// a wrapped line is outside the layout box and remains undecorated, so a
    /// caret or selection there can fall outside this extent; see
    /// [`TextSelection::caret`](crate::TextSelection::caret).
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }
    /// Logical advance width before raster-bound rounding.
    #[must_use]
    pub fn advance_width(&self) -> f32 {
        self.shaped.width() / self.scale
    }
    /// Full typographic advance, including hanging space, for a layout with no ink.
    #[must_use]
    pub fn blank_advance(&self) -> Option<f32> {
        self.ink
            .is_none()
            .then(|| self.shaped.full_width() / self.scale)
    }
    /// First-line typographic extent `(above, below)` its baseline in logical
    /// pixels, or `None` when the layout has no lines.
    ///
    /// Unlike ink bounds, these metrics stay stable as the visible glyphs
    /// change, so two labels of different styles can align their baselines
    /// using [`Self::first_baseline`].
    #[must_use]
    pub fn first_line_box(&self) -> Option<(f32, f32)> {
        let metrics = *self.shaped.lines().next()?.metrics();
        Some((
            metrics.baseline / self.scale,
            (metrics.line_height - metrics.baseline) / self.scale,
        ))
    }
    /// Distance from the layout's paint origin to its first line's baseline in
    /// logical pixels, or `None` when the layout has no lines.
    ///
    /// Position two layouts at `baseline - layout.first_baseline().unwrap_or(0.0)`
    /// to place their first lines on the same horizontal baseline:
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, Constraints, DrawError, Element, FontData, FontSource, MeasureContext,
    ///     Painter, Point, Runtime, RuntimeError, Size, TextStyle, UpdateContext, Viewport,
    /// };
    /// #[derive(Debug)]
    /// struct BaselinePair;
    /// impl Component for BaselinePair {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         let title = cx.text("Title", None, TextStyle::Heading)?;
    ///         let note = cx.text("note", None, TextStyle::Caption)?;
    ///         assert!(title.first_baseline().unwrap_or(0.0) > note.first_baseline().unwrap_or(0.0));
    ///         Ok(Size::new(title.size().width() + note.size().width(), title.size().height())?)
    ///     }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let title = p.text("Title", None, TextStyle::Heading)?;
    ///         let note = p.text("note", None, TextStyle::Caption)?;
    ///         let base = title.first_baseline().unwrap_or(0.0);
    ///         let fg = p.color(pert_ui::ColorRole::OnSurface);
    ///         title.paint(p, Point::ZERO, fg)?;
    ///         note.paint(p, Point::new(title.size().width(), base - note.first_baseline().unwrap_or(0.0))?, fg)
    ///     }
    /// }
    /// let fonts = FontSource::fixed(
    ///     FontData::from_static(pert_ui_noto::SANS),
    ///     FontData::from_static(pert_ui_noto::SANS_MONO),
    /// )?;
    /// let mut ui = Runtime::with_fonts(fonts);
    /// ui.set_viewport(Viewport::new(200.0, 60.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("pair", BaselinePair))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let _ = ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn first_baseline(&self) -> Option<f32> {
        self.first_line_box()
            .map(|(above, _)| above + self.origin[1])
    }
    pub(crate) fn paint_icon(
        &self,
        painter: &mut Painter,
        rect: Rect,
        color: Color,
        nominal_scale: f32,
        turn: crate::QuarterTurn,
    ) -> Result<(), DrawError> {
        let [x, y, w, h] = rect.values();
        let Some([left, top, right, bottom]) = self.ink else {
            return Ok(());
        };
        if right <= left || bottom <= top {
            return Ok(());
        }
        // Lay the ink out upright in the extent the turn will occupy, then place
        // each part where the turn puts it.
        let upright = turn.turned(Size::new(w, h)?);
        let (w, h) = (upright.width(), upright.height());
        let factor = (w / (right - left))
            .min(h / (bottom - top))
            .min(nominal_scale);
        let parts = painter
            .text
            .clone()
            .with_service(|service| Ok(service.coverage(self)?))?;
        let snap_icon = turn == crate::QuarterTurn::None
            && ((f64::from(factor) * painter.physical_scale / f64::from(self.scale)) - 1.0).abs()
                < 0.001;
        if snap_icon {
            painter.grid_aligned.set(true);
        }
        painter.with_clip(rect, |painter| {
            for p in parts.iter() {
                let part = turn.place(
                    upright,
                    Rect::new(
                        (w - (right - left) * factor) / 2.0 + (p.offset[0] - left) * factor,
                        (h - (bottom - top) * factor) / 2.0 + (p.offset[1] - top) * factor,
                        p.image.width() as f32 / self.scale * factor,
                        p.image.height() as f32 / self.scale * factor,
                    )?,
                )?;
                let (dx, dy) = if snap_icon {
                    let px = painter.physical_origin[0]
                        + f64::from(x + part.x()) * painter.physical_scale;
                    let py = painter.physical_origin[1]
                        + f64::from(y + part.y()) * painter.physical_scale;
                    (
                        (((px + 0.5).floor() - px) / painter.physical_scale) as f32,
                        (((py + 0.5).floor() - py) / painter.physical_scale) as f32,
                    )
                } else {
                    (0.0, 0.0)
                };
                painter.draw_mask_blended(
                    &p.image,
                    Rect::new(
                        x + part.x() + dx,
                        y + part.y() + dy,
                        part.width(),
                        part.height(),
                    )?,
                    color,
                    turn,
                    crate::MaskBlend::Text,
                );
            }
            Ok::<(), DrawError>(())
        })?;
        Ok(())
    }
    /// Records this layout with its top-left at the local logical `origin`.
    /// `color` supplies inherited foreground; explicit span colors are
    /// preserved. Theme span colors subscribe the painting component.
    ///
    /// # Errors
    /// As [`Self::paint_turned`].
    pub fn paint(
        &self,
        painter: &mut Painter,
        origin: crate::Point,
        color: Color,
    ) -> Result<(), DrawError> {
        self.paint_turned(painter, origin, crate::QuarterTurn::None, color)
    }
    /// Records this layout turned by a quarter turn, with the turned text's
    /// top-left at the local logical `origin`.
    ///
    /// The turned text occupies [`QuarterTurn::turned`](crate::QuarterTurn::turned)
    /// of [`Self::size`], so a line turned [`Left`](crate::QuarterTurn::Left) is as
    /// wide as the line was tall and reads upwards, as a vertical axis label does.
    /// The same glyph coverage is drawn as for [`Self::paint`]: nothing is
    /// shaped again, and turning needs no raster of its own. The layout's
    /// first paint, turned or not, renders the coverage that its clones then
    /// share. Colors resolve as for [`Self::paint`].
    ///
    /// # Errors
    /// Returns [`DrawError::Runtime`] holding [`RuntimeError::Geometry`] with
    /// [`GeometryError::NonFinite`](crate::GeometryError::NonFinite) for a turned
    /// placement that is not finite; a [`Point`](crate::Point) origin is
    /// already finite.
    pub fn paint_turned(
        &self,
        painter: &mut Painter,
        origin: crate::Point,
        turn: crate::QuarterTurn,
        color: Color,
    ) -> Result<(), DrawError> {
        let (parts, anchor, dec_origin) = self.placed_parts(painter, origin, turn)?;
        for part in parts.iter() {
            let tint = decorations::resolve_color(painter, self.colors[part.brush], color);
            let dest = self.part_rect(painter, part, origin, turn, anchor)?;
            painter.draw_mask_blended(&part.image, dest, tint, turn, crate::MaskBlend::Text);
        }
        for line in self.decorations.iter() {
            let tint = decorations::resolve_color(painter, line.color, color);
            let local_x = line.x + self.origin[0];
            let local_y = line.y + self.origin[1];
            let dest = if let Some([ox, oy]) = dec_origin {
                Rect::new(ox + local_x, oy + local_y, line.width, line.thickness)?
            } else {
                let placed = turn.place(
                    self.size,
                    Rect::new(local_x, local_y, line.width, line.thickness)?,
                )?;
                Rect::new(
                    origin.x() + placed.x(),
                    origin.y() + placed.y(),
                    placed.width(),
                    placed.height(),
                )?
            };
            decorations::paint_line(painter, dest, line.width, line.thickness, tint);
        }
        Ok(())
    }
    /// Records the shadow of this layout with its top-left at the local
    /// logical `origin`: a drop shadow, a glow or an outline cast by all of
    /// its glyphs and inline icons, as [`Shadow`](crate::Shadow) shows. Underline
    /// and strikethrough decorations do not cast shadows. Call it before
    /// [`Self::paint`] at the same origin.
    ///
    /// The shadow's coverage lies exactly where [`Self::paint`] puts the
    /// glyphs. A layout with spans of several colors casts one shadow for
    /// all of them, so their shadows do not overlap where the spans meet; its
    /// combined coverage is blended when the shadow is recorded. A zero
    /// alpha or a layout without ink records nothing. The shadow extends
    /// outside the painting component's allocation up to its ancestor clip,
    /// as [`Painter::shadow_shape`] describes, and is derived and cached by
    /// the renderer as [`Painter::shadow_mask`] describes.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{ColorRole, Component, DrawError, Element, Length, Painter, Point,
    ///     Runtime, RuntimeError, Shadow, TextStyle, UpdateContext, Viewport};
    /// struct Title;
    /// impl Component for Title {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let title = p.text("Glow", None, TextStyle::Heading)?;
    ///         let at = Point::new(10.0, 10.0)?;
    ///         let glow = Shadow::new(Length::new(6.0)?).with_spread(1.0)?;
    ///         title.paint_shadow(p, at, glow, p.color(ColorRole::Primary))?;
    ///         title.paint(p, at, p.color(ColorRole::OnSurface))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(120.0, 50.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("title", Title))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let _ = ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// As [`Self::paint_shadow_turned`].
    pub fn paint_shadow(
        &self,
        painter: &mut Painter,
        origin: crate::Point,
        shadow: crate::Shadow,
        color: Color,
    ) -> Result<(), DrawError> {
        self.paint_shadow_turned(painter, origin, crate::QuarterTurn::None, shadow, color)
    }
    /// Records the shadow of this layout turned by a quarter turn, placed as
    /// [`Self::paint_turned`] places the text; the shadow's offset stays in
    /// window directions. Otherwise as [`Self::paint_shadow`].
    ///
    /// # Errors
    /// As [`Self::paint_turned`], and [`DrawError::Runtime`] holding
    /// [`RuntimeError::Text`] with [`TextError::TooLarge`] and
    /// [`TextLimit::Coverage`] when the glyph masks combined into the one
    /// caster exceed [`MaskImage::MAX_PIXELS`](crate::MaskImage::MAX_PIXELS).
    pub fn paint_shadow_turned(
        &self,
        painter: &mut Painter,
        origin: crate::Point,
        turn: crate::QuarterTurn,
        shadow: crate::Shadow,
        color: Color,
    ) -> Result<(), DrawError> {
        if color.alpha() == 0.0 {
            return Ok(());
        }
        let (parts, anchor, _) = self.placed_parts(painter, origin, turn)?;
        let combined;
        let part = match &*parts {
            [] => return Ok(()),
            [part] => part,
            parts => {
                combined = combine(parts, self.scale)?;
                &combined
            }
        };
        let dest = self.part_rect(painter, part, origin, turn, anchor)?;
        painter.shadow_mask_turned(&part.image, dest, shadow, color, turn);
        Ok(())
    }
    /// The coverage parts this layout draws at `origin` turned by `turn`,
    /// and the physical anchor they are snapped to, if any.
    fn placed_parts(
        &self,
        painter: &mut Painter,
        origin: crate::Point,
        turn: crate::QuarterTurn,
    ) -> Result<PlacedParts, DrawError> {
        painter.text_drawn.set(true);
        let scale_matches = (painter.physical_scale - f64::from(self.scale)).abs() < 0.001;
        let unstretched = turn == crate::QuarterTurn::None && scale_matches;
        let physical = [
            painter.physical_origin[0] + f64::from(origin.x()) * painter.physical_scale,
            painter.physical_origin[1] + f64::from(origin.y()) * painter.physical_scale,
        ];
        let phase_parts =
            if scale_matches && painter.text_rendering != crate::TextRenderingMode::LineMask {
                // Keep quarter-pixel horizontal phasing while snapping vertical
                // baselines to whole physical pixels so horizontal stems stay crisp
                // and phase caches hold 4 phases instead of 16. Quarter-turned text
                // shares the zero-phase mask so turning never triggers a second
                // rasterization or duplicate mask texture.
                let (phase, anchor, dec_origin) = if turn == crate::QuarterTurn::None {
                    let snapped_x = (physical[0] * 4.0 + 0.5).floor() * 0.25;
                    let anchor = [snapped_x.floor(), (physical[1] + 0.5).floor()];
                    let dec_origin = [
                        ((snapped_x - painter.physical_origin[0]) / painter.physical_scale) as f32,
                        ((anchor[1] - painter.physical_origin[1]) / painter.physical_scale) as f32,
                    ];
                    (
                        [((snapped_x - anchor[0]) * 4.0) as u8, 0],
                        Some(anchor),
                        Some(dec_origin),
                    )
                } else {
                    ([0, 0], None, None)
                };
                let text = painter.text.clone();
                match text.with_service(|service| Ok(service.phase_parts(self, phase)?)) {
                    Ok(parts) => Some((parts, anchor, dec_origin)),
                    // Phase coverage can be one pixel larger than the already
                    // prepared mask. Retain valid text at the raster limit.
                    Err(RuntimeError::Text(TextError::TooLarge(_))) => None,
                    Err(error) => return Err(error.into()),
                }
            } else {
                None
            };
        let (parts, snapped_anchor, dec_origin) = match phase_parts {
            Some(placed) => placed,
            None => {
                // Snap 1:1 LineMask text vertically to whole physical pixels so
                // horizontal stems stay crisp while preserving exact horizontal
                // alignment (for example right-aligned monospace readouts).
                let (anchor, dec_origin) = if unstretched {
                    painter.grid_aligned.set(true);
                    let snapped_y = (physical[1] + 0.5).floor();
                    let dec_origin = [
                        origin.x(),
                        ((snapped_y - painter.physical_origin[1]) / painter.physical_scale) as f32,
                    ];
                    (Some([physical[0], snapped_y]), Some(dec_origin))
                } else {
                    (None, None)
                };
                (
                    painter
                        .text
                        .clone()
                        .with_service(|service| Ok(service.coverage(self)?))?,
                    anchor,
                    dec_origin,
                )
            }
        };
        Ok((parts, snapped_anchor, dec_origin))
    }
    /// Where `part` of this layout is drawn at `origin` turned by `turn`,
    /// snapped to `anchor` when one is given.
    fn part_rect(
        &self,
        painter: &Painter,
        part: &MaskPart,
        origin: crate::Point,
        turn: crate::QuarterTurn,
        anchor: Option<[f64; 2]>,
    ) -> Result<Rect, DrawError> {
        let (x, y) = (origin.x(), origin.y());
        Ok(if let Some(anchor) = anchor {
            // Compute final local coordinates directly in f64 from integer
            // physical pixel offsets to avoid intermediate f32 drift at
            // non-binary scales (e.g. 0.9, 1.1).
            let scale = painter.physical_scale;
            let dest_x = ((anchor[0] + part.offset_px[0] as f64 - painter.physical_origin[0])
                / scale) as f32;
            let dest_y = ((anchor[1] + part.offset_px[1] as f64 - painter.physical_origin[1])
                / scale) as f32;
            let dest_w = (f64::from(part.image.width()) / scale) as f32;
            let dest_h = (f64::from(part.image.height()) / scale) as f32;
            Rect::new(dest_x, dest_y, dest_w, dest_h)?
        } else {
            let placed = turn.place(
                self.size,
                Rect::new(
                    part.offset[0],
                    part.offset[1],
                    part.image.width() as f32 / self.scale,
                    part.image.height() as f32 / self.scale,
                )?,
            )?;
            Rect::new(
                x + placed.x(),
                y + placed.y(),
                placed.width(),
                placed.height(),
            )?
        })
    }
}
/// A layout's coverage parts, physical anchor for mask placement, and
/// snapped logical origin for upright decoration lines.
type PlacedParts = (Arc<[MaskPart]>, Option<[f64; 2]>, Option<[f32; 2]>);

/// One coverage part holding every part of `parts`, laid over each other
/// on the pixels they share, for a shadow cast by the whole layout.
///
/// # Errors
/// `TooLarge` when the combined mask exceeds the raster limit.
fn combine(parts: &[MaskPart], scale: f32) -> Result<MaskPart, TextError> {
    let too_large = || TextError::TooLarge(TextLimit::Coverage);
    let mut bounds = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
    for part in parts {
        let [x, y] = part.offset_px;
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x + i64::from(part.image.width())),
            bounds[3].max(y + i64::from(part.image.height())),
        ];
    }
    let width = usize::try_from(bounds[2] - bounds[0]).map_err(|_| too_large())?;
    let height = usize::try_from(bounds[3] - bounds[1]).map_err(|_| too_large())?;
    if width
        .checked_mul(height)
        .is_none_or(|n| n > MaskImage::MAX_PIXELS)
    {
        return Err(too_large());
    }
    let mut pixels = vec![0u8; width * height];
    for part in parts {
        let part_width = part.image.width() as usize;
        let left = (part.offset_px[0] - bounds[0]) as usize;
        let top = (part.offset_px[1] - bounds[1]) as usize;
        for (row, line) in part.image.pixels().chunks_exact(part_width).enumerate() {
            let start = (top + row) * width + left;
            for (dest, &coverage) in pixels[start..start + part_width].iter_mut().zip(line) {
                *dest = (u16::from(coverage)
                    + (u16::from(*dest) * (255 - u16::from(coverage)) + 127) / 255)
                    as u8;
            }
        }
    }
    Ok(MaskPart {
        image: MaskImage::new(width as u32, height as u32, pixels).map_err(|_| too_large())?,
        offset: [bounds[0] as f32 / scale, bounds[1] as f32 / scale],
        offset_px: [bounds[0], bounds[1]],
        brush: 0,
    })
}

#[derive(Clone, PartialEq)]
struct ResolvedSpan {
    range: std::ops::Range<usize>,
    font: usize,
    size: f32,
    weight: FontWeight,
    font_style: FontStyle,
    underline_brush: Option<usize>,
    strikethrough_brush: Option<usize>,
    brush: usize,
    icon: bool,
}
/// The character that holds an inline gap's place in resolved text.
const OBJECT_REPLACEMENT: char = '\u{FFFC}';
#[derive(Clone, PartialEq)]
struct Resolved {
    text: String,
    spans: Vec<ResolvedSpan>,
    gaps: Vec<(usize, f32)>,
    colors: Vec<TextColor>,
    icon_brushes: Vec<bool>,
    default_font: usize,
    default_size: f32,
    default_weight: FontWeight,
    default_font_style: FontStyle,
    default_underline: Option<TextColor>,
    default_strikethrough: Option<TextColor>,
}
impl Resolved {
    fn bytes(&self) -> usize {
        self.text.capacity()
            + self.spans.capacity() * size_of::<ResolvedSpan>()
            + self.gaps.capacity() * size_of::<(usize, f32)>()
            + self.colors.capacity() * size_of::<TextColor>()
            + self.icon_brushes.capacity() * size_of::<bool>()
    }
}
#[derive(PartialEq)]
struct Key {
    resolved: Resolved,
    width: Option<f32>,
    scale: f64,
    fallback_generation: u64,
}
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct RasterSignature {
    canvas: [i64; 2],
    runs: Vec<RasterRun>,
}
/// Normalizes an optional synthesis skew angle to hashable bits (`0` for
/// upright / zero / non-finite).
fn skew_bits(skew: Option<f32>) -> u32 {
    match skew {
        Some(deg) if deg.is_finite() && deg != 0.0 => deg.to_bits(),
        _ => 0,
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct RasterRun {
    font: (u64, u32),
    size: u32,
    coordinates: Vec<i16>,
    skew: u32,
    glyphs: Vec<(u32, u32, u32)>,
    brush: usize,
    // Target ink center and line bounds, in physical coordinates.
    alignment: Option<[u32; 3]>,
}
#[derive(Clone, Eq, Hash, PartialEq)]
struct PhaseGlyphKey {
    font: (u64, u32),
    size: u32,
    coordinates: Vec<i16>,
    skew: u32,
    glyph: u16,
    phase: [u8; 2],
}
#[derive(Clone)]
struct CachedGlyph {
    image: Arc<raster::GlyphRaster>,
}
/// Bounded LRU cache keyed by `K`, evicting least-recently-used entries by
/// entry count and byte budget.
struct LruCache<K, V> {
    entries: HashMap<K, (V, usize, u64)>,
    order: BTreeMap<u64, K>,
    next_stamp: u64,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}
impl<K: Clone + Eq + std::hash::Hash, V: Clone> LruCache<K, V> {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            next_stamp: 0,
            bytes: 0,
            max_entries,
            max_bytes,
        }
    }
    fn get(&mut self, key: &K) -> Option<V> {
        let (value, _, stamp) = self.entries.get_mut(key)?;
        self.order.remove(stamp);
        let next = self.next_stamp;
        self.next_stamp += 1;
        *stamp = next;
        self.order.insert(next, key.clone());
        Some(value.clone())
    }
    fn contains_key(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }
    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
    #[cfg(test)]
    fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(k, (v, _, _))| (k, v))
    }
    #[cfg(test)]
    fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.values().map(|(v, _, _)| v)
    }
    #[cfg(test)]
    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }
    fn insert(&mut self, key: K, value: V, bytes: usize) {
        if bytes > self.max_bytes {
            return;
        }
        if let Some((_, old_bytes, old_stamp)) = self.entries.remove(&key) {
            self.order.remove(&old_stamp);
            self.bytes -= old_bytes;
        }
        while self.entries.len() >= self.max_entries || self.bytes + bytes > self.max_bytes {
            let Some((_, old_key)) = self.order.pop_first() else {
                break;
            };
            if let Some((_, old_bytes, _)) = self.entries.remove(&old_key) {
                self.bytes -= old_bytes;
            }
        }
        let stamp = self.next_stamp;
        self.next_stamp += 1;
        self.bytes += bytes;
        self.order.insert(stamp, key.clone());
        self.entries.insert(key, (value, bytes, stamp));
    }
}
#[derive(Clone, Eq, Hash, PartialEq)]
struct PhaseLineKey {
    signature: Arc<RasterSignature>,
    scale: u32,
    phase: [u8; 2],
    canvas_origin: [i64; 2],
}
impl RasterSignature {
    fn bytes(&self) -> usize {
        self.runs.capacity() * size_of::<RasterRun>()
            + self
                .runs
                .iter()
                .map(|r| {
                    r.coordinates.capacity() * size_of::<i16>()
                        + r.glyphs.capacity() * size_of::<(u32, u32, u32)>()
                })
                .sum::<usize>()
    }
}
struct CachedText {
    key: Key,
    signature: Arc<RasterSignature>,
    layout: TextLayout,
    bytes: usize,
}
enum TextCacheState {
    Pending(FontSource),
    Ready(Box<TextService>),
    Closed,
}

/// One UI-local cache shared by all preparation contexts.
pub(crate) struct TextCache {
    state: RefCell<TextCacheState>,
    owner: Rc<()>,
}
impl TextCache {
    pub(crate) fn new(source: FontSource) -> Self {
        Self {
            state: RefCell::new(TextCacheState::Pending(source)),
            owner: Rc::new(()),
        }
    }
    pub(crate) fn with_service<T>(
        &self,
        f: impl FnOnce(&mut TextService) -> Result<T, RuntimeError>,
    ) -> Result<T, RuntimeError> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| RuntimeError::BorrowConflict)?;
        if let TextCacheState::Pending(source) = &*state {
            let service = TextService::with_source(self.owner.clone(), source)?;
            *state = TextCacheState::Ready(Box::new(service));
        }
        match &mut *state {
            TextCacheState::Ready(service) => f(service),
            TextCacheState::Closed => Err(RuntimeError::Closed),
            TextCacheState::Pending(_) => Err(TextError::Font.into()),
        }
    }
    pub(crate) fn clear(&self) {
        *self.state.borrow_mut() = TextCacheState::Closed;
    }
    pub(crate) fn prepare(
        &self,
        text: &str,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        self.with_service(|s| s.prepare_plain(text, request))
    }
    pub(crate) fn prepare_rich(
        &self,
        text: &RichText,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        self.with_service(|s| s.prepare_rich(text, request))
    }
    pub(crate) fn fit(
        &self,
        text: &str,
        request: TextRequest<'_>,
        width: f32,
        overflow: TextOverflow,
    ) -> Result<FittedText, RuntimeError> {
        self.with_service(|s| s.fit_plain(text, request, width, overflow))
    }
}

/// Everything one text preparation takes besides its content.
#[derive(Clone, Copy)]
pub(crate) struct TextRequest<'a> {
    /// Logical wrapping width, or `None` for one unwrapped line per paragraph.
    pub(crate) width: Option<f32>,
    /// Physical pixels per logical pixel wanted. Preparation lowers it for text
    /// above [`MAX_FONT_PIXELS`]; the layout records the scale it used.
    pub(crate) scale: f64,
    /// Selects the default font role and whole-text typography overrides.
    pub(crate) format: TextFormat,
    /// Logical size of text without an explicit span size.
    pub(crate) font_size: f32,
    span_sizes: &'a [(crate::MetricRole, f32)],
    /// Logical size of inline icons; zero omits them.
    pub(crate) icon_size: f32,
    /// Logical width of each inline gap.
    pub(crate) gap: f32,
    /// Receives the bits of the font and icon roles the text reads.
    pub(crate) reads: &'a Cell<u64>,
}
impl<'a> TextRequest<'a> {
    /// Unwrapped text at scale 1 without inline icons or gaps.
    pub(crate) fn new(format: impl Into<TextFormat>, font_size: f32, reads: &'a Cell<u64>) -> Self {
        Self {
            width: None,
            scale: 1.0,
            format: format.into(),
            font_size,
            span_sizes: &[],
            icon_size: 0.0,
            gap: 0.0,
            reads,
        }
    }
    pub(crate) const fn width(mut self, width: Option<f32>) -> Self {
        self.width = width;
        self
    }
    pub(crate) const fn scale(mut self, scale: f64) -> Self {
        self.scale = scale;
        self
    }
    pub(crate) fn span_sizes(mut self, sizes: &'a [(crate::MetricRole, f32)]) -> Self {
        self.span_sizes = sizes;
        self
    }
    /// Sets the logical icon size and gap width used by rich text.
    pub(crate) const fn inline(mut self, icon_size: f32, gap: f32) -> Self {
        self.icon_size = icon_size;
        self.gap = gap;
        self
    }
}
pub(crate) struct TextService {
    pub(crate) fonts: parley::FontContext,
    pub(crate) registry: registry::Registry,
    layout: parley::LayoutContext<TextBrush>,
    rasterizer: raster::GlyphRasterizer,
    paragraphs: raster::tiles::ParagraphCache,
    cache: prepared::PreparedCache,
    /// Renders coverage at preparation, as before it became lazy, so unit
    /// tests can read it; a test of laziness turns it off.
    #[cfg(test)]
    eager_coverage: bool,
    phase_glyphs: LruCache<PhaseGlyphKey, CachedGlyph>,
    phase_lines: LruCache<PhaseLineKey, Arc<[MaskPart]>>,
    /// Lazily cached blank-outline checks per `(blob_id, face_index, glyph_id, coords)`
    /// for admitted discovered fonts.
    blank_glyphs: LruCache<fallback::BlankGlyphKey, bool>,
    /// Recent truncation results, so a layout pass at an unchanged width
    /// reuses its cut instead of searching again.
    fits: VecDeque<(FitKey, usize)>,
    #[cfg(test)]
    resolutions: Cell<usize>,
    #[cfg(test)]
    fit_searches: Cell<usize>,
    /// How many times text was shaped, cached or not.
    #[cfg(test)]
    shapings: Cell<usize>,
    /// How many Parley layouts were built: one per shaping, two when a font
    /// ligates a tab with printable text.
    #[cfg(test)]
    parley_builds: Cell<usize>,
    /// Off for the pre-fix reference: tabs keep their ordinary brush.
    #[cfg(test)]
    hide_tabs: bool,
    /// The longest text shaped, in bytes.
    #[cfg(test)]
    longest_shaped: Cell<usize>,
}
/// Everything that decides where plain text is cut to fit a width.
#[derive(PartialEq)]
struct FitKey {
    /// The first line, which is all a truncation shows.
    line: String,
    /// Whether more text follows the line, so the ellipsis always shows.
    more: bool,
    /// Whether `line` is the bounded cut of a longer line, whose cluster
    /// boundaries at the join differ from a text of the same bytes.
    cut: bool,
    font: usize,
    size: u32,
    weight: FontWeight,
    font_style: FontStyle,
    underline: bool,
    strikethrough: bool,
    scale: u64,
    width: u32,
    overflow: TextOverflow,
    fallback_generation: u64,
}
/// The most truncation results the service remembers.
const FIT_MEMORY: usize = 64;
impl TextService {
    #[cfg(test)]
    pub(crate) fn noto_source() -> FontSource {
        FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid")
    }
    #[cfg(test)]
    pub(crate) fn new() -> Result<Self, TextError> {
        Self::with_source(Rc::new(()), &Self::noto_source())
    }
    #[cfg(test)]
    pub(crate) fn with_test_source(source: &FontSource) -> Result<Self, TextError> {
        Self::with_source(Rc::new(()), source)
    }
    fn with_source(owner: Rc<()>, source: &FontSource) -> Result<Self, TextError> {
        let mut fonts = parley::FontContext {
            collection: parley::fontique::Collection::new(parley::fontique::CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            source_cache: parley::fontique::SourceCache::new(Default::default()),
        };
        let registry = registry::Registry::new(owner, &mut fonts, source)?;
        Ok(Self {
            fonts,
            registry,
            layout: parley::LayoutContext::new(),
            rasterizer: raster::GlyphRasterizer::new(),
            paragraphs: Default::default(),
            cache: prepared::PreparedCache::default(),
            #[cfg(test)]
            eager_coverage: true,
            phase_glyphs: LruCache::new(4096, CACHE_BYTES),
            phase_lines: LruCache::new(PHASE_LINE_ENTRIES, CACHE_BYTES),
            blank_glyphs: LruCache::new(4096, 128 * 1024),
            fits: VecDeque::new(),
            #[cfg(test)]
            resolutions: Cell::new(0),
            #[cfg(test)]
            fit_searches: Cell::new(0),
            #[cfg(test)]
            shapings: Cell::new(0),
            #[cfg(test)]
            parley_builds: Cell::new(0),
            #[cfg(test)]
            hide_tabs: true,
            #[cfg(test)]
            longest_shaped: Cell::new(0),
        })
    }
    #[cfg(test)]
    pub(crate) fn prepare(
        &mut self,
        text: &str,
        width: Option<f32>,
        scale: f64,
        style: TextStyle,
    ) -> Result<TextLayout, RuntimeError> {
        self.prepare_plain(
            text,
            TextRequest::new(style, style.pixels(), &Cell::new(0))
                .width(width)
                .scale(scale),
        )
    }
    fn prepare_plain(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        let mut budget = fallback::FallbackBudget::new();
        self.prepare_plain_with_budget(text, request, &mut budget)
    }
    fn prepare_plain_with_budget(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<TextLayout, RuntimeError> {
        let TextRequest {
            width,
            format,
            font_size,
            reads,
            ..
        } = request;
        let scale = effective_scale(request.scale, [font_size]);
        let role = format.style().font_role();
        reads.set(reads.get() | role.mask());
        let font = self
            .registry
            .default_family_index(&mut self.fonts, role)?
            .ok_or(TextError::NoFont)?;
        let generation = self.registry.fallback_generation();
        // Borrow the request until a miss. Ordinary rich controls use this path too.
        if format.underline().is_none()
            && format.strikethrough().is_none()
            && let Some(entry) = self.cached_plain(
                text,
                width,
                scale,
                font,
                font_size,
                format.weight(),
                format.font_style(),
                generation,
            )
        {
            return Ok(entry.layout.clone());
        }
        let request = TextRequest::new(format, font_size, reads);
        let resolved = self.resolve(&RichText::from(text), request)?;
        self.prepare_resolved(resolved, request.width(width).scale(scale), None, budget)
    }
    /// The cached layout of plain undecorated `text` in the role's default font,
    /// exactly as `prepare_plain` would prepare it.
    #[allow(clippy::too_many_arguments)]
    fn cached_plain(
        &mut self,
        text: &str,
        width: Option<f32>,
        scale: f64,
        font: usize,
        font_size: f32,
        weight: FontWeight,
        font_style: FontStyle,
        fallback_generation: u64,
    ) -> Option<&CachedText> {
        self.cache.find_plain(
            text,
            width,
            scale,
            font,
            font_size,
            weight,
            font_style,
            fallback_generation,
        )
    }
    fn resolve(
        &mut self,
        content: &RichText,
        request: TextRequest<'_>,
    ) -> Result<Resolved, RuntimeError> {
        let TextRequest {
            format,
            font_size,
            icon_size,
            gap,
            reads,
            ..
        } = request;
        #[cfg(test)]
        self.resolutions.set(self.resolutions.get() + 1);
        if content.parts.len() > RichText::MAX_SEGMENTS {
            return Err(TextError::TooLarge(TextLimit::Segments).into());
        }
        let role = format.style().font_role();
        let default_weight = format.weight();
        let default_font_style = format.font_style();
        let mut resolved = Resolved {
            text: String::new(),
            spans: Vec::new(),
            gaps: Vec::new(),
            colors: vec![TextColor::Inherit],
            icon_brushes: vec![false],
            default_font: 0,
            default_size: font_size,
            default_weight,
            default_font_style,
            default_underline: format.underline(),
            default_strikethrough: format.strikethrough(),
        };
        let intern_color = |resolved: &mut Resolved, color: TextColor| -> usize {
            if let Some(i) = resolved
                .colors
                .iter()
                .zip(&resolved.icon_brushes)
                .position(|(c, is_icon)| *c == color && !is_icon)
            {
                i
            } else {
                resolved.colors.push(color);
                resolved.icon_brushes.push(false);
                resolved.colors.len() - 1
            }
        };
        // The paragraph's empty-line metrics use the default font even when every
        // visible run overrides it. The first text span sets that default; an icon
        // must not change paragraph typography just because it precedes text, and
        // icon-only rich text must not require a text font.
        let mut first = true;
        let mut first_icon_font = None;
        for part in &content.parts {
            let (text, font, size, weight, font_style, underline, strikethrough, color, icon) =
                match part {
                    rich::Inline::Text(span) => {
                        let font = match &span.font {
                            Some(rich::FontChoice::Exact(id)) => {
                                self.registry.validate_face_family(id)?
                            }
                            Some(rich::FontChoice::Family(id)) => {
                                self.registry.validate_family(id)?
                            }
                            choice => {
                                let r = if let Some(rich::FontChoice::Role(r)) = choice {
                                    *r
                                } else {
                                    role
                                };
                                reads.set(reads.get() | r.mask());
                                self.registry
                                    .default_family_index(&mut self.fonts, r)?
                                    .ok_or(TextError::NoFont)?
                            }
                        };
                        (
                            std::borrow::Cow::Borrowed(span.text.as_str()),
                            font,
                            match span.size {
                                None => font_size,
                                Some(crate::Spacing::Fixed(length)) => length.get(),
                                Some(crate::Spacing::Theme(role)) => {
                                    request
                                        .span_sizes
                                        .iter()
                                        .find(|(key, _)| *key == role)
                                        .ok_or(TextError::Geometry)?
                                        .1
                                }
                            },
                            span.weight.unwrap_or(default_weight),
                            span.font_style.unwrap_or(default_font_style),
                            span.underline.resolve(format.underline(), span.color),
                            span.strikethrough
                                .resolve(format.strikethrough(), span.color),
                            span.color,
                            false,
                        )
                    }
                    rich::Inline::Icon(source, color) => {
                        let (font, ch, mask) = self.registry.icon(source)?;
                        reads.set(reads.get() | mask);
                        if first_icon_font.is_none() {
                            first_icon_font = Some(font);
                        }
                        (
                            std::borrow::Cow::Owned(ch.to_string()),
                            font,
                            icon_size,
                            FontWeight::NORMAL,
                            FontStyle::Normal,
                            None,
                            None,
                            *color,
                            true,
                        )
                    }
                    rich::Inline::Gap => {
                        // Parley places an inline box at an object replacement
                        // character of its own in the text.
                        if resolved.text.len() + OBJECT_REPLACEMENT.len_utf8()
                            > crate::TextEditError::MAX_TEXT_BYTES
                        {
                            return Err(crate::TextEditError::TooLarge.into());
                        }
                        resolved.gaps.push((resolved.text.len(), gap));
                        resolved.text.push(OBJECT_REPLACEMENT);
                        continue;
                    }
                };
            if icon && size == 0.0 {
                continue;
            }
            if !size.is_finite() || size <= 0.0 {
                return Err(TextError::Geometry.into());
            }
            if resolved.text.len() + text.len() > crate::TextEditError::MAX_TEXT_BYTES {
                return Err(crate::TextEditError::TooLarge.into());
            }
            if first && !icon {
                resolved.default_font = font;
                resolved.default_size = size;
                resolved.default_weight = weight;
                resolved.default_font_style = font_style;
                resolved.default_underline = underline;
                resolved.default_strikethrough = strikethrough;
                first = false;
            }
            // Keep validation and paragraph defaults above, but never pass an
            // empty style range to the shaper (including between inline icons).
            if text.is_empty() {
                continue;
            }
            let start = resolved.text.len();
            resolved.text.push_str(&text);
            // An icon needs its own brush boundary even when a custom icon uses
            // the same font and color as adjacent text. Ordinary text can merge.
            let brush = if icon {
                resolved.colors.push(color);
                resolved.icon_brushes.push(true);
                resolved.colors.len() - 1
            } else {
                intern_color(&mut resolved, color)
            };
            let underline_brush = underline.map(|c| intern_color(&mut resolved, c));
            let strikethrough_brush = strikethrough.map(|c| intern_color(&mut resolved, c));
            resolved.spans.push(ResolvedSpan {
                range: start..resolved.text.len(),
                font,
                size,
                weight,
                font_style,
                underline_brush,
                strikethrough_brush,
                brush,
                icon,
            });
        }
        if first {
            if let Some(icon_font) = first_icon_font {
                resolved.default_font = icon_font;
                resolved.default_weight = FontWeight::NORMAL;
                resolved.default_font_style = FontStyle::Normal;
                resolved.default_underline = None;
                resolved.default_strikethrough = None;
            } else {
                reads.set(reads.get() | role.mask());
                resolved.default_font = self
                    .registry
                    .default_family_index(&mut self.fonts, role)?
                    .ok_or(TextError::NoFont)?;
            }
        }
        Ok(resolved)
    }
    pub(crate) fn prepare_rich(
        &mut self,
        text: &RichText,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        if request.gap.is_finite()
            && request.gap >= 0.0
            && let Some(plain) = text.as_plain()
        {
            return self.prepare_plain(plain, request);
        }
        let resolved = self.resolve(text, request)?;
        let mut budget = fallback::FallbackBudget::new();
        self.prepare_resolved(resolved, request, None, &mut budget)
    }
    /// Unwrapped logical width of plain text, shaped without rasterizing.
    fn plain_width(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<f32, RuntimeError> {
        Ok(self.plain_shape(text, request, budget)?.0)
    }
    /// Shapes plain text unwrapped without rasterizing, under the key
    /// `prepare_plain` would prepare it with, and returns its logical width
    /// with the key, the shaped layout and whether it may be cached.
    fn plain_shape(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<(f32, Key, parley::Layout<TextBrush>, bool), RuntimeError> {
        let scale = effective_scale(request.scale, [request.font_size]);
        let plain = TextRequest::new(request.format, request.font_size, request.reads);
        let resolved = self.resolve(&RichText::from(text), plain)?;
        let mut key = Key {
            resolved,
            width: None,
            scale,
            fallback_generation: self.registry.fallback_generation(),
        };
        let (layout, cacheable) = self.build_layout(&key, budget)?;
        key.fallback_generation = self.registry.fallback_generation();
        Ok((layout.width() / scale as f32, key, layout, cacheable))
    }
    /// Prepares plain text to fit `width` as `overflow` asks. A truncated
    /// result is searched once per text, font, size, scale and width: the
    /// search shapes candidates without rasterizing them, and the cut is
    /// remembered so later layout passes prepare only the shown text.
    pub(crate) fn fit_plain(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        width: f32,
        overflow: TextOverflow,
    ) -> Result<FittedText, RuntimeError> {
        if !width.is_finite() || width < 0.0 {
            return Err(TextError::Geometry.into());
        }
        if overflow == TextOverflow::Wrap {
            return Ok(FittedText {
                layout: self.prepare_plain(text, request.width(Some(width)))?,
                shown: None,
            });
        }
        let request = request.width(None);
        // A line too long to prepare is cut first; the cut always shows the
        // ellipsis, as a line followed by a line break does.
        let bounded = fit::bounded(text, overflow);
        let (line, bounds, broken) = match &bounded {
            Some((cut, bounds)) => (cut.as_str(), bounds.clone(), true),
            None => fit::clusters(text),
        };
        let role = request.format.style().font_role();
        request.reads.set(request.reads.get() | role.mask());
        let font = self
            .registry
            .default_family_index(&mut self.fonts, role)?
            .ok_or(TextError::NoFont)?;
        // One aggregate operation budget shared across fit retries; each
        // restart requires `fallback_generation` to advance (bounded by
        // `MAX_DISCOVERED_FAMILIES` + `MAX_DISCOVERED_FACES`), proving termination.
        let mut budget = fallback::FallbackBudget::new();
        loop {
            let gen_before = self.registry.fallback_generation();
            let key = FitKey {
                line: line.to_owned(),
                more: broken,
                cut: bounded.is_some(),
                font,
                size: request.font_size.to_bits(),
                weight: request.format.weight(),
                font_style: request.format.font_style(),
                underline: request.format.underline().is_some(),
                strikethrough: request.format.strikethrough().is_some(),
                scale: effective_scale(request.scale, [request.font_size]).to_bits(),
                width: width.to_bits(),
                overflow,
                fallback_generation: gen_before,
            };
            // A cut is remembered only for a text that did not fit at this key,
            // so with one the whole text is not measured again.
            let remembered = self
                .fits
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, kept)| *kept);
            if remembered.is_none()
                && !broken
                && let Some(full) = self.fit_whole(text, request, width, &mut budget)?
            {
                return Ok(FittedText {
                    layout: full,
                    shown: None,
                });
            }
            if self.registry.fallback_generation() != gen_before {
                continue;
            }
            let count = bounds.len() - 1;
            // Without a line break the whole line did not fit, so at least one
            // cluster goes; after a break the whole first line may stay.
            let most = if broken {
                count
            } else {
                count.saturating_sub(1)
            };
            let mut restarted = false;
            let mut kept = match remembered {
                Some(kept) => kept,
                None => {
                    #[cfg(test)]
                    self.fit_searches.set(self.fit_searches.get() + 1);
                    let (mut low, mut high) = (0, most);
                    while low < high {
                        let middle = (low + high).div_ceil(2);
                        let shown = fit::candidate(line, &bounds, middle, overflow);
                        // A candidate is longer with every kept cluster, so one
                        // beyond the byte limit is treated as too wide.
                        if shown.len() <= crate::TextEditError::MAX_TEXT_BYTES
                            && self.plain_width(&shown, request, &mut budget)? <= width
                        {
                            low = middle;
                        } else {
                            high = middle - 1;
                        }
                        if self.registry.fallback_generation() != gen_before {
                            restarted = true;
                            break;
                        }
                    }
                    low
                }
            };
            if restarted {
                continue;
            }
            // The search measures advances; the prepared layout also counts glyph
            // overhangs, so step back while the result is still too wide.
            loop {
                let shown = fit::candidate(line, &bounds, kept, overflow);
                if shown.len() > crate::TextEditError::MAX_TEXT_BYTES && kept > 0 {
                    kept -= 1;
                    continue;
                }
                let layout = self.prepare_plain_with_budget(&shown, request, &mut budget)?;
                if self.registry.fallback_generation() != gen_before {
                    restarted = true;
                    break;
                }
                if layout.size().width() <= width || kept == 0 {
                    if !budget.hit_limit && remembered != Some(kept) {
                        self.fits.retain(|(k, _)| *k != key);
                        if self.fits.len() >= FIT_MEMORY {
                            self.fits.pop_front();
                        }
                        self.fits.push_back((key, kept));
                    }
                    return Ok(FittedText {
                        layout,
                        shown: Some(shown),
                    });
                }
                kept -= 1;
            }
            if restarted {
                continue;
            }
        }
    }
    /// The whole unwrapped plain text prepared, if it fits `width`.
    ///
    /// Its advance width is read from a cached layout under the key
    /// `prepare_plain` uses, or else measured by shaping without rasterizing
    /// first: text far wider than `width` may exceed the raster limit as a
    /// whole, though a truncation fits. A fitting text then reuses that
    /// shaping for its raster, so it is shaped once. The prepared layout also
    /// counts glyph overhangs, which can still make it too wide.
    fn fit_whole(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        width: f32,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<Option<TextLayout>, RuntimeError> {
        let TextRequest {
            format,
            font_size,
            reads,
            ..
        } = request;
        let scale = effective_scale(request.scale, [font_size]);
        let role = format.style().font_role();
        reads.set(reads.get() | role.mask());
        let font = self
            .registry
            .default_family_index(&mut self.fonts, role)?
            .ok_or(TextError::NoFont)?;
        let generation = self.registry.fallback_generation();
        let full = if format.underline().is_none()
            && format.strikethrough().is_none()
            && let Some(entry) = self.cached_plain(
                text,
                None,
                scale,
                font,
                font_size,
                format.weight(),
                format.font_style(),
                generation,
            ) {
            reads.set(reads.get() | role.mask());
            if entry.layout.shaped.width() / scale as f32 > width {
                return Ok(None);
            }
            entry.layout.clone()
        } else {
            let (advance, key, shaped, cacheable) = self.plain_shape(text, request, budget)?;
            if advance > width {
                return Ok(None);
            }
            let plain = TextRequest::new(format, font_size, reads);
            self.prepare_resolved(
                key.resolved,
                plain.width(None).scale(scale),
                Some((shaped, cacheable)),
                budget,
            )?
        };
        Ok((full.size().width() <= width).then_some(full))
    }
    /// Prepares resolved text through the cache; `shaped`, when given, is
    /// this very text already shaped under the same key, which a cache miss
    /// rasterizes instead of shaping again.
    fn prepare_resolved(
        &mut self,
        resolved: Resolved,
        request: TextRequest<'_>,
        shaped: Option<(parley::Layout<TextBrush>, bool)>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<TextLayout, RuntimeError> {
        let TextRequest { width, gap, .. } = request;
        let scale = effective_scale(
            request.scale,
            std::iter::once(resolved.default_size).chain(resolved.spans.iter().map(|s| s.size)),
        );
        if !scale.is_finite()
            || scale <= 0.0
            || !(scale as f32).is_finite()
            || scale as f32 <= 0.0
            || width.is_some_and(|w| !w.is_finite() || w < 0.0)
            || !gap.is_finite()
            || gap < 0.0
        {
            return Err(TextError::Geometry.into());
        }
        if resolved.gaps.iter().any(|(_, gap)| {
            !(*gap * scale as f32).is_finite() || *gap * scale as f32 > MAX_SIDE as f32
        }) {
            return Err(TextError::TooLarge(TextLimit::RasterSide).into());
        }
        let mut key = Key {
            resolved,
            width,
            scale,
            fallback_generation: self.registry.fallback_generation(),
        };
        if let Some(entry) = self.cache.find_key(&key) {
            return Ok(entry.layout.clone());
        }
        let (signature, result, cacheable) = self.shape(&key, shaped, budget)?;
        key.fallback_generation = self.registry.fallback_generation();
        #[cfg(test)]
        if self.eager_coverage {
            self.coverage(&result)?;
        }
        if cacheable {
            // Coverage is accounted when the entry is cached, before it is
            // rendered, so the budget bounds what painting will retain.
            let bytes = result.coverage_bytes
                + result.decorations.len() * size_of::<decorations::DecorationLine>()
                + key.resolved.text.len() * 128
                + key.resolved.bytes()
                + signature.bytes()
                + size_of::<CachedText>();
            self.cache.insert(CachedText {
                key,
                signature: result.signature.clone(),
                layout: result.clone(),
                bytes,
            });
        }
        Ok(result)
    }
    /// Shapes `key`, then reuses the coverage of a cached entry whose positioned
    /// glyphs are identical, or rasterizes and composites new coverage.
    fn shape(
        &mut self,
        key: &Key,
        shaped: Option<(parley::Layout<TextBrush>, bool)>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<(RasterSignature, TextLayout, bool), RuntimeError> {
        let resolved = &key.resolved;
        let scale = key.scale as f32;
        let (layout, cacheable) = match shaped {
            Some(pair) => pair,
            None => self.build_layout(key, budget)?,
        };
        if !layout.width().is_finite() || !layout.height().is_finite() {
            return Err(TextError::Geometry.into());
        }
        let canvas = [layout.width().ceil() as i64, layout.height().ceil() as i64];
        if canvas[0] > MAX_SIDE || canvas[1] > MAX_SIDE {
            return Err(TextError::TooLarge(TextLimit::RasterSide).into());
        }
        if canvas[0] * canvas[1] > MaskImage::MAX_PIXELS as i64 {
            return Err(TextError::TooLarge(TextLimit::Coverage).into());
        }
        let signature = raster_signature(resolved, &layout, canvas);
        let decorations = decorations::extract_decorations(&layout, &resolved.colors, scale);
        if let Some(entry) = self.cache.find_signature(resolved, scale, &signature)
            && entry.layout.decorations == decorations
        {
            let mut result = entry.layout.clone();
            result.shaped = Arc::new(layout);
            result.decorations = decorations;
            return Ok((signature, result, cacheable));
        }
        // Measurement needs only where the glyphs land; their coverage is
        // rendered when the layout is first painted.
        let (glyphs, glyph_bounds) =
            self.rasterize_glyphs(&layout, &signature, RasterPass::Bounds)?;
        let bounds = decorations::extend_bounds(glyph_bounds, &decorations)?;
        let [left, top, right, bottom] = bounds;
        let width = u32::try_from(right - left).map_err(|_| TextError::Geometry)?;
        let height = u32::try_from(bottom - top).map_err(|_| TextError::Geometry)?;
        let size = Size::new(width as f32 / scale, height as f32 / scale)
            .map_err(|_| TextError::Geometry)?;
        let ink = ink_bounds(&glyphs, bounds, scale);
        let coverage_bytes = composite_runs(&glyphs, bounds)?
            .iter()
            .map(|run| run.pixels() + size_of::<MaskPart>())
            .sum();
        let retained_signature = Arc::new(signature.clone());
        Ok((
            signature,
            TextLayout {
                size,
                ink,
                parts: Arc::default(),
                canvas: bounds,
                coverage_bytes,
                colors: resolved.colors.clone().into(),
                decorations,
                shaped: Arc::new(layout),
                scale,
                origin: [-left as f32 / scale, -top as f32 / scale],
                signature: retained_signature,
            },
            cacheable,
        ))
    }
    /// Shapes, wraps and aligns the resolved spans in physical pixels, with
    /// each literal tab's brush tagged hidden.
    ///
    /// Text without tabs is built once with no further scan. With tabs, one
    /// walk of the shaped atoms finds tabs a font ligated with other text; only
    /// then is the same text built once more with those tabs' original brush,
    /// which cannot change shaping, so the second layout is final.
    fn build_layout(
        &mut self,
        key: &Key,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<(parley::Layout<TextBrush>, bool), RuntimeError> {
        self.build_directed(key, parley::BaseDirection::Auto, budget)
    }
    fn build_with_tabs(
        &mut self,
        key: &Key,
        span_families: &[Vec<usize>],
        range_overrides: &[(std::ops::Range<usize>, Vec<usize>)],
        direction: parley::BaseDirection,
    ) -> Result<parley::Layout<TextBrush>, TextError> {
        let resolved = &key.resolved;
        let hidden = tabs::hidden_ranges(&resolved.text, &[]);
        #[cfg(test)]
        let hidden = if self.hide_tabs { hidden } else { Vec::new() };
        let layout = self.build_parley(key, span_families, range_overrides, &hidden, direction)?;
        if hidden.is_empty() {
            return Ok(layout);
        }
        let mixed = tabs::mixed_tabs(&layout, &resolved.text);
        if mixed.is_empty() {
            return Ok(layout);
        }
        let hidden = tabs::hidden_ranges(&resolved.text, &mixed);
        self.build_parley(key, span_families, range_overrides, &hidden, direction)
    }
    fn build_directed(
        &mut self,
        key: &Key,
        direction: parley::BaseDirection,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<(parley::Layout<TextBrush>, bool), RuntimeError> {
        #[cfg(test)]
        {
            self.shapings.set(self.shapings.get() + 1);
            let length = key.resolved.text.len().max(self.longest_shaped.get());
            self.longest_shaped.set(length);
        }
        let resolved = &key.resolved;
        let build_span_families = |registry: &registry::Registry| -> Vec<Vec<usize>> {
            let fallback = registry.fallback_family_indices();
            resolved
                .spans
                .iter()
                .map(|s| {
                    if s.icon || fallback.is_empty() {
                        vec![s.font]
                    } else {
                        let mut list = Vec::with_capacity(1 + fallback.len());
                        list.push(s.font);
                        for &fam in &fallback {
                            if fam != s.font {
                                list.push(fam);
                            }
                        }
                        list
                    }
                })
                .collect()
        };
        if !self.registry.has_discovery() {
            let span_families = build_span_families(&self.registry);
            let layout = self.build_with_tabs(key, &span_families, &[], direction)?;
            return Ok((layout, true));
        }

        let mut raw_overrides: Vec<(std::ops::Range<usize>, usize)> = Vec::new();
        let mut tried_by_range: HashMap<std::ops::Range<usize>, Vec<usize>> = HashMap::new();
        let mut prev_missing: HashMap<std::ops::Range<usize>, usize> = HashMap::new();
        let mut pending_repairs: HashMap<std::ops::Range<usize>, (registry::NegativeKey, usize)> =
            HashMap::new();

        for pass in 0..fallback::MAX_FALLBACK_PASSES {
            let span_families = build_span_families(&self.registry);
            let range_overrides: Vec<(std::ops::Range<usize>, Vec<usize>)> = raw_overrides
                .iter()
                .map(|(range, fam)| {
                    let mut list = vec![*fam];
                    if let Some(span_idx) = resolved
                        .spans
                        .iter()
                        .position(|s| s.range.start <= range.start && range.start < s.range.end)
                    {
                        for &f in &span_families[span_idx] {
                            if !list.contains(&f) {
                                list.push(f);
                            }
                        }
                    }
                    (range.clone(), list)
                })
                .collect();
            let layout = self.build_with_tabs(key, &span_families, &range_overrides, direction)?;
            let defects = {
                let registry = &self.registry;
                fallback::collect_defects(
                    &layout,
                    resolved,
                    &mut self.rasterizer,
                    &mut self.blank_glyphs,
                    |blob_id| registry.is_discovered_blob(blob_id),
                )
            };
            // Any previously overridden range that is no longer defective
            // succeeded: persist the repair in the session cache so future
            // texts and paragraphs reuse it immediately without re-querying.
            let active_ranges: std::collections::HashSet<&std::ops::Range<usize>> =
                defects.iter().map(|d| &d.range).collect();
            pending_repairs.retain(|range, (neg_key, fam)| {
                if !active_ranges.contains(range) {
                    self.registry.record_override_repair(neg_key.clone(), *fam);
                    false
                } else {
                    true
                }
            });

            if defects.is_empty() {
                return Ok((layout, !budget.hit_limit));
            }
            if pass + 1 == fallback::MAX_FALLBACK_PASSES {
                budget.hit_limit = true;
                return Ok((layout, false));
            }

            // If any cluster is `.notdef` and unoverridden source defaults
            // (`Body`/`Monospace`) are still unresolved, resolve them first.
            if defects
                .iter()
                .any(|d| d.kind == fallback::DefectKind::Missing)
                && self.registry.has_unresolved_source_roles()
                && self.registry.resolve_source_fallbacks(&mut self.fonts)?
            {
                continue;
            }

            let mut made_progress = false;
            let mut next_missing: HashMap<std::ops::Range<usize>, usize> = HashMap::new();
            // Deduplicate identical cluster queries within the same pass so
            // repeated missing clusters (e.g. "★ ★ ★") trigger one query.
            let mut pass_queried: HashMap<registry::NegativeKey, Option<usize>> = HashMap::new();

            for defect in defects {
                let Some(cluster_text) = resolved.text.get(defect.range.clone()) else {
                    continue;
                };
                let primary_family = resolved.spans[defect.span_index].font;
                let neg_key = registry::NegativeKey {
                    text: cluster_text.to_owned(),
                    weight: defect.weight,
                    style: defect.style,
                    primary_family,
                };

                // 1. Escalate a family appended on the previous pass if the
                //    same range is still `.notdef` (e.g. cmap-covered by primary
                //    but missing after shaping).
                if defect.kind == fallback::DefectKind::Missing
                    && let Some(prev_fam) = prev_missing.remove(&defect.range)
                {
                    let already_overridden = raw_overrides
                        .iter()
                        .any(|(r, f)| *r == defect.range && *f == prev_fam);
                    if !already_overridden {
                        fallback::upsert_range_override(
                            &mut raw_overrides,
                            defect.range.clone(),
                            prev_fam,
                        );
                        pending_repairs.insert(defect.range, (neg_key, prev_fam));
                        made_progress = true;
                        continue;
                    }
                }

                // 2. Reuse a session-remembered range override before querying
                //    discovery (keeps covered-blank / escalated repairs working
                //    across subsequent layouts, paragraphs and cache evictions).
                if let Some(repaired_fam) = self.registry.override_repair(&neg_key) {
                    let tried = tried_by_range.entry(defect.range.clone()).or_default();
                    if !tried.contains(&repaired_fam) {
                        tried.push(repaired_fam);
                        fallback::upsert_range_override(
                            &mut raw_overrides,
                            defect.range.clone(),
                            repaired_fam,
                        );
                        pending_repairs.insert(defect.range, (neg_key, repaired_fam));
                        made_progress = true;
                        continue;
                    }
                }

                // 3. For covered-blank clusters, try any already-admitted
                //    fallback family in this span as a fallback-first override
                //    before calling the provider or negative-caching.
                if defect.kind == fallback::DefectKind::CoveredBlank {
                    let tried = tried_by_range.entry(defect.range.clone()).or_default();
                    if let Some(&candidate_fam) = span_families[defect.span_index]
                        .iter()
                        .find(|&&f| f != primary_family && !tried.contains(&f))
                    {
                        tried.push(candidate_fam);
                        fallback::upsert_range_override(
                            &mut raw_overrides,
                            defect.range.clone(),
                            candidate_fam,
                        );
                        pending_repairs.insert(defect.range, (neg_key, candidate_fam));
                        made_progress = true;
                        continue;
                    }
                }

                // 4. Reuse a decision already made for an identical cluster in
                //    this same pass.
                if let Some(cached_outcome) = pass_queried.get(&neg_key) {
                    if let Some(&fam_idx) = cached_outcome.as_ref() {
                        let tried = tried_by_range.entry(defect.range.clone()).or_default();
                        if !tried.contains(&fam_idx) {
                            tried.push(fam_idx);
                            let already_in_span =
                                span_families[defect.span_index].contains(&fam_idx);
                            if defect.kind == fallback::DefectKind::CoveredBlank || already_in_span
                            {
                                fallback::upsert_range_override(
                                    &mut raw_overrides,
                                    defect.range.clone(),
                                    fam_idx,
                                );
                                pending_repairs.insert(defect.range, (neg_key, fam_idx));
                            } else {
                                next_missing.insert(defect.range, fam_idx);
                            }
                            made_progress = true;
                        }
                    }
                    continue;
                }

                if self.registry.is_negative_cached(&neg_key) {
                    continue;
                }
                if budget.remaining_candidates == 0 {
                    budget.hit_limit = true;
                    break;
                }
                let mut rejected: Vec<u64> = self.registry.rejected_admission_ids().collect();
                for &fam in &span_families[defect.span_index] {
                    if let Some(pid) = self.registry.family_provider_id(fam)
                        && !rejected.contains(&pid)
                    {
                        rejected.push(pid);
                    }
                }
                if let Some(tried) = tried_by_range.get(&defect.range) {
                    for &fam in tried {
                        if let Some(pid) = self.registry.family_provider_id(fam)
                            && !rejected.contains(&pid)
                        {
                            rejected.push(pid);
                        }
                    }
                }
                let request = FontDiscoveryRequest::new(
                    cluster_text,
                    defect.weight,
                    defect.style,
                    &rejected,
                    budget.remaining_candidates,
                );
                let outcome = self.registry.discover_fallback(&request)?;
                let checked = outcome.candidates_checked();
                budget.remaining_candidates = budget.remaining_candidates.saturating_sub(checked);
                if outcome.is_budget_exhausted() {
                    budget.remaining_candidates = 0;
                    budget.hit_limit = true;
                    break;
                }
                let Some(discovered) = outcome.into_family() else {
                    pass_queried.insert(neg_key.clone(), None);
                    if tried_by_range.get(&defect.range).is_none_or(Vec::is_empty) {
                        self.registry.insert_negative_cache(neg_key);
                    }
                    continue;
                };
                let Some(fam_idx) =
                    self.registry
                        .admit_discovered_family(&mut self.fonts, discovered, true)
                else {
                    budget.hit_limit = true;
                    pass_queried.insert(neg_key, None);
                    continue;
                };
                pass_queried.insert(neg_key.clone(), Some(fam_idx));
                let tried = tried_by_range.entry(defect.range.clone()).or_default();
                if tried.contains(&fam_idx) {
                    continue;
                }
                tried.push(fam_idx);
                let already_in_span = span_families[defect.span_index].contains(&fam_idx);
                if defect.kind == fallback::DefectKind::CoveredBlank || already_in_span {
                    fallback::upsert_range_override(
                        &mut raw_overrides,
                        defect.range.clone(),
                        fam_idx,
                    );
                    pending_repairs.insert(defect.range, (neg_key, fam_idx));
                } else {
                    next_missing.insert(defect.range, fam_idx);
                }
                made_progress = true;
            }
            prev_missing = next_missing;
            if !made_progress {
                return Ok((layout, !budget.hit_limit));
            }
        }
        unreachable!("fallback loop returns on the final pass")
    }
    /// One Parley build of `key` with its span `families`, optional range-scoped
    /// fallback-first `range_overrides`, and `hidden` ascending byte ranges
    /// carrying [`TextBrush::HiddenTab`].
    ///
    /// Each pushed property is inserted into Parley's span list, shifting the
    /// later spans, so overrides in rich text cost time proportional to the
    /// spans after them, and each override adds style entries, font metric
    /// queries and glyph sub-runs.
    fn build_parley(
        &mut self,
        key: &Key,
        span_families: &[Vec<usize>],
        range_overrides: &[(std::ops::Range<usize>, Vec<usize>)],
        hidden: &[std::ops::Range<usize>],
        direction: parley::BaseDirection,
    ) -> Result<parley::Layout<TextBrush>, TextError> {
        #[cfg(test)]
        self.parley_builds.set(self.parley_builds.get() + 1);
        let resolved = &key.resolved;
        let text = &resolved.text;
        let scale = key.scale as f32;
        let named_family = |indices: &[usize]| -> parley::FontFamily<'_> {
            let list: Vec<_> = indices
                .iter()
                .map(|&idx| {
                    parley::FontFamilyName::Named(std::borrow::Cow::Borrowed(
                        self.registry.families[idx].name.as_str(),
                    ))
                })
                .collect();
            parley::FontFamily::List(std::borrow::Cow::Owned(list))
        };
        let mut builder = self
            .layout
            .ranged_builder(&mut self.fonts, text, scale, true);
        builder.set_base_direction(direction);
        builder.push_default(named_family(&[resolved.default_font]));
        // Round text line height to whole physical pixels so multi-line text
        // keeps an even baseline rhythm instead of alternating 19/20 px rows.
        let line_height = |size: f32| (size * 1.4 * scale).round().max(1.0) / scale;
        builder.push_default(parley::StyleProperty::FontSize(resolved.default_size));
        builder.push_default(parley::StyleProperty::FontWeight(parley::FontWeight::new(
            resolved.default_weight.get(),
        )));
        builder.push_default(parley::StyleProperty::FontStyle(
            resolved.default_font_style.to_parley(),
        ));
        builder.push_default(parley::LineHeight::Absolute(line_height(
            resolved.default_size,
        )));
        for (span, families) in resolved.spans.iter().zip(span_families) {
            builder.push(named_family(families), span.range.clone());
            builder.push(
                parley::StyleProperty::FontSize(span.size),
                span.range.clone(),
            );
            builder.push(
                parley::StyleProperty::FontWeight(parley::FontWeight::new(span.weight.get())),
                span.range.clone(),
            );
            builder.push(
                parley::StyleProperty::FontStyle(span.font_style.to_parley()),
                span.range.clone(),
            );
            if let Some(ub) = span.underline_brush {
                builder.push(parley::StyleProperty::Underline(true), span.range.clone());
                builder.push(
                    parley::StyleProperty::UnderlineBrush(Some(TextBrush::Color(ub))),
                    span.range.clone(),
                );
            }
            if let Some(sb) = span.strikethrough_brush {
                builder.push(
                    parley::StyleProperty::Strikethrough(true),
                    span.range.clone(),
                );
                builder.push(
                    parley::StyleProperty::StrikethroughBrush(Some(TextBrush::Color(sb))),
                    span.range.clone(),
                );
            }
            // Icons reserve their nominal height at the top of Parley's line
            // box; the ink is centered on neighboring text below. Text keeps
            // its ordinary 40% leading, and an absolute default keeps inline
            // gaps from inheriting icon leading.
            builder.push(
                parley::LineHeight::Absolute(if span.icon {
                    span.size
                } else {
                    line_height(span.size)
                }),
                span.range.clone(),
            );
            if span.icon {
                builder.push(parley::VerticalAlign::TOP, span.range.clone());
            }
            builder.push(
                parley::StyleProperty::Brush(TextBrush::Color(span.brush)),
                span.range.clone(),
            );
        }
        for (range, families) in range_overrides {
            builder.push(named_family(families), range.clone());
        }
        // After the spans, so a tab keeps its span's font, size and line height.
        for range in hidden {
            builder.push(
                parley::StyleProperty::Brush(TextBrush::HiddenTab),
                range.clone(),
            );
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
        let mut layout = builder.build(text);
        let physical_width = key.width.map(|w| w * scale);
        if physical_width.is_some_and(|v| !v.is_finite()) {
            return Err(TextError::Geometry);
        }
        // Start alignment is Parley's default.
        layout.break_all_lines(physical_width);
        Ok(layout)
    }
    /// Places every drawn glyph of `layout` on the physical pixel grid, aligning
    /// icons to their neighboring text, and returns the glyphs together with the
    /// canvas grown to contain them as `[left, top, right, bottom]` physical
    /// pixels.
    ///
    /// With `pass` [`RasterPass::Bounds`], glyph placements are computed from
    /// the outlines' bounds exactly as rasterizing would place them, and no
    /// coverage is rendered: this is all measurement needs. The other passes
    /// render each glyph's coverage, at the layout's own subpixel positions or
    /// at a quarter-pixel phase through the phase glyph cache.
    fn rasterize_glyphs(
        &mut self,
        layout: &parley::Layout<TextBrush>,
        signature: &RasterSignature,
        pass: RasterPass,
    ) -> Result<(Vec<PlacedGlyph>, [i64; 4]), TextError> {
        let (phase, cache) = match pass {
            RasterPass::Phase(phase) => (phase, true),
            RasterPass::Bounds | RasterPass::Coverage => ([0, 0], false),
        };
        let [mut right, mut bottom] = signature.canvas;
        let (mut left, mut top) = (0i64, 0i64);
        let mut raster_bytes = 0usize;
        let mut glyphs = Vec::new();
        // Each icon segment owns a unique brush, including in bidi text.
        // Look up its alignment by identity instead of coupling two traversals.
        let alignments: BTreeMap<_, _> = signature
            .runs
            .iter()
            .filter_map(|run| run.alignment.map(|alignment| (run.brush, alignment)))
            .collect();
        for line in layout.lines() {
            for item in line.items() {
                let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                // A literal tab has no coverage: skip it before building a scaler.
                let TextBrush::Color(brush) = glyph_run.style().brush else {
                    continue;
                };
                let alignment = alignments.get(&brush).copied();
                let run = glyph_run.run();
                let font = run.font();
                let coordinates: Vec<i16> = run
                    .normalized_coords()
                    .iter()
                    .map(|coord| coord.to_bits())
                    .collect();
                let skew_deg = run.synthesis().skew().unwrap_or(0.0);
                let skew = skew_bits(run.synthesis().skew());
                let font_id = (font.data.id(), font.index);
                let Some(mut run_rasterizer) = self.rasterizer.run(
                    &font.data,
                    font.index,
                    run.font_size(),
                    &coordinates,
                    skew_deg,
                ) else {
                    return Err(TextError::Font);
                };
                for glyph in glyph_run.positioned_glyphs() {
                    let id = u16::try_from(glyph.id).map_err(|_| TextError::Font)?;
                    let x = if cache {
                        ((glyph.x + f32::from(phase[0]) * 0.25) * 4.0).round() * 0.25
                    } else {
                        glyph.x
                    };
                    let y = if cache {
                        ((glyph.y + f32::from(phase[1]) * 0.25) * 4.0).round() * 0.25
                    } else {
                        glyph.y
                    };
                    let key = cache.then(|| PhaseGlyphKey {
                        font: font_id,
                        size: run.font_size().to_bits(),
                        coordinates: coordinates.clone(),
                        skew,
                        glyph: id,
                        phase: [
                            ((x - x.floor()) * 4.0).round() as u8 % 4,
                            ((y - y.floor()) * 4.0).round() as u8 % 4,
                        ],
                    });
                    let cached = key.as_ref().and_then(|key| self.phase_glyphs.get(key));
                    let offset = swash::zeno::Vector::new(
                        x - x.floor(),
                        // Outline offset points upward in Y; destination
                        // coordinates point downward.
                        -(y - y.floor()),
                    );
                    let cached = if let Some(cached) = cached {
                        Some(cached)
                    } else if pass == RasterPass::Bounds {
                        run_rasterizer
                            .placement(id, offset)
                            .map(|image| CachedGlyph {
                                image: Arc::new(image),
                            })
                    } else {
                        run_rasterizer.render(id, offset).map(|image| CachedGlyph {
                            image: Arc::new(image),
                        })
                    };
                    let Some(cached) = cached else {
                        continue;
                    }; // No image at all has no ink either.
                    let image = &cached.image;
                    if let Some(key) = key
                        && !self.phase_glyphs.contains_key(&key)
                    {
                        self.phase_glyphs
                            .insert(key, cached.clone(), image.data.len());
                    }
                    // An alpha raster has one byte per pixel, rendered or not.
                    let glyph_bytes = (image.placement.width as usize)
                        .checked_mul(image.placement.height as usize)
                        .ok_or(TextError::TooLarge(TextLimit::Coverage))?;
                    raster_bytes = raster_bytes
                        .checked_add(glyph_bytes)
                        .ok_or(TextError::TooLarge(TextLimit::Coverage))?;
                    if raster_bytes > RASTER_BYTES {
                        return Err(TextError::TooLarge(TextLimit::Coverage));
                    }
                    // A zero-area raster, such as a space's, has no coverage and
                    // places nothing: it neither aligns nor extends the bounds.
                    // Its cache entry above stays, so the phase path does not
                    // render it again on the next line miss.
                    if image.placement.width == 0 || image.placement.height == 0 {
                        continue;
                    }
                    let x = x.floor() as i64 + i64::from(image.placement.left);
                    let mut y = y.floor() as i64 - i64::from(image.placement.top);
                    if let Some(alignment) = alignment {
                        let [center, line_top, line_bottom] = alignment.map(f32::from_bits);
                        // A phase can change the raster bounds by one pixel.
                        // Align against the unphased icon, then compensate for
                        // the new top bearing so it stays with neighboring text.
                        let unphased = (cache && phase[1] != 0)
                            .then(|| {
                                run_rasterizer.render(
                                    id,
                                    swash::zeno::Vector::new(
                                        glyph.x - glyph.x.floor(),
                                        -(glyph.y - glyph.y.floor()),
                                    ),
                                )
                            })
                            .flatten();
                        if let Some(reference) = &unphased {
                            raster_bytes = raster_bytes
                                .checked_add(reference.data.len())
                                .ok_or(TextError::TooLarge(TextLimit::Coverage))?;
                            if raster_bytes > RASTER_BYTES {
                                return Err(TextError::TooLarge(TextLimit::Coverage));
                            }
                        }
                        // An outline absent at zero phase keeps the ordinary
                        // bounds-based alignment of the available raster.
                        let reference = unphased.as_ref().unwrap_or(image);
                        let height = reference.placement.height as f32;
                        // Keep ink inside the existing line box. Unusually large
                        // custom glyphs retain their baseline if they cannot fit.
                        let min = line_top.ceil();
                        let max = (line_bottom - height).floor();
                        if min <= max {
                            y = (center - height * 0.5).round().clamp(min, max) as i64
                                + i64::from(reference.placement.top)
                                - i64::from(image.placement.top);
                        }
                    }
                    let glyph = PlacedGlyph {
                        x,
                        y,
                        image: cached.image,
                        brush,
                    };
                    left = left.min(glyph.x);
                    top = top.min(glyph.y);
                    right = right.max(glyph.right());
                    bottom = bottom.max(glyph.bottom());
                    if right - left > MAX_SIDE || bottom - top > MAX_SIDE {
                        return Err(TextError::TooLarge(TextLimit::RasterSide));
                    }
                    if (right - left) * (bottom - top) > MaskImage::MAX_PIXELS as i64 {
                        return Err(TextError::TooLarge(TextLimit::Coverage));
                    }
                    glyphs.push(glyph);
                }
            }
        }
        Ok((glyphs, [left, top, right, bottom]))
    }

    /// The composited coverage of `layout`, rendered on first use and then
    /// shared by every clone of it and every layout of the same signature.
    ///
    /// # Errors
    /// `Font` or `TooLarge` as preparation would have returned them, which
    /// cannot happen for a layout this service prepared.
    fn coverage(&mut self, layout: &TextLayout) -> Result<Arc<[MaskPart]>, TextError> {
        if let Some(parts) = layout.parts.0.get() {
            return Ok(parts.clone());
        }
        let (glyphs, bounds) =
            self.rasterize_glyphs(&layout.shaped, &layout.signature, RasterPass::Coverage)?;
        debug_assert_eq!(
            decorations::extend_bounds(bounds, &layout.decorations),
            Ok(layout.canvas),
            "rendered placements match measured ones"
        );
        let parts: Arc<[MaskPart]> = composite(&glyphs, layout.canvas, layout.scale)?.into();
        Ok(layout.parts.0.get_or_init(|| parts).clone())
    }
    fn phase_parts(
        &mut self,
        layout: &TextLayout,
        phase: [u8; 2],
    ) -> Result<Arc<[MaskPart]>, TextError> {
        let line_key = PhaseLineKey {
            signature: layout.signature.clone(),
            scale: layout.scale.to_bits(),
            phase,
            canvas_origin: [layout.canvas[0], layout.canvas[1]],
        };
        if let Some(parts) = self.phase_lines.get(&line_key) {
            return Ok(parts);
        }
        let (glyphs, bounds) =
            self.rasterize_glyphs(&layout.shaped, &layout.signature, RasterPass::Phase(phase))?;
        let original_left = layout.canvas[0];
        let original_top = layout.canvas[1];
        let mut parts = composite(&glyphs, bounds, layout.scale)?;
        let dx_px = bounds[0] - original_left;
        let dy_px = bounds[1] - original_top;
        let dx = dx_px as f32 / layout.scale;
        let dy = dy_px as f32 / layout.scale;
        for part in &mut parts {
            part.offset[0] += dx;
            part.offset[1] += dy;
            part.offset_px[0] += dx_px;
            part.offset_px[1] += dy_px;
        }
        let bytes = parts
            .iter()
            .map(|part| part.image.pixels().len() + size_of::<MaskPart>())
            .sum::<usize>();
        let parts: Arc<[MaskPart]> = parts.into();
        self.phase_lines.insert(line_key, parts.clone(), bytes);
        Ok(parts)
    }
}

/// One rendered glyph with its top-left corner at a physical canvas pixel.
struct PlacedGlyph {
    x: i64,
    y: i64,
    image: Arc<raster::GlyphRaster>,
    brush: usize,
}
impl PlacedGlyph {
    fn right(&self) -> i64 {
        self.x + i64::from(self.image.placement.width)
    }
    fn bottom(&self) -> i64 {
        self.y + i64::from(self.image.placement.height)
    }
}

/// What decides a layout's coverage: its canvas and every positioned glyph, with
/// the alignment target of each icon run. Equal signatures rasterize equally.
///
/// Hidden tab runs have no coverage and are left out entirely, so a tab never
/// shares a signature with a missing character that shapes to the same glyph.
/// They still count as text when an icon looks for its nearest text run.
fn raster_signature(
    resolved: &Resolved,
    layout: &parley::Layout<TextBrush>,
    canvas: [i64; 2],
) -> RasterSignature {
    let is_icon = |brush: TextBrush| match brush {
        TextBrush::Color(index) => resolved.icon_brushes[index],
        TextBrush::HiddenTab => false,
    };
    let mut line_top = 0.0;
    RasterSignature {
        canvas,
        runs: layout
            .lines()
            .flat_map(|line| {
                let line_start = line_top;
                line_top += line.metrics().line_height;
                let line_end = line_top;
                let runs: Vec<_> = line
                    .items()
                    .filter_map(|item| {
                        if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                            Some(run)
                        } else {
                            None
                        }
                    })
                    .collect();
                runs.iter()
                    .enumerate()
                    .filter_map(|(index, glyph_run)| {
                        let run = glyph_run.run();
                        let TextBrush::Color(brush) = glyph_run.style().brush else {
                            return None;
                        };
                        let alignment = resolved.icon_brushes[brush].then(|| {
                            // Use the nearest text run on this visual line, including
                            // its actual fallback font and size. Keep icons inside the
                            // nominal line box, without extra icon-font leading.
                            runs.iter()
                                .enumerate()
                                .filter(|(_, other)| !is_icon(other.style().brush))
                                .min_by_key(|(other, _)| index.abs_diff(*other))
                                .map(|(_, other)| {
                                    let metrics = other.run().font_metrics();
                                    let cap = metrics
                                        .cap_height
                                        .filter(|h| h.is_finite() && *h > 0.0)
                                        .unwrap_or(other.run().font_size() * 0.7);
                                    [other.baseline() - cap * 0.5, line_start, line_end]
                                        .map(f32::to_bits)
                                })
                                .unwrap_or_else(|| {
                                    [(line_start + line_end) * 0.5, line_start, line_end]
                                        .map(f32::to_bits)
                                })
                        });
                        Some(RasterRun {
                            font: (run.font().data.id(), run.font().index),
                            brush,
                            alignment,
                            size: run.font_size().to_bits(),
                            coordinates: run
                                .normalized_coords()
                                .iter()
                                .map(|coord| coord.to_bits())
                                .collect(),
                            skew: skew_bits(run.synthesis().skew()),
                            glyphs: glyph_run
                                .positioned_glyphs()
                                .map(|glyph| (glyph.id, glyph.x.to_bits(), glyph.y.to_bits()))
                                .collect(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .collect(),
    }
}

/// The logical bounds of all ink relative to the canvas's top-left corner, or
/// `None` when no glyph has ink.
fn ink_bounds(glyphs: &[PlacedGlyph], canvas: [i64; 4], scale: f32) -> Option<[f32; 4]> {
    let [left, top, right, bottom] = canvas;
    if glyphs.is_empty() {
        return None;
    }
    let mut bounds = [right, bottom, left, top];
    for glyph in glyphs {
        bounds[0] = bounds[0].min(glyph.x);
        bounds[1] = bounds[1].min(glyph.y);
        bounds[2] = bounds[2].max(glyph.right());
        bounds[3] = bounds[3].max(glyph.bottom());
    }
    Some([
        (bounds[0] - left) as f32 / scale,
        (bounds[1] - top) as f32 / scale,
        (bounds[2] - left) as f32 / scale,
        (bounds[3] - top) as f32 / scale,
    ])
}

/// One composited coverage mask: a run of consecutive glyphs with one brush,
/// as a range of the placed glyphs, and the physical rectangle it covers.
struct CompositeRun {
    glyphs: std::ops::Range<usize>,
    rect: [i64; 4],
}
impl CompositeRun {
    fn width(&self) -> usize {
        (self.rect[2] - self.rect[0]) as usize
    }
    fn pixels(&self) -> usize {
        self.width() * (self.rect[3] - self.rect[1]) as usize
    }
}

/// The masks [`composite`] makes of `glyphs` in `canvas`, without their
/// pixels: one per run of consecutive glyphs with one brush, bounding the
/// run. A single run keeps the whole canvas, so plain text preserves its
/// layout geometry. Runs without area make no mask.
///
/// # Errors
/// `TooLarge(Coverage)` when the masks together exceed the raster limit.
fn composite_runs(
    glyphs: &[PlacedGlyph],
    canvas: [i64; 4],
) -> Result<Vec<CompositeRun>, TextError> {
    let [left, top, right, bottom] = canvas;
    let mut runs = Vec::new();
    let mut total = 0usize;
    let mut start = 0;
    for run in glyphs.chunk_by(|a, b| a.brush == b.brush) {
        let range = start..start + run.len();
        start = range.end;
        let (mut l, mut t, mut r, mut b) = (right, bottom, left, top);
        for glyph in run {
            l = l.min(glyph.x);
            t = t.min(glyph.y);
            r = r.max(glyph.right());
            b = b.max(glyph.bottom());
        }
        if run.len() == glyphs.len() {
            (l, t, r, b) = (left, top, right, bottom);
        }
        if r > l && b > t {
            let run = CompositeRun {
                glyphs: range,
                rect: [l, t, r, b],
            };
            total = total
                .checked_add(run.pixels())
                .ok_or(TextError::TooLarge(TextLimit::Coverage))?;
            if total > RASTER_BYTES {
                return Err(TextError::TooLarge(TextLimit::Coverage));
            }
            runs.push(run);
        }
    }
    Ok(runs)
}

/// Blends each run of consecutive glyphs with one brush into one coverage
/// mask, as [`composite_runs`] lays the masks out.
fn composite(
    glyphs: &[PlacedGlyph],
    canvas: [i64; 4],
    scale: f32,
) -> Result<Vec<MaskPart>, TextError> {
    let [left, top, ..] = canvas;
    let mut parts = Vec::new();
    for run in composite_runs(glyphs, canvas)? {
        let [l, t, ..] = run.rect;
        let w = run.width();
        let mut pixels = vec![0u8; run.pixels()];
        let brush = glyphs[run.glyphs.start].brush;
        for glyph in &glyphs[run.glyphs.clone()] {
            let gw = glyph.image.placement.width as usize;
            if gw == 0 {
                continue;
            }
            for (index, coverage) in glyph.image.data.iter().copied().enumerate() {
                let px = (glyph.x - l) as usize + index % gw;
                let py = (glyph.y - t) as usize + index / gw;
                let dest = pixels.get_mut(py * w + px).ok_or(TextError::Geometry)?;
                *dest = (u16::from(coverage)
                    + (u16::from(*dest) * (255 - u16::from(coverage)) + 127) / 255)
                    as u8;
            }
        }
        parts.push(MaskPart {
            image: MaskImage::new(w as u32, (run.rect[3] - t) as u32, pixels)
                .map_err(|_| TextError::TooLarge(TextLimit::Coverage))?,
            offset: [(l - left) as f32 / scale, (t - top) as f32 / scale],
            offset_px: [l - left, t - top],
            brush,
        });
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn image(layout: &TextLayout) -> &MaskImage {
        &layout.parts.first().unwrap().image
    }

    #[test]
    fn phase_cache_reuses_visible_rows_across_vertical_scroll_phases()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut service = TextService::new()?;
        let layouts = (0..60)
            .map(|row| {
                service.prepare(
                    &format!("Hamburgefonts 0123456789 — Il1 O0 row {row}"),
                    None,
                    0.9,
                    TextStyle::Body,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut warmed = Vec::new();
        for y_phase in 0..4 {
            for layout in &layouts {
                warmed.push(service.phase_parts(layout, [0, y_phase])?);
            }
        }
        for y_phase in 0..4 {
            for (row, layout) in layouts.iter().enumerate() {
                let cached = service.phase_parts(layout, [0, y_phase])?;
                assert!(Arc::ptr_eq(&cached, &warmed[y_phase as usize * 60 + row]));
            }
        }
        assert!(service.phase_lines.bytes <= CACHE_BYTES);
        Ok(())
    }

    #[test]
    #[ignore = "opt-in release-profile measurement of phase-cache reuse"]
    fn phase_cache_scroll_profile() -> Result<(), Box<dyn std::error::Error>> {
        use std::time::{Duration, Instant};

        for scale in [0.75, 0.9, 1.25] {
            for rows in [20, 60, 100] {
                for (motion, phases) in [("vertical", 4usize), ("two-axis", 16usize)] {
                    let mut service = TextService::new()?;
                    let layouts = (0..rows)
                        .map(|row| {
                            service.prepare(
                                &format!("Hamburgefonts 0123456789 — Il1 O0 row {row}"),
                                None,
                                scale,
                                TextStyle::Body,
                            )
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut samples = Vec::with_capacity(32);
                    let mut hits = 0usize;
                    let mut misses = 0usize;
                    let mut evictions = 0usize;
                    let mut peak_line_bytes = 0usize;
                    let mut peak_glyph_bytes = 0usize;
                    for frame in 0..(phases + 32) {
                        let step = frame % phases;
                        let phase = if phases == 4 {
                            [0, step as u8]
                        } else {
                            [(step % 4) as u8, (step / 4) as u8]
                        };
                        let start = Instant::now();
                        for layout in &layouts {
                            let key = PhaseLineKey {
                                signature: layout.signature.clone(),
                                scale: layout.scale.to_bits(),
                                phase,
                                canvas_origin: [layout.canvas[0], layout.canvas[1]],
                            };
                            let hit = service.phase_lines.contains_key(&key);
                            let before = service.phase_lines.len();
                            let parts = service.phase_parts(layout, phase)?;
                            std::hint::black_box(parts);
                            if frame >= phases {
                                if hit {
                                    hits += 1;
                                } else {
                                    misses += 1;
                                    if service.phase_lines.contains_key(&key) {
                                        evictions += before + 1 - service.phase_lines.len();
                                    }
                                }
                            }
                        }
                        if frame >= phases {
                            samples.push(start.elapsed());
                        }
                        peak_line_bytes = peak_line_bytes.max(service.phase_lines.bytes);
                        peak_glyph_bytes = peak_glyph_bytes.max(service.phase_glyphs.bytes);
                        assert!(service.phase_lines.bytes <= CACHE_BYTES);
                        assert!(service.phase_glyphs.bytes <= CACHE_BYTES);
                        assert!(service.phase_lines.len() <= PHASE_LINE_ENTRIES);
                        assert!(service.phase_glyphs.len() <= 4096);
                    }
                    samples.sort_unstable();
                    let percentile =
                        |rank: usize| -> Duration { samples[(samples.len() - 1) * rank / 100] };
                    println!(
                        "phase cache scale={scale:.2} rows={rows} motion={motion}: hit={hits} miss={misses} evict={evictions}, line={peak_line_bytes} B/{} entries, glyph={peak_glyph_bytes} B/{} entries, update median/p95={}/{} us",
                        service.phase_lines.len(),
                        service.phase_glyphs.len(),
                        percentile(50).as_micros(),
                        percentile(95).as_micros(),
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn width_changes_reuse_identical_rasters_but_reflow_matches_fresh_preparation() {
        let mut service = TextService::new().unwrap();
        for scale in [1.0, 1.25, 2.0] {
            for style in [TextStyle::Body, TextStyle::Monospace] {
                let first = service
                    .prepare("Count: 42", Some(180.0), scale, style)
                    .unwrap();
                let wider = service
                    .prepare("Count: 42", Some(220.0), scale, style)
                    .unwrap();
                assert_eq!(
                    image(&first).pixels().as_ptr(),
                    image(&wider).pixels().as_ptr()
                );
                for text in [
                    "A longer label with several words",
                    "Åäö e\u{301} ffi",
                    "abc אבג 123",
                    "אבג 123",
                    "a\n\nb  ",
                    "",
                ] {
                    let mut fresh = TextService::new().unwrap();
                    for width in [220.0, 80.0, 81.0, 20.0, 0.0, 180.0] {
                        let actual = service.prepare(text, Some(width), scale, style).unwrap();
                        // Empty the comparison cache so equivalence cannot mask stale reuse.
                        fresh.cache.clear();
                        let expected = fresh.prepare(text, Some(width), scale, style).unwrap();
                        assert_eq!(actual.size(), expected.size());
                        assert_eq!(
                            actual.parts.first().map(|p| &p.image).map(|i| (
                                i.width(),
                                i.height(),
                                i.pixels()
                            )),
                            expected.parts.first().map(|p| &p.image).map(|i| (
                                i.width(),
                                i.height(),
                                i.pixels()
                            ))
                        );
                    }
                }
                let narrow = service
                    .prepare("Count: 42", Some(30.0), scale, style)
                    .unwrap();
                assert!(narrow.size().height() > first.size().height());
            }
        }
    }
    #[test]
    fn sizes_above_the_raster_limit_lower_the_scale_instead_of_failing() {
        let mut service = TextService::new().unwrap();
        let reads = Cell::new(0);
        // A plain 200-pixel label at scale 2 rasterizes at 256 pixels.
        let plain = service
            .prepare_plain(
                "Aa",
                TextRequest::new(TextStyle::Body, 200.0, &reads).scale(2.0),
            )
            .unwrap();
        assert_eq!(plain.scale, (MAX_FONT_PIXELS / 200.0) as f32);
        let limit = service
            .prepare_plain(
                "Aa",
                TextRequest::new(TextStyle::Body, 128.0, &reads).scale(2.0),
            )
            .unwrap();
        assert_eq!(limit.scale, 2.0, "exactly at the limit keeps the scale");
        // The largest rich span decides, even when the style's size is small.
        let content = RichText::new()
            .text("a")
            .span(TextSpan::new("B").size(crate::Length::new(400.0).unwrap()));
        let rich = service
            .prepare_rich(
                &content,
                TextRequest::new(TextStyle::Body, 14.0, &reads).scale(1.0),
            )
            .unwrap();
        assert_eq!(rich.scale, (MAX_FONT_PIXELS / 400.0) as f32);
        // Logical size tracks the text, not its raster: about 400 * 1.4 tall.
        assert!(
            (rich.size().height() - 560.0).abs() < 60.0,
            "{:?}",
            rich.size()
        );
        let again = service
            .prepare_rich(
                &content,
                TextRequest::new(TextStyle::Body, 14.0, &reads).scale(3.0),
            )
            .unwrap();
        assert!(
            Arc::ptr_eq(&rich.parts, &again.parts),
            "scales above the limit share one preparation"
        );
    }
    #[test]
    fn cache_budget_and_entry_limit_include_owned_metadata() {
        let mut service = TextService::new().unwrap();
        let live = service
            .prepare("Keep alive", Some(180.0), 1.0, TextStyle::Body)
            .unwrap();
        let pixels = image(&live).pixels().to_vec();
        for index in 0..prepared::TEXT_ENTRIES + 12 {
            service
                .prepare(&format!("Label {index}"), Some(180.0), 1.0, TextStyle::Body)
                .unwrap();
            assert!(service.cache.len() <= prepared::TEXT_ENTRIES);
            assert!(service.cache.bytes() <= CACHE_BYTES);
            assert_eq!(
                service.cache.bytes(),
                service.cache.iter().map(|entry| entry.bytes).sum()
            );
        }
        assert!(
            !service
                .cache
                .iter()
                .any(|entry| entry.key.resolved.text == "Keep alive")
        );
        assert_eq!(image(&live).pixels(), pixels);
    }
    #[test]
    fn a_working_set_above_the_old_entry_limit_keeps_hitting() {
        let mut service = TextService::new().unwrap();
        let labels: Vec<_> = (0..1000)
            .map(|index| format!("Control {index:04}"))
            .collect();
        // Three measure passes interleaved over every label, as a wrap of a
        // thousand checkboxes measures them.
        for _ in 0..3 {
            for label in &labels {
                service
                    .prepare(label, Some(180.0), 1.0, TextStyle::Body)
                    .unwrap();
            }
        }
        assert_eq!(service.shapings.get(), labels.len());
    }
    #[test]
    fn measured_text_renders_its_coverage_only_when_painted() {
        let mut lazy = TextService::new().unwrap();
        lazy.eager_coverage = false;
        let mut eager = TextService::new().unwrap();
        for scale in [1.0, 1.5] {
            let layout = lazy
                .prepare("Lazy coverage", Some(180.0), scale, TextStyle::Body)
                .unwrap();
            assert!(layout.parts.0.get().is_none(), "measuring renders nothing");
            let expected = eager
                .prepare("Lazy coverage", Some(180.0), scale, TextStyle::Body)
                .unwrap();
            assert_eq!(layout.size(), expected.size());
            assert_eq!(layout.ink, expected.ink);
            assert_eq!(layout.coverage_bytes, expected.coverage_bytes);
            let parts = lazy.coverage(&layout).unwrap();
            assert_eq!(parts.len(), expected.parts.len());
            for (part, expected) in parts.iter().zip(expected.parts.iter()) {
                assert_eq!(part.image, expected.image);
                assert_eq!(part.offset, expected.offset);
            }
            let again = lazy
                .prepare("Lazy coverage", Some(180.0), scale, TextStyle::Body)
                .unwrap();
            assert!(
                Arc::ptr_eq(&lazy.coverage(&again).unwrap(), &parts),
                "the cached layout shares the rendered coverage"
            );
        }
    }
    #[test]
    fn measured_placements_equal_rendered_placements() {
        let mut service = TextService::new().unwrap();
        let reads = Cell::new(0);
        let texts = [
            "Hamburgefonts 0123456789 — Il1 O0 ,.;:!?'\"()[]{}",
            "abc אבג 123 ﻼ",
            "WAVE fi fl ffi Tj Ty Yo",
            "jgpqy ÅÄÖ åäö ß Ñ ç",
        ];
        for style in [TextStyle::Body, TextStyle::Heading, TextStyle::Monospace] {
            for scale in [0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
                for text in texts {
                    let content = RichText::new()
                        .icon(Icon::Close)
                        .gap()
                        .text(text)
                        .icon(Icon::Settings);
                    for content in [RichText::from(text), content] {
                        let request = TextRequest::new(style, style.pixels(), &reads)
                            .width(Some(160.0))
                            .scale(scale)
                            .inline(16.0, 6.0);
                        let resolved = service.resolve(&content, request).unwrap();
                        let key = Key {
                            resolved,
                            width: Some(160.0),
                            scale,
                            fallback_generation: service.registry.fallback_generation(),
                        };
                        let mut budget = fallback::FallbackBudget::new();
                        let (layout, _) = service.build_layout(&key, &mut budget).unwrap();
                        let canvas = [layout.width().ceil() as i64, layout.height().ceil() as i64];
                        let signature = raster_signature(&key.resolved, &layout, canvas);
                        let (measured, measured_bounds) = service
                            .rasterize_glyphs(&layout, &signature, RasterPass::Bounds)
                            .unwrap();
                        let (rendered, rendered_bounds) = service
                            .rasterize_glyphs(&layout, &signature, RasterPass::Coverage)
                            .unwrap();
                        let context = format!("{text:?} {style:?} at {scale}");
                        assert_eq!(measured_bounds, rendered_bounds, "{context}");
                        assert_eq!(measured.len(), rendered.len(), "{context}");
                        for (m, r) in measured.iter().zip(&rendered) {
                            assert_eq!((m.x, m.y, m.brush), (r.x, r.y, r.brush), "{context}");
                            let place = |g: &PlacedGlyph| {
                                let p = g.image.placement;
                                (p.left, p.top, p.width, p.height)
                            };
                            assert_eq!(place(m), place(r), "{context}");
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn a_hit_refreshes_the_entry_before_eviction() {
        let mut service = TextService::new().unwrap();
        service
            .prepare("Keep alive", None, 1.0, TextStyle::Body)
            .unwrap();
        for index in 0..prepared::TEXT_ENTRIES + 12 {
            service
                .prepare("Keep alive", None, 1.0, TextStyle::Body)
                .unwrap();
            service
                .prepare(&format!("Label {index}"), None, 1.0, TextStyle::Body)
                .unwrap();
        }
        assert!(
            service
                .cache
                .iter()
                .any(|entry| entry.key.resolved.text == "Keep alive"),
            "the most recently used entry survives eviction"
        );
        assert!(
            !service
                .cache
                .iter()
                .any(|entry| entry.key.resolved.text == "Label 0"),
            "the least recently used entry is evicted"
        );
    }
}

#[cfg(test)]
mod rich_tests {
    use super::*;
    fn rich(
        service: &mut TextService,
        content: &RichText,
        width: Option<f32>,
        scale: f64,
    ) -> TextLayout {
        service
            .prepare_rich(
                content,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0))
                    .width(width)
                    .scale(scale)
                    .inline(16.0, 6.0),
            )
            .unwrap()
    }
    fn ink_center(part: &MaskPart, scale: f32) -> f32 {
        let width = part.image.width() as usize;
        let rows: Vec<_> = part
            .image
            .pixels()
            .chunks(width)
            .enumerate()
            .filter(|(_, row)| row.iter().any(|p| *p != 0))
            .map(|(y, _)| y)
            .collect();
        part.offset[1] * scale + (rows[0] + rows[rows.len() - 1] + 1) as f32 * 0.5
    }

    #[test]
    fn plain_cache_hits_skip_resolution_and_recollect_current_font_roles() {
        for caption in ["Cache me", ""] {
            let mut service = TextService::new().unwrap();
            let content = RichText::from(caption);
            let first = rich(&mut service, &content, None, 1.0);
            let resolutions = service.resolutions.get();
            let reads = Cell::new(0);
            let second = service
                .prepare_rich(
                    &content,
                    TextRequest::new(TextStyle::Heading, 14.0, &reads).inline(16.0, 6.0),
                )
                .unwrap();
            assert_eq!(reads.get(), FontRole::Heading.mask());
            assert_eq!(service.resolutions.get(), resolutions);
            assert!(Arc::ptr_eq(&first.parts, &second.parts));
            let plain = service
                .prepare(caption, None, 1.0, TextStyle::Body)
                .unwrap();
            assert!(Arc::ptr_eq(&first.parts, &plain.parts));
            assert_eq!(service.resolutions.get(), resolutions);
            let mono = service
                .registry
                .default_family_id(&mut service.fonts, FontRole::Monospace)
                .unwrap()
                .unwrap();
            service
                .registry
                .set_default(&mut service.fonts, FontRole::Body, Some(&mono))
                .unwrap();
            let changed = rich(&mut service, &content, None, 1.0);
            assert!(!Arc::ptr_eq(&first.parts, &changed.parts));
            service
                .registry
                .set_default(&mut service.fonts, FontRole::Body, None)
                .unwrap();
            let restored = rich(&mut service, &content, None, 1.0);
            assert!(Arc::ptr_eq(&first.parts, &restored.parts));
        }
    }

    #[test]
    fn named_span_style_replaces_both_slots_and_keeps_tint() {
        let mut service = TextService::new().unwrap();
        let mut other = TextService::new().unwrap();
        let foreign = other
            .registry
            .default_family_id(&mut other.fonts, FontRole::Body)
            .unwrap()
            .unwrap();
        let content = RichText::new()
            .span(
                TextSpan::new("")
                    .font_family(foreign)
                    .size(crate::Length::from(0))
                    .style(TextStyle::MonospaceMicro),
            )
            .span(
                TextSpan::new("abc")
                    .color_role(crate::ColorRole::Muted)
                    .style(TextStyle::Micro)
                    .font_role(FontRole::Heading),
            )
            .span(
                TextSpan::new("123")
                    .style(TextStyle::MonospaceMicro)
                    .size(crate::Length::from(19)),
            );
        let metrics = crate::ThemeMetrics::default();
        let (icon, gap, sizes) = content.metrics(|role| metrics.metric(role));
        assert_eq!(sizes, [(crate::MetricRole::MicroSize, 10.0)]);
        let reads = Cell::new(0);
        let runs = service
            .resolve(
                &content,
                TextRequest::new(TextStyle::Body, 14.0, &reads)
                    .inline(icon, gap)
                    .span_sizes(&sizes),
            )
            .unwrap();
        let mono = service
            .registry
            .peek_default_family_index(FontRole::Monospace)
            .unwrap();
        assert_eq!((runs.default_font, runs.default_size), (mono, 10.0));
        assert_eq!(
            (runs.spans[0].font, runs.spans[0].size),
            (
                service
                    .registry
                    .peek_default_family_index(FontRole::Heading)
                    .unwrap(),
                10.0
            )
        );
        assert_eq!(
            runs.colors[runs.spans[0].brush],
            TextColor::Role(crate::ColorRole::Muted)
        );
        assert_eq!((runs.spans[1].font, runs.spans[1].size), (mono, 19.0));
        assert_eq!(
            reads.get(),
            FontRole::Heading.mask() | FontRole::Monospace.mask()
        );
    }

    #[test]
    fn empty_styled_spans_keep_paragraph_defaults_and_validate_fonts() {
        let mut service = TextService::new().unwrap();
        let content = RichText::new()
            .span(TextSpan::new("").size(crate::Length::new(28.0).unwrap()))
            .icon(Icon::Add);
        let actual = rich(&mut service, &content, None, 1.0);
        let reads = Cell::new(0);
        let expected = service
            .prepare_rich(
                &RichText::new().icon(Icon::Add),
                TextRequest::new(TextStyle::Body, 28.0, &reads).inline(16.0, 6.0),
            )
            .unwrap();
        assert_eq!(actual.size(), expected.size());
        assert_eq!(actual.shaped.height(), expected.shaped.height());
        let mut other = TextService::new().unwrap();
        let foreign = other
            .registry
            .default_family_id(&mut other.fonts, FontRole::Body)
            .unwrap()
            .unwrap();
        let invalid = RichText::new()
            .icon(Icon::Add)
            .span(TextSpan::new("").font_family(foreign));
        assert!(matches!(
            service.prepare_rich(
                &invalid,
                TextRequest::new(TextStyle::Body, 14.0, &reads).inline(16.0, 6.0),
            ),
            Err(RuntimeError::Font(FontError::ForeignFont))
        ));
    }

    #[test]
    fn bundled_fonts_are_embedded_once_and_registered_by_role() {
        let service = TextService::new().unwrap();
        assert_eq!(
            service.registry.faces[service.registry.icon_face_id().index]
                .data
                .bytes()
                .as_ptr(),
            fonts::MATERIAL_ICONS.as_ptr()
        );
        for (role, expected) in [
            (FontRole::Body, pert_ui_noto::SANS),
            (FontRole::Heading, pert_ui_noto::SANS),
            (FontRole::Monospace, pert_ui_noto::SANS_MONO),
        ] {
            let family = service.registry.peek_default_family_index(role).unwrap();
            let face = service.registry.families[family].faces[0];
            assert_eq!(
                service.registry.faces[face].data.bytes().as_ptr(),
                expected.as_ptr()
            );
        }
    }

    #[test]
    fn collection_with_two_readable_faces_is_rejected_before_registration() {
        let font = pert_ui_noto::SANS;
        let mut bytes = b"ttcf\0\x01\0\0\0\0\0\x02\0\0\0\x14\0\0\0\x14".to_vec();
        bytes.extend_from_slice(font);
        let tables = u16::from_be_bytes([font[4], font[5]]) as usize;
        for index in 0..tables {
            let start = 20 + 12 + index * 16 + 8;
            let offset = u32::from_be_bytes(bytes[start..start + 4].try_into().unwrap());
            bytes[start..start + 4].copy_from_slice(&(offset + 20).to_be_bytes());
        }
        assert!(swash::FontRef::from_index(&bytes, 1).is_some());
        let mut service = TextService::new().unwrap();
        let before_faces = service.registry.faces.len();
        let before_families = service.registry.families.len();
        assert_eq!(
            service
                .registry
                .register(&mut service.fonts, FontData::from_owned(bytes)),
            Err(FontError::InvalidData)
        );
        assert_eq!(service.registry.faces.len(), before_faces);
        assert_eq!(service.registry.families.len(), before_families);
        assert!(
            service
                .prepare("Still usable", None, 1.0, TextStyle::Body)
                .is_ok()
        );
    }

    #[test]
    fn wrapped_bidi_icons_use_their_own_alignment_and_reuse_coverage() {
        let content = RichText::new()
            .icon(Icon::Close)
            .gap()
            .text("ABC אבג ")
            .icon(Icon::Save)
            .gap()
            .text("דהו XYZ ")
            .icon(Icon::Settings);
        for scale in [1.0, 1.25, 2.0] {
            let mut service = TextService::new().unwrap();
            let layout = rich(&mut service, &content, Some(90.0), scale);
            assert!(layout.shaped.lines().count() > 1);
            let signature = &service.cache.newest().unwrap().signature;
            for run in &signature.runs {
                if let Some([center, _, _]) = run.alignment {
                    let part = layout
                        .parts
                        .iter()
                        .find(|part| part.brush == run.brush)
                        .unwrap();
                    assert!((ink_center(part, scale as f32) - f32::from_bits(center)).abs() <= 1.0);
                }
            }
            let again = rich(&mut service, &content, Some(90.0), scale);
            assert!(Arc::ptr_eq(&layout.parts, &again.parts));
        }
    }

    #[test]
    fn inline_icon_ink_aligns_with_neighboring_text_at_each_scale_and_font() {
        for scale in [1.0, 1.25, 2.0] {
            let mut service = TextService::new().unwrap();
            for (role, bytes) in [
                (FontRole::Body, pert_ui_noto::SANS),
                (FontRole::Monospace, pert_ui_noto::SANS_MONO),
            ] {
                let family = service
                    .registry
                    .default_family_id(&mut service.fonts, role)
                    .unwrap()
                    .unwrap();
                let face = service
                    .registry
                    .register(&mut service.fonts, FontData::from_static(bytes))
                    .unwrap();
                let custom = service.registry.glyph(&face, 'A').unwrap();
                for icon in [
                    Icon::Settings.into(),
                    Icon::Power.into(),
                    Icon::ChevronDown.into(),
                    IconSource::Custom(custom),
                ] {
                    for trailing in [false, true] {
                        for size in [14.0, 22.0] {
                            let content = RichText::new().span(
                                TextSpan::new("HI")
                                    .font_family(family.clone())
                                    .size(crate::Length::new(size).unwrap()),
                            );
                            let content = if trailing {
                                content.trailing_icon(icon.clone())
                            } else {
                                content.leading_icon(icon.clone())
                            };
                            let layout = rich(&mut service, &content, Some(200.0), scale);
                            assert_eq!(layout.parts.len(), 2);
                            let delta = (ink_center(&layout.parts[0], scale as f32)
                                - ink_center(&layout.parts[1], scale as f32))
                            .abs();
                            assert!(
                                delta <= 1.0,
                                "ink center delta {delta}, scale {scale}, size {size}"
                            );
                            // Width-independent reuse retains the aligned pixels.
                            let wider = rich(&mut service, &content, Some(240.0), scale);
                            assert!(Arc::ptr_eq(&layout.parts, &wider.parts));
                        }
                    }
                }
            }
            let standalone = rich(
                &mut service,
                &RichText::new().icon(Icon::Settings),
                None,
                scale,
            );
            let material = service.registry.icon_face_id();
            let baseline = rich(
                &mut service,
                &RichText::new().span(
                    TextSpan::new("\u{e8b8}")
                        .font(material)
                        .size(crate::Length::new(16.0).unwrap()),
                ),
                None,
                scale,
            );
            let text = rich(&mut service, &RichText::from("HI"), None, scale);
            assert_eq!(standalone.size().height(), text.size().height());
            assert_eq!(standalone.size().width(), baseline.size().width());
            let ink_rows = |image: &MaskImage| {
                image
                    .pixels()
                    .chunks(image.width() as usize)
                    .filter(|row| row.iter().any(|alpha| *alpha != 0))
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                ink_rows(&standalone.parts[0].image),
                ink_rows(&baseline.parts[0].image)
            );
        }
    }

    #[test]
    fn segment_boundaries_preserve_clusters_bidi_and_wrapping() {
        for scale in [1.0, 1.25, 2.0] {
            for text in ["office e\u{301} אבג 123", "abc\n\nשלום", "Åäö café"] {
                let split = text
                    .chars()
                    .fold(RichText::new(), |t, ch| t.text(ch.to_string()));
                let mut service = TextService::new().unwrap();
                for width in [None, Some(200.0), Some(60.0), Some(10.0)] {
                    let plain = service
                        .prepare(text, width, scale, TextStyle::Body)
                        .unwrap();
                    let split = rich(&mut service, &split, width, scale);
                    assert_eq!(plain.size(), split.size());
                    let masks = |t: &TextLayout| {
                        t.parts
                            .iter()
                            .map(|p| (p.offset, p.image.clone()))
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(masks(&plain), masks(&split));
                    for index in 0..=text.len() {
                        assert_eq!(
                            crate::TextSelection::snapped(&plain, index, index).caret(&plain),
                            crate::TextSelection::snapped(&split, index, index).caret(&split)
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn all_builtin_icon_roles_exist_and_custom_font_names_do_not_alias() {
        let mut service = TextService::new().unwrap();
        let icon_face = service.registry.icon_face_id();
        for &role in crate::Icon::ALL {
            let _ = service
                .registry
                .glyph(&icon_face, role.character())
                .unwrap();
        }
        let first = service
            .registry
            .register(
                &mut service.fonts,
                FontData::from_static(pert_ui_noto::SANS),
            )
            .unwrap();
        let second = service
            .registry
            .register(
                &mut service.fonts,
                FontData::from_static(pert_ui_noto::SANS),
            )
            .unwrap();
        let a = rich(
            &mut service,
            &RichText::new().span(TextSpan::new("Test").font(first)),
            None,
            1.0,
        );
        let b = rich(
            &mut service,
            &RichText::new().span(TextSpan::new("Test").font(second)),
            None,
            1.0,
        );
        let font = |t: &TextLayout| {
            t.shaped
                .lines()
                .flat_map(|l| l.items())
                .find_map(|i| {
                    if let parley::PositionedLayoutItem::GlyphRun(r) = i {
                        Some(r.run().font().data.id())
                    } else {
                        None
                    }
                })
                .unwrap()
        };
        assert_ne!(font(&a), font(&b));
        assert_eq!(a.parts[0].image, b.parts[0].image);
    }
    #[test]
    fn text_fallback_uses_bundled_text_and_icon_sources_stay_exact() {
        let mut service = TextService::new().unwrap();
        let icon_font = service.registry.icon_face_id();
        let normal = service.prepare("ΩЖ", None, 1.0, TextStyle::Body).unwrap();
        let fallback = rich(
            &mut service,
            &RichText::new().span(TextSpan::new("ΩЖ").font(icon_font)),
            None,
            1.0,
        );
        assert_eq!(normal.size(), fallback.size());
        // Parley's line boxes can place the same fallback glyph ink at a
        // different baseline when the requested family changes. The actual
        // glyph coverage must still come from the bundled text font.
        let ink_rows = |image: &MaskImage| {
            image
                .pixels()
                .chunks(image.width() as usize)
                .filter(|row| row.iter().any(|alpha| *alpha != 0))
                .flatten()
                .copied()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            normal.parts[0].image.width(),
            fallback.parts[0].image.width()
        );
        assert_eq!(
            ink_rows(&normal.parts[0].image),
            ink_rows(&fallback.parts[0].image)
        );
        let body_face = service
            .registry
            .register(
                &mut service.fonts,
                FontData::from_static(pert_ui_noto::SANS),
            )
            .unwrap();
        let custom = service.registry.glyph(&body_face, 'A').unwrap();
        service
            .registry
            .set_icon(Icon::Close, Some(custom))
            .unwrap();
        let actual = rich(&mut service, &RichText::new().icon(Icon::Close), None, 1.0);
        assert!(!actual.parts.is_empty());
    }

    fn fit(
        service: &mut TextService,
        text: &str,
        width: f32,
        scale: f64,
        overflow: TextOverflow,
    ) -> FittedText {
        let reads = Cell::new(0);
        service
            .fit_plain(
                text,
                TextRequest::new(TextStyle::Body, 14.0, &reads).scale(scale),
                width,
                overflow,
            )
            .unwrap()
    }

    /// The grapheme cluster boundaries of `text`, including its end.
    fn cluster_bounds(text: &str) -> Vec<usize> {
        unicode_segmentation::UnicodeSegmentation::grapheme_indices(text, true)
            .map(|(index, _)| index)
            .chain([text.len()])
            .collect()
    }

    #[test]
    fn a_line_beyond_the_byte_limit_is_cut_on_its_own_cluster_boundaries() {
        let limit = crate::TextEditError::MAX_TEXT_BYTES;
        let budget = limit - fit::ELLIPSIS.len();
        // Exactly the limit is not cut; one byte more is.
        assert!(fit::bounded(&"a".repeat(limit), TextOverflow::Ellipsis).is_none());
        let (cut, bounds) = fit::bounded(&"a".repeat(limit + 1), TextOverflow::Ellipsis).unwrap();
        assert_eq!(cut.len(), budget);
        assert_eq!(bounds, cluster_bounds(&cut));
        // A line break ends the line before the limit applies.
        let broken = format!("short\n{}", "a".repeat(2 * limit));
        assert!(fit::bounded(&broken, TextOverflow::Ellipsis).is_none());
        // One cluster longer than the budget leaves nothing.
        let huge = format!("e{}", "\u{301}".repeat(limit));
        let (cut, bounds) = fit::bounded(&huge, TextOverflow::Ellipsis).unwrap();
        assert_eq!((cut.as_str(), bounds.as_slice()), ("", &[0][..]));
        assert_eq!(
            fit::candidate(&cut, &bounds, 0, TextOverflow::Ellipsis),
            fit::ELLIPSIS
        );
        // Regional-indicator flags and combining marks across both shares,
        // after an odd and an even number of leading indicators.
        for lead in ["", "\u{1F1F8}"] {
            let flags = "\u{1F1F8}\u{1F1EA}".repeat(limit / 8 + 1);
            let marks = "e\u{301}\u{302}".repeat(limit / 5 + 1);
            let text = format!("{lead}{flags} {marks}x{flags}");
            let whole = cluster_bounds(&text);
            for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
                let (cut, bounds) = fit::bounded(&text, overflow).unwrap();
                assert!(cut.len() <= budget, "{overflow:?}");
                assert_eq!(*bounds.last().unwrap(), cut.len());
                let count = bounds.len() - 1;
                let shown = fit::candidate(&cut, &bounds, count, overflow);
                assert!(shown.len() <= limit);
                let (head, tail) = shown.split_once(fit::ELLIPSIS).unwrap();
                assert!(text.starts_with(head) && text.ends_with(tail));
                assert!(whole.contains(&head.len()), "{overflow:?} head");
                assert!(
                    whole.contains(&(text.len() - tail.len())),
                    "{overflow:?} tail"
                );
                if overflow == TextOverflow::MiddleEllipsis {
                    // As many clusters from each end, and the ellipsis at the join.
                    let join = bounds.iter().position(|b| *b == head.len()).unwrap();
                    assert_eq!(join, count - join);
                    assert!(!tail.is_empty());
                } else {
                    assert!(tail.is_empty());
                }
            }
        }
    }

    #[test]
    fn the_cut_keeps_whole_source_clusters_at_each_share_boundary() {
        let limit = crate::TextEditError::MAX_TEXT_BYTES;
        let budget = limit - fit::ELLIPSIS.len();
        let filler = "x".repeat(limit);
        // A combining sequence across the end of the head's share is left out.
        let text = format!("{}e\u{301}\u{302}{filler}", "a".repeat(budget - 2));
        let (cut, _) = fit::bounded(&text, TextOverflow::Ellipsis).unwrap();
        assert_eq!(cut, "a".repeat(budget - 2));
        // Middle: the head's share is budget - budget / 2 bytes, the tail's
        // budget / 2. Whitespace beside the join is trimmed by the cluster
        // boundaries; the kept counts are equal.
        let (head, tail) = (budget - budget / 2, budget / 2);
        let text = format!("{} {filler} {}", "h".repeat(head - 1), "t".repeat(tail - 1));
        let (cut, bounds) = fit::bounded(&text, TextOverflow::MiddleEllipsis).unwrap();
        let count = bounds.len() - 1;
        assert_eq!(count % 2, 0);
        let shown = fit::candidate(&cut, &bounds, count, TextOverflow::MiddleEllipsis);
        let (start, end) = shown.split_once(fit::ELLIPSIS).unwrap();
        assert!(
            !start.ends_with(' ') && !end.starts_with(' '),
            "{:?}",
            &shown[..8]
        );
        assert!(start.chars().all(|c| c == 'h') && end.chars().all(|c| c == 't'));
        // Fewer kept clusters come from both ends, on source boundaries.
        for kept in [1, 2, 7, count / 3] {
            let shown = fit::candidate(&cut, &bounds, kept, TextOverflow::MiddleEllipsis);
            let (start, end) = shown.split_once(fit::ELLIPSIS).unwrap();
            assert!(text.starts_with(start) && text.ends_with(end), "{kept}");
        }
        // A tail run of regional indicators of either parity: pairs from the
        // run's start, so an odd run ends in a single indicator.
        for run in [3, 4, 2001, 2002] {
            let text = format!("{filler}x{}", "\u{1F1F8}".repeat(run));
            let whole = cluster_bounds(&text);
            let (cut, bounds) = fit::bounded(&text, TextOverflow::MiddleEllipsis).unwrap();
            let count = bounds.len() - 1;
            for kept in [count, count - 1, 2] {
                let shown = fit::candidate(&cut, &bounds, kept, TextOverflow::MiddleEllipsis);
                let (_, end) = shown.split_once(fit::ELLIPSIS).unwrap();
                assert!(text.ends_with(end));
                assert!(
                    whole.contains(&(text.len() - end.len())),
                    "run {run}, kept {kept}"
                );
            }
        }
        // One cluster longer than the budget on both sides leaves "…" alone.
        let huge = format!("e{}", "\u{301}".repeat(limit));
        let (cut, bounds) = fit::bounded(&huge, TextOverflow::MiddleEllipsis).unwrap();
        assert_eq!(
            fit::candidate(&cut, &bounds, 0, TextOverflow::MiddleEllipsis),
            fit::ELLIPSIS
        );
    }

    #[test]
    fn a_line_at_the_limit_is_truncated_within_it() {
        // Not cut by the bound, but no candidate with its ellipsis may pass
        // the byte limit either: zero-width clusters fit any width.
        let mut service = TextService::new().unwrap();
        let limit = crate::TextEditError::MAX_TEXT_BYTES;
        for text in [
            format!("{}a\n", "\u{200B}".repeat(limit / 3)),
            format!("{}a", "\u{200B}".repeat(limit / 3)),
            format!("{}\n", "\u{200B}".repeat(limit / 3 - 1)),
        ] {
            for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
                let fitted = fit(&mut service, &text, 120.0, 1.0, overflow);
                if let Some(shown) = fitted.shown() {
                    assert!(shown.len() <= limit, "{overflow:?}");
                }
            }
        }
    }

    #[test]
    fn a_cut_line_is_fitted_with_its_ellipsis_and_never_shaped_whole() {
        let mut service = TextService::new().unwrap();
        let limit = crate::TextEditError::MAX_TEXT_BYTES;
        // A long log line, and zero-width clusters whose whole cut would fit
        // the width: the ellipsis shows either way.
        let words = "word ".repeat(200_000);
        let invisible = "\u{200B}".repeat(20_000);
        for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
            for text in [&words, &invisible] {
                let fitted = fit(&mut service, text, 120.0, 1.0, overflow);
                let shown = fitted.shown().expect("cut text is truncated");
                assert!(shown.contains(fit::ELLIPSIS));
                assert!(shown.len() <= limit);
            }
        }
        assert!(service.longest_shaped.get() <= limit);
        // A cut and an ordinary text of the same bytes keep separate entries,
        // warm or cold: the ordinary one fits whole at the same width.
        let (cut, _) = fit::bounded(&invisible, TextOverflow::Ellipsis).unwrap();
        for _ in 0..2 {
            let ordinary = fit(&mut service, &cut, 120.0, 1.0, TextOverflow::Ellipsis);
            assert_eq!(ordinary.shown(), None);
            let again = fit(&mut service, &invisible, 120.0, 1.0, TextOverflow::Ellipsis);
            assert!(again.shown().is_some());
        }
    }

    #[test]
    fn ellipsis_fits_the_width_keeps_whole_graphemes_and_is_remembered() {
        let mut service = TextService::new().unwrap();
        let text = "Cafe\u{301} au lait with oat milk and e\u{301}clairs";
        for scale in [1.0, 1.5, 2.0] {
            for width in [40.0, 75.0, 120.0, 170.0] {
                for overflow in [TextOverflow::Ellipsis, TextOverflow::MiddleEllipsis] {
                    let fitted = fit(&mut service, text, width, scale, overflow);
                    let shown = fitted.shown().expect("narrower than the text");
                    assert!(
                        fitted.layout().size().width() <= width,
                        "{shown:?} at {width}"
                    );
                    assert!(shown.contains(fit::ELLIPSIS));
                    // Every kept cluster is whole: removing the ellipsis leaves
                    // a prefix and a suffix of the text on cluster boundaries.
                    let (head, tail) = shown.split_once(fit::ELLIPSIS).unwrap();
                    assert!(text.starts_with(head) && text.ends_with(tail));
                    let boundaries: Vec<usize> =
                        unicode_segmentation::UnicodeSegmentation::grapheme_indices(text, true)
                            .map(|(index, _)| index)
                            .chain([text.len()])
                            .collect();
                    assert!(boundaries.contains(&head.len()));
                    assert!(boundaries.contains(&(text.len() - tail.len())));
                    if overflow == TextOverflow::Ellipsis {
                        assert!(tail.is_empty());
                    }
                }
            }
        }
        // A wider width keeps more text, and the whole text fits untouched.
        let narrow = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
        let wide = fit(&mut service, text, 160.0, 1.0, TextOverflow::Ellipsis);
        assert!(wide.shown().unwrap().len() > narrow.shown().unwrap().len());
        let whole = fit(&mut service, text, 2000.0, 1.0, TextOverflow::Ellipsis);
        assert!(!whole.is_truncated());
        // The same text, font, size, scale and width reuse the cut.
        let searches = service.fit_searches.get();
        let again = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
        assert_eq!(again.shown(), narrow.shown());
        assert_eq!(service.fit_searches.get(), searches);
        let _ = fit(&mut service, text, 81.0, 1.0, TextOverflow::Ellipsis);
        assert_eq!(service.fit_searches.get(), searches + 1);
    }

    fn fit_at(
        service: &mut TextService,
        text: &str,
        size: f32,
        width: f32,
        scale: f64,
    ) -> Result<FittedText, RuntimeError> {
        let reads = Cell::new(0);
        service.fit_plain(
            text,
            TextRequest::new(TextStyle::Body, size, &reads).scale(scale),
            width,
            TextOverflow::Ellipsis,
        )
    }

    #[test]
    fn a_fitting_ellipsis_text_is_shaped_once_and_then_not_at_all() {
        let mut service = TextService::new().unwrap();
        let text = "A short cell";
        let before = service.shapings.get();
        let first = fit(&mut service, text, 400.0, 1.0, TextOverflow::Ellipsis);
        assert!(!first.is_truncated());
        assert_eq!(service.shapings.get(), before + 1, "cold: shaped once");
        // Measure, arrange and repaint at the same width, and a narrower
        // width at which it still fits.
        for width in [400.0, 400.0, 400.0, 200.0] {
            let again = fit(&mut service, text, width, 1.0, TextOverflow::Ellipsis);
            assert!(!again.is_truncated());
            assert_eq!(again.layout().size(), first.layout().size());
        }
        assert_eq!(service.shapings.get(), before + 1, "warm: not shaped");
    }

    #[test]
    fn a_truncated_text_measures_the_whole_string_once() {
        let mut service = TextService::new().unwrap();
        let text = "A message far too long for its narrow table column";
        let first = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
        assert!(first.is_truncated());
        let shaped = service.shapings.get();
        for _ in 0..3 {
            let again = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
            assert_eq!(again.shown(), first.shown());
        }
        assert_eq!(service.shapings.get(), shaped, "the remembered cut answers");
    }

    #[test]
    fn cold_and_warm_fits_agree_around_the_advance_width() {
        let reads = Cell::new(0);
        let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
        let mut texts = vec!["Wide Words", "fff", "ƒjord"];
        // A text whose glyphs overhang their advance fits by advance and not
        // by ink at its advance width; the bundled font has some.
        let mut probe = TextService::new().unwrap();
        let overhanging = ["ƒ", "j", "f", "ʃ", "y", "Ψ"]
            .into_iter()
            .find(|text| {
                let mut budget = fallback::FallbackBudget::new();
                let advance = probe.plain_width(text, request, &mut budget).unwrap();
                probe.prepare_plain(text, request).unwrap().size().width() > advance
            })
            .expect("a glyph that overhangs its advance");
        texts.push(overhanging);
        for text in texts {
            let mut budget = fallback::FallbackBudget::new();
            let advance = TextService::new()
                .unwrap()
                .plain_width(text, request, &mut budget)
                .unwrap();
            for width in [advance - 0.5, advance, advance + 0.5] {
                let cold = fit(
                    &mut TextService::new().unwrap(),
                    text,
                    width,
                    1.0,
                    TextOverflow::Ellipsis,
                );
                let mut service = TextService::new().unwrap();
                service.prepare_plain(text, request).unwrap();
                let _ = fit(&mut service, text, width, 1.0, TextOverflow::Ellipsis);
                let warm = fit(&mut service, text, width, 1.0, TextOverflow::Ellipsis);
                assert_eq!(cold.shown(), warm.shown(), "{text:?} at {width}");
                assert_eq!(cold.layout().size(), warm.layout().size());
                // Font handles differ between services; the raster and the
                // positioned glyphs do not.
                let glyphs = |layout: &TextLayout| {
                    let signature = &layout.signature;
                    (
                        signature.canvas.to_vec(),
                        signature
                            .runs
                            .iter()
                            .map(|run| run.glyphs.clone())
                            .collect::<Vec<_>>(),
                    )
                };
                assert_eq!(glyphs(cold.layout()), glyphs(warm.layout()));
            }
        }
    }

    #[test]
    fn only_a_plain_unwrapped_entry_under_the_same_key_answers_the_width() {
        let reads = Cell::new(0);
        let text = "Cached text";
        // Wrapped and rich preparations of the same text do not answer it.
        let mut service = TextService::new().unwrap();
        let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
        service
            .prepare_plain(text, request.width(Some(500.0)))
            .unwrap();
        service
            .prepare_rich(
                &RichText::new().span(
                    TextSpan::new(text).color(Color::from_linear(1.0, 0.0, 0.0, 1.0).unwrap()),
                ),
                request,
            )
            .unwrap();
        // Entries with an icon or a gap after the same text neither.
        service
            .prepare_rich(
                &RichText::from(text).icon(Icon::Check),
                request.inline(16.0, 6.0),
            )
            .unwrap();
        service
            .prepare_rich(
                &RichText::from(text).gap().span(TextSpan::new("")),
                request.inline(16.0, 6.0),
            )
            .unwrap();
        let before = service.shapings.get();
        let _ = fit_at(&mut service, text, 14.0, 400.0, 1.0).unwrap();
        assert_eq!(service.shapings.get(), before + 1);
        // Another size or scale misses.
        let _ = fit_at(&mut service, text, 15.0, 400.0, 1.0).unwrap();
        let _ = fit_at(&mut service, text, 14.0, 400.0, 2.0).unwrap();
        assert_eq!(service.shapings.get(), before + 3);
        // Scales that reduce to the same effective scale hit: 200 px is
        // rasterized at 256 at both 2× and 3×.
        let _ = fit_at(&mut service, "Big", 200.0, 4000.0, 2.0).unwrap();
        let shaped = service.shapings.get();
        let _ = fit_at(&mut service, "Big", 200.0, 4000.0, 3.0).unwrap();
        assert_eq!(service.shapings.get(), shaped);
    }

    #[test]
    fn a_cache_hit_records_the_font_read_and_another_font_misses() {
        let mut service = TextService::new().unwrap();
        let text = "Read tracking";
        let _ = fit_at(&mut service, text, 14.0, 400.0, 1.0).unwrap();
        let reads = Cell::new(0);
        let before = service.shapings.get();
        let hit = service
            .fit_plain(
                text,
                TextRequest::new(TextStyle::Body, 14.0, &reads),
                400.0,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert!(!hit.is_truncated());
        assert_eq!(service.shapings.get(), before, "a hit");
        assert_ne!(reads.get() & FontRole::Body.mask(), 0);
        // The body role now resolves to the monospace font.
        let monospace = service
            .registry
            .default_family_id(&mut service.fonts, FontRole::Monospace)
            .unwrap()
            .unwrap();
        service
            .registry
            .set_default(&mut service.fonts, FontRole::Body, Some(&monospace))
            .unwrap();
        let _ = fit_at(&mut service, text, 14.0, 400.0, 1.0).unwrap();
        assert_eq!(service.shapings.get(), before + 1);
    }

    #[test]
    fn evicting_the_layout_or_the_cut_keeps_the_result() {
        let mut service = TextService::new().unwrap();
        let text = "A message far too long for its narrow table column";
        let first = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
        let searches = service.fit_searches.get();
        // Preparing other texts evicts the prepared candidate from the
        // bounded layout cache; the cut is still remembered.
        let reads = Cell::new(0);
        for index in 0..prepared::TEXT_ENTRIES + 2 {
            service
                .prepare_plain(
                    &format!("filler {index}"),
                    TextRequest::new(TextStyle::Body, 14.0, &reads),
                )
                .unwrap();
        }
        let shaped = service.shapings.get();
        let again = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
        assert_eq!(again.shown(), first.shown());
        assert_eq!(service.fit_searches.get(), searches, "no new search");
        assert_eq!(service.shapings.get(), shaped + 1, "the candidate again");
        // Fitting more texts than `FIT_MEMORY` forgets the cut; the search
        // finds it again.
        for index in 0..FIT_MEMORY {
            let _ = fit(
                &mut service,
                &format!("another long text that is cut, number {index}"),
                80.0,
                1.0,
                TextOverflow::Ellipsis,
            );
        }
        let searches = service.fit_searches.get();
        let again = fit(&mut service, text, 80.0, 1.0, TextOverflow::Ellipsis);
        assert_eq!(again.shown(), first.shown());
        assert_eq!(service.fit_searches.get(), searches + 1);
    }

    #[test]
    fn a_text_beyond_the_raster_limit_truncates_unless_the_cut_is_too() {
        let mut service = TextService::new().unwrap();
        let text = "W".repeat(1000);
        let reads = Cell::new(0);
        let request = TextRequest::new(TextStyle::Body, 14.0, &reads);
        let mut budget = fallback::FallbackBudget::new();
        assert!(service.plain_width(&text, request, &mut budget).unwrap() > MAX_SIDE as f32);
        let fitted = fit(&mut service, &text, 100.0, 1.0, TextOverflow::Ellipsis);
        assert!(fitted.is_truncated());
        assert_eq!(
            fit_at(&mut service, &text, 14.0, 9000.0, 1.0).err(),
            Some(RuntimeError::Text(TextError::TooLarge(
                TextLimit::RasterSide
            )))
        );
    }

    #[test]
    fn ellipsis_handles_line_breaks_tiny_widths_and_invalid_widths() {
        let mut service = TextService::new().unwrap();
        let broken = fit(
            &mut service,
            "First\nsecond",
            500.0,
            1.0,
            TextOverflow::Ellipsis,
        );
        assert_eq!(broken.shown(), Some("First\u{2026}"));
        let tiny = fit(
            &mut service,
            "Overflowing",
            1.0,
            1.0,
            TextOverflow::Ellipsis,
        );
        assert_eq!(tiny.shown(), Some("\u{2026}"));
        let wrapped = fit(&mut service, "Two words", 30.0, 1.0, TextOverflow::Wrap);
        assert!(!wrapped.is_truncated());
        let reads = Cell::new(0);
        for width in [f32::NAN, -1.0, f32::INFINITY] {
            assert!(
                service
                    .fit_plain(
                        "x",
                        TextRequest::new(TextStyle::Body, 14.0, &reads),
                        width,
                        TextOverflow::Ellipsis,
                    )
                    .is_err()
            );
        }
    }

    #[test]
    fn highlights_validate_boundaries_and_merge_ranges() {
        let text = "Reverb send";
        let content = RichText::highlighted(text, [7..11, 0..3, 2..6, 4..4]).unwrap();
        assert_eq!(content.plain_text(), text);
        let spans: Vec<_> = content
            .parts
            .iter()
            .map(|part| match part {
                rich::Inline::Text(span) => (span.text.clone(), span.color),
                _ => unreachable!(),
            })
            .collect();
        let lit = TextColor::Role(crate::ColorRole::Highlight);
        assert_eq!(
            spans,
            vec![
                ("Reverb".to_owned(), lit),
                (" ".to_owned(), TextColor::Inherit),
                ("send".to_owned(), lit),
            ]
        );
        assert_eq!(
            RichText::highlighted(text, std::iter::once(3..20)),
            Err(HighlightError::OutOfBounds {
                start: 3,
                end: 20,
                len: 11
            })
        );
        assert_eq!(
            RichText::highlighted("e\u{301}x", std::iter::once(0..1)),
            Err(HighlightError::NotGraphemeBoundary { index: 1 })
        );
        assert_eq!(
            RichText::highlighted("", std::iter::once(0..0))
                .unwrap()
                .plain_text(),
            ""
        );
    }

    #[test]
    fn fractional_baseline_bounds_coverage_and_zero_phase_agree()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut service = TextService::new()?;
        // Fractional scales put glyph baselines at non-integer physical Y.
        for scale in [1.15, 1.25, 1.33, 1.5, 1.75] {
            let layout = service.prepare("Agpy\nAgpy", None, scale, TextStyle::Body)?;
            let (bounds_glyphs, bounds_box) =
                service.rasterize_glyphs(&layout.shaped, &layout.signature, RasterPass::Bounds)?;
            let (cov_glyphs, cov_box) = service.rasterize_glyphs(
                &layout.shaped,
                &layout.signature,
                RasterPass::Coverage,
            )?;
            let (phase_glyphs, _) = service.rasterize_glyphs(
                &layout.shaped,
                &layout.signature,
                RasterPass::Phase([0, 0]),
            )?;
            assert_eq!(bounds_box, cov_box, "scale {scale}: bounds vs coverage box");
            assert_eq!(bounds_glyphs.len(), cov_glyphs.len());
            for (b, c) in bounds_glyphs.iter().zip(&cov_glyphs) {
                let (bp, cp) = (b.image.placement, c.image.placement);
                assert_eq!(
                    (b.x, b.y, bp.left, bp.top, bp.width, bp.height),
                    (c.x, c.y, cp.left, cp.top, cp.width, cp.height),
                    "scale {scale}: Bounds and Coverage glyph placements must match"
                );
            }
            for (c, p) in cov_glyphs.iter().zip(&phase_glyphs) {
                // Phase quantizes to quarter pixels, so vertical offset differs by at most 1 px.
                assert!(
                    (c.y - p.y).abs() <= 1,
                    "scale {scale}: Coverage y={} vs Phase([0,0]) y={}",
                    c.y,
                    p.y
                );
            }
        }
        Ok(())
    }

    #[test]
    fn bundled_noto_fonts_use_skrifa_autohinter() {
        use skrifa::raw::TableProvider;
        for (name, bytes) in [
            ("Noto Sans", pert_ui_noto::SANS),
            ("Noto Sans Mono", pert_ui_noto::SANS_MONO),
        ] {
            let parsed = skrifa::FontRef::from_index(bytes, 0).unwrap();
            assert!(parsed.data_for_tag(skrifa::Tag::new(b"fpgm")).is_none());
            assert!(parsed.data_for_tag(skrifa::Tag::new(b"cvt ")).is_none());
            // Compare autohinted raster from our rasterizer against raw swash
            // (which selects skrifa's no-op bytecode interpreter because of the
            // 7-byte prep stub): autohinting snaps stems and changes coverage.
            let mut rasterizer = raster::GlyphRasterizer::new();
            let gid = skrifa::MetadataProvider::charmap(&parsed)
                .map('H')
                .unwrap()
                .to_u32() as u16;
            let data = parley::fontique::Blob::new(std::sync::Arc::new(bytes));
            let hinted = rasterizer
                .run(&data, 0, 14.0, &[], 0.0)
                .unwrap()
                .render(gid, swash::zeno::Vector::ZERO)
                .unwrap();
            let mut swash_ctx = swash::scale::ScaleContext::new();
            let swash_ref = swash::FontRef::from_index(bytes, 0).unwrap();
            let mut scaler = swash_ctx.builder(swash_ref).size(14.0).hint(true).build();
            let unhinted = swash::scale::Render::new(&[swash::scale::Source::Outline])
                .format(swash::zeno::Format::Alpha)
                .render(&mut scaler, gid)
                .unwrap();
            assert_ne!(
                hinted.data, unhinted.data,
                "{name} must be autohinted rather than left unhinted"
            );
        }
    }

    #[test]
    fn phase_lru_evicts_least_recently_used_entry() {
        let mut cache = LruCache::new(2, 1024);
        cache.insert("a", 1usize, 10);
        cache.insert("b", 2usize, 10);
        // Touch "a" so "b" becomes least recently used.
        assert_eq!(cache.get(&"a"), Some(1));
        cache.insert("c", 3usize, 10);
        assert!(cache.contains_key(&"a"));
        assert!(!cache.contains_key(&"b"));
        assert!(cache.contains_key(&"c"));
        assert_eq!(cache.bytes, 20);
    }

    #[test]
    fn multiline_body_keeps_uniform_whole_pixel_baseline_cadence() {
        let mut service = TextService::new().unwrap();
        let layout = service
            .prepare("one\ntwo\nthree\nfour\nfive", None, 1.0, TextStyle::Body)
            .unwrap();
        let baselines: Vec<f32> = layout
            .shaped
            .lines()
            .map(|line| line.metrics().baseline)
            .collect();
        assert_eq!(baselines.len(), 5);
        for pair in baselines.windows(2) {
            assert_eq!(
                pair[1] - pair[0],
                20.0,
                "expected even 20 px cadence, got {baselines:?}"
            );
        }
    }

    #[test]
    fn mask_blend_text_contrast_is_monotonic_finite_and_luminance_aware() {
        use crate::MaskBlend;
        let white = Color::WHITE;
        let black = Color::from_srgb8(0, 0, 0, 255);
        assert_eq!(MaskBlend::Linear.contrast_factor(white), 0.0);
        assert_eq!(MaskBlend::Linear.contrast_factor(black), 0.0);
        let k_white = MaskBlend::Text.contrast_factor(white);
        let k_black = MaskBlend::Text.contrast_factor(black);
        assert!(k_white.is_finite() && k_white < 0.0);
        assert!(k_black.is_finite() && k_black > 0.0);
        for color in [white, black, Color::from_srgb8(120, 140, 180, 255)] {
            assert_eq!(MaskBlend::Text.adjust_coverage(0.0, color), 0.0);
            assert_eq!(MaskBlend::Text.adjust_coverage(1.0, color), 1.0);
            let mut prev = 0.0;
            for step in 1..=100 {
                let a = step as f32 / 100.0;
                let adj = MaskBlend::Text.adjust_coverage(a, color);
                assert!(adj.is_finite() && adj >= prev && adj <= 1.0);
                prev = adj;
            }
        }
        // Dark-on-light strengthens mid-coverage; light-on-dark attenuates halos.
        assert!(MaskBlend::Text.adjust_coverage(0.5, black) > 0.5);
        assert!(MaskBlend::Text.adjust_coverage(0.5, white) < 0.5);
    }

    #[test]
    fn font_source_fixed_rejects_invalid_and_oversized_data() {
        let valid = || FontData::from_static(pert_ui_noto::SANS);
        let invalid_cases = [
            FontData::from_owned(Vec::new()),
            FontData::from_owned(b"not a font".to_vec()),
            FontData::from_owned(b"ttcf\0\x01\0\0\0\0\0\x01".to_vec()),
            FontData::from_owned(vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        ];
        for bad in invalid_cases {
            assert_eq!(
                FontSource::fixed(bad.clone(), valid()).unwrap_err(),
                FontError::InvalidData
            );
            assert_eq!(
                FontSource::fixed(valid(), bad).unwrap_err(),
                FontError::InvalidData
            );
        }
        let oversized = FontData::from_owned(vec![0u8; FontData::MAX_BYTES + 1]);
        assert_eq!(
            FontSource::fixed(oversized.clone(), valid()).unwrap_err(),
            FontError::TooLarge
        );
        assert_eq!(
            FontSource::fixed(valid(), oversized).unwrap_err(),
            FontError::TooLarge
        );
    }

    #[test]
    fn empty_font_source_decouples_icons_and_explicit_fonts_from_text_roles() {
        let mut service = TextService::with_test_source(&FontSource::none()).unwrap();
        for role in FONT_ROLES {
            assert_eq!(service.registry.peek_default_family_index(role), None);
            assert_eq!(
                service
                    .registry
                    .default_family_id(&mut service.fonts, role)
                    .unwrap(),
                None
            );
        }
        // Plain text (non-empty and empty), fitting and paragraphs require the role.
        for text in ["Hello", ""] {
            let reads = Cell::new(0);
            assert_eq!(
                service
                    .prepare_plain(text, TextRequest::new(TextStyle::Body, 14.0, &reads))
                    .unwrap_err(),
                RuntimeError::Text(TextError::NoFont)
            );
            assert_eq!(reads.get(), FontRole::Body.mask());
        }
        assert_eq!(
            service
                .fit_plain(
                    "Hello",
                    TextRequest::new(TextStyle::Monospace, 14.0, &Cell::new(0)),
                    40.0,
                    TextOverflow::Ellipsis,
                )
                .unwrap_err(),
            RuntimeError::Text(TextError::NoFont)
        );
        assert_eq!(
            service
                .paragraph(
                    "Paragraph",
                    TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
                    ParagraphDirection::Auto,
                )
                .unwrap_err(),
            RuntimeError::Text(TextError::NoFont)
        );
        // Empty RichText still checks role availability.
        let reads = Cell::new(0);
        assert_eq!(
            service
                .prepare_rich(
                    &RichText::new(),
                    TextRequest::new(TextStyle::Heading, 18.0, &reads).inline(16.0, 4.0),
                )
                .unwrap_err(),
            RuntimeError::Text(TextError::NoFont)
        );
        assert_eq!(reads.get(), FontRole::Heading.mask());

        // Icon-only RichText works without any text font and does not read a text role.
        let icon_reads = Cell::new(0);
        let icon_layout = service
            .prepare_rich(
                &RichText::new().icon(Icon::Add),
                TextRequest::new(TextStyle::Body, 14.0, &icon_reads).inline(16.0, 4.0),
            )
            .unwrap();
        assert!(icon_layout.size().width() > 0.0 && icon_layout.size().height() > 0.0);
        assert_eq!(icon_reads.get() & FontRole::Body.mask(), 0);
        assert_eq!(icon_reads.get(), Icon::Add.mask());

        // Explicit-font text spans also work without any default text roles.
        let explicit = service
            .registry
            .register(
                &mut service.fonts,
                FontData::from_static(pert_ui_noto::SANS),
            )
            .unwrap();
        let explicit_reads = Cell::new(0);
        let explicit_layout = service
            .prepare_rich(
                &RichText::new().span(TextSpan::new("Explicit").font(explicit)),
                TextRequest::new(TextStyle::Body, 14.0, &explicit_reads).inline(16.0, 4.0),
            )
            .unwrap();
        assert!(explicit_layout.size().width() > 0.0);
        assert_eq!(explicit_reads.get(), 0);
    }

    /// Minimal valid TrueType outline font with explicit `OS/2` weight, width
    /// class and italic bit, optionally padded to an exact byte size.
    fn synthetic_face(
        weight: u16,
        width_class: u16,
        italic: bool,
        advance_a: u16,
        exact_bytes: Option<usize>,
    ) -> FontData {
        synthetic_face_with_strikeout(weight, width_class, italic, advance_a, exact_bytes, None)
    }

    /// Minimal valid TrueType outline font with optional `OS/2` strikeout
    /// `(size, position)` in font design units.
    fn synthetic_face_with_strikeout(
        weight: u16,
        width_class: u16,
        italic: bool,
        advance_a: u16,
        exact_bytes: Option<usize>,
        strikeout: Option<(i16, i16)>,
    ) -> FontData {
        let be = |values: &[i32]| -> Vec<u8> {
            values
                .iter()
                .flat_map(|v| (*v as u16).to_be_bytes())
                .collect()
        };
        let characters: Vec<char> = (' '..='~').collect();
        let count = characters.len() as i32 + 1;
        let (mut low, mut high, mut widest) = (0, 0, 500);
        let (mut metrics, mut glyphs, mut offsets) = (be(&[500, 0]), Vec::new(), be(&[0, 0, 0, 0]));
        for &c in &characters {
            let width = i32::from(if c == 'a' || c == 'A' { advance_a } else { 500 });
            widest = widest.max(width);
            metrics.extend(be(&[width, 0]));
            if c != ' ' {
                (low, high) = (low.min(0), high.max(width));
                glyphs.extend(be(&[1, 0, 0, width, 700, 3, 0]));
                glyphs.extend([1; 4]);
                glyphs.extend(be(&[0, 0, width, 0, 0, 700, 0, -700]));
            }
            offsets.extend((glyphs.len() as u32).to_be_bytes());
        }
        let mut cmap = be(&[0, 1, 3, 1, 0, 12, 4, 32, 0, 4, 4, 1, 0]);
        cmap.extend(be(&[0x7e, 0xffff, 0, 0x20, 0xffff, 1 - 0x20, 1, 0, 0]));
        let mut os2 = vec![0u8; 78];
        os2[4..6].copy_from_slice(&weight.to_be_bytes());
        os2[6..8].copy_from_slice(&width_class.to_be_bytes());
        if let Some((strike_size, strike_pos)) = strikeout {
            os2[26..28].copy_from_slice(&strike_size.to_be_bytes());
            os2[28..30].copy_from_slice(&strike_pos.to_be_bytes());
        }
        let fs_selection: u16 = if italic { 0x0001 } else { 0x0040 };
        os2[62..64].copy_from_slice(&fs_selection.to_be_bytes());
        let mac_style = if italic { 2 } else { 0 } | if weight >= 700 { 1 } else { 0 };
        let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
            (b"OS/2", os2),
            (b"cmap", cmap),
            (b"glyf", glyphs),
            (
                b"head",
                be(&[
                    1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, low, 0,
                    high, 700, mac_style, 8, 2, 1, 0,
                ]),
            ),
            (
                b"hhea",
                be(&[
                    1, 0, 800, -200, 0, widest, low, low, high, 1, 0, 0, 0, 0, 0, 0, 0, count,
                ]),
            ),
            (b"hmtx", metrics),
            (b"loca", offsets),
            (
                b"maxp",
                be(&[1, 0, count, 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]),
            ),
            (b"name", be(&[0, 0, 6])),
        ];
        if let Some(target) = exact_bytes {
            // Add an extra non-essential table at the end (sorted after `name`)
            // sized so the final buffer hits `target` bytes exactly.
            let num_tables = tables.len() + 1;
            let header = 12 + 16 * num_tables;
            let base_body: usize = tables
                .iter()
                .map(|(_, data)| data.len().next_multiple_of(4))
                .sum();
            let base_total = header + base_body;
            assert!(target >= base_total, "target {target} < base {base_total}");
            tables.push((b"zzzz", vec![0u8; target - base_total]));
        }
        let num_tables = tables.len() as u16;
        let max_pow2 = 1u16 << num_tables.ilog2();
        let search_range = max_pow2 * 16;
        let entry_selector = num_tables.ilog2() as u16;
        let range_shift = num_tables * 16 - search_range;
        let mut font = be(&[
            1,
            0,
            i32::from(num_tables),
            i32::from(search_range),
            i32::from(entry_selector),
            i32::from(range_shift),
        ]);
        let mut body = Vec::new();
        let start = 12 + 16 * tables.len();
        let last = tables.len() - 1;
        for (idx, (tag, data)) in tables.into_iter().enumerate() {
            font.extend(tag);
            font.extend([0; 4]);
            font.extend(((start + body.len()) as u32).to_be_bytes());
            font.extend((data.len() as u32).to_be_bytes());
            body.extend(data);
            if idx != last || exact_bytes.is_none() {
                body.resize(body.len().next_multiple_of(4), 0);
            }
        }
        font.extend(body);
        if let Some(target) = exact_bytes {
            assert_eq!(font.len(), target);
        }
        FontData::from_owned(font)
    }

    #[test]
    fn register_family_is_atomic_on_invalid_final_face_and_duplicate_attributes() {
        let mut service = TextService::new().unwrap();
        let snapshot = |service: &mut TextService| {
            let names: Vec<String> = service
                .fonts
                .collection
                .family_names()
                .map(str::to_owned)
                .collect();
            (
                service.registry.faces.len(),
                service.registry.families.len(),
                service.registry.retained_bytes(),
                names,
            )
        };
        let before = snapshot(&mut service);
        let fallback_before: Vec<String> = service
            .registry
            .fallback_families()
            .into_iter()
            .map(str::to_owned)
            .collect();
        let defaults_before = FONT_ROLES.map(|r| {
            service
                .registry
                .default_family_id(&mut service.fonts, r)
                .unwrap()
        });

        let regular = synthetic_face(400, 5, false, 500, None);
        let bold = synthetic_face(700, 5, false, 650, None);
        let italic = synthetic_face(400, 5, true, 520, None);
        let duplicate_regular = synthetic_face(400, 5, false, 600, None);

        // Empty family is rejected without mutating anything.
        assert_eq!(
            service.registry.register_family(&mut service.fonts, vec![]),
            Err(FontError::EmptyFamily)
        );
        assert_eq!(snapshot(&mut service), before);

        // Invalid final face leaves both Registry and fontique::Collection untouched.
        assert_eq!(
            service.registry.register_family(
                &mut service.fonts,
                vec![
                    regular.clone(),
                    bold.clone(),
                    FontData::from_owned(b"corrupt".to_vec())
                ],
            ),
            Err(FontError::InvalidData)
        );
        assert_eq!(snapshot(&mut service), before);

        // Duplicate (weight, width, style) attributes are rejected atomically.
        assert_eq!(
            service.registry.register_family(
                &mut service.fonts,
                vec![regular.clone(), bold.clone(), duplicate_regular],
            ),
            Err(FontError::DuplicateFace {
                first: 0,
                second: 2
            })
        );
        assert_eq!(snapshot(&mut service), before);

        // Valid multi-face family commits all faces under one fontique family name
        // without changing defaults or fallback.
        let family = service
            .registry
            .register_family(&mut service.fonts, vec![regular, bold, italic])
            .unwrap();
        assert_eq!(service.registry.faces.len(), before.0 + 3);
        assert_eq!(service.registry.families.len(), before.1 + 1);
        assert_eq!(service.registry.families[family.index].faces.len(), 3);
        let name = service.registry.families[family.index].name.clone();
        let info = service.fonts.collection.family_by_name(&name).unwrap();
        assert_eq!(info.fonts().len(), 3);
        // Caller order is preserved and fontique matches each attribute cleanly.
        let reg_match = info
            .match_index(
                parley::fontique::FontWidth::NORMAL,
                parley::fontique::FontStyle::Normal,
                parley::fontique::FontWeight::NORMAL,
                false,
            )
            .unwrap();
        let bold_match = info
            .match_index(
                parley::fontique::FontWidth::NORMAL,
                parley::fontique::FontStyle::Normal,
                parley::fontique::FontWeight::BOLD,
                false,
            )
            .unwrap();
        let italic_match = info
            .match_index(
                parley::fontique::FontWidth::NORMAL,
                parley::fontique::FontStyle::Italic,
                parley::fontique::FontWeight::NORMAL,
                false,
            )
            .unwrap();
        assert_eq!((reg_match, bold_match, italic_match), (0, 1, 2));
        assert_eq!(
            service
                .registry
                .fallback_families()
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
            fallback_before
        );
        assert_eq!(
            FONT_ROLES.map(|r| service
                .registry
                .default_family_id(&mut service.fonts, r)
                .unwrap()),
            defaults_before
        );
    }

    #[test]
    fn register_family_enforces_family_face_and_shared_byte_budgets() {
        // 1. Shared FontData accounting in Registry and FontSource.
        let mut service = TextService::with_test_source(&FontSource::none()).unwrap();
        let base_bytes = service.registry.retained_bytes();
        assert_eq!(base_bytes, fonts::MATERIAL_ICONS.len());
        let shared = synthetic_face(400, 5, false, 500, None);
        let shared_len = shared.bytes().len();
        let _ = service
            .registry
            .register(&mut service.fonts, shared.clone())
            .unwrap();
        assert_eq!(service.registry.retained_bytes(), base_bytes + shared_len);
        // Cloning the same FontData adds 0 retained bytes.
        let _ = service
            .registry
            .register(&mut service.fonts, shared.clone())
            .unwrap();
        assert_eq!(service.registry.retained_bytes(), base_bytes + shared_len);
        // A separate heap allocation with identical content is accounted separately.
        let distinct_copy = FontData::from_owned(shared.bytes().to_vec());
        let _ = service
            .registry
            .register(&mut service.fonts, distinct_copy)
            .unwrap();
        assert_eq!(
            service.registry.retained_bytes(),
            base_bytes + shared_len * 2
        );
        // Repeated FontData::from_static over the same static slice is counted once.
        let _ = service
            .registry
            .register(
                &mut service.fonts,
                FontData::from_static(pert_ui_noto::SANS),
            )
            .unwrap();
        let after_noto = service.registry.retained_bytes();
        assert_eq!(
            after_noto,
            base_bytes + shared_len * 2 + pert_ui_noto::SANS.len()
        );
        let _ = service
            .registry
            .register(
                &mut service.fonts,
                FontData::from_static(pert_ui_noto::SANS),
            )
            .unwrap();
        assert_eq!(service.registry.retained_bytes(), after_noto);

        // FontSource::fixed deduplicates shared FontData across body and monospace.
        let source = FontSource::fixed(shared.clone(), shared.clone()).unwrap();
        let fixed_service = TextService::with_test_source(&source).unwrap();
        assert_eq!(
            fixed_service.registry.retained_bytes(),
            fonts::MATERIAL_ICONS.len() + shared_len
        );

        // FontSource::fixed_families validation (empty, duplicate, invalid final face).
        let bold = synthetic_face(700, 5, false, 600, None);
        assert_eq!(
            FontSource::fixed_families([], [shared.clone()]).unwrap_err(),
            FontError::EmptyFamily
        );
        assert_eq!(
            FontSource::fixed_families([shared.clone()], []).unwrap_err(),
            FontError::EmptyFamily
        );
        assert_eq!(
            FontSource::fixed_families(
                [shared.clone(), bold.clone(), shared.clone()],
                [shared.clone()]
            )
            .unwrap_err(),
            FontError::DuplicateFace {
                first: 0,
                second: 2
            }
        );
        assert_eq!(
            FontSource::fixed_families(
                [shared.clone(), FontData::from_owned(b"bad".to_vec())],
                [shared.clone()]
            )
            .unwrap_err(),
            FontError::InvalidData
        );
        let multi_source =
            FontSource::fixed_families([shared.clone(), bold.clone()], [shared.clone()]).unwrap();
        let multi_service = TextService::with_test_source(&multi_source).unwrap();
        assert_eq!(
            multi_service.registry.retained_bytes(),
            fonts::MATERIAL_ICONS.len() + shared_len + bold.bytes().len()
        );

        // 2. MAX_CUSTOM_FAMILIES boundary (256).
        let mut fam_service = TextService::with_test_source(&FontSource::none()).unwrap();
        for _ in 0..crate::FontManager::MAX_CUSTOM_FAMILIES {
            let _ = fam_service
                .registry
                .register(&mut fam_service.fonts, shared.clone())
                .unwrap();
        }
        let fam_faces_before = fam_service.registry.faces.len();
        let fam_families_before = fam_service.registry.families.len();
        let fam_names_before = fam_service.fonts.collection.family_names().count();
        assert_eq!(
            fam_service
                .registry
                .register(&mut fam_service.fonts, shared.clone()),
            Err(FontError::TooLarge)
        );
        assert_eq!(
            fam_service
                .registry
                .register_family(&mut fam_service.fonts, vec![shared.clone()]),
            Err(FontError::TooLarge)
        );
        assert_eq!(fam_service.registry.faces.len(), fam_faces_before);
        assert_eq!(fam_service.registry.families.len(), fam_families_before);
        assert_eq!(
            fam_service.fonts.collection.family_names().count(),
            fam_names_before
        );

        // 3. MAX_CUSTOM_FACES boundary (1024), reached before MAX_CUSTOM_FAMILIES (256).
        let mut face_service = TextService::with_test_source(&FontSource::none()).unwrap();
        let eight_weights: Vec<FontData> = (1..=8)
            .map(|i| synthetic_face(i * 100, 5, false, 500, None))
            .collect();
        for _ in 0..127 {
            let _ = face_service
                .registry
                .register_family(&mut face_service.fonts, eight_weights.clone())
                .unwrap();
        }
        // 127 * 8 = 1016 custom faces; add 4 more to reach 1020.
        let _ = face_service
            .registry
            .register_family(&mut face_service.fonts, eight_weights[..4].to_vec())
            .unwrap();
        let before_limit = (
            face_service.registry.faces.len(),
            face_service.registry.families.len(),
            face_service.fonts.collection.family_names().count(),
        );
        // 1020 + 5 = 1025 > MAX_CUSTOM_FACES: rejected atomically.
        assert_eq!(
            face_service
                .registry
                .register_family(&mut face_service.fonts, eight_weights[..5].to_vec()),
            Err(FontError::TooLarge)
        );
        assert_eq!(
            (
                face_service.registry.faces.len(),
                face_service.registry.families.len(),
                face_service.fonts.collection.family_names().count(),
            ),
            before_limit
        );
        // 1020 + 4 = 1024: succeeds at exact boundary.
        let _ = face_service
            .registry
            .register_family(&mut face_service.fonts, eight_weights[..4].to_vec())
            .unwrap();
        // 1024 + 1 = 1025: rejected.
        assert_eq!(
            face_service
                .registry
                .register(&mut face_service.fonts, shared.clone()),
            Err(FontError::TooLarge)
        );

        // 4. MAX_TOTAL_BYTES boundary (64 MiB) with exact-fit and shared-clone check.
        let mut byte_service = TextService::with_test_source(&FontSource::none()).unwrap();
        let chunk_size = 15 * 1024 * 1024;
        let mut chunks = Vec::new();
        for i in 0..4 {
            let chunk = synthetic_face(400 + i * 10, 5, false, 500, Some(chunk_size));
            let _ = byte_service
                .registry
                .register(&mut byte_service.fonts, chunk.clone())
                .unwrap();
            chunks.push(chunk);
        }
        let remaining =
            crate::FontManager::MAX_TOTAL_BYTES - byte_service.registry.retained_bytes();
        // One byte past MAX_TOTAL_BYTES is rejected atomically.
        let too_big = synthetic_face(500, 5, false, 500, Some(remaining + 1));
        let bytes_before = (
            byte_service.registry.faces.len(),
            byte_service.registry.families.len(),
            byte_service.registry.retained_bytes(),
            byte_service.fonts.collection.family_names().count(),
        );
        assert_eq!(
            byte_service
                .registry
                .register(&mut byte_service.fonts, too_big),
            Err(FontError::TooLarge)
        );
        assert_eq!(
            (
                byte_service.registry.faces.len(),
                byte_service.registry.families.len(),
                byte_service.registry.retained_bytes(),
                byte_service.fonts.collection.family_names().count(),
            ),
            bytes_before
        );
        // Exact remaining bytes succeeds.
        let exact_fit = synthetic_face(510, 5, false, 500, Some(remaining));
        let _ = byte_service
            .registry
            .register(&mut byte_service.fonts, exact_fit)
            .unwrap();
        assert_eq!(
            byte_service.registry.retained_bytes(),
            crate::FontManager::MAX_TOTAL_BYTES
        );
        // A shared clone of an already-retained chunk still succeeds at the byte limit.
        let _ = byte_service
            .registry
            .register(&mut byte_service.fonts, chunks[0].clone())
            .unwrap();
        // Any brand-new allocation fails with TooLarge.
        assert_eq!(
            byte_service.registry.register(
                &mut byte_service.fonts,
                synthetic_face(520, 5, false, 500, None)
            ),
            Err(FontError::TooLarge)
        );
    }

    #[test]
    fn registration_rejects_unreadable_outlines_atomically() {
        fn find_table_entry(bytes: &[u8], tag: [u8; 4]) -> usize {
            let count = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
            (0..count)
                .map(|i| 12 + i * 16)
                .find(|&pos| bytes[pos..pos + 4] == tag)
                .expect("expected SFNT table")
        }

        // 1. TrueType font with `loca` renamed to `locb`: table directory stays
        // sorted and `glyf`/`cmap`/`name` remain readable to swash/fontique,
        // while skrifa cannot open its outline collection.
        let regular = synthetic_face(400, 5, false, 500, None);
        let bold = synthetic_face(700, 5, false, 650, None);
        let mut missing_loca_bytes = regular.bytes().to_vec();
        let loca_entry = find_table_entry(&missing_loca_bytes, *b"loca");
        missing_loca_bytes[loca_entry..loca_entry + 4].copy_from_slice(b"locb");
        let missing_loca = FontData::from_owned(missing_loca_bytes);
        assert!(
            swash::FontRef::from_index(missing_loca.bytes(), 0)
                .and_then(|f| f.table(swash::Tag::from_be_bytes(*b"glyf")))
                .is_some(),
            "test fixture should keep a readable glyf table"
        );
        assert!(
            skrifa::Font::new(missing_loca.0.clone(), 0)
                .expect("skrifa parses outer table directory")
                .outline_glyphs()
                .source()
                .is_none(),
            "test fixture should lack a skrifa outline source"
        );

        // 2. OpenType CFF font with a truncated/corrupt `CFF ` table: swash still
        // sees the `CFF ` table tag, while skrifa cannot open its CFF outlines.
        let mut corrupt_cff_bytes = fonts::MATERIAL_ICONS.to_vec();
        let cff_entry = find_table_entry(&corrupt_cff_bytes, *b"CFF ");
        let cff_offset = u32::from_be_bytes(
            corrupt_cff_bytes[cff_entry + 8..cff_entry + 12]
                .try_into()
                .unwrap(),
        ) as usize;
        corrupt_cff_bytes[cff_entry + 12..cff_entry + 16].copy_from_slice(&2u32.to_be_bytes());
        corrupt_cff_bytes[cff_offset..cff_offset + 2].copy_from_slice(&[0xFF, 0xFF]);
        let corrupt_cff = FontData::from_owned(corrupt_cff_bytes);
        assert!(
            swash::FontRef::from_index(corrupt_cff.bytes(), 0)
                .and_then(|f| f.table(swash::Tag::from_be_bytes(*b"CFF ")))
                .is_some(),
            "test fixture should keep a readable CFF table entry"
        );
        assert!(
            skrifa::Font::new(corrupt_cff.0.clone(), 0)
                .expect("skrifa parses outer table directory")
                .outline_glyphs()
                .source()
                .is_none(),
            "test fixture should lack a skrifa CFF outline source"
        );

        let mut service = TextService::new().unwrap();
        let snapshot = |service: &mut TextService| {
            let names: Vec<String> = service
                .fonts
                .collection
                .family_names()
                .map(str::to_owned)
                .collect();
            (
                service.registry.faces.len(),
                service.registry.families.len(),
                service.registry.retained_bytes(),
                names,
                FONT_ROLES.map(|r| {
                    service
                        .registry
                        .default_family_id(&mut service.fonts, r)
                        .unwrap()
                }),
            )
        };
        let before = snapshot(&mut service);

        for bad in [missing_loca, corrupt_cff] {
            assert_eq!(
                FontSource::fixed(bad.clone(), regular.clone()).unwrap_err(),
                FontError::InvalidData
            );
            assert_eq!(
                FontSource::fixed(regular.clone(), bad.clone()).unwrap_err(),
                FontError::InvalidData
            );
            assert_eq!(
                FontSource::fixed_families(
                    [regular.clone(), bold.clone(), bad.clone()],
                    [regular.clone()]
                )
                .unwrap_err(),
                FontError::InvalidData
            );
            assert_eq!(
                service.registry.register(&mut service.fonts, bad.clone()),
                Err(FontError::InvalidData)
            );
            assert_eq!(snapshot(&mut service), before);
            assert_eq!(
                service
                    .registry
                    .register_family(&mut service.fonts, vec![regular.clone(), bold.clone(), bad]),
                Err(FontError::InvalidData)
            );
            assert_eq!(snapshot(&mut service), before);
        }
    }

    #[test]
    fn shutdown_releases_fixed_source_font_data_even_with_surviving_signal() {
        for initialize_service in [false, true] {
            let body = synthetic_face(400, 5, false, 500, None);
            let mono = synthetic_face(400, 5, false, 600, None);
            let body_weak = Arc::downgrade(&body.0);
            let mono_weak = Arc::downgrade(&mono.0);
            let source = FontSource::fixed(body, mono).unwrap();

            let mut ui = crate::Runtime::with_fonts(source);
            let keep = ui.signal(42_u32);
            if initialize_service {
                let _ = ui.fonts().default_font(FontRole::Body).unwrap();
            }
            assert!(
                body_weak.upgrade().is_some() && mono_weak.upgrade().is_some(),
                "source bytes stay alive while runtime is active (initialized={initialize_service})"
            );

            ui.shutdown();
            assert!(
                body_weak.upgrade().is_none() && mono_weak.upgrade().is_none(),
                "shutdown must release fixed-source FontData even while a Signal keeps Shared alive (initialized={initialize_service})"
            );
            assert_eq!(keep.get(), Err(RuntimeError::Closed));
        }
    }

    #[test]
    fn unbounded_family_iterators_fail_fast_with_too_large() {
        let face = synthetic_face(400, 5, false, 500, None);
        assert_eq!(
            FontSource::fixed_families(std::iter::repeat(face.clone()), [face.clone()])
                .unwrap_err(),
            FontError::TooLarge
        );
        assert_eq!(
            FontSource::fixed_families([face.clone()], std::iter::repeat(face.clone()))
                .unwrap_err(),
            FontError::TooLarge
        );

        let mut ui = crate::Runtime::with_fonts(FontSource::none());
        let fonts = ui.fonts();
        assert_eq!(
            fonts.register_family(std::iter::repeat(face.clone())),
            Err(RuntimeError::Font(FontError::TooLarge))
        );
        ui.shutdown();
        assert_eq!(
            fonts.register_family(std::iter::repeat(face)),
            Err(RuntimeError::Closed)
        );
    }

    #[test]
    fn font_weight_validation_ordering_and_text_format() {
        assert_eq!(FontWeight::default(), FontWeight::NORMAL);
        assert_eq!(FontWeight::MIN.get(), 1.0);
        assert_eq!(FontWeight::MAX.get(), 1000.0);
        assert_eq!(FontWeight::THIN.get(), 100.0);
        assert_eq!(FontWeight::EXTRA_LIGHT.get(), 200.0);
        assert_eq!(FontWeight::LIGHT.get(), 300.0);
        assert_eq!(FontWeight::NORMAL.get(), 400.0);
        assert_eq!(FontWeight::MEDIUM.get(), 500.0);
        assert_eq!(FontWeight::SEMIBOLD.get(), 600.0);
        assert_eq!(FontWeight::BOLD.get(), 700.0);
        assert_eq!(FontWeight::EXTRA_BOLD.get(), 800.0);
        assert_eq!(FontWeight::BLACK.get(), 900.0);

        let custom = FontWeight::try_from(550.0).unwrap();
        assert_eq!(f32::from(custom), 550.0);
        assert!(FontWeight::MEDIUM < custom && custom < FontWeight::SEMIBOLD);

        for invalid in [
            0.0,
            -400.0,
            0.999,
            1000.001,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ] {
            assert_eq!(FontWeight::new(invalid), Err(TextError::InvalidWeight));
            assert_eq!(FontWeight::try_from(invalid), Err(TextError::InvalidWeight));
        }

        let format = TextFormat::from(TextStyle::Body).with_weight(FontWeight::BOLD);
        let heading = format.with_style(TextStyle::Heading);
        assert_eq!(heading.style(), TextStyle::Heading);
        assert_eq!(heading.weight(), FontWeight::BOLD);
        assert_eq!(heading.metric(), crate::MetricRole::HeadingSize);
        assert_eq!(TextFormat::default(), TextFormat::new(TextStyle::Body));
    }

    #[test]
    fn variable_font_weights_clamping_and_cache_isolation() {
        let mut service = TextService::new().unwrap();
        let ink_sum = |service: &mut TextService, layout: &TextLayout| -> u64 {
            service
                .coverage(layout)
                .unwrap()
                .iter()
                .flat_map(|part| part.image.pixels().iter().map(|&p| u64::from(p)))
                .sum()
        };

        // Variable weights across Noto Sans's 100..=900 wght axis and clamping at 1000.
        let mut layouts = Vec::new();
        let mut sums = Vec::new();
        for weight in [
            FontWeight::THIN,
            FontWeight::NORMAL,
            FontWeight::BOLD,
            FontWeight::BLACK,
            FontWeight::MAX,
        ] {
            let format = TextFormat::new(TextStyle::Body).with_weight(weight);
            let layout = service
                .prepare_plain("Hello World", TextRequest::new(format, 14.0, &Cell::new(0)))
                .unwrap();
            sums.push(ink_sum(&mut service, &layout));
            layouts.push(layout);
        }
        assert!(
            sums[0] < sums[1] && sums[1] < sums[2] && sums[2] < sums[3],
            "variable weights should increase ink density: {sums:?}"
        );
        // 1000 clamps to Noto Sans's 900 wght extent.
        assert_eq!(
            layouts[3].signature.runs[0].coordinates,
            layouts[4].signature.runs[0].coordinates
        );
        assert_eq!(sums[3], sums[4]);
        // Distinct keys for 400 vs 700 hit find_plain independently without aliasing.
        let shapings_before = service.shapings.get();
        let normal_again = service
            .prepare_plain(
                "Hello World",
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
            )
            .unwrap();
        let bold_again = service
            .prepare_plain(
                "Hello World",
                TextRequest::new(
                    TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD),
                    14.0,
                    &Cell::new(0),
                ),
            )
            .unwrap();
        assert_eq!(service.shapings.get(), shapings_before);
        assert_ne!(
            normal_again.signature.runs[0].coordinates,
            bold_again.signature.runs[0].coordinates
        );

        // RichText::as_plain returns None whenever a span overrides weight (even NORMAL).
        assert_eq!(RichText::from("plain").as_plain(), Some("plain"));
        assert_eq!(
            RichText::new()
                .span(TextSpan::new("plain").weight(FontWeight::BOLD))
                .as_plain(),
            None
        );
        assert_eq!(
            RichText::new()
                .span(TextSpan::new("plain").weight(FontWeight::NORMAL))
                .as_plain(),
            None
        );

        // FitKey isolates NORMAL and BOLD truncations at the same width.
        // Fit BOLD first so `self.fits` holds a cached cut before testing NORMAL.
        let sample = "MMMM MMMM MMMM";
        let bold_format = TextFormat::new(TextStyle::Body).with_weight(FontWeight::BOLD);
        let normal_full = service
            .prepare_plain(
                sample,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
            )
            .unwrap();
        let bold_full = service
            .prepare_plain(sample, TextRequest::new(bold_format, 14.0, &Cell::new(0)))
            .unwrap();
        assert!(
            bold_full.size().width() > normal_full.size().width(),
            "bold should be wider than normal for {sample:?}"
        );
        let tight = normal_full.size().width();
        let searches_before = service.fit_searches.get();
        let fit_bold = service
            .fit_plain(
                sample,
                TextRequest::new(bold_format, 14.0, &Cell::new(0)),
                tight,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert!(fit_bold.is_truncated());
        assert!(fit_bold.layout().size().width() <= tight);
        assert_eq!(service.fit_searches.get(), searches_before + 1);
        // Normal must NOT reuse the cached bold cut at `tight`.
        let fit_normal = service
            .fit_plain(
                sample,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
                tight,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert!(!fit_normal.is_truncated());
        assert_eq!(service.fit_searches.get(), searches_before + 1);

        // At a narrower width where both weights truncate differently, each
        // weight searches independently and reuses its own warm cache entry.
        let narrow = normal_full.size().width() * 0.65;
        let s0 = service.fit_searches.get();
        let narrow_bold_1 = service
            .fit_plain(
                sample,
                TextRequest::new(bold_format, 14.0, &Cell::new(0)),
                narrow,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert_eq!(service.fit_searches.get(), s0 + 1);
        let narrow_bold_2 = service
            .fit_plain(
                sample,
                TextRequest::new(bold_format, 14.0, &Cell::new(0)),
                narrow,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert_eq!(service.fit_searches.get(), s0 + 1);
        assert_eq!(narrow_bold_1.shown(), narrow_bold_2.shown());

        let narrow_normal_1 = service
            .fit_plain(
                sample,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
                narrow,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert_eq!(service.fit_searches.get(), s0 + 2);
        let narrow_normal_2 = service
            .fit_plain(
                sample,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
                narrow,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert_eq!(service.fit_searches.get(), s0 + 2);
        assert_eq!(narrow_normal_1.shown(), narrow_normal_2.shown());
        assert!(narrow_normal_1.is_truncated() && narrow_bold_1.is_truncated());
        assert_ne!(narrow_normal_1.shown(), narrow_bold_1.shown());

        // ParagraphLayout ShapeKey isolates weights.
        let para_normal = service
            .paragraph(
                sample,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
                ParagraphDirection::Auto,
            )
            .unwrap();
        let para_bold = service
            .paragraph(
                sample,
                TextRequest::new(bold_format, 14.0, &Cell::new(0)),
                ParagraphDirection::Auto,
            )
            .unwrap();
        assert!(para_bold.size().width() > para_normal.size().width());

        // Inline icons inside a bold TextFormat resolve to NORMAL weight — even
        // when the icon comes from a variable font with a `wght` axis.
        let noto_face = service
            .registry
            .register(
                &mut service.fonts,
                FontData::from_static(pert_ui_noto::SANS),
            )
            .unwrap();
        let var_icon = service.registry.glyph(&noto_face, 'M').unwrap();
        let icon_only = RichText::new().icon(var_icon);
        let resolved_icon = service
            .resolve(
                &icon_only,
                TextRequest::new(bold_format, 14.0, &Cell::new(0)).inline(16.0, 4.0),
            )
            .unwrap();
        assert_eq!(resolved_icon.default_weight, FontWeight::NORMAL);
        assert_eq!(resolved_icon.spans[0].weight, FontWeight::NORMAL);
        let icon_normal = service
            .prepare_rich(
                &icon_only,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)).inline(16.0, 4.0),
            )
            .unwrap();
        let icon_bold = service
            .prepare_rich(
                &icon_only,
                TextRequest::new(bold_format, 14.0, &Cell::new(0)).inline(16.0, 4.0),
            )
            .unwrap();
        assert_eq!(icon_normal.size(), icon_bold.size());
        assert_eq!(
            icon_normal.signature.runs[0].coordinates,
            icon_bold.signature.runs[0].coordinates
        );
        assert_eq!(
            ink_sum(&mut service, &icon_normal),
            ink_sum(&mut service, &icon_bold)
        );
    }

    #[test]
    fn static_multi_face_bold_and_single_face_no_faux_bold() {
        let mut service = TextService::with_test_source(&FontSource::none()).unwrap();
        let regular = synthetic_face(400, 5, false, 500, None);
        let bold = synthetic_face(700, 5, false, 650, None);

        // Multi-face family selects the 700 face for FontWeight::BOLD.
        let family = service
            .registry
            .register_family(&mut service.fonts, vec![regular.clone(), bold])
            .unwrap();
        let span_normal = RichText::new().span(
            TextSpan::new("aaaa")
                .font_family(family.clone())
                .weight(FontWeight::NORMAL),
        );
        let span_bold = RichText::new().span(
            TextSpan::new("aaaa")
                .font_family(family)
                .weight(FontWeight::BOLD),
        );
        let normal_layout = service
            .prepare_rich(
                &span_normal,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
            )
            .unwrap();
        let bold_layout = service
            .prepare_rich(
                &span_bold,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
            )
            .unwrap();
        assert!(
            bold_layout.advance_width() > normal_layout.advance_width() * 1.2,
            "multi-face bold should select the wider 700 face: normal={}, bold={}",
            normal_layout.advance_width(),
            bold_layout.advance_width()
        );
        assert_ne!(
            normal_layout.signature.runs[0].font,
            bold_layout.signature.runs[0].font
        );

        // Single-face static font renders at its native weight (no faux bold).
        let single = service
            .registry
            .register(&mut service.fonts, regular)
            .unwrap();
        let single_normal = service
            .prepare_rich(
                &RichText::new().span(
                    TextSpan::new("aaaa")
                        .font(single.clone())
                        .weight(FontWeight::NORMAL),
                ),
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
            )
            .unwrap();
        let single_bold = service
            .prepare_rich(
                &RichText::new().span(TextSpan::new("aaaa").font(single).weight(FontWeight::BOLD)),
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
            )
            .unwrap();
        assert_eq!(single_normal.advance_width(), single_bold.advance_width());
        assert_eq!(
            single_normal.signature.runs[0].font,
            single_bold.signature.runs[0].font
        );
        assert_eq!(
            service.coverage(&single_normal).unwrap()[0].image.pixels(),
            service.coverage(&single_bold).unwrap()[0].image.pixels()
        );
    }

    #[test]
    fn font_style_true_italic_synthetic_oblique_and_cache_isolation() {
        // 1. Multi-face static family with true Italic and Bold Italic faces:
        // selects the actual italic face without applying synthetic skew.
        let mut static_service = TextService::with_test_source(&FontSource::none()).unwrap();
        let regular = synthetic_face(400, 5, false, 500, None);
        let italic = synthetic_face(400, 5, true, 580, None);
        let bold_italic = synthetic_face(700, 5, true, 660, None);
        let family = static_service
            .registry
            .register_family(
                &mut static_service.fonts,
                vec![regular, italic, bold_italic],
            )
            .unwrap();

        let make = |service: &mut TextService, weight: FontWeight, style: FontStyle| {
            service
                .prepare_rich(
                    &RichText::new().span(
                        TextSpan::new("aaaa")
                            .font_family(family.clone())
                            .weight(weight)
                            .font_style(style),
                    ),
                    TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
                )
                .unwrap()
        };
        let l_reg = make(&mut static_service, FontWeight::NORMAL, FontStyle::Normal);
        let l_ital = make(&mut static_service, FontWeight::NORMAL, FontStyle::Italic);
        let l_bi = make(&mut static_service, FontWeight::BOLD, FontStyle::Italic);
        assert!(l_ital.advance_width() > l_reg.advance_width());
        assert!(l_bi.advance_width() > l_ital.advance_width());
        assert_eq!(l_reg.signature.runs[0].skew, 0);
        assert_eq!(
            l_ital.signature.runs[0].skew, 0,
            "true italic face must not receive synthetic skew"
        );
        assert_eq!(
            l_bi.signature.runs[0].skew, 0,
            "true bold-italic face must not receive synthetic skew"
        );

        // 2. Upright Noto Sans (no ital/slnt axis) applies 14° synthetic skew
        // for both Italic and Oblique, and isolates all caches cleanly.
        let mut service = TextService::new().unwrap();
        let upright_fmt = TextFormat::new(TextStyle::Body);
        let italic_fmt = upright_fmt.with_font_style(FontStyle::Italic);
        let oblique_fmt = upright_fmt.with_font_style(FontStyle::Oblique);
        let bold_italic_fmt = italic_fmt.with_weight(FontWeight::BOLD);

        let upright = service
            .prepare_plain("Hello", TextRequest::new(upright_fmt, 14.0, &Cell::new(0)))
            .unwrap();
        let italic = service
            .prepare_plain("Hello", TextRequest::new(italic_fmt, 14.0, &Cell::new(0)))
            .unwrap();
        let oblique = service
            .prepare_plain("Hello", TextRequest::new(oblique_fmt, 14.0, &Cell::new(0)))
            .unwrap();
        let bold_italic = service
            .prepare_plain(
                "Hello",
                TextRequest::new(bold_italic_fmt, 14.0, &Cell::new(0)),
            )
            .unwrap();
        assert_eq!(upright.signature.runs[0].skew, 0);
        assert_eq!(italic.signature.runs[0].skew, 14.0_f32.to_bits());
        assert_eq!(oblique.signature.runs[0].skew, 14.0_f32.to_bits());
        assert_eq!(bold_italic.signature.runs[0].skew, 14.0_f32.to_bits());
        assert!(
            italic.size().width() > upright.size().width(),
            "synthetic italic overhang should widen layout bounds"
        );
        assert_ne!(
            service.coverage(&upright).unwrap()[0].image.pixels(),
            service.coverage(&italic).unwrap()[0].image.pixels()
        );
        assert_ne!(
            service.coverage(&italic).unwrap()[0].image.pixels(),
            service.coverage(&bold_italic).unwrap()[0].image.pixels()
        );

        // Warm plain cache distinguishes Normal vs Italic without reshaping.
        let shapings = service.shapings.get();
        let u2 = service
            .prepare_plain("Hello", TextRequest::new(upright_fmt, 14.0, &Cell::new(0)))
            .unwrap();
        let i2 = service
            .prepare_plain("Hello", TextRequest::new(italic_fmt, 14.0, &Cell::new(0)))
            .unwrap();
        assert_eq!(service.shapings.get(), shapings);
        assert_eq!(u2.signature.runs[0].skew, 0);
        assert_eq!(i2.signature.runs[0].skew, 14.0_f32.to_bits());

        // FitKey isolates Italic vs Normal (fit Italic first so `self.fits` is populated).
        let sample = "HHHHHHHHHH";
        let normal_w = service
            .prepare_plain(sample, TextRequest::new(upright_fmt, 14.0, &Cell::new(0)))
            .unwrap()
            .size()
            .width();
        let italic_w = service
            .prepare_plain(sample, TextRequest::new(italic_fmt, 14.0, &Cell::new(0)))
            .unwrap()
            .size()
            .width();
        assert!(italic_w > normal_w);
        let fit_i = service
            .fit_plain(
                sample,
                TextRequest::new(italic_fmt, 14.0, &Cell::new(0)),
                normal_w,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert!(fit_i.is_truncated());
        let fit_u = service
            .fit_plain(
                sample,
                TextRequest::new(upright_fmt, 14.0, &Cell::new(0)),
                normal_w,
                TextOverflow::Ellipsis,
            )
            .unwrap();
        assert!(!fit_u.is_truncated());

        // Inline icons inside an italic TextFormat stay upright (skew == 0).
        let noto_face = service
            .registry
            .register(
                &mut service.fonts,
                FontData::from_static(pert_ui_noto::SANS),
            )
            .unwrap();
        let icon = service.registry.glyph(&noto_face, 'H').unwrap();
        let icon_only = RichText::new().icon(icon);
        let icon_italic = service
            .prepare_rich(
                &icon_only,
                TextRequest::new(italic_fmt, 14.0, &Cell::new(0)).inline(16.0, 4.0),
            )
            .unwrap();
        assert_eq!(icon_italic.signature.runs[0].skew, 0);

        // RichText::as_plain returns None for font_style, underline, or strikethrough overrides.
        assert_eq!(
            RichText::new()
                .span(TextSpan::new("x").font_style(FontStyle::Italic))
                .as_plain(),
            None
        );
        assert_eq!(
            RichText::new()
                .span(TextSpan::new("x").underline(true))
                .as_plain(),
            None
        );
        assert_eq!(
            RichText::new()
                .span(TextSpan::new("x").underline(false))
                .as_plain(),
            None
        );
        assert_eq!(
            RichText::new()
                .span(TextSpan::new("x").strikethrough(true))
                .as_plain(),
            None
        );
        assert_eq!(
            RichText::new()
                .span(TextSpan::new("x").strikethrough(false))
                .as_plain(),
            None
        );
    }

    #[test]
    fn text_decorations_metrics_inheritance_merging_tabs_icons_and_hanging_whitespace() {
        let mut service = TextService::new().unwrap();
        let both = TextFormat::new(TextStyle::Body)
            .with_underline(true)
            .with_strikethrough(true);
        let layout = service
            .prepare_plain("Hello", TextRequest::new(both, 14.0, &Cell::new(0)))
            .unwrap();
        assert_eq!(layout.decorations.len(), 2);
        let baseline = layout.first_baseline().unwrap() - layout.origin[1];
        let (strike, under) = if layout.decorations[0].y < layout.decorations[1].y {
            (&layout.decorations[0], &layout.decorations[1])
        } else {
            (&layout.decorations[1], &layout.decorations[0])
        };
        assert!(
            strike.y < baseline,
            "strikethrough y={} must sit above baseline={}",
            strike.y,
            baseline
        );
        assert!(
            under.y > baseline,
            "underline y={} must sit below baseline={}",
            under.y,
            baseline
        );
        assert!(strike.width > 0.0 && strike.thickness > 0.0);
        assert!(under.width > 0.0 && under.thickness > 0.0);

        // Three-state TextSpan inheritance: inherit foreground color, turn off
        // on middle span, override role color on third span.
        let inherited_u = TextFormat::new(TextStyle::Body).with_underline(true);
        let rich = RichText::new()
            .span(TextSpan::new("one ").color_role(crate::ColorRole::Primary))
            .span(TextSpan::new("two ").underline(false))
            .span(TextSpan::new("three").underline_color_role(crate::ColorRole::Error));
        let rich_layout = service
            .prepare_rich(&rich, TextRequest::new(inherited_u, 14.0, &Cell::new(0)))
            .unwrap();
        assert_eq!(rich_layout.decorations.len(), 2);
        assert_eq!(
            rich_layout.decorations[0].color,
            TextColor::Role(crate::ColorRole::Primary)
        );
        assert_eq!(
            rich_layout.decorations[1].color,
            TextColor::Role(crate::ColorRole::Error)
        );
        assert!(
            rich_layout.decorations[1].x
                > rich_layout.decorations[0].x + rich_layout.decorations[0].width + 5.0,
            "middle span with underline(false) must leave an undecorated gap"
        );

        // Inline icons and gaps produce no decorations; literal tabs inside an
        // underlined span keep a single merged underline across the tab advance.
        let with_icon = RichText::new().icon(Icon::Info).gap().text("a\tb");
        let icon_layout = service
            .prepare_rich(
                &with_icon,
                TextRequest::new(inherited_u, 14.0, &Cell::new(0)).inline(16.0, 6.0),
            )
            .unwrap();
        assert_eq!(
            icon_layout.decorations.len(),
            1,
            "icon and gap are undecorated while `a\\tb` merges into one underline"
        );
        assert!(
            icon_layout.decorations[0].x >= 20.0,
            "underline must start after the 16px icon + 6px gap: x={}",
            icon_layout.decorations[0].x
        );

        // Hanging trailing spaces at a wrapped line break do not extend the underline.
        let wrapped = service
            .prepare_plain(
                "hello        world",
                TextRequest::new(inherited_u, 14.0, &Cell::new(0)).width(Some(50.0)),
            )
            .unwrap();
        assert_eq!(wrapped.decorations.len(), 2);
        assert!(
            wrapped.decorations[0].x + wrapped.decorations[0].width <= 50.5,
            "hanging trailing spaces must not extend underline past wrap width: {:?}",
            wrapped.decorations[0]
        );

        // PreparedCache isolates decoration color changes (literal-to-literal & role-to-role).
        let red = Color::from_srgb8(255, 0, 0, 255);
        let blue = Color::from_srgb8(0, 0, 255, 255);
        let l_red = service
            .prepare_plain(
                "Color",
                TextRequest::new(
                    TextFormat::new(TextStyle::Body).with_underline_color(TextColor::Literal(red)),
                    14.0,
                    &Cell::new(0),
                ),
            )
            .unwrap();
        let l_blue = service
            .prepare_plain(
                "Color",
                TextRequest::new(
                    TextFormat::new(TextStyle::Body).with_underline_color(TextColor::Literal(blue)),
                    14.0,
                    &Cell::new(0),
                ),
            )
            .unwrap();
        assert_eq!(l_red.decorations[0].color, TextColor::Literal(red));
        assert_eq!(l_blue.decorations[0].color, TextColor::Literal(blue));

        // ParagraphLayout extracts decorations and ShapeKey isolates them.
        let para_plain = service
            .paragraph(
                "Paragraph",
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
                ParagraphDirection::Auto,
            )
            .unwrap();
        let para_dec = service
            .paragraph(
                "Paragraph",
                TextRequest::new(both, 14.0, &Cell::new(0)),
                ParagraphDirection::Auto,
            )
            .unwrap();
        assert!(para_plain.decorations.is_empty());
        assert_eq!(para_dec.decorations.len(), 2);

        // RTL hanging trailing whitespace at a wrapped line break does not
        // extend the underline past the visible line content.
        let rtl_wrapped = service
            .prepare_plain(
                "אבגדה        וזחטי",
                TextRequest::new(inherited_u, 14.0, &Cell::new(0)).width(Some(50.0)),
            )
            .unwrap();
        assert_eq!(rtl_wrapped.decorations.len(), 2);
        assert!(
            rtl_wrapped.decorations[0].x >= -0.01 && rtl_wrapped.decorations[0].width <= 50.5,
            "RTL hanging trailing spaces must not extend underline: {:?}",
            rtl_wrapped.decorations[0]
        );
    }

    #[test]
    fn phase_line_cache_isolates_decoration_extended_canvas_origin() {
        // Strikeout position 1600 sits well above the line's baseline, extending
        // the decorated layout's canvas top into negative physical pixels while
        // keeping the glyph raster signature identical to the undecorated layout.
        let face = synthetic_face_with_strikeout(400, 5, false, 500, None, Some((80, 1600)));
        let source = FontSource::fixed(face.clone(), face).unwrap();
        let run_order = |decorated_first: bool| {
            let mut service = TextService::with_test_source(&source).unwrap();
            let plain_fmt = TextFormat::new(TextStyle::Body);
            let dec_fmt = plain_fmt.with_strikethrough(true);
            let plain = service
                .prepare_plain("aa", TextRequest::new(plain_fmt, 14.0, &Cell::new(0)))
                .unwrap();
            let dec = service
                .prepare_plain("aa", TextRequest::new(dec_fmt, 14.0, &Cell::new(0)))
                .unwrap();
            assert_eq!(plain.signature, dec.signature);
            assert!(
                dec.canvas[1] < plain.canvas[1],
                "strikethrough above ascent must extend canvas top: plain={:?} dec={:?}",
                plain.canvas,
                dec.canvas
            );
            let (plain_parts, dec_parts) = if decorated_first {
                let d = service.phase_parts(&dec, [1, 0]).unwrap();
                let p = service.phase_parts(&plain, [1, 0]).unwrap();
                (p, d)
            } else {
                let p = service.phase_parts(&plain, [1, 0]).unwrap();
                let d = service.phase_parts(&dec, [1, 0]).unwrap();
                (p, d)
            };
            assert_eq!(
                dec_parts[0].offset_px[1] - plain_parts[0].offset_px[1],
                plain.canvas[1] - dec.canvas[1],
                "phase_parts must adjust mask offsets for each layout's canvas origin"
            );
            assert!(
                ((plain_parts[0].offset[1] - plain.origin[1])
                    - (dec_parts[0].offset[1] - dec.origin[1]))
                    .abs()
                    < 1e-4,
                "glyphs must land at identical layout-box coordinates in both orders"
            );
        };
        run_order(false);
        run_order(true);
    }

    #[test]
    fn decoration_bounds_preserve_exact_physical_width_and_fit_cache_isolation() {
        // At scale 1.25 and font_size 33.6, advance_a = 500 produces an exact
        // 21.0 physical-pixel advance whose logical-f32 roundtrip previously
        // ceiled to 22 physical pixels.
        let face = synthetic_face(400, 5, false, 500, None);
        let source = FontSource::fixed(face.clone(), face).unwrap();
        for decorated_first in [false, true] {
            let mut service = TextService::with_test_source(&source).unwrap();
            let plain_fmt = TextFormat::new(TextStyle::Body);
            let dec_fmt = plain_fmt.with_underline(true).with_strikethrough(true);
            let plain = service
                .prepare_plain(
                    "a",
                    TextRequest::new(plain_fmt, 33.6, &Cell::new(0)).scale(1.25),
                )
                .unwrap();
            let dec = service
                .prepare_plain(
                    "a",
                    TextRequest::new(dec_fmt, 33.6, &Cell::new(0)).scale(1.25),
                )
                .unwrap();
            assert_eq!(plain.canvas[2], 21);
            assert_eq!(
                dec.canvas[2], 21,
                "exact physical decoration edge must not inflate canvas width"
            );
            assert_eq!(dec.size().width(), plain.size().width());

            let exact_width = plain.size().width();
            let (fit_first, fit_second) = if decorated_first {
                (
                    service
                        .fit_plain(
                            "a",
                            TextRequest::new(dec_fmt, 33.6, &Cell::new(0)).scale(1.25),
                            exact_width,
                            TextOverflow::Ellipsis,
                        )
                        .unwrap(),
                    service
                        .fit_plain(
                            "a",
                            TextRequest::new(plain_fmt, 33.6, &Cell::new(0)).scale(1.25),
                            exact_width,
                            TextOverflow::Ellipsis,
                        )
                        .unwrap(),
                )
            } else {
                (
                    service
                        .fit_plain(
                            "a",
                            TextRequest::new(plain_fmt, 33.6, &Cell::new(0)).scale(1.25),
                            exact_width,
                            TextOverflow::Ellipsis,
                        )
                        .unwrap(),
                    service
                        .fit_plain(
                            "a",
                            TextRequest::new(dec_fmt, 33.6, &Cell::new(0)).scale(1.25),
                            exact_width,
                            TextOverflow::Ellipsis,
                        )
                        .unwrap(),
                )
            };
            assert!(!fit_first.is_truncated());
            assert!(!fit_second.is_truncated());

            // Truncating fit must populate distinct `FitKey` cache entries for
            // decorated vs undecorated requests in both orders.
            let searches_before = service.fit_searches.get();
            let fits_before = service.fits.len();
            let narrow = exact_width * 2.0;
            let (trunc_first, trunc_second) = if decorated_first {
                (
                    service
                        .fit_plain(
                            "aaaa",
                            TextRequest::new(dec_fmt, 33.6, &Cell::new(0)).scale(1.25),
                            narrow,
                            TextOverflow::Ellipsis,
                        )
                        .unwrap(),
                    service
                        .fit_plain(
                            "aaaa",
                            TextRequest::new(plain_fmt, 33.6, &Cell::new(0)).scale(1.25),
                            narrow,
                            TextOverflow::Ellipsis,
                        )
                        .unwrap(),
                )
            } else {
                (
                    service
                        .fit_plain(
                            "aaaa",
                            TextRequest::new(plain_fmt, 33.6, &Cell::new(0)).scale(1.25),
                            narrow,
                            TextOverflow::Ellipsis,
                        )
                        .unwrap(),
                    service
                        .fit_plain(
                            "aaaa",
                            TextRequest::new(dec_fmt, 33.6, &Cell::new(0)).scale(1.25),
                            narrow,
                            TextOverflow::Ellipsis,
                        )
                        .unwrap(),
                )
            };
            assert!(trunc_first.is_truncated());
            assert!(trunc_second.is_truncated());
            assert_eq!(
                service.fits.len(),
                fits_before + 2,
                "FitKey must keep separate remembered-cut entries for decorated vs undecorated text"
            );
            assert_eq!(
                service.fit_searches.get(),
                searches_before + 2,
                "decorated and undecorated truncating fits must not reuse each other's FitKey"
            );
        }
    }

    #[test]
    fn zero_valued_font_decoration_metrics_fall_back_off_baseline() {
        // `synthetic_face` leaves OS/2 strikeout position & size zeroed and has
        // no `post` underline table. Both decorations must fall back cleanly off
        // the baseline.
        let face = synthetic_face(400, 5, false, 500, None);
        let source = FontSource::fixed(face.clone(), face).unwrap();
        let mut service = TextService::with_test_source(&source).unwrap();
        let fmt = TextFormat::new(TextStyle::Body)
            .with_underline(true)
            .with_strikethrough(true);
        let layout = service
            .prepare_plain("Hello", TextRequest::new(fmt, 14.0, &Cell::new(0)))
            .unwrap();
        assert_eq!(layout.decorations.len(), 2);
        let baseline = layout.first_baseline().unwrap() - layout.origin[1];
        let (strike, under) = if layout.decorations[0].y < layout.decorations[1].y {
            (&layout.decorations[0], &layout.decorations[1])
        } else {
            (&layout.decorations[1], &layout.decorations[0])
        };
        assert!(
            strike.y < baseline - 1.0,
            "fallback strikethrough y={} must sit strictly above baseline={}",
            strike.y,
            baseline
        );
        assert!(
            under.y > baseline,
            "fallback underline y={} must sit strictly below baseline={}",
            under.y,
            baseline
        );
    }

    #[test]
    fn decoration_merging_never_bridges_narrow_gaps_or_undecorated_spans() {
        let mut service = TextService::new().unwrap();
        let fmt = TextFormat::new(TextStyle::Body).with_underline(true);
        // Positive inline gap narrower than the 0.5 px merge tolerance.
        let gapped = RichText::new().text("a").gap().text("b");
        let gapped_layout = service
            .prepare_rich(
                &gapped,
                TextRequest::new(fmt, 14.0, &Cell::new(0)).inline(16.0, 0.25),
            )
            .unwrap();
        assert_eq!(
            gapped_layout.decorations.len(),
            2,
            "explicit 0.25px inline gap must not be bridged by underline merging"
        );

        // Explicitly undecorated span whose glyph advance is <= 0.5 px.
        let narrow_face = synthetic_face(400, 5, false, 20, None);
        let narrow_source = FontSource::fixed(narrow_face.clone(), narrow_face).unwrap();
        let mut narrow_service = TextService::with_test_source(&narrow_source).unwrap();
        let split = RichText::new()
            .span(TextSpan::new("b").underline(true))
            .span(TextSpan::new("a").underline(false))
            .span(TextSpan::new("b").underline(true));
        let split_layout = narrow_service
            .prepare_rich(
                &split,
                TextRequest::new(TextStyle::Body, 14.0, &Cell::new(0)),
            )
            .unwrap();
        assert_eq!(
            split_layout.decorations.len(),
            2,
            "narrow explicitly undecorated span must break underline merging"
        );
    }
}
