//! What drawing covers in the window, and which clips it needs.

use crate::{DisplayList, DrawCommand, LayerClip, Point, Rect, ShadowCaster, Viewport};

/// Whether nothing of a drawn rectangle is left inside its clip.
pub(super) fn box_hidden(rect: Rect, clip: Option<Rect>) -> bool {
    rect.is_empty() || clip.is_some_and(|clip| rect.intersection(clip).is_empty())
}

/// The commands outside every layer of `commands`, with each outermost layer
/// standing for its content.
pub(super) fn top_level(commands: &[DrawCommand]) -> impl Iterator<Item = &DrawCommand> {
    let mut depth = 0usize;
    commands.iter().filter(move |command| match command {
        DrawCommand::PushLayer { .. } => {
            depth += 1;
            depth == 1
        }
        DrawCommand::PopLayer => {
            depth = depth.saturating_sub(1);
            false
        }
        _ => depth == 0,
    })
}

/// Conservative logical bounding box `[x0, y0, x1, y1]` of one composed window
/// command, already intersected with its own `clip` when present.
fn command_logical_bounds(
    command: &DrawCommand,
    scene: &DisplayList,
    viewport: Viewport,
) -> Option<[f64; 4]> {
    let intersect_clip = |b: [f64; 4], clip: Option<Rect>| -> [f64; 4] {
        match clip {
            Some(c) => {
                let c = rect_edges(c);
                [
                    b[0].max(c[0]),
                    b[1].max(c[1]),
                    b[2].min(c[2]),
                    b[3].min(c[3]),
                ]
            }
            None => b,
        }
    };
    match *command {
        DrawCommand::FillRect { rect, .. } => Some(rect_edges(rect)),
        DrawCommand::DrawMask { rect, clip, .. }
        | DrawCommand::DrawImage { rect, clip, .. }
        | DrawCommand::DrawExternalTexture { rect, clip, .. } => {
            Some(intersect_clip(rect_edges(rect), clip))
        }
        DrawCommand::DrawShape { geometry, clip, .. } => {
            let b = geometry.conservative_bounds(viewport)?;
            Some(intersect_clip(b, clip))
        }
        DrawCommand::DrawShadow {
            caster,
            shadow,
            clip,
            ..
        } => {
            let bounds = match caster {
                ShadowCaster::InnerShape { rect, shape, .. } => {
                    Some(crate::ShapeGeometry::Rect { rect, shape }.conservative_bounds(viewport)?)
                }
                ShadowCaster::Shape { rect, .. } => shadow.conservative_bounds(rect, viewport)?,
                ShadowCaster::Mask {
                    rect, mask, turn, ..
                } => {
                    let mask = scene.mask(mask)?;
                    Some(mask_shadow_bounds(
                        shadow,
                        rect,
                        (mask.width(), mask.height()),
                        turn,
                        viewport,
                    )?)
                }
                ShadowCaster::Vector {
                    vector,
                    origin,
                    scale,
                    ..
                } => Some(shadow.coverage_bounds(
                    vector_bounds(scene.vector(vector)?, origin, scale, viewport)?,
                    viewport,
                    vector_texel(viewport, scale),
                )?),
                _ => None,
            };
            Some(bounds.map_or([0.0; 4], |b| intersect_clip(b, clip)))
        }
        DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            clip,
            ..
        } => {
            let b = vector_bounds(scene.vector(vector)?, origin, scale, viewport)?;
            Some(intersect_clip(b, clip))
        }
        DrawCommand::PushLayer { bounds, .. } => Some(rect_edges(bounds)),
        DrawCommand::PopLayer | _ => None,
    }
}

/// Logical bounds `[x0, y0, x1, y1]` of the shadow of a `size` mask drawn
/// over `rect` turned by `turn`: the rectangle its lowering draws, and a frame
/// pixel of antialiasing on each side. `None` without a frame, or when the
/// shadow cannot be prepared, which its lowering reports.
pub(super) fn mask_shadow_bounds(
    shadow: crate::Shadow,
    rect: Rect,
    size: (u32, u32),
    turn: crate::QuarterTurn,
    viewport: Viewport,
) -> Option<[f64; 4]> {
    let extent = viewport.frame_extent();
    let mapping = crate::FrameMapping::new(extent.width(), extent.height(), viewport).ok()?;
    let factors = mapping.factors();
    let rect = shadow.mask_bounds(rect, size, turn, factors).ok()?;
    let [x0, y0, x1, y1] = rect_edges(rect);
    let (ax, ay) = (1.0 / factors[0], 1.0 / factors[1]);
    Some([x0 - ax, y0 - ay, x1 + ax, y1 + ay])
}

