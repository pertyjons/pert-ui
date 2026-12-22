//! The CPU renderer against hand-computed pixels: a mathematical oracle for
//! the rendering model, through scenes built only with public APIs.
use pert_ui_cpu::{CpuRenderError, CpuRenderer};
use pert_ui_runtime::testing::HostIntegration;
use pert_ui_runtime::{
    CaptureRequest, CaptureTarget, Color, Component, DisplayList, DrawError, Element, FillRule,
    FontData, FontSource, FrameImage, ImageSampling, Length, LimitError, MaskImage, Painter, Path,
    Point, QuarterTurn, RasterImage, Rect, Runtime, RuntimeError, SceneError, Shape,
    ShapePrepareError, ShapeStyle, StrokePrepareError, StrokeStyle, UpdateContext, Viewport,
};
use std::time::Duration;

fn noto_runtime() -> Runtime {
    Runtime::with_fonts(
        FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    )
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// What a test scene draws.
type Paint = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;

/// A component that paints whatever its closure draws.
struct Scene(Paint);
impl Component for Scene {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        _: &pert_ui_runtime::MeasureContext<'_>,
        available: pert_ui_runtime::Constraints,
    ) -> Result<pert_ui_runtime::Size, RuntimeError> {
        Ok(pert_ui_runtime::Size::new(
            available.width().unwrap_or(0.0),
            available.height().unwrap_or(0.0),
        )?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        (self.0)(painter)
    }
}

fn scene(
    width: f32,
    height: f32,
    scale: f64,
    paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
) -> Result<DisplayList, Box<dyn std::error::Error>> {
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(width, height, scale)?)?;
    ui.mount_tree(Element::new("scene", Scene(Box::new(paint))))?;
    ui.flush(Duration::ZERO)?;
    Ok(ui.paint()?)
}

fn render(scene: &DisplayList) -> Result<FrameImage, CpuRenderError> {
    CpuRenderer::new().render(scene)
}

fn pixel(frame: &FrameImage, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * frame.width() + x) * 4) as usize;
    frame.pixels()[start..start + 4].try_into().unwrap()
}

#[test]
fn thin_rounded_outline_keeps_all_sides_at_75_percent_zoom() -> TestResult {
    let frame = render(&scene(60.0, 40.0, 0.75, |p| {
        p.fill_rect(
            Rect::new(0.0, 0.0, 60.0, 40.0)?,
            Color::from_srgb8(0, 0, 0, 255),
        );
        p.stroke_shape(
            Rect::new(10.25, 10.25, 40.0, 20.0)?,
            Shape::rounded(Length::new(4.0)?),
            Length::new(1.0)?,
            Color::WHITE,
        )
    })?)?;
    for (x, y) in [(20, 8), (20, 22), (8, 15), (37, 15)] {
        assert_eq!(
            pixel(&frame, x, y),
            [255, 255, 255, 255],
            "side at ({x}, {y})"
        );
    }
    Ok(())
}

/// The stored bytes of a linear premultiplied color, as the oracle computes them.
fn stored(linear: [f32; 4]) -> [u8; 4] {
    let encode = |value: f32| {
        Color::from_linear(value.clamp(0.0, 1.0), 0.0, 0.0, 1.0)
            .unwrap()
            .to_srgb8()[0]
    };
    [
        encode(linear[0]),
        encode(linear[1]),
        encode(linear[2]),
        (linear[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

/// The linear premultiplied value of stored bytes.
fn loaded(bytes: [u8; 4]) -> [f32; 4] {
    let decode = |byte: u8| Color::from_srgb8(byte, 0, 0, 255).red();
    [
        decode(bytes[0]),
        decode(bytes[1]),
        decode(bytes[2]),
        f32::from(bytes[3]) / 255.0,
    ]
}

/// Source-over of a straight color with `coverage` onto stored bytes.
fn over(destination: [u8; 4], color: Color, coverage: f32) -> [u8; 4] {
    let [r, g, b, a] = color.channels();
    let a = a * coverage;
    let d = loaded(destination);
    let keep = 1.0 - a;
    stored([
        r * a + d[0] * keep,
        g * a + d[1] * keep,
        b * a + d[2] * keep,
        a + d[3] * keep,
    ])
}

fn background() -> [u8; 4] {
    let [r, g, b, a] = Color::BACKGROUND.channels();
    stored([r * a, g * a, b * a, a])
}

#[test]
fn the_frame_starts_as_the_premultiplied_background() -> TestResult {
    let frame = render(&scene(3.0, 2.0, 1.0, |_| Ok(()))?)?;
    assert_eq!((frame.width(), frame.height()), (3, 2));
    for y in 0..2 {
        for x in 0..3 {
            assert_eq!(pixel(&frame, x, y), background());
        }
    }
    Ok(())
}

#[test]
fn opaque_integer_fills_are_exact_and_cover_pixel_centers() -> TestResult {
    let red = Color::from_linear(1.0, 0.0, 0.0, 1.0)?;
    let frame = render(&scene(4.0, 1.0, 1.0, move |p| {
        p.fill_rect(Rect::new(1.0, 0.0, 2.0, 1.0)?, red);
        Ok(())
    })?)?;
    assert_eq!(pixel(&frame, 0, 0), background());
    assert_eq!(pixel(&frame, 1, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&frame, 2, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&frame, 3, 0), background());
    // A center on the leading edge is covered, one on the trailing edge not.
    let frame = render(&scene(3.0, 1.0, 1.0, move |p| {
        p.fill_rect(Rect::new(0.5, 0.0, 1.0, 1.0)?, red);
        Ok(())
    })?)?;
    assert_eq!(pixel(&frame, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&frame, 1, 0), background());
    // A rectangle that misses every center draws nothing.
    let frame = render(&scene(2.0, 1.0, 1.0, move |p| {
        p.fill_rect(Rect::new(0.6, 0.0, 0.3, 1.0)?, red);
        Ok(())
    })?)?;
    assert_eq!(pixel(&frame, 0, 0), background());
    Ok(())
}

#[test]
fn logical_geometry_follows_the_physical_scale() -> TestResult {
    let white = Color::WHITE;
    let frame = render(&scene(2.0, 2.0, 2.0, move |p| {
        p.fill_rect(Rect::new(0.0, 0.0, 1.0, 1.0)?, white);
        Ok(())
    })?)?;
    assert_eq!((frame.width(), frame.height()), (4, 4));
    for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        assert_eq!(pixel(&frame, x, y), [255; 4]);
    }
    assert_eq!(pixel(&frame, 2, 0), background());
    assert_eq!(pixel(&frame, 0, 2), background());
    Ok(())
}

#[test]
fn translucent_overlap_quantizes_after_each_command() -> TestResult {
    let blue = Color::from_linear(0.0, 0.2, 1.0, 0.5)?;
    let orange = Color::from_linear(1.0, 0.4, 0.0, 0.3)?;
    let frame = render(&scene(1.0, 1.0, 1.0, move |p| {
        let all = Rect::new(0.0, 0.0, 1.0, 1.0)?;
        p.fill_rect(all, blue);
        p.fill_rect(all, orange);
        Ok(())
    })?)?;
    let expected = over(over(background(), blue, 1.0), orange, 1.0);
    assert_eq!(pixel(&frame, 0, 0), expected);
    Ok(())
}

#[test]
fn clips_crop_fills_masks_and_images() -> TestResult {
    let white = Color::WHITE;
    let frame = render(&scene(4.0, 1.0, 1.0, move |p| {
        p.with_clip(Rect::new(1.0, 0.0, 2.0, 1.0).unwrap(), |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 4.0, 1.0).unwrap(), white);
        });
        Ok(())
    })?)?;
    assert_eq!(pixel(&frame, 0, 0), background());
    assert_eq!(pixel(&frame, 1, 0), [255; 4]);
    assert_eq!(pixel(&frame, 2, 0), [255; 4]);
    assert_eq!(pixel(&frame, 3, 0), background());
    Ok(())
}

