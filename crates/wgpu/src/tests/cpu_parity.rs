//! CPU/GPU parity: one fixture corpus rendered by the hardware renderer and by
//! `pert_ui_cpu::CpuRenderer`, compared under the rendering contract's tiers.
//!
//! The exact tier (integer-aligned opaque fills in colors that are exact sRGB
//! bytes, nearest-sampled images and their quarter turns, the opaque clear)
//! requires equal bytes. The tolerance
//! tier (translucency, bilinear filtering, text and vector coverage, fractional
//! edges) allows a difference of at most one per 8-bit channel; it does not
//! classify which pixels may differ, and arbitrary linear colors differ by one
//! in the interior where the API's sRGB encoding rounds differently. A failing
//! fixture writes both images to the temporary directory. Fractional edges stay
//! clear of pixel centers: an edge within the GPU's subpixel precision of one
//! may be snapped across it, which the rendering contract leaves outside both
//! tiers. Evidence for the
//! adapter it ran on; run through `pert-ui-native-checks`.
//!
//! Strokes, which both renderers cover themselves,
//! share the third tier of analytic shapes below: a stroke's edge pixels are
//! those its reference, `PreparedStroke::coverage`, does not decide. A pixel
//! on the edge of several shapes or strokes may differ by the tier once for
//! each, since every command stores its result in 8 bits.
//!
//! Analytic shapes have a third tier. Each pixel of a shape fixture is
//! classified from the CPU reference: it is an *edge* pixel when a shape whose
//! span holds it decides it neither by exact arithmetic nor with every
//! reference distance at least half a pixel plus
//! [`PreparedShape::PARITY_MARGIN`] from its boundary. Edge pixels may differ
//! by at most [`EDGE_TIER`]; every other pixel of a shape fixture is in the
//! tolerance tier, or in the exact tier where the fixture says so. The run
//! prints the largest difference of each tier.
//!
//! A pixel under several masks, such as text drawn over the coverage shadow
//! it casts, may likewise differ by the tolerance tier once for each mask.
//!
//! The edge tier is one step per channel and the margin 1/16 pixel: on
//! 2026-11-11 the corpus measured a largest edge difference of 1, and no
//! decided pixel outside its tier, on Intel UHD Graphics 770 with Mesa on
//! Vulkan, the only adapter available. They are measurements on that adapter.
//! A larger difference on another one is a finding to correct in the shader
//! or the preparation, up to [`EDGE_LIMIT`], beyond which the approach itself
//! is in question; `docs/rendering-platform.md` states the tiers.
use super::native_smoke::native_test_event_loop;
use super::*;
use crate::Notice;
use pert_ui_scene::{DisplayList, DrawCommand, LimitError, PhysicalExtent};
use pert_ui_widgets::{
    Column, Component, DrawError, Element, FillRule, Icon, ImageSampling, Label, Length, MaskImage,
    Painter, Path, Point, PointerEvent, PointerKind, QuarterTurn, RasterImage, ReadSignal, Rect,
    RichText, RuntimeError, ScrollArea, Shape, TextColor, TextRenderingMode, TextStyle,
    UpdateContext, Viewport,
};
use pert_ui_widgets::{
    Constraints, Corner, CornerKind, CornerPosition, FrameMapping, MeasureContext, PreparedShadow,
    PreparedShape, PreparedStroke, Shadow, ShapeGeometry, ShapeStyle, Size, ViewScale,
    ViewTransform, ZoomController, ZoomView,
};
use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{Window, WindowId},
};

/// The corpus's logical and physical size.
const SIZE: u32 = 64;

/// The largest channel difference an edge pixel of an analytic shape may
/// show: what the corpus measured on the available adapter.
const EDGE_TIER: u8 = 1;

/// The largest value [`EDGE_TIER`] may ever be raised to after a measurement
/// on another adapter.
const EDGE_LIMIT: u8 = 4;

// The tier never exceeds its limit.
const _: () = assert!(EDGE_TIER <= EDGE_LIMIT);

type Paint = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;

/// How many masks of the lowered `scene` cover each frame pixel, where more
/// than one does: each stores its result in 8 bits, so such a pixel may
/// differ by the tolerance tier once for each. Empty when none overlap.
fn mask_stacks(scene: &DisplayList) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    // Strokes stay vectors on both renderers; only masks are counted.
    let lowered = pert_ui_widgets::VectorRasterizer::default().prepare_fills(scene)?;
    let scale = lowered.viewport().scale();
    let mut stacks = vec![0u8; (SIZE * SIZE) as usize];
    for command in lowered.commands() {
        if let DrawCommand::DrawMask { rect, clip, .. } = *command {
            let area = clip.map_or(rect, |clip| rect.intersection(clip));
            if area.is_empty() {
                continue;
            }
            let [x, y, w, h] = area.values().map(|v| f64::from(v) * scale);
            let pixels = |from: f64, to: f64| {
                (from.floor().max(0.0) as u32)..(to.ceil().clamp(0.0, f64::from(SIZE)) as u32)
            };
            for py in pixels(y, y + h) {
                for px in pixels(x, x + w) {
                    let stack = &mut stacks[(py * SIZE + px) as usize];
                    *stack = stack.saturating_add(1);
                }
            }
        }
    }
    if stacks.iter().all(|stack| *stack < 2) {
        stacks.clear();
    }
    Ok(stacks)
}

/// Paints one fixture.
struct Fixture(Paint);
impl Component for Fixture {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        (self.0)(painter)
    }
}

/// One fixture: its name, whether it is in the exact tier, and its scene.
struct Case {
    name: &'static str,
    exact: bool,
    scene: DisplayList,
}

fn case(
    name: &'static str,
    exact: bool,
    paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
) -> Result<Case, Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(SIZE as f32, SIZE as f32, 1.0)?)?;
    ui.mount_tree(Element::new("fixture", Fixture(Box::new(paint))))?;
    ui.flush(std::time::Duration::ZERO)?;
    Ok(Case {
        name,
        exact,
        scene: ui.paint()?,
    })
}

/// A fixture laid out from an element tree at a physical extent and scale.
fn tree(
    name: &'static str,
    scale: f64,
    element: pert_ui_widgets::Element,
) -> Result<Case, Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::from_physical(
        pert_ui_widgets::PhysicalExtent::new(SIZE, SIZE),
        scale,
    )?)?;
    ui.mount_tree(element)?;
    ui.flush(std::time::Duration::ZERO)?;
    Ok(Case {
        name,
        exact: false,
        scene: ui.paint()?,
    })
}

/// A fixture of analytic shapes on a `SIZE`-pixel frame at `scale`: every
/// shape method records `DrawShape`.
fn shapes(
    name: &'static str,
    exact: bool,
    scale: f64,
    paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
) -> Result<Case, Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::from_physical(
        pert_ui_widgets::PhysicalExtent::new(SIZE, SIZE),
        scale,
    )?)?;
    ui.mount_tree(Element::new("fixture", Fixture(Box::new(paint))))?;
    ui.flush(std::time::Duration::ZERO)?;
    Ok(Case {
        name,
        exact,
        scene: ui.paint()?,
    })
}