/// Whether the bounds `[x0, y0, x1, y1]` miss `clip`.
pub(super) fn misses([x0, y0, x1, y1]: [f64; 4], clip: Rect) -> bool {
    let [cx, cy, cw, ch] = clip.values().map(f64::from);
    x1 <= cx || x0 >= cx + cw || y1 <= cy || y0 >= cy + ch
}

/// Frame pixels per pixel of a vector's coverage at view `scale`, on the axis
/// where the frame is denser: one, or more where a magnifying view holds a
/// fill below its displayed size.
pub(super) fn vector_texel(viewport: Viewport, scale: f32) -> f64 {
    let window = viewport.scale();
    // The frame can be denser along one axis than the window's scale says.
    let extent = viewport.frame_extent();
    let density = |pixels: u32, length: f32| {
        if length > 0.0 {
            f64::from(pixels) / f64::from(length)
        } else {
            window
        }
    };
    let densest =
        density(extent.width(), viewport.width()).max(density(extent.height(), viewport.height()));
    let wanted = densest * f64::from(scale);
    (wanted / Viewport::raster_scale(window, scale)).max(1.0)
}

/// The edges `[x0, y0, x1, y1]` of a rectangle.
fn rect_edges(r: Rect) -> [f64; 4] {
    let [x, y, w, h] = r.values().map(f64::from);
    [x, y, x + w, y + h]
}

/// Conservative logical bounds `[x0, y0, x1, y1]` of a vector's coverage
/// placed by `origin` and `scale`: a stroke grown by its half width times
/// its miter reach, and a pixel of its coverage on each side for
/// antialiasing.
pub(super) fn vector_bounds(
    geom: &crate::VectorGeometry,
    origin: Point,
    scale: f32,
    viewport: Viewport,
) -> Option<[f64; 4]> {
    let [lx, ly, lw, lh] = geom.path().bounds().values().map(f64::from);
    let geom_scale = scale;
    let scale = f64::from(scale);
    // How far coverage reaches past the path in physical pixels, as the
    // stroke's preparation bounds it, plus a pixel of antialiasing.
    let reach = match geom.style() {
        crate::VectorStyle::Fill(_) => 0.0,
        crate::VectorStyle::Stroke(style) => {
            let width = f64::from(style.width().get()) * viewport.scale() * scale;
            crate::PreparedStroke::reach(style, width)
        }
    } + 1.0;
    // Physical pixels to logical units along each axis of the frame.
    let extent = viewport.frame_extent();
    let per_x = if extent.width() > 0 {
        f64::from(viewport.width()) / f64::from(extent.width())
    } else {
        1.0 / viewport.scale()
    };
    let per_y = if extent.height() > 0 {
        f64::from(viewport.height()) / f64::from(extent.height())
    } else {
        1.0 / viewport.scale()
    };
    // A fill's coverage pixel, in logical units, is wider than a frame pixel
    // where a magnifying view holds the fill below its displayed size.
    let texel = match geom.style() {
        crate::VectorStyle::Fill(_) => scale / Viewport::raster_scale(viewport.scale(), geom_scale),
        crate::VectorStyle::Stroke(_) => 0.0,
    };
    let (mx, my) = ((reach * per_x).max(texel), (reach * per_y).max(texel));
    let ox = f64::from(origin.x());
    let oy = f64::from(origin.y());
    let b = [
        ox + lx * scale - mx,
        oy + ly * scale - my,
        ox + (lx + lw) * scale + mx,
        oy + (ly + lh) * scale + my,
    ];
    b.iter().all(|v| v.is_finite()).then_some(b)
}