#[test]
fn masks_filter_coverage_bilinearly_with_clamped_edges() -> TestResult {
    let white = Color::WHITE;
    let frame = render(&scene(4.0, 1.0, 1.0, move |p| {
        let mask = MaskImage::new(2, 1, vec![255, 0])?;
        p.draw_mask(&mask, Rect::new(0.0, 0.0, 4.0, 1.0)?, white);
        Ok(())
    })?)?;
    // Centers at u = 1/8, 3/8, 5/8, 7/8 sample texel positions -0.25, 0.25,
    // 0.75 and 1.25: clamped full coverage, then 3/4, 1/4 and clamped none.
    for (x, coverage) in [(0, 1.0), (1, 0.75), (2, 0.25), (3, 0.0)] {
        assert_eq!(
            pixel(&frame, x, 0),
            over(background(), white, coverage),
            "{x}"
        );
    }
    Ok(())
}

#[test]
fn a_quarter_turn_maps_the_source_through_its_corners() -> TestResult {
    let white = Color::WHITE;
    let frame = render(&scene(1.0, 2.0, 1.0, move |p| {
        let mask = MaskImage::new(2, 1, vec![255, 0])?;
        p.draw_mask_turned(
            &mask,
            Rect::new(0.0, 0.0, 1.0, 2.0)?,
            white,
            QuarterTurn::Right,
        );
        Ok(())
    })?)?;
    // Turned right, the upright source's left column runs down the right
    // side, so the covered texel reaches the top or the bottom.
    let top = pixel(&frame, 0, 0);
    let bottom = pixel(&frame, 0, 1);
    let full = over(background(), white, 1.0);
    let none = over(background(), white, 0.0);
    assert!(
        (top == full && bottom == none) || (top == none && bottom == full),
        "{top:?} {bottom:?}"
    );
    let source = QuarterTurn::Right.source(0.5, 0.25);
    let expected_top = if source[0] < 0.5 { full } else { none };
    assert_eq!(top, expected_top);
    Ok(())
}

#[test]
fn images_are_decoded_to_linear_light_before_filtering() -> TestResult {
    let image = RasterImage::from_srgba8(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255])?;
    let linear = image.clone();
    let frame = render(&scene(4.0, 1.0, 1.0, move |p| {
        p.draw_image(
            &linear,
            Rect::new(0.0, 0.0, 4.0, 1.0)?,
            ImageSampling::Linear,
        );
        Ok(())
    })?)?;
    // Halfway between black and white in linear light is 0.5, which encodes
    // as 188, not the 128 that filtering encoded bytes would give.
    let mix = |weight: f32| stored([weight, weight, weight, 1.0]);
    assert_eq!(pixel(&frame, 0, 0), mix(0.0));
    assert_eq!(pixel(&frame, 1, 0), mix(0.25));
    assert_eq!(pixel(&frame, 2, 0), mix(0.75));
    assert_eq!(pixel(&frame, 3, 0), mix(1.0));
    let frame = render(&scene(4.0, 1.0, 1.0, move |p| {
        p.draw_image(
            &image,
            Rect::new(0.0, 0.0, 4.0, 1.0)?,
            ImageSampling::Nearest,
        );
        Ok(())
    })?)?;
    assert_eq!(pixel(&frame, 1, 0), [0, 0, 0, 255]);
    assert_eq!(pixel(&frame, 2, 0), [255; 4]);
    Ok(())
}

#[test]
fn a_tint_fades_and_colors_an_image() -> TestResult {
    let image = RasterImage::from_srgba8(1, 1, vec![255, 255, 255, 255])?;
    let tint = Color::from_linear(1.0, 0.0, 0.0, 0.5)?;
    let frame = render(&scene(1.0, 1.0, 1.0, move |p| {
        p.draw_image_tinted(
            &image,
            Rect::new(0.0, 0.0, 1.0, 1.0)?,
            ImageSampling::Nearest,
            tint,
        );
        Ok(())
    })?)?;
    assert_eq!(pixel(&frame, 0, 0), over(background(), tint, 1.0));
    Ok(())
}

#[test]
fn vectors_are_prepared_into_coverage_and_drawn() -> TestResult {
    let white = Color::WHITE;
    let frame = render(&scene(20.0, 20.0, 1.0, move |p| {
        let circle = Path::circle(Point::new(10.0, 10.0)?, Length::new(6.0)?)?;
        p.fill_path(&circle, FillRule::NonZero, white)?;
        Ok(())
    })?)?;
    assert_eq!(pixel(&frame, 10, 10), [255; 4], "the center is inside");
    assert_eq!(pixel(&frame, 1, 1), background(), "a corner is outside");
    // Edge pixels carry partial coverage.
    let edge = pixel(&frame, 4, 10);
    assert!(edge != background() && edge != [255; 4], "{edge:?}");
    Ok(())
}

#[test]
fn a_straight_stroke_is_covered_by_its_distance_without_a_mask() -> TestResult {
    let white = Color::WHITE;
    let line = |y: f32, width: f32| -> Result<FrameImage, Box<dyn std::error::Error>> {
        Ok(render(&scene(20.0, 20.0, 1.0, move |p| {
            p.stroke_polyline(
                &[Point::new(4.0, y)?, Point::new(16.0, y)?],
                StrokeStyle::new(Length::new(width)?),
                white,
            )
        })?)?)
    };
    // Two pixels wide on a pixel boundary: rows 9 and 10, butt ends at
    // x = 4 and x = 16.
    let frame = line(10.0, 2.0)?;
    for (x, y, covered) in [
        (10, 9, true),
        (10, 10, true),
        (10, 8, false),
        (10, 11, false),
        (4, 9, true),
        (3, 9, false),
        (15, 10, true),
        (16, 10, false),
    ] {
        let expected = if covered { [255; 4] } else { background() };
        assert_eq!(pixel(&frame, x, y), expected, "({x}, {y})");
    }
    // Half a pixel lower its edges pass through pixel centers: half
    // coverage on rows 9 and 11.
    let frame = line(10.5, 2.0)?;
    let half = over(background(), white, 0.5);
    assert_eq!(pixel(&frame, 10, 9), half);
    assert_eq!(pixel(&frame, 10, 10), [255; 4]);
    assert_eq!(pixel(&frame, 10, 11), half);
    // A stroke a quarter pixel wide is drawn one pixel wide at a quarter
    // of the coverage.
    let frame = line(10.5, 0.25)?;
    assert_eq!(pixel(&frame, 10, 10), over(background(), white, 0.25));
    assert_eq!(pixel(&frame, 10, 9), background());
    Ok(())
}

#[test]
fn a_stroke_that_cannot_be_prepared_is_a_typed_error() -> TestResult {
    let mut renderer = CpuRenderer::new();
    let wide = scene(20.0, 20.0, 1.0, |p| {
        p.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0)?, Color::WHITE);
        p.stroke_polyline(
            &[Point::new(4.0, 10.0)?, Point::new(16.0, 10.0)?],
            StrokeStyle::new(Length::new(140_000.0)?),
            Color::WHITE,
        )
    })?;
    assert_eq!(
        renderer.render(&wide),
        Err(CpuRenderError::Drawing(SceneError::Stroke(
            StrokePrepareError::OutOfRange
        )))
    );
    // The renderer stays usable.
    assert!(renderer.render(&scene(1.0, 1.0, 1.0, |_| Ok(()))?).is_ok());
    Ok(())
}