/// For how many of `scene`'s analytic shapes and renderer-covered strokes
/// each pixel is an edge pixel, by the CPU reference; empty when the scene
/// has neither. Each command stores its result in 8 bits, so a pixel on the
/// edge of several may differ by the tier once for each.
fn edge_pixels(scene: &DisplayList) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut edges = Vec::new();
    let mapping = FrameMapping::new(SIZE, SIZE, scene.viewport())?;
    let clear = 0.5 + PreparedShape::PARITY_MARGIN;
    for command in scene.commands() {
        // A stroke the renderers cover themselves: its undecided pixels.
        if let DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            paint,
            clip,
        } = *command
            && let Some(vector) = scene.vector(vector)
            && PreparedStroke::accepts(vector)
        {
            // A transparent solid stroke is not drawn and adds no allowance.
            if matches!(paint, pert_ui_widgets::Paint::Solid(color) if color.alpha() == 0.0) {
                continue;
            }
            if edges.is_empty() {
                edges = vec![0u8; (SIZE * SIZE) as usize];
            }
            if let Some(stroke) = PreparedStroke::new(vector, origin, scale, clip, &mapping)? {
                for [x0, y0, x1, y1] in stroke.tiles() {
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let edge = &mut edges[(y * SIZE + x) as usize];
                            *edge =
                                edge.saturating_add(u8::from(!stroke.coverage(x, y).is_decided()));
                        }
                    }
                }
            }
            continue;
        }
        if let DrawCommand::PushLayer {
            bounds,
            clip: Some(layer_clip),
            ..
        } = *command
        {
            if edges.is_empty() {
                edges = vec![0u8; (SIZE * SIZE) as usize];
            }
            if let Some(prepared) =
                PreparedShape::new(&layer_clip.as_geometry(), None, Some(bounds), &mapping)?
            {
                let [x0, y0, x1, y1] = prepared.span();
                for y in y0..y1 {
                    for x in x0..x1 {
                        let coverage = prepared.coverage(x, y);
                        let decided =
                            coverage.exact_arithmetic() || coverage.outer_distance().abs() >= clear;
                        let edge = &mut edges[(y * SIZE + x) as usize];
                        *edge = edge.saturating_add(u8::from(!decided));
                    }
                }
            }
            continue;
        }
        // A coverage shadow is drawn as a mask, whose tier is the interior's.
        if let DrawCommand::DrawShadow {
            caster,
            shadow,
            color,
            clip,
            ..
        } = *command
        {
            if color.alpha() == 0.0 {
                continue;
            }
            if edges.is_empty() {
                edges = vec![0u8; (SIZE * SIZE) as usize];
            }
            use pert_ui_widgets::ShadowCaster;
            let (rect, shape, shadow) = match caster {
                ShadowCaster::Shape { rect, shape, .. } => (rect, shape, shadow),
                ShadowCaster::InnerShape { rect, shape, .. } => {
                    // A sharp inner rim has two boundaries. Count this
                    // command at most once even when their edges coincide.
                    if shadow.blur_radius() != Length::ZERO {
                        continue;
                    }
                    let receiver = ShapeGeometry::Rect { rect, shape };
                    if let Some(base) = PreparedShape::new(&receiver, None, clip, &mapping)? {
                        let [x0, y0, x1, y1] = base.span();
                        let inner = PreparedShadow::inner(rect, shape, shadow, clip, &mapping)?;
                        let hole = PreparedShadow::new(
                            rect,
                            shape,
                            shadow.with_spread(-shadow.spread())?,
                            clip,
                            &mapping,
                        )?;
                        if let Some(inner) = inner {
                            for y in y0..y1 {
                                for x in x0..x1 {
                                    let cov = base.coverage(x, y);
                                    let receiver_edge = !cov.exact_arithmetic()
                                        && cov.outer_distance().abs() < clear;
                                    let hole_edge = hole.as_ref().is_some_and(|h| {
                                        let value = h.coverage(x, y);
                                        value > 0. && value < 1. && inner.coverage(x, y) > 0.
                                    });
                                    let edge = &mut edges[(y * SIZE + x) as usize];
                                    *edge =
                                        edge.saturating_add(u8::from(receiver_edge || hole_edge));
                                }
                            }
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            if let Some(prepared) = PreparedShadow::new(rect, shape, shadow, clip, &mapping)? {
                let sigma = prepared.parameters().sigma();
                // Blurred shadows sit in the 1-step tolerance tier; zero-blur
                // shadows share DrawShape's edge tier (`0.5 + PARITY_MARGIN`).
                if sigma == 0.0 {
                    let spread = shadow.spread();
                    let w = rect.width() + 2.0 * spread;
                    let h = rect.height() + 2.0 * spread;
                    if w > 0.0 && h > 0.0 {
                        let expanded = Rect::new(
                            rect.x() + shadow.offset().x() - spread,
                            rect.y() + shadow.offset().y() - spread,
                            w,
                            h,
                        )?;
                        let mut adjusted = Shape::RECTANGLE;
                        for pos in [
                            CornerPosition::TopLeft,
                            CornerPosition::TopRight,
                            CornerPosition::BottomRight,
                            CornerPosition::BottomLeft,
                        ] {
                            let c = shape.corner(pos);
                            let raw = c.size().get();
                            let next = if raw == 0.0 {
                                Corner::SQUARE
                            } else {
                                match c.kind() {
                                    CornerKind::Square => Corner::SQUARE,
                                    CornerKind::Round => {
                                        let r = (raw + spread).max(0.0);
                                        if r > 0.0 {
                                            Corner::round(Length::new(r)?)
                                        } else {
                                            Corner::SQUARE
                                        }
                                    }
                                    CornerKind::Cut => {
                                        let r = (raw + (2.0 - std::f32::consts::SQRT_2) * spread)
                                            .max(0.0);
                                        if r > 0.0 {
                                            Corner::cut(Length::new(r)?)
                                        } else {
                                            Corner::SQUARE
                                        }
                                    }
                                    _ => Corner::SQUARE,
                                }
                            };
                            adjusted = adjusted.with_corner(pos, next);
                        }
                        let geometry = ShapeGeometry::Rect {
                            rect: expanded,
                            shape: adjusted,
                        };
                        if let Some(equiv) = PreparedShape::new(&geometry, None, clip, &mapping)? {
                            let [x0, y0, x1, y1] = equiv.span();
                            for y in y0..y1 {
                                for x in x0..x1 {
                                    let coverage = equiv.coverage(x, y);
                                    let decided = coverage.exact_arithmetic()
                                        || coverage.outer_distance().abs() >= clear;
                                    let edge = &mut edges[(y * SIZE + x) as usize];
                                    *edge = edge.saturating_add(u8::from(!decided));
                                }
                            }
                        }
                    }
                }
            }
            continue;
        }
        let DrawCommand::DrawShape {
            geometry,
            border,
            clip,
            ..
        } = command
        else {
            continue;
        };
        if edges.is_empty() {
            edges = vec![0u8; (SIZE * SIZE) as usize];
        }
        let Some(shape) = PreparedShape::new(geometry, border.as_ref(), *clip, &mapping)? else {
            continue;
        };
        let [x0, y0, x1, y1] = shape.span();
        for y in y0..y1 {
            for x in x0..x1 {
                let coverage = shape.coverage(x, y);
                let decided = coverage.exact_arithmetic()
                    || (coverage.outer_distance().abs() >= clear
                        && coverage
                            .inner_distance()
                            .is_none_or(|distance| distance.abs() >= clear));
                let edge = &mut edges[(y * SIZE + x) as usize];
                *edge = edge.saturating_add(u8::from(!decided));
            }
        }
    }
    Ok(edges)
}

/// The stroke fixtures: every join and cap at three scales, each with open
/// and closed paths, short segments, a reversal, a straight continuation, a
/// point, widths from a quarter pixel to twelve, a long miter, geometry far
/// from the frame, curves, a clip that cuts segments and a translucent
/// stroke over the others. At the larger
/// scales the frame cuts them.
fn stroke_corpus() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    use pert_ui_widgets::{LineCap, LineJoin, PathBuilder, StrokeStyle};
    let red = Color::from_srgb8(230, 40, 20, 255);
    let green = Color::from_srgb8(30, 180, 60, 255);
    let translucent = Color::from_linear(0.2, 0.4, 1.0, 0.45)?;
    let mut cases = Vec::new();
    for (scale, scale_name) in [(1.0, "100%"), (1.25, "125%"), (2.0, "200%")] {
        for (join, join_name) in [
            (LineJoin::Round, "round"),
            (LineJoin::Bevel, "bevel"),
            (LineJoin::Miter, "miter"),
        ] {
            for (cap, cap_name) in [
                (LineCap::Butt, "butt"),
                (LineCap::Round, "round"),
                (LineCap::Square, "square"),
            ] {
                let name: &'static str =
                    format!("strokes {join_name} joins {cap_name} caps {scale_name}").leak();
                cases.push(shapes(name, false, scale, move |p| {
                    let style = |width: f32| -> Result<StrokeStyle, DrawError> {
                        Ok(StrokeStyle::new(Length::new(width)?)
                            .with_cap(cap)
                            .with_join(join)
                            .with_miter_limit(8.0)?)
                    };
                    let points = |values: &[(f32, f32)]| -> Result<Vec<Point>, DrawError> {
                        Ok(values
                            .iter()
                            .map(|&(x, y)| Point::new(x, y))
                            .collect::<Result<_, _>>()?)
                    };
                    // A wave at a sub-pixel phase, with short segments.
                    let wave: Vec<(f32, f32)> = (0..40)
                        .map(|i| {
                            let t = i as f32;
                            (2.3 + t * 1.37, 14.6 + 9.0 * (t * 0.8).sin())
                        })
                        .collect();
                    p.stroke_polyline(&points(&wave)?, style(1.5)?, red)?;
                    // Sharp turns, a reversal and a straight continuation.
                    p.stroke_polyline(
                        &points(&[
                            (4.25, 30.5),
                            (20.0, 27.0),
                            (6.0, 34.0),
                            (22.0, 36.25),
                            (30.0, 36.25),
                            (14.0, 36.25),
                            (14.0, 44.0),
                            (14.0, 50.0),
                        ])?,
                        style(3.0)?,
                        green,
                    )?;
                    // A closed path and a point.
                    let closed = PathBuilder::new()
                        .move_to(Point::new(30.2, 40.4)?)
                        .line_to(Point::new(44.7, 43.1)?)
                        .line_to(Point::new(33.5, 55.8)?)
                        .close()
                        .move_to(Point::new(50.5, 50.25)?)
                        .close()
                        .build()?;
                    p.stroke_path(&closed, style(4.0)?, red)?;
                    // Widths below a pixel, and a wide stroke.
                    p.stroke_polyline(&points(&[(2.0, 3.3), (60.0, 5.1)])?, style(0.25)?, green)?;
                    p.stroke_polyline(&points(&[(2.0, 7.7), (60.0, 6.2)])?, style(0.75)?, green)?;
                    p.stroke_polyline(
                        &points(&[(40.0, 22.0), (58.0, 30.0)])?,
                        style(12.0)?,
                        translucent,
                    )?;
                    // Geometry far from the frame, through it.
                    p.stroke_polyline(
                        &points(&[(-1.0e6, -3.0e5), (26.0, 58.5), (2.0e6, 61.0)])?,
                        style(2.0)?,
                        red,
                    )?;
                    // Curves, flattened alike by both renderers: an ellipse
                    // and an open cubic with its caps.
                    p.stroke_ellipse(Rect::new(48.3, 36.4, 13.0, 9.5)?, style(1.5)?, red)?;
                    let arch = PathBuilder::new()
                        .move_to(Point::new(3.2, 62.0)?)
                        .cubic_to(
                            Point::new(3.2, 50.0)?,
                            Point::new(12.0, 52.0)?,
                            Point::new(11.5, 62.5)?,
                        )
                        .quad_to(Point::new(16.0, 56.0)?, Point::new(22.0, 63.0)?)
                        .build()?;
                    p.stroke_path(&arch, style(2.5)?, green)?;
                    // A clip that cuts segments, at a sub-pixel edge.
                    let cut: Vec<(f32, f32)> = (0..12)
                        .map(|i| (44.0 + 1.6 * i as f32, 8.0 + 9.0 * (i % 2) as f32))
                        .collect();
                    p.with_clip(Rect::new(47.3, 10.6, 11.2, 5.9)?, |p| {
                        p.stroke_polyline(&points(&cut)?, style(2.5)?, green)
                    })?;
                    Ok(())
                })?);
            }
        }
    }
    cases.extend(viewed_strokes()?);
    cases.extend(long_miters()?);
    Ok(cases)
}

/// The view factors of [`viewed_strokes`]: below and above the eight-fold
/// cap that limits a mask's raster scale, which strokes the renderers cover
/// themselves are not held to.
const VIEW_FACTORS: [f32; 2] = [3.5, 12.0];

// One factor on each side of the cap.
const _: () = assert!(VIEW_FACTORS[0] < 8.0 && VIEW_FACTORS[1] > 8.0);

/// Paints a fixture of a given logical size, as a view's content.
struct Content(f32, Paint);
impl Component for Content {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(self.0, self.0)?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        (self.1)(painter)
    }
}

/// Strokes under a view transform: each command's scale is the view's
/// factor, at scales 1 and 2. The content is laid out on a grid of four
/// units sized to fill the frame at either factor, and its widths, sub-pixel
/// ones included, are set in displayed pixels.
fn viewed_strokes() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    use pert_ui_widgets::{LineCap, LineJoin, PathBuilder, StrokeStyle};
    let red = Color::from_srgb8(230, 40, 20, 255);
    let green = Color::from_srgb8(30, 180, 60, 255);
    let translucent = Color::from_linear(0.2, 0.4, 1.0, 0.45)?;
    let mut cases = Vec::new();
    for (scale, scale_name) in [(1.0, "100%"), (2.0, "200%")] {
        for factor in VIEW_FACTORS {
            let name: &'static str = format!("strokes viewed at {factor}x {scale_name}").leak();
            // One grid unit in local units: the content fills the frame
            // less a margin. One displayed physical pixel in local units.
            let unit = (SIZE as f32 / scale as f32 - 6.0) / (4.0 * factor);
            let pixel = 1.0 / (factor * scale as f32);
            let paint = move |p: &mut Painter| -> Result<(), DrawError> {
                let style = |pixels: f32, cap: LineCap, join: LineJoin| {
                    Ok::<_, DrawError>(
                        StrokeStyle::new(Length::new(pixels * pixel)?)
                            .with_cap(cap)
                            .with_join(join),
                    )
                };
                let points = |values: &[(f32, f32)]| -> Result<Vec<Point>, DrawError> {
                    Ok(values
                        .iter()
                        .map(|&(x, y)| Point::new(x * unit, y * unit))
                        .collect::<Result<_, _>>()?)
                };
                let at = |x: f32, y: f32| Point::new(x * unit, y * unit);
                // Sharp turns, a reversal and a straight continuation.
                p.stroke_polyline(
                    &points(&[
                        (0.21, 0.37),
                        (1.43, 0.18),
                        (0.35, 0.81),
                        (1.62, 0.93),
                        (0.9, 0.93),
                        (0.9, 1.47),
                    ])?,
                    style(3.0, LineCap::Square, LineJoin::Miter)?,
                    green,
                )?;
                // A curve with round caps, and a point.
                let curve = PathBuilder::new()
                    .move_to(at(2.03, 0.31)?)
                    .quad_to(at(3.9, 0.4)?, at(2.6, 1.77)?)
                    .move_to(at(3.41, 1.63)?)
                    .close()
                    .build()?;
                p.stroke_path(&curve, style(2.5, LineCap::Round, LineJoin::Round)?, red)?;
                // A closed path with bevels, translucent.
                let closed = PathBuilder::new()
                    .move_to(at(0.3, 2.1)?)
                    .line_to(at(1.9, 2.4)?)
                    .line_to(at(0.8, 3.7)?)
                    .close()
                    .build()?;
                p.stroke_path(
                    &closed,
                    style(4.0, LineCap::Butt, LineJoin::Bevel)?,
                    translucent,
                )?;
                // Widths below a displayed pixel.
                p.stroke_polyline(
                    &points(&[(2.2, 2.33), (3.9, 2.61)])?,
                    style(0.6, LineCap::Butt, LineJoin::Miter)?,
                    green,
                )?;
                p.stroke_polyline(
                    &points(&[(2.2, 3.07), (3.9, 2.88)])?,
                    style(0.25, LineCap::Butt, LineJoin::Miter)?,
                    red,
                )
            };
            let mut ui = crate::noto_runtime();
            ui.set_viewport(Viewport::from_physical(
                PhysicalExtent::new(SIZE, SIZE),
                scale,
            )?)?;
            let zoom = ZoomController::new(&ui);
            ui.mount_tree(Element::new(
                "view",
                ZoomView::new([(
                    Point::ZERO,
                    Element::new("content", Content(4.0 * unit, Box::new(paint))),
                )])
                .controller(&zoom),
            ))?;
            // At a sub-pixel phase.
            zoom.set(ViewTransform::new(
                ViewScale::new(factor)?,
                Point::new(2.3, 1.7)?,
            ))?;
            ui.flush(std::time::Duration::ZERO)?;
            cases.push(Case {
                name,
                exact: false,
                scene: ui.paint()?,
            });
        }
    }
    Ok(cases)
}

/// The ratio of miter length to half width of [`long_miters`]' joins: the
/// tip lies this many half widths from the vertex. With the largest half
/// width and scale 2 the miter is 24 000 physical pixels long, within the
/// 65 536-pixel evaluation domain.
const MITER_RATIO: f32 = 4000.0;

/// Miters thousands of pixels long at turns close to a reversal, under a
/// miter limit in the thousands: one with its vertex in the frame and the
/// miter running out of it, one with only its tip's wedge in it, at scales 1
/// and 2.
fn long_miters() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    use pert_ui_widgets::{LineCap, LineJoin, StrokeStyle};
    let red = Color::from_srgb8(230, 40, 20, 255);
    let translucent = Color::from_linear(0.2, 0.4, 1.0, 0.45)?;
    let mut cases = Vec::new();
    for (scale, name) in [
        (1.0, "strokes: long miters 100%"),
        (2.0, "strokes: long miters 200%"),
    ] {
        cases.push(shapes(name, false, scale, move |p| {
            let style = |width: f32| -> Result<StrokeStyle, DrawError> {
                Ok(StrokeStyle::new(Length::new(width)?)
                    .with_cap(LineCap::Butt)
                    .with_join(LineJoin::Miter)
                    .with_miter_limit(2.0 * MITER_RATIO)?)
            };
            // Into the vertex along `toward` x and almost straight back:
            // 1 / cos of half the turn is the ratio for a turn of
            // pi - 2 / ratio, and the miter points on along `toward`.
            let reversal = |vertex: (f32, f32), toward: f32, length: f32| {
                let back = 2.0 / MITER_RATIO;
                [
                    (vertex.0 - toward * length, vertex.1),
                    vertex,
                    (
                        vertex.0 - toward * length * back.cos(),
                        vertex.1 + length * back.sin(),
                    ),
                ]
                .into_iter()
                .map(|(x, y)| Point::new(x, y))
                .collect::<Result<Vec<_>, _>>()
            };
            // The vertex in the frame, the miter running out to the right.
            p.stroke_polyline(&reversal((24.3, 18.6), 1.0, 20.0)?, style(5.0)?, red)?;
            // The vertex 12 000 pixels to the right and only the tip's
            // wedge, narrower than a pixel, in the frame.
            let half = 3.0;
            p.stroke_polyline(
                &reversal((12.4 + half * MITER_RATIO, 44.2), -1.0, 300.0)?,
                style(2.0 * half)?,
                translucent,
            )
        })?);
    }
    Ok(cases)
}