/// Union of top-level commands in `commands`, intersected with `limit`.
pub(super) fn slice_content_bounds(
    commands: &[DrawCommand],
    scene: &DisplayList,
    viewport: Viewport,
    limit: Rect,
) -> Option<Rect> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for command in top_level(commands) {
        let Some([x0, y0, x1, y1]) = command_logical_bounds(command, scene, viewport) else {
            return Some(limit);
        };
        if x1 > x0 && y1 > y0 {
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x1);
            max_y = max_y.max(y1);
        }
    }
    if !(min_x < max_x && min_y < max_y) {
        return None;
    }
    let [lx, ly, lw, lh] = limit.values().map(f64::from);
    let x0 = min_x.max(lx);
    let y0 = min_y.max(ly);
    let x1 = max_x.min(lx + lw);
    let y1 = max_y.min(ly + lh);
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    let mut fx0 = x0 as f32;
    if f64::from(fx0) > x0 {
        fx0 = fx0.next_down();
    }
    let mut fy0 = y0 as f32;
    if f64::from(fy0) > y0 {
        fy0 = fy0.next_down();
    }
    let mut w = (x1 - f64::from(fx0)) as f32;
    let mut h = (y1 - f64::from(fy0)) as f32;
    if f64::from(fx0) + f64::from(w) < x1 {
        w = w.next_up();
    }
    if f64::from(fy0) + f64::from(h) < y1 {
        h = h.next_up();
    }
    Rect::new(fx0, fy0, w, h).ok().filter(|r| !r.is_empty())
}

/// Sound physical-pixel corner-intersection elision for a shaped clip layer.
///
/// Returns `true` only when every top-level command in `commands` lies inside
/// the prepared silhouette's outer snapped edges and is strictly disjoint from
/// all four conservative corner exclusion boxes (`ceil(size) + 1.0` physical
/// pixels for both `Round` and `Cut`).
pub(super) fn can_elide_shape_clip(
    placed_clip: LayerClip,
    bounds: Rect,
    commands: &[DrawCommand],
    scene: &DisplayList,
    viewport: Viewport,
) -> bool {
    let extent = viewport.frame_extent();
    if extent.width() == 0 || extent.height() == 0 {
        return false;
    }
    let Ok(mapping) = crate::FrameMapping::new(extent.width(), extent.height(), viewport) else {
        return false;
    };
    let Ok(Some(prepared)) =
        crate::PreparedShape::new(&placed_clip.as_geometry(), None, Some(bounds), &mapping)
    else {
        return false;
    };
    let Some(([e_l, e_t, e_r, e_b], sizes)) = prepared.outer_elision_geometry() else {
        return false;
    };
    let margins = sizes.map(|s| if s > 0.0 { s.ceil() + 1.0 } else { 0.0 });
    let corners = [
        [e_l, e_t, e_l + margins[0], e_t + margins[0]],
        [e_r - margins[1], e_t, e_r, e_t + margins[1]],
        [e_r - margins[2], e_b - margins[2], e_r, e_b],
        [e_l, e_b - margins[3], e_l + margins[3], e_b],
    ];
    let [sx, sy, _] = mapping.factors();
    top_level(commands).all(|command| {
        command_logical_bounds(command, scene, viewport).is_some_and(|bounds| {
            box_clear_of_corners(bounds, [sx, sy], [e_l, e_t, e_r, e_b], &corners)
        })
    })
}

fn box_clear_of_corners(
    logical: [f64; 4],
    [sx, sy]: [f64; 2],
    [e_l, e_t, e_r, e_b]: [f64; 4],
    corners: &[[f64; 4]; 4],
) -> bool {
    let px0 = (logical[0] * sx).floor();
    let py0 = (logical[1] * sy).floor();
    let px1 = (logical[2] * sx).ceil();
    let py1 = (logical[3] * sy).ceil();
    if px1 <= px0 || py1 <= py0 {
        return true;
    }
    if px0 < e_l || py0 < e_t || px1 > e_r || py1 > e_b {
        return false;
    }
    for &[cx0, cy0, cx1, cy1] in corners {
        if cx1 > cx0 && cy1 > cy0 && px0 < cx1 && px1 > cx0 && py0 < cy1 && py1 > cy0 {
            return false;
        }
    }
    true
}