#[test]
fn refusals_happen_before_any_work() -> TestResult {
    let mut renderer = CpuRenderer::new();
    let empty = scene(0.0, 10.0, 1.0, |_| Ok(()))?;
    assert_eq!(renderer.render(&empty), Err(CpuRenderError::EmptyViewport));
    let huge = scene(5000.0, 5000.0, 1.0, |_| Ok(()))?;
    assert_eq!(
        renderer.render(&huge),
        Err(CpuRenderError::Limit(LimitError::FrameSize {
            width: 5000,
            height: 5000
        }))
    );
    // The renderer stays usable.
    assert!(renderer.render(&scene(1.0, 1.0, 1.0, |_| Ok(()))?).is_ok());
    Ok(())
}

/// A mounted label in a runtime the CPU renderer serves captures for.
fn captured_ui() -> Result<(Runtime, CpuRenderer), Box<dyn std::error::Error>> {
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(120.0, 60.0, 2.0)?)?;
    ui.mount_tree(Element::new(
        "scene",
        Scene(Box::new(|p| {
            p.fill_rect(Rect::new(10.0, 10.0, 40.0, 20.0)?, Color::WHITE);
            Ok(())
        })),
    ))?;
    ui.flush(Duration::ZERO)?;
    ui.set_capture_support(true);
    Ok((ui, CpuRenderer::new()))
}