/// The shape fixtures: every geometry at sub-pixel phases and three scales.
fn shape_corpus() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    let red = Color::from_srgb8(230, 40, 20, 255);
    let green = Color::from_srgb8(30, 180, 60, 255);
    let translucent = Color::from_linear(0.2, 0.4, 1.0, 0.45)?;
    let orange = Color::from_linear(1.0, 0.5, 0.0, 0.3)?;
    let length = |value: f32| Length::new(value);
    let mut cases = Vec::new();
    for (scale, name) in [
        (1.0, "shapes: rounded and cut, scale 1"),
        (1.25, "shapes: rounded and cut, scale 1.25"),
        (2.0, "shapes: rounded and cut, scale 2"),
    ] {
        cases.push(shapes(name, true, scale, move |p| {
            // Opaque exact colors at fractional positions: interiors are exact.
            p.draw_shape(
                Rect::new(1.3, 1.7, 14.4, 9.2)?,
                Shape::rounded(length(3.0)?),
                ShapeStyle::fill(red),
            )?;
            let mixed = Shape::rounded(length(2.5)?)
                .with_corner(CornerPosition::TopRight, Corner::cut(length(4.0)?))
                .with_corner(CornerPosition::BottomLeft, Corner::SQUARE);
            p.draw_shape(
                Rect::new(17.6, 2.2, 12.1, 10.9)?,
                mixed,
                ShapeStyle::fill(green).with_border(length(1.0)?, red),
            )?;
            // One corner past half, round and cut, and a radius below a pixel.
            let single =
                Shape::RECTANGLE.with_corner(CornerPosition::TopLeft, Corner::round(length(9.0)?));
            p.draw_shape(
                Rect::new(1.1, 13.4, 14.0, 9.0)?,
                single,
                ShapeStyle::fill(green),
            )?;
            p.draw_shape(
                Rect::new(17.2, 14.6, 12.0, 8.0)?,
                Shape::cut_top_right(length(8.0)?),
                ShapeStyle::fill(red),
            )?;
            p.draw_shape(
                Rect::new(1.4, 24.3, 6.0, 5.0)?,
                Shape::rounded(length(0.6)?),
                ShapeStyle::fill(red),
            )?;
            // Corners that do not fit, a border wider than half and a hairline.
            p.draw_shape(
                Rect::new(9.3, 24.1, 9.0, 5.5)?,
                Shape::rounded(length(20.0)?),
                ShapeStyle::fill(green).with_border(length(1.5)?, red),
            )?;
            p.draw_shape(
                Rect::new(20.2, 24.4, 9.0, 4.0)?,
                Shape::rounded(length(1.5)?),
                ShapeStyle::fill(green).with_border(length(3.0)?, red),
            )?;
            p.stroke_shape(
                Rect::new(1.2, 30.1, 0.4, 1.2)?,
                Shape::cut_top_right(length(0.3)?),
                length(0.2)?,
                green,
            )
        })?);
    }
    for (scale, name) in [
        (1.0, "shapes: translucent, scale 1"),
        (1.25, "shapes: translucent, scale 1.25"),
        (2.0, "shapes: translucent, scale 2"),
    ] {
        cases.push(shapes(name, false, scale, move |p| {
            // A translucent border over a translucent fill, over a fill.
            p.fill_rect(Rect::new(4.0, 4.0, 20.0, 20.0)?, red);
            p.draw_shape(
                Rect::new(2.3, 2.6, 26.2, 16.4)?,
                Shape::rounded(length(5.0)?)
                    .with_corner(CornerPosition::BottomRight, Corner::cut(length(6.0)?)),
                ShapeStyle::fill(translucent).with_border(length(2.0)?, orange),
            )?;
            // Clipped at fractional edges.
            p.with_clip(Rect::new(6.4, 20.3, 17.7, 7.1)?, |p| {
                p.draw_shape(
                    Rect::new(2.0, 18.0, 27.0, 12.0)?,
                    Shape::rounded(length(4.0)?),
                    ShapeStyle::fill(orange).with_border(length(1.0)?, translucent),
                )
            })
        })?);
    }
    for (scale, name) in [
        (1.0, "shapes: arcs and triangles, scale 1"),
        (1.25, "shapes: arcs and triangles, scale 1.25"),
        (2.0, "shapes: arcs and triangles, scale 2"),
    ] {
        cases.push(shapes(name, false, scale, move |p| {
            // A full ring, a part with caps, a thin stroke and a tiny arc.
            p.stroke_arc(
                Point::new(8.3, 8.6)?,
                length(6.0)?,
                0.0,
                360.0,
                length(2.0)?,
                red,
            )?;
            p.stroke_arc(
                Point::new(22.7, 8.2)?,
                length(6.0)?,
                33.0,
                200.0,
                length(2.5)?,
                green,
            )?;
            p.stroke_arc(
                Point::new(8.4, 23.1)?,
                length(6.0)?,
                -70.0,
                290.0,
                length(0.4)?,
                red,
            )?;
            p.stroke_arc(
                Point::new(18.0, 20.0)?,
                length(1.2)?,
                10.0,
                90.0,
                length(0.8)?,
                green,
            )?;
            p.stroke_arc(
                Point::new(25.1, 25.4)?,
                length(4.0)?,
                271.0,
                0.5,
                length(3.0)?,
                translucent,
            )?;
            // Triangles in both windings, an obtuse one and a sliver.
            p.fill_triangle(
                [
                    Point::new(14.2, 14.1)?,
                    Point::new(21.9, 15.3)?,
                    Point::new(15.4, 19.8)?,
                ],
                translucent,
            )?;
            p.fill_triangle(
                [
                    Point::new(22.3, 16.2)?,
                    Point::new(24.1, 23.7)?,
                    Point::new(30.6, 17.4)?,
                ],
                orange,
            )?;
            p.fill_triangle(
                [
                    Point::new(1.2, 30.4)?,
                    Point::new(30.7, 30.9)?,
                    Point::new(16.0, 31.3)?,
                ],
                red,
            )
        })?);
    }
    // Geometry far beyond the frame: relocated edges and a clipped view of a
    // large ring.
    cases.push(shapes("shapes: beyond the frame", false, 1.0, move |p| {
        p.draw_shape(
            Rect::new(-30_000.0, 40.3, 30_050.4, 30_000.0)?,
            Shape::rounded(length(9.0)?),
            ShapeStyle::fill(translucent).with_border(length(2.0)?, red),
        )?;
        p.stroke_arc(
            Point::new(-900.0, 20.0)?,
            length(940.0)?,
            350.0,
            20.0,
            length(3.0)?,
            green,
        )
    })?);
    cases.push(domain_edge_case()?);
    for (scale, name) in [
        (1.0, "shapes: thresholds, scale 1"),
        (1.25, "shapes: thresholds, scale 1.25"),
        (2.0, "shapes: thresholds, scale 2"),
    ] {
        cases.push(shapes(name, false, scale, move |p| {
            // Border widths on either side of the rounding threshold.
            for (index, width) in [1.49f32, 1.5, 0.49, 0.5, 2.5].into_iter().enumerate() {
                p.draw_shape(
                    Rect::new(1.3 + 6.1 * index as f32, 1.2, 5.2, 7.4)?,
                    Shape::rounded(length(1.5)?),
                    ShapeStyle::fill(translucent).with_border(length(width)?, red),
                )?;
            }
            // Arcs approaching zero width and zero sweep.
            for (index, (sweep, width)) in [
                (300.0f32, 0.05f32),
                (300.0, 0.004),
                (0.01, 2.0),
                (0.01, 0.3),
                (359.99, 1.0),
            ]
            .into_iter()
            .enumerate()
            {
                p.stroke_arc(
                    Point::new(4.2 + 6.0 * index as f32, 14.3)?,
                    length(2.4)?,
                    17.0,
                    sweep,
                    length(width)?,
                    green,
                )?;
            }
            // Triangles close to degenerate: a short edge and a thin needle.
            p.fill_triangle(
                [
                    Point::new(2.0, 20.0)?,
                    Point::new(2.01, 20.0)?,
                    Point::new(2.0, 30.0)?,
                ],
                red,
            )?;
            p.fill_triangle(
                [
                    Point::new(5.0, 20.3)?,
                    Point::new(30.0, 20.4)?,
                    Point::new(5.0, 20.5)?,
                ],
                green,
            )?;
            p.fill_triangle(
                [
                    Point::new(5.1, 23.2)?,
                    Point::new(12.3, 23.2)?,
                    Point::new(8.7, 23.9)?,
                ],
                orange,
            )
        })?);
    }
    Ok(cases)
}

/// Shapes whose prepared parameters lie far from the span, near the
/// evaluation domain's limit of 65 536 pixels, where `f32` has the fewest
/// fraction bits left.
fn domain_edge_case() -> Result<Case, Box<dyn std::error::Error>> {
    let red = Color::from_srgb8(230, 40, 20, 255);
    let green = Color::from_srgb8(30, 180, 60, 255);
    let translucent = Color::from_linear(0.2, 0.4, 1.0, 0.45)?;
    let length = |value: f32| Length::new(value);
    shapes("shapes: near the domain's edge", false, 1.0, move |p| {
        // A corner radius of about 16 000 pixels, whose center is that far
        // from the frame.
        p.draw_shape(
            Rect::new(-32_000.0, -32_000.0, 32_050.3, 32_040.6)?,
            Shape::rounded(length(30_000.0)?),
            ShapeStyle::fill(translucent).with_border(length(2.0)?, red),
        )?;
        // An arc of radius 30 020 around a center 30 000 pixels to the left.
        p.stroke_arc(
            Point::new(-30_000.0, 31.7)?,
            length(30_020.0)?,
            355.0,
            10.0,
            length(3.0)?,
            green,
        )?;
        // A triangle with a vertex 65 000 pixels away.
        p.fill_triangle(
            [
                Point::new(-65_000.0, 10.2)?,
                Point::new(40.3, 44.1)?,
                Point::new(40.3, 60.2)?,
            ],
            red,
        )
    })
}

#[test]
fn the_stroke_fixtures_reach_view_scales_and_long_miters() -> Result<(), Box<dyn std::error::Error>>
{
    /// Each stroke command's scale and prepared stroke.
    fn strokes(case: &Case) -> Result<Vec<(f32, PreparedStroke)>, Box<dyn std::error::Error>> {
        let mapping = FrameMapping::new(SIZE, SIZE, case.scene.viewport())?;
        let mut strokes = Vec::new();
        for command in case.scene.commands() {
            if let DrawCommand::DrawVector {
                vector,
                origin,
                scale,
                clip,
                ..
            } = *command
            {
                let vector = case.scene.vector(vector).ok_or("missing vector")?;
                let stroke = PreparedStroke::new(vector, origin, scale, clip, &mapping)?
                    .ok_or_else(|| format!("{}: a stroke draws nothing", case.name))?;
                strokes.push((scale, stroke));
            }
        }
        Ok(strokes)
    }
    // Every stroke of a viewed case is scaled by its view, below and above
    // eight, and the sub-pixel ones are thinner than a pixel as displayed.
    let viewed = viewed_strokes()?;
    assert_eq!(viewed.len(), 2 * VIEW_FACTORS.len());
    for (case, factor) in viewed.iter().zip(VIEW_FACTORS.iter().cycle()) {
        let strokes = strokes(case)?;
        assert_eq!(strokes.len(), 5, "{}", case.name);
        assert!(
            strokes.iter().all(|(scale, _)| scale == factor),
            "{}",
            case.name
        );
        let thin = strokes
            .iter()
            .filter(|(_, stroke)| stroke.thin() < 1.0)
            .count();
        assert_eq!(thin, 2, "{}", case.name);
    }
    // Each long miter is a miter join whose wedge reaches thousands of
    // pixels from the vertex: the one in the frame through its join's
    // reach, the far one through its vertex.
    const MITER: u32 = 3 << 6;
    for case in long_miters()? {
        let strokes = strokes(&case)?;
        let [(_, near), (_, far)] = &strokes[..] else {
            return Err(format!("{}: not two strokes", case.name).into());
        };
        let miter = |stroke: &PreparedStroke| {
            stroke
                .segments()
                .iter()
                .find(|segment| segment.flags & (3 << 6) == MITER)
                .copied()
        };
        let near = miter(near).ok_or("the near stroke has no miter")?;
        assert!(near.end_k > 8_000.0, "{}: {near:?}", case.name);
        let far = miter(far).ok_or("the far stroke has no miter")?;
        assert!(far.b[0] > 10_000.0, "{}: {far:?}", case.name);
        assert!(
            far.b[0] < MITER_RATIO * 3.0 * 2.0 + SIZE as f32,
            "{}: {far:?}",
            case.name
        );
    }
    Ok(())
}

