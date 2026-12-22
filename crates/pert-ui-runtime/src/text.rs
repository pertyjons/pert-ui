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
mod tests;

#[cfg(test)]
mod rich_tests;