#[test]
fn window_component_path_and_region_captures_are_crops_of_one_frame() -> TestResult {
    let (mut ui, mut renderer) = captured_ui()?;
    let full = renderer.render(&ui.paint()?)?;
    let window = ui.primary_window().id();
    let targets = [
        CaptureTarget::Window(window),
        CaptureTarget::Path(vec!["scene".into()]),
        CaptureTarget::Region {
            window,
            x: 10.0,
            y: 10.0,
            width: 20.0,
            height: 10.0,
        },
    ];
    for target in targets {
        let pending = ui.request_capture(CaptureRequest::new(target.clone()));
        ui.flush(Duration::ZERO)?;
        assert_eq!(renderer.serve_captures(&mut ui), 1, "{target:?}");
        let capture = pending.wait()?.value?;
        let [x, y, _, _] = capture.region;
        let (left, top) = (
            (f64::from(x) * capture.scale) as u32,
            (f64::from(y) * capture.scale) as u32,
        );
        for row in 0..capture.image.height() {
            for column in 0..capture.image.width() {
                assert_eq!(
                    pixel(&capture.image, column, row),
                    pixel(&full, left + column, top + row),
                    "{target:?} at {column},{row}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_region_reaching_past_the_window_is_cropped_and_reported() -> TestResult {
    let (mut ui, mut renderer) = captured_ui()?;
    let window = ui.primary_window().id();
    let pending = ui.request_capture(CaptureRequest::new(CaptureTarget::Region {
        window,
        x: 100.0,
        y: 40.0,
        width: 50.0,
        height: 50.0,
    }));
    ui.flush(Duration::ZERO)?;
    renderer.serve_captures(&mut ui);
    let capture = pending.wait()?.value?;
    assert!(capture.clipped);
    assert_eq!(capture.region, [100.0, 40.0, 20.0, 20.0]);
    assert_eq!((capture.image.width(), capture.image.height()), (40, 40));
    let invalid = ui.request_capture(CaptureRequest::new(CaptureTarget::Region {
        window,
        x: 0.0,
        y: 0.0,
        width: -1.0,
        height: 5.0,
    }));
    assert_eq!(
        invalid.wait()?.value.err(),
        Some(pert_ui_runtime::CaptureError::InvalidRegion)
    );
    let outside = ui.request_capture(CaptureRequest::new(CaptureTarget::Region {
        window,
        x: 500.0,
        y: 0.0,
        width: 5.0,
        height: 5.0,
    }));
    assert_eq!(
        outside.wait()?.value.err(),
        Some(pert_ui_runtime::CaptureError::Hidden)
    );
    Ok(())
}

#[test]
fn a_reused_renderer_draws_each_scene_as_a_fresh_one_would() -> TestResult {
    // The prepared-vector cache must neither keep a replaced path nor confuse
    // two paths drawn at the same place in successive scenes.
    let circle = |radius: f32| {
        scene(40.0, 40.0, 1.0, move |p| {
            let path = Path::circle(Point::new(20.0, 20.0)?, Length::new(radius)?)?;
            p.fill_path(&path, FillRule::NonZero, Color::WHITE)?;
            Ok(())
        })
    };
    let (small, large) = (circle(8.0)?, circle(16.0)?);
    let mut reused = CpuRenderer::new();
    let first = reused.render(&small)?;
    let second = reused.render(&large)?;
    assert_ne!(first.pixels(), second.pixels());
    assert_eq!(second.pixels(), render(&large)?.pixels());
    // A refused scene in between leaves the renderer as it was.
    let huge = scene(5000.0, 5000.0, 1.0, |_| Ok(()))?;
    assert!(reused.render(&huge).is_err());
    assert_eq!(reused.render(&small)?.pixels(), first.pixels());
    Ok(())
}

#[test]
fn a_capture_shows_the_flush_it_reports() -> TestResult {
    let (mut ui, mut renderer) = captured_ui()?;
    let window = ui.primary_window().id();
    let pending = ui.request_capture(CaptureRequest::new(CaptureTarget::Window(window)));
    ui.flush(Duration::from_millis(250))?;
    renderer.serve_captures(&mut ui);
    let capture = pending.wait()?.value?;
    assert_eq!(capture.at, Duration::from_millis(250));
    assert_eq!(capture.window, window);
    assert_eq!(capture.scale, 2.0);
    assert_eq!(
        capture.image.pixels(),
        renderer.render(&ui.paint()?)?.pixels(),
        "the capture is the frame of that flush"
    );
    // Nothing is left to serve once every request has its reply.
    assert_eq!(renderer.serve_captures(&mut ui), 0);
    Ok(())
}

#[test]
fn crops_follow_the_frame_scale_of_a_native_extent() -> TestResult {
    // At 1000 physical pixels and scale 1.5 the logical width is just above
    // 666.67, so a logical x of 500 lands just before physical column 750.
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::from_physical(
        pert_ui_runtime::PhysicalExtent::new(1000, 100),
        1.5,
    )?)?;
    ui.mount_tree(Element::new("scene", Scene(Box::new(|_| Ok(())))))?;
    ui.flush(Duration::ZERO)?;
    ui.set_capture_support(true);
    let mut renderer = CpuRenderer::new();
    let window = ui.primary_window().id();
    let pending = ui.request_capture(CaptureRequest::new(CaptureTarget::Region {
        window,
        x: 500.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
    }));
    ui.flush(Duration::ZERO)?;
    renderer.serve_captures(&mut ui);
    let capture = pending.wait()?.value?;
    let logical = f64::from(ui.inspect().windows[0].viewport.width());
    let left = (500.0 * 1000.0 / logical).floor() as u32;
    let right = (510.0 * 1000.0 / logical).ceil() as u32;
    assert_eq!(
        capture.image.width(),
        right - left,
        "outward to the frame's own grid"
    );
    Ok(())
}

#[test]
fn a_malformed_region_is_invalid_even_in_a_hidden_window() -> TestResult {
    let (mut ui, _) = captured_ui()?;
    let window = ui.primary_window().id();
    ui.set_window_visible(false)?;
    let pending = ui.request_capture(CaptureRequest::new(CaptureTarget::Region {
        window,
        x: f32::NAN,
        y: 0.0,
        width: 5.0,
        height: 5.0,
    }));
    assert_eq!(
        pending.wait()?.value.err(),
        Some(pert_ui_runtime::CaptureError::InvalidRegion)
    );
    Ok(())
}

#[test]
fn an_opaque_frame_clears_with_the_background_at_full_alpha() -> TestResult {
    // A translucent theme background: a capture keeps it premultiplied, a
    // presented frame shows its RGB opaque, as an opaque GPU surface does.
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(4.0, 2.0, 1.0)?)?;
    let translucent = Color::from_linear(1.0, 1.0, 1.0, 0.5)?;
    ui.theme().set_color(
        pert_ui_runtime::ThemeMode::Dark,
        pert_ui_runtime::ColorRole::Background,
        translucent,
    )?;
    ui.theme().set_mode(pert_ui_runtime::ThemeMode::Dark)?;
    let fill = Color::from_linear(0.0, 0.0, 1.0, 0.5)?;
    ui.mount_tree(Element::new(
        "scene",
        Scene(Box::new(move |p| {
            p.fill_rect(Rect::new(0.0, 0.0, 2.0, 2.0)?, fill);
            Ok(())
        })),
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    let mut renderer = CpuRenderer::new();
    let opaque = renderer.render_opaque(&scene)?;
    assert_eq!(pixel(&opaque, 3, 0), stored([1.0, 1.0, 1.0, 1.0]));
    assert_eq!(
        pixel(&opaque, 0, 0),
        over(stored([1.0, 1.0, 1.0, 1.0]), fill, 1.0)
    );
    let kept = renderer.render(&scene)?;
    assert_eq!(pixel(&kept, 3, 0), stored([0.5, 0.5, 0.5, 0.5]));
    Ok(())
}

/// A scene on a transparent background, so that a pixel's alpha is the
/// coverage drawn on it.
fn shapes(
    width: f32,
    height: f32,
    scale: f64,
    paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
) -> Result<DisplayList, Box<dyn std::error::Error>> {
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(width, height, scale)?)?;
    ui.theme().set_color(
        pert_ui_runtime::ThemeMode::Dark,
        pert_ui_runtime::ColorRole::Background,
        Color::from_linear(0.0, 0.0, 0.0, 0.0)?,
    )?;
    ui.theme().set_mode(pert_ui_runtime::ThemeMode::Dark)?;
    ui.mount_tree(Element::new("scene", Scene(Box::new(paint))))?;
    ui.flush(Duration::ZERO)?;
    Ok(ui.paint()?)
}

const CLEAR: [u8; 4] = [0; 4];

fn alpha(coverage: f32) -> u8 {
    (coverage.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[test]
fn a_rounded_shape_covers_by_distance_to_its_corner() -> TestResult {
    let white = Color::WHITE;
    for (scale, radius) in [(1.0f64, 4.0f32), (1.25, 5.0), (2.0, 8.0)] {
        let scene = shapes(30.0, 30.0, scale, move |p| {
            p.draw_shape(
                Rect::new(0.0, 0.0, 20.0, 20.0)?,
                Shape::rounded(Length::new(4.0)?),
                ShapeStyle::fill(white),
            )
        })?;
        assert!(scene.masks().is_empty());
        let frame = render(&scene)?;
        // The corner's center is (radius, radius) in physical pixels.
        let hand = |x: u32, y: u32| {
            let (dx, dy) = (x as f32 + 0.5 - radius, y as f32 + 0.5 - radius);
            0.5 - ((dx * dx + dy * dy).sqrt() - radius)
        };
        for (x, y) in [(0u32, 0u32), (1, 1), (0, 2), (2, 1), (1, 3)] {
            assert_eq!(
                pixel(&frame, x, y)[3],
                alpha(hand(x, y)),
                "scale {scale} at {x} {y}"
            );
        }
        // Straight edges are exact: the last pixel inside and the first outside.
        let edge = (20.0 * scale) as u32;
        assert_eq!(pixel(&frame, edge - 1, edge / 2), [255; 4]);
        assert_eq!(pixel(&frame, edge, edge / 2), CLEAR);
        assert_eq!(pixel(&frame, edge / 2, edge / 2), [255; 4]);
    }
    Ok(())
}

#[test]
fn a_border_is_whole_pixels_inside_the_shape() -> TestResult {
    let fill = Color::from_srgb8(0, 0, 255, 255);
    let line = Color::from_srgb8(255, 0, 0, 255);
    // (scale, logical border width) and the physical width it must have.
    for (scale, width, physical) in [
        (1.0f64, 1.0f32, 1u32),
        (1.0, 1.49, 1),
        (1.0, 1.5, 2),
        (1.0, 0.2, 1),
        (1.25, 1.0, 1),
        (2.0, 1.0, 2),
    ] {
        let scene = shapes(50.0, 50.0, scale, move |p| {
            p.draw_shape(
                Rect::new(4.0, 4.0, 40.0, 40.0)?,
                Shape::RECTANGLE,
                ShapeStyle::fill(fill).with_border(Length::new(width)?, line),
            )
        })?;
        let frame = render(&scene)?;
        let left = (4.0 * scale) as u32;
        let row = (20.0 * scale) as u32;
        assert_eq!(pixel(&frame, left - 1, row), CLEAR, "{scale} {width}");
        for inset in 0..physical {
            assert_eq!(
                pixel(&frame, left + inset, row),
                [255, 0, 0, 255],
                "{scale} {width} {inset}"
            );
        }
        assert_eq!(
            pixel(&frame, left + physical, row),
            [0, 0, 255, 255],
            "{scale} {width}"
        );
    }
    // A border of half the extent or more takes the whole silhouette.
    for width in [5.0f32, 9.0] {
        let scene = shapes(30.0, 30.0, 1.0, move |p| {
            p.draw_shape(
                Rect::new(4.0, 4.0, 20.0, 10.0)?,
                Shape::RECTANGLE,
                ShapeStyle::fill(fill).with_border(Length::new(width)?, line),
            )
        })?;
        assert_eq!(pixel(&render(&scene)?, 14, 9), [255, 0, 0, 255]);
    }
    Ok(())
}

#[test]
fn fill_and_border_are_one_silhouette() -> TestResult {
    // Opaque fill and opaque border: the alpha at the outer edge is the
    // silhouette's coverage, counted once.
    let fill = Color::from_srgb8(0, 0, 255, 255);
    let line = Color::from_srgb8(255, 0, 0, 255);
    let scene = shapes(30.0, 30.0, 1.0, move |p| {
        p.draw_shape(
            Rect::new(0.0, 0.0, 20.0, 20.0)?,
            Shape::rounded(Length::new(4.0)?),
            ShapeStyle::fill(fill).with_border(Length::new(1.0)?, line),
        )
    })?;
    let frame = render(&scene)?;
    let outer = 0.5 - ((2.0f32 * 2.5 * 2.5).sqrt() - 4.0);
    assert_eq!(pixel(&frame, 1, 1)[3], alpha(outer));
    // Two commands apply the fractional edge coverage twice.
    let pair = shapes(30.0, 30.0, 1.0, move |p| {
        let rect = Rect::new(0.0, 0.0, 20.0, 20.0)?;
        let shape = Shape::rounded(Length::new(4.0)?);
        p.fill_shape(rect, shape, fill)?;
        p.stroke_shape(rect, shape, Length::new(1.0)?, line)
    })?;
    assert_eq!(pair.commands().len(), 2);
    assert!(pixel(&render(&pair)?, 1, 1)[3] > alpha(outer));
    // A translucent border over a translucent fill: in the band the source
    // is B + F·(1 − B.a), in the interior F.
    let fill = Color::from_linear(0.0, 0.0, 1.0, 0.5)?;
    let line = Color::from_linear(1.0, 0.0, 0.0, 0.25)?;
    let scene = shapes(30.0, 30.0, 1.0, move |p| {
        p.draw_shape(
            Rect::new(0.0, 0.0, 20.0, 20.0)?,
            Shape::RECTANGLE,
            ShapeStyle::fill(fill).with_border(Length::new(2.0)?, line),
        )
    })?;
    let frame = render(&scene)?;
    assert_eq!(pixel(&frame, 10, 10), stored([0.0, 0.0, 0.5, 0.5]));
    assert_eq!(
        pixel(&frame, 1, 10),
        stored([0.25, 0.0, 0.5 * 0.75, 0.25 + 0.5 * 0.75])
    );
    Ok(())
}

#[test]
fn arcs_and_triangles_are_drawn_from_their_distance() -> TestResult {
    let white = Color::WHITE;
    let arc = |sweep: f32, width: f32| {
        shapes(24.0, 24.0, 1.0, move |p| {
            p.stroke_arc(
                Point::new(10.5, 10.5)?,
                Length::new(5.0)?,
                0.0,
                sweep,
                Length::new(width)?,
                white,
            )
        })
    };
    // A full ring of radius 5 and width 2 around the center of pixel (10, 10).
    let ring = arc(360.0, 2.0)?;
    assert!(ring.masks().is_empty());
    let frame = render(&ring)?;
    let hand = |x: u32, y: u32| {
        let r = ((x as f32 - 10.0).powi(2) + (y as f32 - 10.0).powi(2)).sqrt();
        0.5 - ((r - 5.0).abs() - 1.0)
    };
    for (x, y) in [
        (15u32, 10u32),
        (17, 10),
        (13, 14),
        (10, 10),
        (14, 14),
        (11, 4),
    ] {
        assert_eq!(pixel(&frame, x, y)[3], alpha(hand(x, y)), "{x} {y}");
    }
    // A quarter: its far side is empty and its caps are round.
    let frame = render(&arc(90.0, 2.0)?)?;
    assert_eq!(pixel(&frame, 15, 10), [255; 4]);
    assert_eq!(pixel(&frame, 5, 10), CLEAR);
    assert_eq!(pixel(&frame, 15, 9)[3], alpha(0.5));
    // A stroke thinner than a pixel fades with its width.
    for width in [0.5f32, 0.25] {
        assert_eq!(
            pixel(&render(&arc(360.0, width)?)?, 15, 10)[3],
            alpha(width)
        );
    }
    // A sweep or a width of zero draws nothing.
    assert!(arc(0.0, 2.0)?.commands().is_empty());
    assert!(arc(90.0, 0.0)?.commands().is_empty());
    // A right triangle with legs of 10: inside, on the hypotenuse, outside.
    let triangle = shapes(24.0, 24.0, 1.0, move |p| {
        p.fill_triangle(
            [
                Point::new(2.0, 2.0)?,
                Point::new(12.0, 2.0)?,
                Point::new(2.0, 12.0)?,
            ],
            white,
        )?;
        // Collinear points draw nothing.
        p.fill_triangle(
            [
                Point::new(15.0, 15.0)?,
                Point::new(17.0, 17.0)?,
                Point::new(19.0, 19.0)?,
            ],
            white,
        )
    })?;
    assert_eq!(triangle.commands().len(), 1);
    let frame = render(&triangle)?;
    assert_eq!(pixel(&frame, 4, 4), [255; 4]);
    assert_eq!(pixel(&frame, 7, 6)[3], alpha(0.5));
    assert_eq!(pixel(&frame, 8, 7), CLEAR);
    assert_eq!(pixel(&frame, 16, 16), CLEAR);
    Ok(())
}

#[test]
fn a_clip_crops_a_shape_at_whole_pixels() -> TestResult {
    let white = Color::WHITE;
    let scene = shapes(30.0, 30.0, 1.0, move |p| {
        p.with_clip(Rect::new(5.49, 0.0, 6.0, 30.0)?, |p| {
            p.draw_shape(
                Rect::new(0.0, 4.0, 20.0, 12.0)?,
                Shape::rounded(Length::new(3.0)?),
                ShapeStyle::fill(white),
            )
        })
    })?;
    let frame = render(&scene)?;
    // The clip spans pixels 5..11: an edge just before a center keeps it.
    assert_eq!(pixel(&frame, 4, 10), CLEAR);
    assert_eq!(pixel(&frame, 5, 10), [255; 4]);
    assert_eq!(pixel(&frame, 10, 10), [255; 4]);
    assert_eq!(pixel(&frame, 11, 10), CLEAR);
    assert_eq!(pixel(&frame, 7, 3), CLEAR);
    Ok(())
}

#[test]
fn a_shape_beyond_the_evaluation_range_is_a_typed_error() -> TestResult {
    let scene = shapes(30.0, 30.0, 1.0, |p| {
        p.draw_shape(
            Rect::new(-1.0e6, -1.0e6, 2.0e6, 2.0e6)?,
            Shape::rounded(Length::new(5.0e5)?),
            ShapeStyle::fill(Color::WHITE),
        )
    })?;
    let error = render(&scene).expect_err("the corner is far larger than the range");
    assert!(matches!(
        error,
        CpuRenderError::Shape(ShapePrepareError::OutOfRange)
    ));
    // A capture keeps the cause.
    assert!(matches!(
        pert_ui_runtime::CaptureError::from(pert_ui_scene::CaptureRenderError::from(error)),
        pert_ui_runtime::CaptureError::Shape(ShapePrepareError::OutOfRange)
    ));
    // Every renderer conversion of the other cause keeps it too.
    assert!(matches!(
        pert_ui_runtime::CaptureError::from(pert_ui_scene::CaptureRenderError::from(
            CpuRenderError::from(ShapePrepareError::BorderNotAllowed)
        )),
        pert_ui_runtime::CaptureError::Shape(ShapePrepareError::BorderNotAllowed)
    ));
    Ok(())
}

#[test]
fn cut_small_and_oversized_corners_cover_by_their_distance() -> TestResult {
    let white = Color::WHITE;
    let draw = |shape: Shape, w: f32, h: f32, scale: f64| {
        shapes(40.0, 30.0, scale, move |p| {
            p.draw_shape(Rect::new(0.0, 0.0, w, h)?, shape, ShapeStyle::fill(white))
        })
    };
    // A cut of 4 at the top right of a 16-wide rectangle runs along
    // x − y = 12; a pixel center's distance is (x − y − 12) / √2.
    for scale in [1.0f64, 2.0] {
        let frame = render(&draw(
            Shape::cut_top_right(Length::new(4.0)?),
            16.0,
            20.0,
            scale,
        )?)?;
        let line = 12.0 * scale as f32;
        for (x, y) in [
            (12u32, 0u32),
            (13, 0),
            (13, 1),
            (15, 3),
            (15, 2),
            (14, 1),
            (11, 0),
        ] {
            let (x, y) = (x * scale as u32, y * scale as u32);
            let d = (x as f32 - y as f32 - line) / std::f32::consts::SQRT_2;
            assert_eq!(
                pixel(&frame, x, y)[3],
                alpha(0.5 - d),
                "scale {scale} at {x} {y}"
            );
        }
    }
    // A radius below one pixel: only the corner pixel loses coverage.
    let frame = render(&draw(Shape::rounded(Length::new(0.75)?), 16.0, 20.0, 1.0)?)?;
    let corner = 0.5 - ((2.0f32 * 0.25 * 0.25).sqrt() - 0.75);
    assert_eq!(pixel(&frame, 0, 0)[3], alpha(corner));
    assert_eq!(pixel(&frame, 1, 0), [255; 4]);
    // A zero-size corner is square.
    let frame = render(&draw(Shape::rounded(Length::new(0.0)?), 16.0, 20.0, 1.0)?)?;
    assert_eq!(pixel(&frame, 0, 0), [255; 4]);
    // One round corner of the full height of a 30×10 rectangle: center
    // (10, 10), radius 10.
    let single = Shape::RECTANGLE.with_corner(
        pert_ui_runtime::CornerPosition::TopLeft,
        pert_ui_runtime::Corner::round(Length::new(10.0)?),
    );
    let frame = render(&draw(single, 30.0, 10.0, 1.0)?)?;
    for (x, y) in [(0u32, 5u32), (2, 3), (4, 1), (0, 9), (6, 0)] {
        let r = ((x as f32 - 9.5).powi(2) + (y as f32 - 9.5).powi(2)).sqrt();
        assert_eq!(pixel(&frame, x, y)[3], alpha(0.5 - (r - 10.0)), "{x} {y}");
    }
    assert_eq!(pixel(&frame, 29, 0), [255; 4]);
    // Corners that do not fit are scaled together: a radius of 15 on every
    // corner of a 30×20 rectangle becomes 10.
    let frame = render(&draw(Shape::rounded(Length::new(15.0)?), 30.0, 20.0, 1.0)?)?;
    let r = (2.0f32 * 7.5 * 7.5).sqrt();
    assert_eq!(pixel(&frame, 2, 2)[3], alpha(0.5 - (r - 10.0)));
    Ok(())
}

#[test]
fn arcs_and_triangles_scale_with_the_viewport() -> TestResult {
    let white = Color::WHITE;
    // At scale 2 the ring of radius 5 and width 2 around (10.5, 10.5) has
    // radius 10 and width 4 around physical (21, 21).
    let ring = shapes(24.0, 24.0, 2.0, move |p| {
        p.stroke_arc(
            Point::new(10.5, 10.5)?,
            Length::new(5.0)?,
            0.0,
            360.0,
            Length::new(2.0)?,
            white,
        )
    })?;
    let frame = render(&ring)?;
    let hand = |x: u32, y: u32| {
        let r = ((x as f32 - 20.5).powi(2) + (y as f32 - 20.5).powi(2)).sqrt();
        0.5 - ((r - 10.0).abs() - 2.0)
    };
    for (x, y) in [
        (30u32, 20u32),
        (33, 20),
        (32, 21),
        (28, 28),
        (20, 20),
        (9, 15),
    ] {
        assert_eq!(pixel(&frame, x, y)[3], alpha(hand(x, y)), "{x} {y}");
    }
    // The triangle's hypotenuse x + y = 14 becomes x + y = 28.
    let triangle = shapes(24.0, 24.0, 2.0, move |p| {
        p.fill_triangle(
            [
                Point::new(2.0, 2.0)?,
                Point::new(12.0, 2.0)?,
                Point::new(2.0, 12.0)?,
            ],
            white,
        )
    })?;
    let frame = render(&triangle)?;
    for (x, y) in [(13u32, 14u32), (14, 14), (15, 13), (8, 8), (4, 10), (3, 10)] {
        let hypotenuse = (x as f32 + y as f32 + 1.0 - 28.0) / std::f32::consts::SQRT_2;
        let d = hypotenuse
            .max(4.0 - (x as f32 + 0.5))
            .max(4.0 - (y as f32 + 0.5));
        assert_eq!(pixel(&frame, x, y)[3], alpha(0.5 - d), "{x} {y}");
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

/// The fallback's stroke masks, drawn by this renderer, give the coverage
/// it draws strokes with: the frames agree in linear light within the
/// masks' eight-bit quantization and their placement, for each of up to
/// two overlapping strokes, plus the frames' own encoding to bytes.
#[test]
fn the_fallbacks_stroke_masks_draw_as_the_strokes_do() -> TestResult {
    let p = |x: f32, y: f32| Point::new(x, y).expect("finite point");
    let zigzag = move || Path::polyline([p(4.0, 40.0), p(20.0, 8.0), p(30.0, 40.0), p(44.0, 10.0)]);
    let curve = move || {
        pert_ui_runtime::PathBuilder::new()
            .move_to(p(6.0, 30.0))
            .quad_to(p(20.0, 2.0), p(34.0, 30.0))
            .cubic_to(p(40.0, 44.0), p(52.0, 4.0), p(58.0, 24.0))
            .build()
    };
    let width = |value: f32| Length::new(value).map(StrokeStyle::new);
    let white = Color::WHITE;
    let navy = Color::from_linear(0.02, 0.05, 0.3, 1.0)?;
    let veil = Color::from_linear(0.9, 0.6, 0.1, 0.4)?;
    let round = pert_ui_runtime::LineCap::Round;
    let bevel = pert_ui_runtime::LineJoin::Bevel;
    let cases = [
        (
            "opaque on the dark clear",
            scene(64.0, 48.0, 1.0, move |painter| {
                painter.stroke_path(&zigzag()?, width(3.0)?, white)?;
                painter.stroke_path(&curve()?, width(5.0)?.with_cap(round), white)
            })?,
        ),
        (
            "hairline",
            scene(64.0, 48.0, 1.0, move |painter| {
                painter.stroke_path(&zigzag()?, width(0.4)?, white)
            })?,
        ),
        (
            "on a light fill",
            scene(64.0, 48.0, 1.0, move |painter| {
                painter.fill_rect(Rect::new(0.0, 0.0, 64.0, 48.0)?, white);
                painter.stroke_path(&curve()?, width(4.0)?.with_join(bevel), navy)
            })?,
        ),
        (
            "translucent and overlapping",
            scene(64.0, 48.0, 1.0, move |painter| {
                painter.stroke_path(&zigzag()?, width(3.0)?, veil)?;
                painter.stroke_path(&curve()?, width(2.5)?, veil)
            })?,
        ),
        (
            // The clip's bottom edge, 10.6 + 5.9, lies on pixel centers.
            "clipped at pixel centers",
            scene(64.0, 48.0, 1.0, move |painter| {
                painter.with_clip(Rect::new(10.3, 10.6, 30.0, 5.9)?, |painter| {
                    painter.stroke_path(&zigzag()?, width(2.5)?, white)
                })
            })?,
        ),
        (
            "fractional scale",
            scene(63.3, 47.7, 1.25, move |painter| {
                painter.stroke_path(&curve()?, width(1.5)?.with_cap(round), white)
            })?,
        ),
    ];
    // Per stroke: half an eight-bit step of quantization and 2⁻⁸ of a step
    // between neighboring texels for the placement.
    let per_stroke = 0.5 / 255.0 + 2f64.powi(-8);
    for (name, scene) in cases {
        let direct = render(&scene)?;
        let masked = render(&scene.rasterized()?)?;
        assert!(
            scene
                .commands()
                .iter()
                .any(|command| matches!(command, pert_ui_runtime::DrawCommand::DrawVector { .. })),
            "{name}: the scene holds strokes"
        );
        let mut largest = 0.0f64;
        for (index, (a, b)) in direct
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(masked.pixels().as_chunks::<4>().0)
            .enumerate()
        {
            for channel in 0..3 {
                let (a, b) = (a[channel], b[channel]);
                // Each frame rounds its result to the nearest byte.
                let step =
                    |code: u8| linear(code.saturating_add(1)) - linear(code.saturating_sub(1));
                let difference = (linear(a) - linear(b)).abs();
                largest = largest.max(difference);
                assert!(
                    difference <= 2.0 * per_stroke + step(a).max(step(b)),
                    "{name}: pixel {index} channel {channel}: {a} and {b}"
                );
            }
            assert!(a[3].abs_diff(b[3]) <= 3, "{name}: pixel {index} alpha");
        }
        println!("{name}: largest linear difference {largest:.5}");
    }
    Ok(())
}

#[test]
fn gradient_masks_vectors_arcs_and_triangles_render_and_agree_with_rasterized_fallback()
-> Result<(), Box<dyn std::error::Error>> {
    struct Scene;
    impl Component for Scene {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            let stops = [
                (0.0, Color::from_srgb8(240, 40, 40, 255)),
                (1.0, Color::from_srgb8(40, 80, 240, 255)),
            ];
            let grad = pert_ui_runtime::Gradient::linear(
                Point::new(0.0, 0.0)?,
                Point::new(64.0, 0.0)?,
                stops,
            )?;
            let mask = MaskImage::new(2, 2, vec![255, 128, 64, 255])?;
            p.draw_mask_turned(
                &mask,
                Rect::new(2.0, 2.0, 12.0, 12.0)?,
                grad.clone(),
                QuarterTurn::Right,
            );
            p.draw_mask_blended(
                &mask,
                Rect::new(18.0, 2.0, 12.0, 12.0)?,
                grad.clone(),
                QuarterTurn::None,
                pert_ui_runtime::MaskBlend::Text,
            );
            p.fill_ellipse(Rect::new(34.0, 2.0, 16.0, 14.0)?, grad.clone())?;
            p.stroke_polyline(
                &[
                    Point::new(4.0, 26.0)?,
                    Point::new(32.0, 34.0)?,
                    Point::new(58.0, 24.0)?,
                ],
                pert_ui_runtime::StrokeStyle::new(Length::new(4.0)?),
                grad.clone(),
            )?;
            p.stroke_arc(
                Point::new(16.0, 48.0)?,
                Length::new(8.0)?,
                0.0,
                270.0,
                Length::new(3.0)?,
                grad.clone(),
            )?;
            p.fill_triangle(
                [
                    Point::new(34.0, 56.0)?,
                    Point::new(56.0, 56.0)?,
                    Point::new(45.0, 40.0)?,
                ],
                grad,
            )?;
            Ok(())
        }
    }

    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
    ui.mount_tree(Element::new("scene", Scene))?;
    ui.flush(std::time::Duration::ZERO)?;
    let scene = ui.paint()?;
    let rasterized = scene.rasterized()?;

    let mut cpu = CpuRenderer::new();
    let direct = cpu.render(&scene)?;
    let fallback = cpu.render(&rasterized)?;

    // Direct GPU/CPU stroke coverage and rasterized-mask fallback agree closely.
    let mut max_diff = 0u8;
    for (a, b) in direct.pixels().iter().zip(fallback.pixels()) {
        max_diff = max_diff.max(a.abs_diff(*b));
    }
    assert!(
        max_diff <= 4,
        "direct vs rasterized fallback gradient stroke diff {max_diff}"
    );
    // Verify the left and right ends of the gradient stroke have distinct colors
    // (red-dominant on left, blue-dominant on right).
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * direct.width() as usize + x) * 4;
        direct.pixels()[i..i + 4].try_into().unwrap()
    };
    let left = px(6, 26);
    let right = px(56, 25);
    assert!(left[0] > left[2], "left stroke should be reddish: {left:?}");
    assert!(
        right[2] > right[0],
        "right stroke should be bluish: {right:?}"
    );
    Ok(())
}

#[test]
fn isolated_layers_opacity_clips_banding_and_depth_limits() -> TestResult {
    use pert_ui_runtime::{Gradient, Opacity};
    // 1. Overlapping opaque fills inside 0.5 group opacity have zero double-blending.
    let red = Color::from_srgb8(240, 40, 40, 255);
    let blue = Color::from_srgb8(40, 80, 240, 255);
    let group = shapes(40.0, 40.0, 1.0, move |p| {
        p.with_opacity(Opacity::new(0.5)?, |p| {
            p.fill_rect(Rect::new(4.0, 4.0, 20.0, 20.0)?, red);
            p.fill_rect(Rect::new(12.0, 12.0, 20.0, 20.0)?, blue);
            Ok(())
        })
    })?;
    let single = shapes(40.0, 40.0, 1.0, move |p| {
        p.with_opacity(Opacity::new(0.5)?, |p| {
            p.fill_rect(Rect::new(12.0, 12.0, 20.0, 20.0)?, blue);
            Ok(())
        })
    })?;
    let f_group = render(&group)?;
    let f_single = render(&single)?;
    // Overlap pixel (16, 16) must equal single blue at 0.5 opacity (zero red bleed).
    assert_eq!(pixel(&f_group, 16, 16), pixel(&f_single, 16, 16));
    // Non-overlapping red pixel (6, 6) is faded red.
    assert_ne!(pixel(&f_group, 6, 6), pixel(&f_single, 6, 6));

    // 2. Gradient inside a rounded clip preserves exact frame-anchored Bayer dither
    // in the interior (comparing to non-layered gradient).
    let grad_stops = [
        (0.0, Color::from_srgb8(220, 50, 40, 255)),
        (1.0, Color::from_srgb8(40, 120, 230, 255)),
    ];
    let layered_grad = shapes(64.0, 160.0, 1.0, move |p| {
        let g = Gradient::linear(Point::new(0.0, 0.0)?, Point::new(64.0, 0.0)?, grad_stops)?;
        p.with_shape_clip(
            Rect::new(6.0, 6.0, 52.0, 148.0)?,
            Shape::rounded(Length::from(10)),
            |p| {
                p.fill_rect(Rect::new(6.0, 6.0, 52.0, 148.0)?, g);
                Ok(())
            },
        )
    })?;
    let plain_grad = shapes(64.0, 160.0, 1.0, move |p| {
        let g = Gradient::linear(Point::new(0.0, 0.0)?, Point::new(64.0, 0.0)?, grad_stops)?;
        p.fill_rect(Rect::new(6.0, 6.0, 52.0, 148.0)?, g);
        Ok(())
    })?;
    let f_lg = render(&layered_grad)?;
    let f_pg = render(&plain_grad)?;
    for y in 16..144 {
        for x in 20..44 {
            assert_eq!(
                pixel(&f_lg, x, y),
                pixel(&f_pg, x, y),
                "frame-anchored dither drifted at ({x},{y})"
            );
        }
    }
    // Corner pixel (6, 6) is clipped out to background.
    assert_ne!(pixel(&f_lg, 6, 6), pixel(&f_pg, 6, 6));

    // 3. Tall layer (> 64 rows) exercises multi-band striping cleanly across band seams.
    let tall = shapes(40.0, 160.0, 1.0, move |p| {
        p.with_shape_clip(
            Rect::new(4.0, 4.0, 32.0, 152.0)?,
            Shape::rounded(Length::from(8)),
            |p| {
                p.with_opacity(Opacity::new(0.75)?, |p| {
                    p.fill_rect(Rect::new(4.0, 4.0, 32.0, 152.0)?, red);
                    Ok(())
                })
            },
        )
    })?;
    let f_tall = render(&tall)?;
    // Rows 60..72 straddle the 64-row band seam and must be uniform.
    let ref_px = pixel(&f_tall, 20, 60);
    for y in 61..72 {
        assert_eq!(pixel(&f_tall, 20, y), ref_px, "band seam mismatch at y={y}");
    }

    // 4. Exceeding MAX_LAYER_DEPTH returns LimitError::LayerDepth before drawing.
    struct Deep(u32);
    impl Component for Deep {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            fn nest(p: &mut Painter, remaining: u32) {
                if remaining == 0 {
                    p.fill_rect(Rect::new(0.0, 0.0, 16.0, 16.0).unwrap(), Color::WHITE);
                } else {
                    p.with_opacity(Opacity::new(0.9).unwrap(), |p| nest(p, remaining - 1));
                }
            }
            nest(painter, self.0);
            Ok(())
        }
    }
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(16.0, 16.0, 1.0)?)?;
    ui.mount_tree(Element::new("deep", Deep(DisplayList::MAX_LAYER_DEPTH + 1)))?;
    ui.flush(std::time::Duration::ZERO)?;
    let err = CpuRenderer::new().render(&ui.paint()?).unwrap_err();
    assert!(matches!(
        err,
        pert_ui_cpu::CpuRenderError::Limit(LimitError::LayerDepth { depth: 17, max: 16 })
    ));
    Ok(())
}

#[test]
fn cropped_capture_preserves_rounded_clip_and_opacity() -> TestResult {
    use pert_ui_runtime::{Opacity, Size};
    use pert_ui_widgets::Container;
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(80.0, 80.0, 1.0)?)?;
    ui.set_capture_support(true);
    let red = Color::from_srgb8(230, 50, 40, 255);
    let blue = Color::from_srgb8(40, 90, 220, 255);
    ui.mount_tree(Element::new(
        "root",
        Container::new(Element::new(
            "card",
            Container::new(Element::new(
                "body",
                Scene(Box::new(move |p| {
                    p.fill_rect(Rect::from_size(p.size()), red);
                    Ok(())
                })),
            ))
            .preferred_size(Size::new(48.0, 48.0)?)
            .background(blue)
            .clip_shape(Shape::rounded(Length::from(10)))
            .opacity(Opacity::new(0.6)?),
        ))
        .padding(Length::from(12)),
    ))?;
    ui.flush(Duration::ZERO)?;
    let full = CpuRenderer::new().render(&ui.paint()?)?;
    let pending = ui.request_capture(CaptureRequest::new(CaptureTarget::Path(vec![
        "root".into(),
        "card".into(),
    ])));
    ui.flush(Duration::ZERO)?;
    let mut cpu = CpuRenderer::new();
    assert_eq!(cpu.serve_captures(&mut ui), 1);
    let capture = pending.try_reply()?.value?;
    assert_eq!(capture.image.width(), 56);
    assert_eq!(capture.image.height(), 56);
    for y in 0..56 {
        for x in 0..56 {
            assert_eq!(
                pixel(&capture.image, x, y),
                pixel(&full, x + 12, y + 12),
                "cropped capture differs at ({x},{y})"
            );
        }
    }
    Ok(())
}

#[test]
fn collapsed_inset_clip_draws_nothing_and_budget_limit_applies() -> TestResult {
    use pert_ui_runtime::{LayerClip, Opacity};
    // 1. A LayerClip whose 2 * inset >= min(w, h) prepares to None and must
    // suppress all enclosed child drawing (never fall back to unclipped).
    struct CollapsedClipParent(Option<Element>);
    impl Component for CollapsedClipParent {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn take_children(&mut self) -> Vec<Element> {
            self.0.take().into_iter().collect()
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let r = Rect::new(4.0, 4.0, 20.0, 20.0)?;
            painter.clip_children_shape(
                LayerClip::new(r, Shape::rounded(Length::from(4))).with_inset(Length::from(12)),
            );
            Ok(())
        }
    }
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(32.0, 32.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "p",
        CollapsedClipParent(Some(Element::new(
            "child",
            Scene(Box::new(|p| {
                p.fill_rect(Rect::from_size(p.size()), Color::from_srgb8(255, 0, 0, 255));
                Ok(())
            })),
        ))),
    ))?;
    ui.flush(Duration::ZERO)?;
    let frame = CpuRenderer::new().render(&ui.paint()?)?;
    let bg = pixel(&frame, 0, 0);
    for y in 0..32 {
        for x in 0..32 {
            assert_eq!(
                pixel(&frame, x, y),
                bg,
                "collapsed inset clip leaked child pixel at ({x},{y})"
            );
        }
    }

    // 2. Exceeding CPU_LAYER_BUDGET (64 MiB) across nested wide bands fails with
    // LimitError::LayerBudget before allocating the root image.
    // Width = 20_000, height = 64 -> root image is 5.12 MiB (< FrameImage::MAX_BYTES),
    // while each nested band is 20_000 * 64 * 4 = 5.12 MiB; 13 nested layers = 66.56 MiB > 64 MiB.
    struct WideNested;
    impl Component for WideNested {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            fn nest(p: &mut Painter, rem: u32) {
                if rem == 0 {
                    p.fill_rect(Rect::new(0.0, 0.0, 20_000.0, 64.0).unwrap(), Color::WHITE);
                } else {
                    p.with_opacity(Opacity::new(0.9).unwrap(), |p| nest(p, rem - 1));
                }
            }
            nest(painter, 14);
            Ok(())
        }
    }
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(20_000.0, 64.0, 1.0)?)?;
    ui.mount_tree(Element::new("wide", WideNested))?;
    ui.flush(Duration::ZERO)?;
    let err = CpuRenderer::new().render(&ui.paint()?).unwrap_err();
    assert!(matches!(
        err,
        CpuRenderError::Limit(LimitError::LayerBudget { .. })
    ));
    Ok(())
}