#[test]
fn the_domain_fixture_evaluates_far_from_its_span() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_widgets::ShapeParameters;
    let case = domain_edge_case()?;
    let mapping = FrameMapping::new(SIZE, SIZE, case.scene.viewport())?;
    let mut farthest = Vec::new();
    for command in case.scene.commands() {
        let DrawCommand::DrawShape {
            geometry,
            border,
            clip,
            ..
        } = command
        else {
            continue;
        };
        let shape = PreparedShape::new(geometry, border.as_ref(), *clip, &mapping)?
            .ok_or("a domain fixture shape draws nothing")?;
        farthest.push(match shape.parameters() {
            ShapeParameters::Rect { outer, .. } => outer
                .corners()
                .iter()
                .map(|corner| corner.size())
                .fold(0.0f32, f32::max),
            ShapeParameters::Arc { center, radius, .. } => center[0].abs().min(radius),
            ShapeParameters::Triangle { vertices, .. } => vertices
                .iter()
                .flatten()
                .fold(0.0f32, |a, b| a.max(b.abs())),
            _ => 0.0,
        });
    }
    // The corner, the arc and the triangle, each with a parameter of at
    // least 16 000 pixels, the last close to the limit.
    assert_eq!(farthest.len(), 3, "{farthest:?}");
    assert!(
        farthest.iter().all(|value| *value >= 16_000.0),
        "{farthest:?}"
    );
    assert!(farthest[2] >= 64_000.0, "{farthest:?}");
    Ok(())
}

fn text_mode_case(
    name: &'static str,
    mode: TextRenderingMode,
    scale: f64,
) -> Result<Case, Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::from_physical(
        pert_ui_widgets::PhysicalExtent::new(SIZE, SIZE),
        scale,
    )?)?;
    ui.ui_settings().set_text_rendering(mode)?;
    ui.mount_tree(Element::new(
        "text",
        Fixture(Box::new(|p| {
            p.text("Il1 O0", None, TextStyle::Body)?
                .paint(p, Point::new(3.25, 7.25)?, Color::WHITE)
        })),
    ))?;
    ui.flush(std::time::Duration::ZERO)?;
    Ok(Case {
        name,
        exact: false,
        scene: ui.paint()?,
    })
}

fn rich_icon_case(name: &'static str, scale: f64) -> Result<Case, Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::from_physical(
        pert_ui_widgets::PhysicalExtent::new(SIZE, SIZE),
        scale,
    )?)?;
    ui.ui_settings()
        .set_text_rendering(TextRenderingMode::PhaseLine)?;
    ui.mount_tree(Element::new(
        "rich",
        Fixture(Box::new(|p| {
            let rich = RichText::new().text("H").gap().tinted_icon(
                Icon::Settings,
                TextColor::Literal(Color::from_srgb8(255, 0, 0, 255)),
            );
            p.rich_text(&rich, None, TextStyle::Body)?.paint(
                p,
                Point::new(3.25, 7.25)?,
                Color::WHITE,
            )
        })),
    ))?;
    ui.flush(std::time::Duration::ZERO)?;
    Ok(Case {
        name,
        exact: false,
        scene: ui.paint()?,
    })
}

fn checker() -> Result<RasterImage, DrawError> {
    let mut pixels = Vec::new();
    for index in 0..16u32 {
        let on = (index % 4 + index / 4) % 2 == 0;
        pixels.extend_from_slice(if on {
            &[230, 90, 20, 255]
        } else {
            &[20, 60, 200, 255]
        });
    }
    RasterImage::from_srgba8(4, 4, pixels).map_err(DrawError::from)
}

fn gradient_corpus() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    use pert_ui_widgets::{Gradient, GradientExtend, GradientSpace};
    let mut cases = Vec::new();
    for scale in [1., 1.25, 2.] {
        for space in [
            GradientSpace::Oklab,
            GradientSpace::Linear,
            GradientSpace::Srgb,
        ] {
            cases.push(shapes(
                "gradient shape and border",
                false,
                scale,
                move |p| {
                    let stops = [
                        (0., Color::from_srgb8(200, 22, 130, 30)),
                        (0.5, Color::ACCENT),
                        (0.5, Color::SURFACE),
                        (1., Color::from_srgb8(12, 200, 35, 215)),
                    ];
                    let fill = Gradient::linear(Point::new(4., 0.)?, Point::new(44., 0.)?, stops)?
                        .with_space(space)
                        .with_extend(GradientExtend::Repeat);
                    let border = Gradient::radial(
                        Point::new(12.25, 12.5)?,
                        Size::new(17., 13.)?,
                        0.25,
                        stops,
                    )?
                    .with_space(space)
                    .with_extend(GradientExtend::Reflect);
                    p.with_clip(Rect::new(2., 0., 48., 46.)?, |p| {
                        p.draw_shape(
                            Rect::new(0., 0., 52., 43.)?,
                            Shape::rounded(Length::new(5.)?),
                            ShapeStyle::fill(fill).with_border(Length::new(4.)?, border),
                        )
                    })
                },
            )?);
        }
    }
    // The runtime's independent exact-color tests cover these same pixel
    // centers. Retain them in the hardware corpus as well.
    for radial in [false, true] {
        cases.push(shapes(
            "gradient exact hard-stop side",
            false,
            1.,
            move |p| {
                let black = Color::from_srgb8(0, 0, 0, 255);
                let stops = [(0., black), (0.5, black), (0.5, Color::WHITE)];
                let origin = Point::new(0.5, 0.5)?;
                let gradient = if radial {
                    Gradient::radial(origin, Size::from([74, 74]), 0., stops)?
                } else {
                    Gradient::linear(origin, Point::new(2.5, 12.5)?, stops)?
                };
                p.fill_rect(Rect::new(0., 0., 50., 45.)?, gradient);
                Ok(())
            },
        )?);
    }
    // A hard stop that is the gradient's first stop, away from zero. The
    // shader's stop search starts after the first stop, so the side of this
    // boundary is the one case it decides apart from the reference's search
    // over every stop. Boundaries pass through and beside pixel centers.
    for scale in [1., 1.25, 1.5, 2.] {
        for radial in [false, true] {
            for extend in [
                GradientExtend::Pad,
                GradientExtend::Repeat,
                GradientExtend::Reflect,
            ] {
                cases.push(shapes(
                    "gradient first stop is a hard stop",
                    false,
                    scale,
                    move |p| {
                        let black = Color::from_srgb8(0, 0, 0, 255);
                        let stops = [(0.375, black), (0.375, Color::WHITE), (1., black)];
                        let origin = Point::new(0.5, 0.5)?;
                        let gradient = if radial {
                            Gradient::radial(origin, Size::from([32, 32]), 0., stops)?
                        } else {
                            Gradient::linear(origin, Point::new(16.5, 8.5)?, stops)?
                        }
                        .with_extend(extend);
                        p.fill_rect(Rect::new(0., 0., 50., 45.)?, gradient);
                        Ok(())
                    },
                )?);
            }
        }
    }
    // Gradient masks (including QuarterTurn and MaskBlend::Text), vector fills,
    // vector strokes, arcs, and triangles across scales.
    for scale in [1.0, 1.25, 2.0] {
        cases.push(shapes(
            "gradient masks, vectors, arc and triangle",
            false,
            scale,
            move |p| {
                let stops = [
                    (0.0, Color::from_srgb8(230, 60, 40, 255)),
                    (0.5, Color::from_srgb8(40, 200, 120, 180)),
                    (1.0, Color::from_srgb8(40, 90, 240, 255)),
                ];
                let horiz = Gradient::linear(Point::new(0.0, 0.0)?, Point::new(56.0, 0.0)?, stops)?;
                let radial =
                    Gradient::radial(Point::new(28.0, 28.0)?, Size::from([24, 20]), 0.1, stops)?;
                let mask = MaskImage::new(
                    4,
                    4,
                    vec![
                        0, 64, 192, 255, //
                        32, 128, 255, 220, //
                        96, 200, 180, 128, //
                        255, 160, 64, 0,
                    ],
                )?;
                p.draw_mask_turned(
                    &mask,
                    Rect::new(2.0, 2.0, 16.0, 14.0)?,
                    horiz.clone(),
                    QuarterTurn::Right,
                );
                p.draw_mask_blended(
                    &mask,
                    Rect::new(22.0, 2.0, 16.0, 14.0)?,
                    horiz.clone(),
                    QuarterTurn::None,
                    pert_ui_widgets::MaskBlend::Text,
                );
                p.draw_mask_blended(
                    &mask,
                    Rect::new(34.0, 44.0, 16.0, 10.0)?,
                    horiz.clone(),
                    QuarterTurn::None,
                    pert_ui_widgets::MaskBlend::Squared,
                );
                p.fill_ellipse(Rect::new(40.0, 2.0, 14.0, 14.0)?, radial.clone())?;
                p.stroke_polyline(
                    &[
                        Point::new(4.0, 24.0)?,
                        Point::new(18.0, 32.0)?,
                        Point::new(30.0, 22.0)?,
                    ],
                    pert_ui_widgets::StrokeStyle::new(Length::new(3.0)?)
                        .with_cap(pert_ui_widgets::LineCap::Round)
                        .with_join(pert_ui_widgets::LineJoin::Miter),
                    horiz.clone(),
                )?;
                p.stroke_arc(
                    Point::new(44.0, 30.0)?,
                    Length::new(9.0)?,
                    -45.0,
                    240.0,
                    Length::new(3.0)?,
                    radial,
                )?;
                p.fill_triangle(
                    [
                        Point::new(6.0, 46.0)?,
                        Point::new(26.0, 42.0)?,
                        Point::new(18.0, 56.0)?,
                    ],
                    horiz,
                )?;
                Ok(())
            },
        )?);
    }
    // Sweep gradients: spaces, scales, partial Pad (with hard stop at 1.0),
    // narrow spans, Repeat (integer & non-integer), Reflect (even & odd ratio),
    // 45-degree diagonal start-ray seam, interior hard stops, and sweep on
    // shapes, borders, masks, vectors, arcs and triangles.
    for scale in [1.0, 1.25, 2.0] {
        for space in [
            GradientSpace::Oklab,
            GradientSpace::Linear,
            GradientSpace::Srgb,
        ] {
            cases.push(shapes(
                "sweep gradient full and border",
                false,
                scale,
                move |p| {
                    let stops = [
                        (0.0, Color::from_srgb8(230, 50, 40, 255)),
                        (0.5, Color::from_srgb8(40, 200, 110, 180)),
                        (0.5, Color::from_srgb8(30, 80, 230, 255)),
                        (1.0, Color::from_srgb8(240, 210, 40, 255)),
                    ];
                    let fill = Gradient::sweep(Point::new(26.25, 24.5)?, 45.0, 360.0, stops)?
                        .with_space(space);
                    let border = Gradient::sweep(Point::new(26.25, 24.5)?, -90.0, 120.0, stops)?
                        .with_space(space)
                        .with_extend(GradientExtend::Reflect);
                    p.draw_shape(
                        Rect::new(2.0, 2.0, 48.0, 44.0)?,
                        Shape::rounded(Length::new(6.0)?),
                        ShapeStyle::fill(fill).with_border(Length::new(4.0)?, border),
                    )
                },
            )?);
        }
    }
    for (name, start, sweep, extend, hard_end) in [
        (
            "sweep partial 90 pad with hard end",
            0.0,
            90.0,
            GradientExtend::Pad,
            true,
        ),
        (
            "sweep partial 135 pad",
            45.0,
            135.0,
            GradientExtend::Pad,
            false,
        ),
        (
            "sweep narrow 5 repeat",
            15.0,
            5.0,
            GradientExtend::Repeat,
            false,
        ),
        (
            "sweep narrow 1 repeat",
            0.0,
            1.0,
            GradientExtend::Repeat,
            false,
        ),
        (
            "sweep non-integer 110 repeat",
            30.0,
            110.0,
            GradientExtend::Repeat,
            false,
        ),
        (
            "sweep even 90 reflect",
            45.0,
            90.0,
            GradientExtend::Reflect,
            false,
        ),
        (
            "sweep odd 120 reflect",
            0.0,
            120.0,
            GradientExtend::Reflect,
            false,
        ),
    ] {
        cases.push(shapes(name, false, 1.25, move |p| {
            let black = Color::from_srgb8(0, 0, 0, 255);
            let red = Color::from_srgb8(230, 40, 40, 255);
            let blue = Color::from_srgb8(40, 90, 240, 255);
            let gradient = if hard_end {
                Gradient::sweep(
                    Point::new(25.6, 25.6)?,
                    start,
                    sweep,
                    [
                        (0.0, red),
                        (0.5, black),
                        (0.5, Color::WHITE),
                        (1.0, black),
                        (1.0, blue),
                    ],
                )?
            } else {
                Gradient::sweep(
                    Point::new(25.6, 25.6)?,
                    start,
                    sweep,
                    [(0.0, black), (0.5, red), (0.5, blue), (1.0, Color::WHITE)],
                )?
            }
            .with_extend(extend);
            p.fill_rect(Rect::new(0.0, 0.0, 50.0, 50.0)?, gradient);
            Ok(())
        })?);
    }
    cases.push(shapes("sweep masks, arc and triangle", false, 1.25, |p| {
        let stops = [
            (0.0, Color::from_srgb8(230, 60, 40, 255)),
            (0.5, Color::from_srgb8(40, 200, 120, 200)),
            (1.0, Color::from_srgb8(40, 90, 240, 255)),
        ];
        let sweep = Gradient::sweep(Point::new(24.0, 24.0)?, -90.0, 270.0, stops)?;
        let mask = MaskImage::new(
            4,
            4,
            vec![
                0, 64, 192, 255, //
                32, 128, 255, 220, //
                96, 200, 180, 128, //
                255, 160, 64, 0,
            ],
        )?;
        p.draw_mask_turned(
            &mask,
            Rect::new(2.0, 2.0, 16.0, 14.0)?,
            sweep.clone(),
            QuarterTurn::Left,
        );
        p.draw_mask_blended(
            &mask,
            Rect::new(22.0, 2.0, 16.0, 14.0)?,
            sweep.clone(),
            QuarterTurn::None,
            pert_ui_widgets::MaskBlend::Text,
        );
        p.stroke_arc(
            Point::new(34.0, 32.0)?,
            Length::new(10.0)?,
            -120.0,
            240.0,
            Length::new(3.5)?,
            sweep.clone(),
        )?;
        p.fill_triangle(
            [
                Point::new(4.0, 44.0)?,
                Point::new(22.0, 36.0)?,
                Point::new(16.0, 50.0)?,
            ],
            sweep,
        )?;
        Ok(())
    })?);
    Ok(cases)
}

