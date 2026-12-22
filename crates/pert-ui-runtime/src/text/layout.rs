//! Prepared text: its size, metrics and painting.

use super::{
    cache::RasterSignature,
    coverage::{Coverage, MaskPart, combine},
    decorations,
    error::TextError,
    rich::TextColor,
    tabs::TextBrush,
};
use crate::{Color, DrawError, Painter, Rect, RuntimeError, Size};
use std::sync::Arc;

/// Owned measured text and immutable coverage, independent of its renderer.
/// Produced by public text/rich-text preparation. Preparation shapes the text
/// and places its glyphs; their coverage is rasterized when the layout is first
/// painted, so text that is only measured costs no rasterizing. Clones share
/// masks and shaped geometry, and can outlive cache eviction. Reprepare after content, width, scale,
/// font defaults or style changes; component measurement tracks these dependencies.
/// Rich span colors are resolved at paint time. Text fallback uses the runtime's
/// source families (initial body and monospace under [`FontSource::fixed`](crate::FontSource::fixed),
/// none under [`FontSource::none`](crate::FontSource::none), or lazily discovered drawable families under
/// [`FontSource::with_discovery`](crate::FontSource::with_discovery)); registering custom fonts or assigning role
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
    pub(super) size: Size,
    /// Coverage, rasterized on first use and shared by clones and by layouts
    /// of equal raster signature.
    pub(super) parts: Arc<Coverage>,
    /// The physical raster bounds `[left, top, right, bottom]` the coverage
    /// is composited into.
    pub(super) canvas: [i64; 4],
    /// The bytes the composited coverage takes, known before it is rendered.
    pub(super) coverage_bytes: usize,
    pub(super) colors: Arc<[TextColor]>,
    pub(super) decorations: Arc<[decorations::DecorationLine]>,
    pub(super) ink: Option<[f32; 4]>,
    pub(crate) shaped: Arc<parley::Layout<TextBrush>>,
    pub(crate) scale: f32,
    pub(crate) origin: [f32; 2],
    pub(super) signature: Arc<RasterSignature>,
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
    /// [`TextLimit::Coverage`](crate::TextLimit::Coverage) when the glyph masks combined into the one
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
pub(super) type PlacedParts = (Arc<[MaskPart]>, Option<[f64; 2]>, Option<[f32; 2]>);