#[test]
fn repeated_gradient_panels_match_uncached_strips() -> TestResult {
    use pert_ui_runtime::Gradient;
    let mut renderer = CpuRenderer::new();
    for (scale, x, width, end_y, red, alpha, border) in [
        (1.25, 4., 180., 0., 40, 255, 2),
        (1.25, 4., 180., 120., 40, 255, 2),
        (1.25, 4., 180., 120., 200, 255, 2),
        (1.25, 7., 180., 120., 200, 255, 2),
        (1.25, 7., 158., 120., 200, 255, 2),
        (1.5, 7., 158., 120., 200, 255, 2),
        (1.5, 7., 158., 120., 200, 130, 2),
        (1.25, 4., 180., 0., 40, 255, 40),
        (1.25, 4., 180., 0., 40, 255, 66),
    ] {
        for background in [Color::WHITE, Color::ACCENT] {
            let scene = |strips| {
                shapes(192., 144., scale, move |p| {
                    p.fill_rect(Rect::new(0., 0., 192., 144.)?, background);
                    let gradient = Gradient::linear(
                        Point::new(x, 0.)?,
                        Point::new(x + width, end_y)?,
                        [
                            (0., Color::from_srgb8(red, 70, 120, alpha)),
                            (1., Color::from_srgb8(25, 130, 170, 255)),
                        ],
                    )?;
                    let panel = Rect::new(x, 6., width, 132.)?;
                    let clip = Rect::new(11., 0., 181., 144.)?;
                    p.with_clip(clip, |p| {
                        let draw = |p: &mut Painter| {
                            p.draw_shape(
                                panel,
                                Shape::rounded(Length::from(13)),
                                ShapeStyle::fill(gradient.clone())
                                    .with_border(Length::from(border), background),
                            )
                        };
                        if strips {
                            // Each clipped command falls below the cache threshold.
                            for i in 0..6 {
                                p.with_clip(Rect::new(32. * i as f32, 0., 32., 144.)?, draw)?;
                            }
                            Ok(())
                        } else {
                            draw(p)
                        }
                    })
                })
            };
            let expected = render(&scene(true)?)?;
            let actual = renderer.render(&scene(false)?)?;
            assert!(
                actual.pixels() == expected.pixels(),
                "scale {scale}, x {x}, width {width}, end_y {end_y}, red {red}, alpha {alpha}, border {border}"
            );
        }
    }
    Ok(())
}