/// Analytic box-shadow fixtures: square, round, cut, asymmetric, overlapping
/// diagonal corners, zero-blur, offset, positive/negative spread, solid_box
/// fast path, white glow on dark, and clipped spans across 100%, 125% and 200%.
/// Each case draws a single shadow so translucent shadows do not overlap each
/// other and compound independent ±1 sRGB rounding differences.
fn shadow_corpus() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    let mut cases = Vec::new();
    let scales = [
        (
            1.0,
            "shadows: blurred rounded 100%",
            "shadows: cut and negative spread 100%",
            "shadows: diagonal clipped 100%",
            "shadows: zero blur spread 100%",
            "shadows: glow and solid box 100%",
        ),
        (
            1.25,
            "shadows: blurred rounded 125%",
            "shadows: cut and negative spread 125%",
            "shadows: diagonal clipped 125%",
            "shadows: zero blur spread 125%",
            "shadows: glow and solid box 125%",
        ),
        (
            2.0,
            "shadows: blurred rounded 200%",
            "shadows: cut and negative spread 200%",
            "shadows: diagonal clipped 200%",
            "shadows: zero blur spread 200%",
            "shadows: glow and solid box 200%",
        ),
    ];
    let light_bg = Color::from_srgb8(235, 238, 244, 255);
    cases.push(shapes(
        "inner shadow collapsed and coincident holes",
        false,
        1.,
        |p| {
            p.fill_rect(
                Rect::new(0., 0., 64., 64.)?,
                Color::from_srgb8(0, 0, 0, 255),
            );
            for (x, spread) in [(2., 80.), (34., 0.)] {
                p.inner_shadow_shape(
                    Rect::new(x, 4., 26., 52.)?,
                    Shape::rounded(Length::from(5)),
                    Shadow::new(Length::ZERO).with_spread(spread)?,
                    Color::WHITE,
                );
            }
            Ok(())
        },
    )?);
    for (scale, n_round, n_cut, n_diag, n_sharp, n_glow) in scales {
        cases.push(shapes(
            match scale {
                1.0 => "inner shadow 100%",
                1.25 => "inner shadow 125%",
                _ => "inner shadow 200%",
            },
            false,
            scale,
            move |p| {
                p.fill_rect(
                    Rect::new(0., 0., 64., 64.)?,
                    Color::from_srgb8(0, 0, 0, 255),
                );
                let shape = Shape::rounded(Length::from(9))
                    .with_corner(CornerPosition::BottomRight, Corner::cut(Length::from(8)));
                p.inner_shadow_shape(
                    Rect::new(1.3, 1.7, 30., 28.)?,
                    shape,
                    Shadow::new(Length::from(4))
                        .with_offset(Point::new(1., 2.)?)
                        .with_spread(-0.5)?,
                    Color::WHITE,
                );
                p.with_opacity(pert_ui_widgets::Opacity::new(0.8)?, |p| {
                    p.with_shape_clip(Rect::new(6., 32., 48., 29.)?, shape, |p| {
                        p.inner_shadow_shape(
                            Rect::new(3., 34., 42., 24.)?,
                            shape,
                            Shadow::new(Length::ZERO).with_spread(3.)?,
                            Color::WHITE,
                        );
                        Ok::<(), DrawError>(())
                    })
                })
            },
        )?);
        cases.push(shapes(n_round, false, scale, move |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 64.0, 64.0)?, light_bg);
            let shadow = Shadow::new(Length::new(8.0)?).with_offset(Point::new(0.0, 3.0)?);
            let rect = Rect::new(18.0, 18.0, 28.0, 24.0)?;
            let shape = Shape::rounded(Length::new(6.0)?);
            p.shadow_shape(
                rect,
                shape,
                shadow,
                Color::from_linear(0.0, 0.0, 0.0, 0.45)?,
            );
            p.fill_shape(rect, shape, Color::WHITE)?;
            Ok(())
        })?);

        cases.push(shapes(n_cut, false, scale, move |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 64.0, 64.0)?, light_bg);
            let shadow = Shadow::new(Length::new(6.0)?)
                .with_offset(Point::new(2.5, 2.0)?)
                .with_spread(-1.0)?;
            let rect = Rect::new(16.0, 18.0, 28.0, 24.0)?;
            let shape = Shape::RECTANGLE
                .with_corner(CornerPosition::TopLeft, Corner::cut(Length::new(8.0)?))
                .with_corner(
                    CornerPosition::BottomRight,
                    Corner::round(Length::new(7.0)?),
                );
            p.shadow_shape(rect, shape, shadow, Color::from_linear(0.0, 0.0, 0.0, 0.5)?);
            p.fill_shape(rect, shape, Color::WHITE)?;
            Ok(())
        })?);

        cases.push(shapes(n_diag, false, scale, move |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 64.0, 64.0)?, light_bg);
            // Overlapping diagonal corners (no flat middle band) + clip.
            let shadow = Shadow::new(Length::new(5.0)?);
            let rect = Rect::new(22.0, 22.0, 20.0, 20.0)?;
            let shape = Shape::RECTANGLE
                .with_corner(CornerPosition::TopLeft, Corner::round(Length::new(14.0)?))
                .with_corner(
                    CornerPosition::BottomRight,
                    Corner::round(Length::new(14.0)?),
                );
            let color = Color::from_linear(0.0, 0.0, 0.0, 0.55)?;
            p.with_clip(Rect::new(14.0, 16.0, 34.0, 30.0)?, |p| {
                p.shadow_shape(rect, shape, shadow, color);
            });
            Ok(())
        })?);

        cases.push(shapes(n_sharp, false, scale, move |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 64.0, 64.0)?, light_bg);
            // Unblurred offset shadow with positive spread.
            let shadow = Shadow::new(Length::new(0.0)?)
                .with_offset(Point::new(3.0, 3.0)?)
                .with_spread(2.0)?;
            let rect = Rect::new(18.0, 18.0, 24.0, 20.0)?;
            let shape = Shape::rounded(Length::new(4.0)?);
            p.shadow_shape(rect, shape, shadow, Color::from_linear(0.0, 0.0, 0.0, 0.6)?);
            Ok(())
        })?);

        cases.push(shapes(n_glow, false, scale, move |p| {
            // Large box so `solid_box` (>= 256 px in cfg(test)) exercises the
            // perimeter-strip + fill-quad split path on wgpu.
            let shadow = Shadow::new(Length::new(4.0)?);
            let rect = Rect::new(12.0, 12.0, 40.0, 40.0)?;
            p.shadow_shape(
                rect,
                Shape::rounded(Length::new(4.0)?),
                shadow,
                Color::WHITE,
            );
            Ok(())
        })?);
    }
    // Coverage shadows reach both renderers as the same lowered masks.
    for (scale, name) in [
        (1.0, "shadows: text, path and mask casters 100%"),
        (1.5, "shadows: text, path and mask casters 150%"),
    ] {
        cases.push(shapes(name, false, scale, move |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 64.0, 64.0)?, light_bg);
            let text = p.text("Ag", None, pert_ui_widgets::TextStyle::Heading)?;
            let at = Point::new(4.0, 2.0)?;
            let glow = Shadow::new(Length::new(4.0)?).with_spread(1.0)?;
            // The text over its glow: where both cover a pixel, each may
            // differ by the tolerance tier.
            text.paint_shadow(p, at, glow, Color::from_linear(0.9, 0.3, 0.0, 0.8)?)?;
            text.paint(p, at, Color::from_linear(0.0, 0.0, 0.0, 1.0)?)?;
            let line = pert_ui_widgets::Path::polyline([
                Point::new(6.0, 52.0)?,
                Point::new(30.0, 36.0)?,
                Point::new(58.0, 50.0)?,
            ])?;
            let stroke = pert_ui_widgets::StrokeStyle::new(Length::new(2.0)?);
            p.shadow_path(
                &line,
                pert_ui_widgets::VectorStyle::Stroke(stroke),
                Shadow::new(Length::new(6.0)?).with_offset(Point::new(0.0, 3.0)?),
                Color::from_linear(0.0, 0.0, 0.0, 0.5)?,
            )?;
            p.stroke_path(&line, stroke, Color::from_linear(0.1, 0.2, 0.8, 1.0)?)?;
            let mask =
                pert_ui_widgets::MaskImage::new(8, 8, (0..64).map(|i| (i * 4) as u8).collect())?;
            p.shadow_mask(
                &mask,
                Rect::new(44.0, 6.0, 12.0, 12.0)?,
                Shadow::new(Length::new(3.0)?).with_spread(-1.0)?,
                Color::from_linear(0.0, 0.3, 0.1, 0.7)?,
            );
            // An outline: spread alone, a crisp band around the mask.
            let disc = pert_ui_widgets::MaskImage::new(
                10,
                10,
                (0..100)
                    .map(|i| {
                        let (x, y) = (f32::from(i as u8 % 10) - 4.5, f32::from(i as u8 / 10) - 4.5);
                        (255.0 * (4.5 - x.hypot(y)).clamp(0.0, 1.0)) as u8
                    })
                    .collect(),
            )?;
            let ring = Rect::new(46.0, 22.0, 10.0, 10.0)?;
            p.shadow_mask(
                &disc,
                ring,
                Shadow::new(Length::new(0.0)?).with_spread(1.5)?,
                Color::from_linear(0.8, 0.1, 0.4, 1.0)?,
            );
            p.draw_mask(&disc, ring, Color::from_linear(1.0, 1.0, 1.0, 1.0)?);
            Ok(())
        })?);
    }
    Ok(cases)
}

fn corpus() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    // Exact sRGB bytes, so encoding them back is exact on every backend.
    let red = Color::from_srgb8(230, 40, 20, 255);
    let green = Color::from_srgb8(30, 180, 60, 255);
    // An arbitrary linear color, whose encoding graphics APIs may round
    // differently by one step.
    let linear = Color::from_linear(0.9, 0.1, 0.05, 1.0)?;
    let translucent = Color::from_linear(0.2, 0.4, 1.0, 0.45)?;
    let orange = Color::from_linear(1.0, 0.5, 0.0, 0.3)?;
    Ok(vec![
        case("opaque clear", true, |_| Ok(()))?,
        case("opaque integer fills", true, move |p| {
            p.fill_rect(Rect::new(4.0, 4.0, 20.0, 12.0)?, red);
            p.fill_rect(Rect::new(16.0, 10.0, 30.0, 40.0)?, green);
            Ok(())
        })?,
        case("nearest image", true, |p| {
            p.draw_image(
                &checker()?,
                Rect::new(8.0, 8.0, 32.0, 32.0)?,
                ImageSampling::Nearest,
            );
            Ok(())
        })?,
        case("nearest image turned", true, |p| {
            p.draw_image_turned(
                &checker()?,
                Rect::new(8.0, 8.0, 32.0, 48.0)?,
                ImageSampling::Nearest,
                Color::WHITE,
                QuarterTurn::Right,
            );
            Ok(())
        })?,
        case("arbitrary linear color", false, move |p| {
            p.fill_rect(Rect::new(4.0, 4.0, 40.0, 20.0)?, linear);
            Ok(())
        })?,
        case("translucent overlap", false, move |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 40.0, 40.0)?, translucent);
            p.fill_rect(Rect::new(20.0, 20.0, 40.0, 40.0)?, orange);
            Ok(())
        })?,
        case("fractional edges", false, move |p| {
            p.fill_rect(Rect::new(3.2, 5.7, 20.3, 9.4)?, red);
            Ok(())
        })?,
        case("linear image", false, |p| {
            p.draw_image(
                &checker()?,
                Rect::new(4.0, 4.0, 56.0, 56.0)?,
                ImageSampling::Linear,
            );
            Ok(())
        })?,
        case("tinted mask", false, move |p| {
            let mask = MaskImage::new(3, 2, vec![0, 128, 255, 255, 64, 0])?;
            p.draw_mask(&mask, Rect::new(2.0, 2.0, 60.0, 40.0)?, translucent);
            Ok(())
        })?,
        tree(
            "text",
            1.0,
            pert_ui_widgets::Element::new("label", pert_ui_widgets::Label::new("Pert ÅÄÖ fi 42")),
        )?,
        text_mode_case("text phase line", TextRenderingMode::PhaseLine, 1.0)?,
        text_mode_case("text phase line 75%", TextRenderingMode::PhaseLine, 0.75)?,
        text_mode_case("text phase line 90%", TextRenderingMode::PhaseLine, 0.9)?,
        text_mode_case("text phase line 125%", TextRenderingMode::PhaseLine, 1.25)?,
        rich_icon_case("phase inline icon 75%", 0.75)?,
        rich_icon_case("phase inline icon 90%", 0.9)?,
        rich_icon_case("phase inline icon 125%", 1.25)?,
        tree(
            "fractional scale",
            1.5,
            pert_ui_widgets::Element::new("button", pert_ui_widgets::Button::new("Go", |_| Ok(()))),
        )?,
        tree(
            "thin rounded outline at 75%",
            0.75,
            pert_ui_widgets::Element::new(
                "outline",
                Fixture(Box::new(|p| {
                    p.stroke_shape(
                        Rect::new(10.25, 10.25, 40.0, 20.0)?,
                        Shape::rounded(Length::new(4.0)?),
                        Length::new(1.0)?,
                        Color::WHITE,
                    )
                })),
            ),
        )?,
        case("vector circle", false, move |p| {
            let circle = Path::circle(Point::new(32.0, 32.0)?, Length::new(20.0)?)?;
            p.fill_path(&circle, FillRule::NonZero, green)?;
            Ok(())
        })?,
    ])
}

