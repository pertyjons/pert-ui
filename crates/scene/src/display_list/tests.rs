use crate::{
    Color, DisplayList, DrawCommand, FillRule, Gradient, ImageSampling, MaskBlend, MaskImage,
    PathBuilder, Point, QuarterTurn, RasterImage, RecordedPaint, Rect, VectorGeometry,
    VectorRasterizer, VectorStyle, Viewport,
};
use std::sync::Arc;

#[test]
fn display_list_can_be_consumed_and_lowered_on_another_thread() {
    let viewport = Viewport::new(120.0, 80.0, 2.0).unwrap();
    let mut scene = DisplayList::new(viewport, Color::BACKGROUND);
    let rect = Rect::new(4.0, 4.0, 40.0, 24.0).unwrap();

    scene.push(DrawCommand::FillRect {
        rect,
        color: Color::ACCENT,
    });

    let mask = MaskImage::new(2, 2, vec![255, 128, 64, 0]).unwrap();
    let mask_id = scene.intern_mask(&mask);
    scene.push(DrawCommand::DrawMask {
        rect,
        mask: mask_id,
        paint: RecordedPaint::Solid(Color::TEXT),
        turn: QuarterTurn::None,
        blend: MaskBlend::Text,
        clip: None,
    });

    let image = RasterImage::from_srgba8(1, 1, vec![255, 0, 0, 255]).unwrap();
    let image_id = scene.intern_image(&image);
    scene.push(DrawCommand::DrawImage {
        rect,
        image: image_id,
        tint: Color::WHITE,
        sampling: ImageSampling::Linear,
        turn: QuarterTurn::None,
        clip: None,
    });

    let gradient = Gradient::linear(
        Point::new(0.0, 0.0).unwrap(),
        Point::new(40.0, 0.0).unwrap(),
        [(0.0, Color::ACCENT), (1.0, Color::SURFACE)],
    )
    .unwrap();
    let grad_id = scene.intern_gradient(&gradient);
    scene.push(DrawCommand::DrawMask {
        rect,
        mask: mask_id,
        paint: RecordedPaint::Gradient(grad_id),
        turn: QuarterTurn::None,
        blend: MaskBlend::Linear,
        clip: None,
    });

    let path = PathBuilder::new()
        .move_to(Point::new(0.0, 0.0).unwrap())
        .line_to(Point::new(20.0, 0.0).unwrap())
        .line_to(Point::new(20.0, 20.0).unwrap())
        .close()
        .build()
        .unwrap();
    let vector = VectorGeometry::new(path, VectorStyle::Fill(FillRule::NonZero));
    let vector_id = scene.intern_vector(&vector);
    scene.push(DrawCommand::DrawVector {
        vector: vector_id,
        origin: Point::new(8.0, 8.0).unwrap(),
        scale: 1.0,
        paint: RecordedPaint::Solid(Color::ACCENT),
        clip: None,
    });

    let cmd_copy: DrawCommand = DrawCommand::draw_external_texture(
        rect,
        crate::ExternalTextureId::from_raw(3).unwrap(),
        ImageSampling::Linear,
        QuarterTurn::Half,
        crate::ExternalTextureAlpha::Opaque,
        Color::WHITE,
        None,
    );
    scene.push(cmd_copy);
    assert_eq!(scene.commands().last().copied(), Some(cmd_copy));

    let shared = Arc::new(scene);
    let worker_scene = Arc::clone(&shared);
    let rasterizer = VectorRasterizer::default();

    let (cmd_count, lowered) = std::thread::spawn(move || {
        let mut rasterizer = rasterizer;
        assert_eq!(worker_scene.masks().len(), 1);
        assert_eq!(worker_scene.images().len(), 1);
        assert_eq!(worker_scene.gradients().len(), 1);
        assert_eq!(worker_scene.vectors().len(), 1);
        let lowered = rasterizer.prepare(&worker_scene).unwrap();
        (worker_scene.len(), lowered)
    })
    .join()
    .unwrap();

    assert_eq!(cmd_count, 6);
    assert!(lowered.vectors().is_empty());
    assert!(lowered.masks().len() >= 2);
    let parts = lowered.into_parts();
    assert_eq!(parts.commands.len(), 6);
    assert_eq!(parts.commands[5], cmd_copy);
}