#[test]
fn vertical_gradient_repeats_at_frame_phase_across_clips_and_translucent_borders() -> TestResult {
    use pert_ui_runtime::Gradient;
    let mut renderer = CpuRenderer::new();
    for x in [3., 7.] {
        let scene = |strip_width: usize| {
            shapes(200., 150., 1.25, move |p| {
                let ramp = Gradient::linear(
                    Point::default(),
                    Point::new(0., 120.)?,
                    [(0., Color::WHITE), (1., Color::from_srgb8(1, 23, 45, 255))],
                )?;
                for strip in (0..200).step_by(strip_width) {
                    p.with_clip(
                        Rect::new(strip as f32, 0., strip_width as f32, 150.)?,
                        |p| {
                            p.draw_shape(
                                Rect::new(x, 5., 185., 132.)?,
                                Shape::rounded(Length::from(11)),
                                ShapeStyle::fill(ramp.clone()).with_border(
                                    Length::from(9),
                                    Color::from_srgb8(32, 60, 170, 127),
                                ),
                            )
                        },
                    )?;
                }
                Ok(())
            })
        };
        // Four logical pixels span five physical pixels, shorter than a
        // dither cycle. The reference strips never repeat their sampled bytes.
        let reference = render(&scene(4)?)?;
        let whole = scene(200)?;
        for _ in 0..2 {
            assert!(renderer.render(&whole)?.pixels() == reference.pixels());
        }
    }
    Ok(())
}