/// Isolated layer fixtures: group opacity, rounded/cut/mixed/inset clips over
/// fills, gradients (verifying dynamic layer_offset Bayer dither), masks,
/// text, images, vector strokes, box shadows, and nested layers (depths 1–4)
/// across scales 100%, 125% and 200%.
fn layer_corpus() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    use pert_ui_widgets::{Container, Gradient, LayerClip, Opacity};
    let mut cases = Vec::new();
    let red = Color::from_srgb8(230, 50, 40, 255);
    let blue = Color::from_srgb8(40, 90, 235, 255);
    let green = Color::from_srgb8(40, 190, 100, 255);

    for scale in [1.0, 1.25, 2.0] {
        cases.push(shapes(
            if scale == 1.0 {
                "layers: group opacity overlap 100%"
            } else if scale == 1.25 {
                "layers: group opacity overlap 125%"
            } else {
                "layers: group opacity overlap 200%"
            },
            false,
            scale,
            move |p| {
                let g = Gradient::linear(
                    Point::new(2.0, 2.0)?,
                    Point::new(48.0, 42.0)?,
                    [(0.0, red), (0.5, green), (1.0, blue)],
                )?;
                p.with_opacity(Opacity::new(0.55)?, |p| {
                    p.fill_rect(Rect::new(4.0, 4.0, 28.0, 28.0)?, red);
                    p.fill_rect(Rect::new(14.0, 12.0, 28.0, 28.0)?, g);
                    p.text("Hi 42", None, TextStyle::Body)?.paint(
                        p,
                        Point::new(8.0, 16.0)?,
                        Color::WHITE,
                    )?;
                    Ok::<(), DrawError>(())
                })
            },
        )?);
        cases.push(shapes(
            if scale == 1.0 {
                "layers: rounded clip over primitives 100%"
            } else if scale == 1.25 {
                "layers: rounded clip over primitives 125%"
            } else {
                "layers: rounded clip over primitives 200%"
            },
            false,
            scale,
            move |p| {
                let sweep = Gradient::sweep(
                    Point::new(24.0, 24.0)?,
                    45.0,
                    360.0,
                    [(0.0, red), (0.5, green), (1.0, blue)],
                )?;
                let image = RasterImage::from_srgba8(
                    2,
                    2,
                    vec![
                        255, 60, 40, 255, 40, 220, 90, 255, //
                        40, 90, 245, 255, 240, 220, 40, 255,
                    ],
                )?;
                let mask = MaskImage::new(2, 2, vec![64, 192, 255, 128])?;
                let shape = Shape::RECTANGLE
                    .with_corner(CornerPosition::TopLeft, Corner::round(Length::new(10.0)?))
                    .with_corner(CornerPosition::TopRight, Corner::cut(Length::new(8.0)?))
                    .with_corner(
                        CornerPosition::BottomRight,
                        Corner::round(Length::new(12.0)?),
                    )
                    .with_corner(CornerPosition::BottomLeft, Corner::cut(Length::new(6.0)?));
                p.with_shape_clip(Rect::new(4.0, 4.0, 40.0, 38.0)?, shape, |p| {
                    p.fill_rect(Rect::new(4.0, 4.0, 40.0, 20.0)?, sweep.clone());
                    p.draw_image(
                        &image,
                        Rect::new(4.0, 22.0, 20.0, 20.0)?,
                        ImageSampling::Linear,
                    );
                    p.draw_mask(&mask, Rect::new(24.0, 22.0, 20.0, 20.0)?, sweep.clone());
                    p.stroke_polyline(
                        &[Point::new(4.0, 8.0)?, Point::new(44.0, 36.0)?],
                        pert_ui_widgets::StrokeStyle::new(Length::new(3.0)?),
                        sweep,
                    )?;
                    Ok::<(), DrawError>(())
                })
            },
        )?);
    }

    // Nested layers (depth 4): opacity -> rounded clip -> cut clip -> opacity.
    cases.push(shapes("layers: nested depth 4", false, 1.25, move |p| {
        let g = Gradient::radial(
            Point::new(24.0, 24.0)?,
            Size::from([22, 22]),
            0.1,
            [(0.0, red), (1.0, blue)],
        )?;
        p.with_opacity(Opacity::new(0.8)?, |p| {
            p.with_shape_clip(
                Rect::new(2.0, 2.0, 44.0, 44.0)?,
                Shape::rounded(Length::new(10.0)?),
                |p| {
                    p.fill_rect(Rect::new(2.0, 2.0, 44.0, 44.0)?, green);
                    p.with_shape_clip(
                        Rect::new(8.0, 8.0, 32.0, 32.0)?,
                        Shape::cut_top_right(Length::new(7.0)?),
                        |p| {
                            p.with_opacity(Opacity::new(0.65)?, |p| {
                                p.fill_rect(Rect::new(8.0, 8.0, 32.0, 32.0)?, g);
                                Ok(())
                            })
                        },
                    )
                },
            )
        })
    })?);

    // Container with explicit clip_shape + border_role + opacity.
    cases.push(tree(
        "layers: container clip_shape and opacity",
        1.25,
        Element::new(
            "card",
            Container::new(Element::new(
                "fill",
                Fixture(Box::new(move |p| {
                    p.fill_rect(Rect::from_size(p.size()), red);
                    p.shadow_shape(
                        Rect::new(6.0, 6.0, 20.0, 20.0)?,
                        Shape::rounded(Length::new(4.0)?),
                        Shadow::new(Length::new(4.0)?),
                        Color::from_srgb8(0, 0, 0, 140),
                    );
                    Ok(())
                })),
            ))
            .preferred_size(Size::new(44.0, 44.0)?)
            .background(blue)
            .border_role(pert_ui_widgets::ColorRole::PanelBorder)
            .clip_shape(Shape::rounded(Length::new(9.0)?))
            .opacity(Opacity::new(0.85)?),
        ),
    )?);

    // Exact-tier check: an opaque sRGB8 fill inside an opacity-1.0 rounded clip
    // passes through the sRGB8 layer buffer with zero interior error.
    cases.push(shapes(
        "layers: exact opaque fill in rounded clip",
        true,
        1.0,
        move |p| {
            p.with_shape_clip(
                Rect::new(4.0, 4.0, 48.0, 48.0)?,
                Shape::rounded(Length::new(10.0)?),
                |p| {
                    p.fill_rect(Rect::new(4.0, 4.0, 48.0, 48.0)?, red);
                    p.fill_rect(Rect::new(14.0, 14.0, 28.0, 28.0)?, blue);
                    Ok::<(), DrawError>(())
                },
            )
        },
    )?);

    // Explicit InsetRect clip via `clip_children_shape` matching `stroke_shape` inner edge.
    struct InsetParent(Option<Element>, Color, Color);
    impl Component for InsetParent {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn take_children(&mut self) -> Vec<Element> {
            self.0.take().into_iter().collect()
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            let r = Rect::from_size(p.size());
            let s = Shape::rounded(Length::new(12.0)?);
            let bw = Length::new(3.0)?;
            p.fill_shape(r, s, self.1)?;
            p.clip_children_shape(LayerClip::new(r, s).with_inset(bw));
            Ok(())
        }
        fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
            let r = Rect::from_size(p.size());
            let s = Shape::rounded(Length::new(12.0)?);
            let bw = Length::new(3.0)?;
            p.stroke_shape(r, s, bw, self.2)
        }
    }
    cases.push(tree(
        "layers: inset clip with border",
        1.25,
        Element::new(
            "inset-card",
            InsetParent(
                Some(Element::new(
                    "child",
                    Fixture(Box::new(move |p| {
                        p.fill_rect(Rect::from_size(p.size()), red);
                        Ok(())
                    })),
                )),
                blue,
                Color::WHITE,
            ),
        ),
    )?);

    // Sibling depth-1 layer immediately followed by a depth-1 layer containing a
    // depth-2 nested rounded clip (regression for non-contiguous Layer batch merging).
    cases.push(shapes(
        "layers: sibling then nested",
        false,
        1.25,
        move |p| {
            p.with_opacity(Opacity::new(0.55)?, |p| {
                p.fill_rect(Rect::new(2.0, 2.0, 22.0, 22.0)?, red);
                Ok::<(), DrawError>(())
            })?;
            p.with_opacity(Opacity::new(0.75)?, |p| {
                p.fill_rect(Rect::new(26.0, 6.0, 24.0, 36.0)?, blue);
                p.with_shape_clip(
                    Rect::new(28.0, 10.0, 20.0, 28.0)?,
                    Shape::rounded(Length::new(6.0)?),
                    |p| {
                        p.fill_rect(Rect::new(28.0, 10.0, 20.0, 28.0)?, green);
                        Ok::<(), DrawError>(())
                    },
                )
            })
        },
    )?);

    // Paint so faint that a layer's texels hold its color with a zero alpha.
    cases.push(shapes(
        "layers: faint paint keeps its color",
        false,
        1.0,
        move |p| {
            p.fill_rect(Rect::from_size(p.size()), Color::from_srgb8(4, 4, 4, 255));
            p.with_opacity(Opacity::new(0.95)?, |p| {
                p.fill_rect(
                    Rect::new(8.0, 8.0, 32.0, 32.0)?,
                    Color::from_linear(1.0, 1.0, 1.0, 0.0018)?,
                );
                Ok::<(), DrawError>(())
            })
        },
    )?);

    // Collapsed inset clip (2 * inset >= min(w, h)) draws nothing in both renderers.
    struct CollapsedInset(Option<Element>);
    impl Component for CollapsedInset {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn take_children(&mut self) -> Vec<Element> {
            self.0.take().into_iter().collect()
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            let r = Rect::new(8.0, 8.0, 24.0, 24.0)?;
            p.clip_children_shape(
                LayerClip::new(r, Shape::rounded(Length::from(4))).with_inset(Length::from(14)),
            );
            Ok(())
        }
    }
    cases.push(tree(
        "layers: collapsed inset draws nothing",
        1.0,
        Element::new(
            "collapsed",
            CollapsedInset(Some(Element::new(
                "child",
                Fixture(Box::new(move |p| {
                    p.fill_rect(Rect::from_size(p.size()), red);
                    Ok(())
                })),
            ))),
        ),
    )?);

    Ok(cases)
}

fn max_layer_depth(scene: &DisplayList) -> u8 {
    let mut cur = 0u8;
    let mut max = 0u8;
    for cmd in scene.commands() {
        match cmd {
            DrawCommand::PushLayer { .. } => {
                cur = cur.saturating_add(1);
                max = max.max(cur);
            }
            DrawCommand::PopLayer => {
                cur = cur.saturating_sub(1);
            }
            _ => {}
        }
    }
    max
}

/// Vector fills whose edges lie anywhere within a pixel, pixel centers and
/// their nearest neighborhood included, at three scales. Their coverage is
/// rasterized on the frame's pixels, so both renderers read each texel at
/// its center.
fn fill_corpus() -> Result<Vec<Case>, Box<dyn std::error::Error>> {
    let red = Color::from_srgb8(230, 40, 20, 255);
    let green = Color::from_srgb8(30, 180, 60, 255);
    let translucent = Color::from_linear(0.2, 0.4, 1.0, 0.45)?;
    [
        ("vector fills at any phase", 1.0),
        ("vector fills at any phase 125%", 1.25),
        ("vector fills at any phase 200%", 2.0),
    ]
    .into_iter()
    .map(|(name, scale)| {
        shapes(name, false, scale, move |p| {
            let at = |x: f32, y: f32| Point::new(x, y);
            // Bounds just past pixel centers, within a GPU's subpixel
            // precision of them at scale 1: where coverage anchored at the
            // geometry's bounds put a mask's edge on one side of a center
            // for one renderer and on the other side for the other.
            let centered = Path::polygon([
                at(10.501_22, 6.501_22)?,
                at(22.5, 6.501_22)?,
                at(22.5, 12.25)?,
                at(10.501_22, 12.25)?,
            ])?;
            p.fill_path(&centered, FillRule::NonZero, red)?;
            let slanted = Path::polygon([
                at(3.37, 20.11)?,
                at(27.9, 16.3)?,
                at(21.4, 29.6)?,
                at(8.8, 27.2)?,
            ])?;
            p.fill_path(&slanted, FillRule::NonZero, green)?;
            let circle = Path::circle(at(17.31, 11.77)?, Length::new(6.6)?)?;
            p.fill_path(&circle, FillRule::NonZero, translucent)?;
            Ok(())
        })
    })
    .collect()
}

#[test]
fn the_fill_fixtures_are_rasterized_on_the_frames_pixels() -> Result<(), Box<dyn std::error::Error>>
{
    for case in fill_corpus()? {
        let prepared = case.scene.rasterized()?;
        let scale = case.scene.viewport().scale();
        let mut masks = 0;
        for command in prepared.commands() {
            let DrawCommand::DrawMask { mask, rect, .. } = command else {
                continue;
            };
            masks += 1;
            let mask = prepared.mask(*mask).ok_or("no mask")?;
            let [x, y, w, h] = rect.values().map(|v| f64::from(v) * scale);
            for (value, whole) in [
                (x, x.round()),
                (y, y.round()),
                (w, f64::from(mask.width())),
                (h, f64::from(mask.height())),
            ] {
                assert!((value - whole).abs() < 1e-3, "{}: {rect:?}", case.name);
            }
        }
        assert_eq!(masks, 3, "{}", case.name);
    }
    Ok(())
}

/// A linear-light value of an sRGB-encoded byte.
fn linear(code: u8) -> f64 {
    let c = f64::from(code) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Strict and theme gradients at the same position share only the stop upload.
fn check_theme_ramp_identity(renderer: &mut Renderer) -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_widgets::{Gradient, IntoElement, PaintRole, ThemeMode, ThemePaint, ThemePoint};
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(64., 64., 1.)?)?;
    let stops = [(0., Color::ACCENT), (1., Color::WHITE)];
    let ramp = ThemePaint::linear(
        ThemePoint::fraction(0., 0.)?,
        ThemePoint::fraction(1., 0.)?,
        stops.map(|(t, c)| (t, c.into())),
    )?;
    ui.theme()
        .set_paint(ThemeMode::Dark, PaintRole::ButtonFrame, ramp)?;
    ui.mount_tree(
        Fixture(Box::new(move |p| {
            let rect = Rect::new(0., 0., 20., 12.)?;
            let direct = Gradient::linear(Point::default(), Point::new(20., 0.)?, stops)?;
            p.fill_rect(rect, direct);
            if let Some(fill) = p.resolve_paint(PaintRole::ButtonFrame, rect) {
                p.fill_rect(rect, fill);
            }
            Ok(())
        }))
        .key("identity"),
    )?;
    ui.flush(std::time::Duration::ZERO)?;
    let scene = ui.paint()?;
    assert_eq!(scene.gradients().len(), 2);
    assert_eq!(
        scene.gradients()[0].ramp_key(),
        scene.gradients()[1].ramp_key()
    );
    let mapping = FrameMapping::new(SIZE, SIZE, scene.viewport())?;
    let result = renderer.scene_renderer.gradients.prepare(
        (&renderer.device, &renderer.queue),
        &renderer.scene_renderer.pipelines.shapes.gradient_layout,
        scene.gradients(),
        Some(&mapping),
        &[[0.0, 0.0]],
        64,
    );
    assert!(matches!(
        result,
        Err(RenderError::Limit(LimitError::GradientRecords { .. }))
    ));
    renderer.render_offscreen(scene)?;
    // Each placement occupies 48 bytes and each of the two stops occupies 48 bytes.
    assert_eq!(renderer.scene_renderer.gradients.record_sizes(), (96, 96));
    Ok(())
}
/// Checks policy-aware replay of owned scenes, including fill and border separately.
fn theme_range_cases(renderer: &mut Renderer) -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_widgets::{
        Gradient, PaintRole, PreparedPaint, ThemeCoord, ThemeMode, ThemePaint, ThemePoint,
        ThemeSource,
    };
    let end_color = Color::from_linear(0.2, 0.4, 0.6, 0.75)?;
    let start_color = Color::from_linear(0.5, 0.1, 0.2, 0.5)?;
    let colors = [(0., start_color), (0.02, start_color), (1., end_color)];
    let stops = colors.map(|(t, c)| (t, ThemeSource::from(c)));
    let logical = |x, y| -> Result<ThemePoint, pert_ui_widgets::GradientError> {
        Ok(ThemePoint::new(
            ThemeCoord::new(0., x)?,
            ThemeCoord::new(0., y)?,
        ))
    };
    let mut cpu = pert_ui_cpu::CpuRenderer::new();
    for (dx, dy, large) in [(1. / 32768., 0., false), (20., 20., true)] {
        let mut ui = crate::noto_runtime();
        let role = PaintRole::ButtonFrame;
        let theme = ui.theme();
        let mode = ThemeMode::Dark;
        let recipe = ThemePaint::linear(logical(0., 0.)?, logical(dx, dy)?, stops)?;
        let strict = Gradient::linear(Point::default(), Point::new(dx, dy)?, colors)?;
        let base = Size::new(SIZE as f32, SIZE as f32)?;
        let viewport = |n, scale| Viewport::new(n, n, scale);
        ui.set_viewport(viewport(SIZE as f32, 1.)?)?;
        theme.set_paint(mode, role, recipe)?;
        ui.mount_tree(Element::new(
            "theme-range",
            Fixture(Box::new(move |p| {
                let bounds = Rect::from_size(base);
                if let Some(paint) = p.resolve_paint(role, bounds) {
                    for (left, fill, border) in [
                        (2., paint.clone(), Color::WHITE.into()),
                        (32., Color::SURFACE.into(), paint),
                    ] {
                        p.draw_shape(
                            Rect::new(left, 3., 25., 30.)?,
                            Shape::rounded(Length::from(4)),
                            ShapeStyle::fill(fill).with_border(Length::from(3), border),
                        )?;
                    }
                }
                Ok(())
            })),
        ))?;
        ui.flush(std::time::Duration::ZERO)?;
        let scene = ui.paint()?;
        let mapping = FrameMapping::new(SIZE, SIZE, scene.viewport())?;
        let grad = &scene.gradients()[0];
        assert!(matches!(
            grad.prepare_paint(&mapping)?,
            PreparedPaint::Gradient(_)
        ));
        assert_eq!(grad.ramp_key(), strict.ramp_key());
        assert_ne!(grad, &strict);
        renderer.resize(PhysicalExtent::new(SIZE, SIZE))?;
        renderer.render_offscreen(scene.clone())?;
        let (n, scale) = if large { (1024, 1.) } else { (SIZE, 0.25) };
        ui.set_viewport(viewport(n as f32, scale)?)?;
        ui.flush(std::time::Duration::ZERO)?;
        let fallback_scene = ui.paint()?;
        let extent = fallback_scene.viewport().frame_extent();
        let mapping =
            FrameMapping::new(extent.width(), extent.height(), fallback_scene.viewport())?;
        assert!(strict.prepare_paint(&mapping).is_err());
        assert_eq!(
            grad.prepare_paint(&mapping)?,
            PreparedPaint::Solid(end_color)
        );
        renderer.resize(extent)?;
        let gpu = renderer.render_offscreen(if large { fallback_scene.clone() } else { scene })?;
        assert_eq!(renderer.scene_renderer.gradients.uploaded().1, 0);
        let software = cpu.render(&fallback_scene)?;
        theme.set_paint(mode, role, ThemePaint::solid(end_color))?;
        ui.flush(std::time::Duration::ZERO)?;
        let solid = ui.paint()?;
        if !large {
            ui.set_viewport(viewport(SIZE as f32, 1.)?)?;
            ui.flush(std::time::Duration::ZERO)?;
        }
        let gpu_reference = renderer.render_offscreen(ui.paint()?)?;
        assert!(
            gpu.pixels() == gpu_reference.pixels(),
            "themed fallback differs from GPU solid"
        );
        assert!(
            software.pixels() == cpu.render(&solid)?.pixels(),
            "themed fallback differs from CPU solid"
        );
    }
    renderer.resize(PhysicalExtent::new(SIZE, SIZE))?;
    Ok(())
}

/// Exercise a retained diagonal fill on consecutive frames. The small
/// fixtures in the main corpus are below the CPU cache threshold.
fn repeated_gradient(renderer: &mut Renderer) -> Result<(), Box<dyn std::error::Error>> {
    let extent = PhysicalExtent::new(256, 160);
    renderer.resize(extent)?;
    let mut cpu = pert_ui_cpu::CpuRenderer::new();
    for background in [Color::WHITE, Color::ACCENT] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::from_physical(extent, 1.25)?)?;
        ui.mount_tree(Element::new(
            "panel",
            Fixture(Box::new(move |p| {
                p.fill_rect(Rect::new(0., 0., 205., 128.)?, background);
                let gradient = pert_ui_widgets::Gradient::linear(
                    Point::new(4., 4.)?,
                    Point::new(200., 124.)?,
                    [(0., Color::from_srgb8(12, 24, 48, 255)), (1., Color::WHITE)],
                )?;
                p.fill_shape(
                    Rect::new(4., 4., 196., 120.)?,
                    Shape::rounded(Length::from(12)),
                    gradient,
                )
            })),
        ))?;
        ui.flush(std::time::Duration::ZERO)?;
        let scene = ui.paint()?;
        let software = cpu.render(&scene)?;
        let gpu = renderer.render_offscreen(scene)?;
        assert_eq!(software.pixels().len(), gpu.pixels().len());
        let delta = software
            .pixels()
            .iter()
            .zip(gpu.pixels())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        println!("Repeated gradient at 1.25 scale: largest channel difference {delta}");
        assert!(delta <= 1);
    }
    renderer.resize(PhysicalExtent::new(SIZE, SIZE))?;
    Ok(())
}

/// Checks a capture whose rows are not a multiple of the copy alignment
/// against the CPU renderer, exactly: a row read back at the wrong stride
/// shifts every row after the first.
fn odd_width_readback(renderer: &mut Renderer) -> Result<(), Box<dyn std::error::Error>> {
    let (width, height) = (37, 17);
    let unrestricted = renderer
        .device
        .features()
        .contains(wgpu::Features::UNRESTRICTED_BYTES_PER_ROW);
    println!(
        "Parity read-back at {width}x{height}: UNRESTRICTED_BYTES_PER_ROW {}",
        if unrestricted {
            "enabled"
        } else {
            "not offered"
        }
    );
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::from_physical(
        PhysicalExtent::new(width, height),
        1.0,
    )?)?;
    ui.mount_tree(Element::new(
        "odd-width",
        Fixture(Box::new(move |p| {
            // A distinct exact sRGB column at every x and a band at the
            // bottom, so a misplaced row cannot match.
            for x in 0..width {
                let step = x as u8;
                let color = Color::from_srgb8(step * 6, 250 - step * 6, step.wrapping_mul(13), 255);
                p.fill_rect(Rect::new(x as f32, 0.0, 1.0, height as f32)?, color);
            }
            let band = Color::from_srgb8(230, 40, 20, 255);
            p.fill_rect(Rect::new(3.0, 11.0, 29.0, 4.0)?, band);
            Ok(())
        })),
    ))?;
    ui.flush(std::time::Duration::ZERO)?;
    let scene = ui.paint()?;
    renderer.resize(PhysicalExtent::new(width, height))?;
    let gpu = renderer.render_offscreen(scene.clone());
    renderer.resize(PhysicalExtent::new(SIZE, SIZE))?;
    let gpu = gpu?;
    let software = pert_ui_cpu::CpuRenderer::new().render(&scene)?;
    assert_eq!((gpu.width(), gpu.height()), (width, height));
    assert!(
        gpu.pixels() == software.pixels(),
        "the {width}x{height} capture differs from the CPU renderer"
    );
    Ok(())
}

struct Parity {
    error: Option<Box<dyn std::error::Error>>,
}
impl ApplicationHandler<Notice> for Parity {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let window = Arc::new(
                event_loop.create_window(
                    Window::default_attributes()
                        .with_title("pert-ui CPU/GPU parity")
                        .with_inner_size(winit::dpi::PhysicalSize::new(SIZE, SIZE)),
                )?,
            );
            let mut renderer =
                Renderer::new(window.clone(), PhysicalExtent::new(SIZE, SIZE), |_| {})?;
            let info = renderer.adapter.get_info();
            println!("Parity adapter: {} ({:?})", info.name, info.backend);
            for x in [0., 4.] {
                let case = shapes("move one of two gradient fills", false, 1., move |p| {
                    let stops = [(0., Color::ACCENT), (1., Color::WHITE)];
                    for origin in [x, 30.] {
                        let gradient = pert_ui_widgets::Gradient::linear(
                            Point::new(origin, 0.)?,
                            Point::new(origin + 20., 0.)?,
                            stops,
                        )?;
                        p.fill_rect(Rect::new(origin, 0., 20., 15.)?, gradient);
                    }
                    Ok(())
                })?;
                renderer.render_offscreen(case.scene)?;
                let (placement, stops) = renderer.scene_renderer.gradients.uploaded();
                println!(
                    "Gradient uploads at x={x}: {placement} placement bytes and {stops} stop bytes"
                );
                if x == 0. {
                    assert_eq!((placement, stops), (96, 96));
                } else {
                    assert_eq!((placement, stops), (4, 0));
                }
            }
            check_theme_ramp_identity(&mut renderer)?;
            theme_range_cases(&mut renderer)?;
            odd_width_readback(&mut renderer)?;
            repeated_gradient(&mut renderer)?;
            let mut cpu = pert_ui_cpu::CpuRenderer::new();
            let mut failures = Vec::new();
            let mut edge_tier = 0;
            for case in corpus()?
                .into_iter()
                .chain(fill_corpus()?)
                .chain(gradient_corpus()?)
                .chain(shape_corpus()?)
                .chain(stroke_corpus()?)
                .chain(shadow_corpus()?)
                .chain(layer_corpus()?)
            {
                let gpu = renderer.render_offscreen(case.scene.clone())?;
                let software = cpu.render(&case.scene)?;
                let edges = edge_pixels(&case.scene)?;
                let stacks = mask_stacks(&case.scene)?;
                let layer_depth = max_layer_depth(&case.scene);
                // An edge pixel of a shape or a stroke is judged by the edge
                // tier, once for each command it is an edge pixel of, every
                // other pixel by the fixture's own tier. Each 8-bit offscreen
                // layer composite can add one quantization step (depth `d`).
                let (mut largest, mut differing, mut edge_largest, mut edge_count) = (0, 0, 0, 0);
                let (mut shared_largest, mut beyond, mut stacked_largest) = (0, 0, 0);
                for (index, (a, b)) in gpu
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(software.pixels().as_chunks::<4>().0.iter())
                    .enumerate()
                {
                    let difference = a
                        .iter()
                        .zip(b)
                        .map(|(a, b)| a.abs_diff(*b))
                        .max()
                        .unwrap_or(0);
                    let commands = edges.get(index).copied().unwrap_or(0);
                    if commands > 0 {
                        edge_count += 1;
                        if commands == 1 {
                            edge_largest = edge_largest.max(difference);
                        } else {
                            shared_largest = shared_largest.max(difference);
                        }
                        let edge_bound = EDGE_TIER
                            .saturating_mul(commands)
                            .min(EDGE_LIMIT)
                            .saturating_add(layer_depth);
                        if difference > edge_bound {
                            beyond = beyond.max(difference);
                        }
                    } else if let Some(&stack) = stacks.get(index).filter(|s| **s > 1)
                        && !case.exact
                    {
                        stacked_largest = stacked_largest.max(difference);
                        differing += usize::from(difference > 0);
                        if difference > stack.saturating_add(layer_depth) {
                            beyond = beyond.max(difference);
                        }
                    } else {
                        largest = largest.max(difference);
                        differing += usize::from(difference > 0);
                    }
                }
                if layer_depth == 0 {
                    edge_tier = edge_tier.max(edge_largest);
                }
                let allowed = if case.exact {
                    0
                } else {
                    1u8.saturating_add(layer_depth)
                };
                println!(
                    "Parity {}: {} tier, largest channel difference {largest}, {differing} pixels differ; {edge_count} edge pixels, largest difference {edge_largest}, {shared_largest} where edges overlap, {stacked_largest} where masks overlap",
                    case.name,
                    if case.exact { "exact" } else { "tolerance" },
                );
                if beyond > 0 {
                    largest = largest.max(beyond);
                }
                if largest > allowed {
                    // Both images go beside each other in the temporary
                    // directory, so the difference can be inspected.
                    let slug = diagnostic_slug(case.name);
                    let dir = std::env::temp_dir();
                    let gpu_path = dir.join(format!("pert-ui-parity-{slug}.gpu.png"));
                    let cpu_path = dir.join(format!("pert-ui-parity-{slug}.cpu.png"));
                    std::fs::write(&gpu_path, gpu.encode_png())?;
                    std::fs::write(&cpu_path, software.encode_png())?;
                    failures.push(format!(
                        "{}: difference {largest} > {allowed}; see {} and {}",
                        case.name,
                        gpu_path.display(),
                        cpu_path.display()
                    ));
                }
            }
            println!(
                "Parity edge tier: largest difference {edge_tier} over the shape and stroke fixtures (bound {EDGE_TIER})"
            );
            // The fallback's stroke masks, drawn by this renderer, against
            // the CPU renderer's own strokes, in linear light: within the
            // masks' quantization and placement for each of up to two
            // overlapping strokes, and the frames' encoding to bytes.
            let per_stroke = 0.5 / 255.0 + 2f64.powi(-8);
            let step = |code: u8| linear(code.saturating_add(1)) - linear(code.saturating_sub(1));
            let mut fallback_largest = 0.0f64;
            for case in stroke_corpus()? {
                let gpu = renderer.render_offscreen(case.scene.rasterized()?)?;
                let software = cpu.render(&case.scene)?;
                let mut beyond = None;
                for (index, (a, b)) in gpu
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(software.pixels().as_chunks::<4>().0.iter())
                    .enumerate()
                {
                    for channel in 0..3 {
                        let (a, b) = (a[channel], b[channel]);
                        let difference = (linear(a) - linear(b)).abs();
                        fallback_largest = fallback_largest.max(difference);
                        if difference > 2.0 * per_stroke + step(a).max(step(b)) {
                            beyond.get_or_insert((index, channel, a, b));
                        }
                    }
                    if a[3].abs_diff(b[3]) > 3 {
                        beyond.get_or_insert((index, 3, a[3], b[3]));
                    }
                }
                if let Some((index, channel, a, b)) = beyond {
                    let slug = diagnostic_slug(case.name);
                    let dir = std::env::temp_dir();
                    let gpu_path = dir.join(format!("pert-ui-parity-fallback-{slug}.gpu.png"));
                    let cpu_path = dir.join(format!("pert-ui-parity-fallback-{slug}.cpu.png"));
                    std::fs::write(&gpu_path, gpu.encode_png())?;
                    std::fs::write(&cpu_path, software.encode_png())?;
                    failures.push(format!(
                        "{} through the fallback: pixel {index} channel {channel}: {a} and {b}; see {} and {}",
                        case.name,
                        gpu_path.display(),
                        cpu_path.display()
                    ));
                }
            }
            println!(
                "Parity fallback strokes: largest linear difference {fallback_largest:.5} against the CPU renderer's strokes"
            );
            if failures.is_empty() {
                Ok(())
            } else {
                Err(failures.join("; ").into())
            }
        })();
        self.error = result.err();
        event_loop.exit();
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

/// Renders the corpus on both renderers and checks the tiers.
pub(super) fn cpu_gpu_parity() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = native_test_event_loop()?;
    let mut check = Parity { error: None };
    event_loop.run_app(&mut check)?;
    match check.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

struct MovingText {
    offset: ReadSignal<f32>,
    current: f32,
}

impl Component for MovingText {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.current = cx.read_paint(&self.offset)?;
        Ok(())
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        for row in 0..20 {
            painter
                .text(
                    &format!("Hamburgefonts 0123456789 — Il1 O0 row {row}"),
                    None,
                    TextStyle::Body,
                )?
                .paint(
                    painter,
                    Point::new(12.0 + self.current, 12.0 + row as f32 * 22.0)?,
                    Color::WHITE,
                )?;
        }
        Ok(())
    }
}

fn percentile(samples: &mut [std::time::Duration], percentile: usize) -> u128 {
    samples.sort_unstable();
    samples[(samples.len() - 1) * percentile / 100].as_micros()
}

struct TextModeProbe {
    error: Option<Box<dyn std::error::Error>>,
}

impl ApplicationHandler<Notice> for TextModeProbe {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let window = Arc::new(
                event_loop.create_window(
                    Window::default_attributes()
                        .with_title("pert-ui text modes")
                        .with_inner_size(winit::dpi::PhysicalSize::new(800, 500)),
                )?,
            );
            let mut gpu = Renderer::new(window, PhysicalExtent::new(800, 500), |_| {})?;
            let mut cpu = pert_ui_cpu::CpuRenderer::new();
            // `pert-ui-native-checks` finds the adapter by this `Hardware: `
            // prefix and the `;` after it; its tests pin the text.
            println!("Hardware: {:?}; text modes", gpu.adapter.get_info());
            for mode in [TextRenderingMode::LineMask, TextRenderingMode::PhaseLine] {
                let mut ui = crate::noto_runtime();
                ui.set_viewport(Viewport::new(800.0, 500.0, 1.0)?)?;
                ui.ui_settings().set_text_rendering(mode)?;
                let offset = ui.signal(0.0f32);
                ui.mount_tree(Element::new(
                    "moving-text",
                    MovingText {
                        offset: offset.read_only(),
                        current: 0.0,
                    },
                ))?;
                ui.flush(std::time::Duration::ZERO)?;
                let mut preparation = Vec::new();
                let mut cpu_render = Vec::new();
                let mut gpu_render = Vec::new();
                let mut commands = 0usize;
                let mut mask_bytes = 0usize;
                for frame in 0..32 {
                    offset.set((frame % 4) as f32 * 0.25)?;
                    let start = std::time::Instant::now();
                    ui.flush(std::time::Duration::ZERO)?;
                    let scene = ui.paint()?;
                    preparation.push(start.elapsed());
                    commands = scene.len();
                    mask_bytes = scene.masks().iter().map(|mask| mask.pixels().len()).sum();
                    let start = std::time::Instant::now();
                    let cpu_frame = std::hint::black_box(cpu.render(&scene)?);
                    cpu_render.push(start.elapsed());
                    let start = std::time::Instant::now();
                    let gpu_frame = std::hint::black_box(gpu.render_offscreen(scene)?);
                    gpu_render.push(start.elapsed());
                    if frame == 1
                        && let Some(directory) = std::env::var_os("PERT_UI_TEXT_MODE_REPORT_DIR")
                    {
                        let directory = std::path::Path::new(&directory);
                        std::fs::create_dir_all(directory)?;
                        std::fs::write(
                            directory.join(format!("{mode:?}-cpu.png")),
                            cpu_frame.encode_png(),
                        )?;
                        std::fs::write(
                            directory.join(format!("{mode:?}-gpu.png")),
                            gpu_frame.encode_png(),
                        )?;
                    }
                }
                println!(
                    "Text mode {mode:?}: commands {commands}, scene mask bytes {mask_bytes}; prepare median/p95 {} / {} us, CPU render {} / {} us, GPU offscreen+readback {} / {} us",
                    percentile(&mut preparation.clone(), 50),
                    percentile(&mut preparation, 95),
                    percentile(&mut cpu_render.clone(), 50),
                    percentile(&mut cpu_render, 95),
                    percentile(&mut gpu_render.clone(), 50),
                    percentile(&mut gpu_render, 95),
                );

                let mut scrolled = crate::noto_runtime();
                scrolled.set_viewport(Viewport::new(800.0, 500.0, 1.0)?)?;
                scrolled.ui_settings().set_text_rendering(mode)?;
                scrolled.mount_tree(Element::new(
                    "scroll",
                    ScrollArea::new(Element::new(
                        "rows",
                        Column::new((0..50).map(|row| {
                            Element::new(
                                format!("row-{row}"),
                                Label::new(format!("Hamburgefonts 0123456789 — Il1 O0 row {row}")),
                            )
                        })),
                    )),
                ))?;
                scrolled.flush(std::time::Duration::ZERO)?;
                let mut preparation = Vec::new();
                let mut cpu_render = Vec::new();
                let mut gpu_render = Vec::new();
                let mut commands = 0usize;
                let mut mask_bytes = 0usize;
                for frame in 0..32 {
                    let start = std::time::Instant::now();
                    scrolled.pointer_input(PointerEvent::new(
                        Point::new(20.0, 20.0)?,
                        PointerKind::Scroll(Point::new(0.0, 0.25)?),
                    ))?;
                    scrolled.flush(std::time::Duration::ZERO)?;
                    let scene = scrolled.paint()?;
                    preparation.push(start.elapsed());
                    commands = scene.len();
                    mask_bytes = scene.masks().iter().map(|mask| mask.pixels().len()).sum();
                    let start = std::time::Instant::now();
                    let cpu_frame = std::hint::black_box(cpu.render(&scene)?);
                    cpu_render.push(start.elapsed());
                    let start = std::time::Instant::now();
                    let gpu_frame = std::hint::black_box(gpu.render_offscreen(scene)?);
                    gpu_render.push(start.elapsed());
                    if frame == 1
                        && let Some(directory) = std::env::var_os("PERT_UI_TEXT_MODE_REPORT_DIR")
                    {
                        let directory = std::path::Path::new(&directory);
                        std::fs::create_dir_all(directory)?;
                        std::fs::write(
                            directory.join(format!("{mode:?}-scroll-cpu.png")),
                            cpu_frame.encode_png(),
                        )?;
                        std::fs::write(
                            directory.join(format!("{mode:?}-scroll-gpu.png")),
                            gpu_frame.encode_png(),
                        )?;
                    }
                }
                println!(
                    "Text mode {mode:?} scrolling: commands {commands}, scene mask bytes {mask_bytes}; input+prepare median/p95 {} / {} us, CPU render {} / {} us, GPU offscreen+readback {} / {} us",
                    percentile(&mut preparation.clone(), 50),
                    percentile(&mut preparation, 95),
                    percentile(&mut cpu_render.clone(), 50),
                    percentile(&mut cpu_render, 95),
                    percentile(&mut gpu_render.clone(), 50),
                    percentile(&mut gpu_render, 95),
                );
            }
            Ok(())
        })();
        self.error = result.err();
        event_loop.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

/// Converts a parity case name into a portable filename slug safe on Windows,
/// macOS and Linux (no `:`, spaces or dots that `with_extension` would strip).
fn diagnostic_slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut previous_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            previous_dash = false;
        } else if !previous_dash && !slug.is_empty() {
            slug.push('-');
            previous_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "case".to_owned()
    } else {
        slug
    }
}

/// Native diagnostic for moving text. GPU timings include offscreen readback.
pub(super) fn text_rendering_probe() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = native_test_event_loop()?;
    let mut check = TextModeProbe { error: None };
    event_loop.run_app(&mut check)?;
    match check.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
