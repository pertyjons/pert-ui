use crate::{
    ArrangeContext, Color, Component, Constraints, DrawCommand, DrawError, Element,
    ExternalTextureAlpha, ExternalTextureId, ExternalTextureOptions, FontSource, ImageSampling,
    Length, MeasureContext, Opacity, Painter, Point, QuarterTurn, Rect, Runtime, RuntimeError,
    Shape, Size, UpdateContext, ViewScale, ViewTransform, Viewport,
};
use std::time::Duration;

struct DrawFn<F>(F);
impl<F: Fn(&mut Painter) -> Result<(), DrawError> + 'static> Component for DrawFn<F> {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        (self.0)(painter)
    }
}

struct OffsetBox {
    child: Option<Element>,
    offset: Point,
    child_size: Size,
    transform: Option<ViewTransform>,
    clips: bool,
}

impl Component for OffsetBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.child.take().into_iter().collect()
    }
    fn clips_children(&self) -> bool {
        self.clips
    }
    fn child_transform(&self) -> ViewTransform {
        self.transform.unwrap_or_default()
    }
    fn measure(
        &self,
        _cx: &MeasureContext<'_>,
        _available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(Size::new(200.0, 200.0)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _size: Size) -> Result<(), RuntimeError> {
        cx.place(0, Rect::from_origin_size(self.offset, self.child_size))?;
        Ok(())
    }
}

#[test]
fn draw_external_texture_places_clips_and_preserves_options()
-> Result<(), Box<dyn std::error::Error>> {
    let id = ExternalTextureId::from_raw(11).unwrap();
    let tint = Color::from_linear(0.8, 0.6, 0.4, 0.9)?;

    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(120.0, 100.0, 1.0)?)?;
    let child = Element::new(
        "tex",
        DrawFn(move |p: &mut Painter| {
            let clip = Rect::new(4.0, 5.0, 30.0, 20.0)?;
            p.with_clip(clip, |p| {
                p.draw_external_texture(
                    id,
                    Rect::new(0.0, 0.0, 50.0, 40.0)?,
                    ExternalTextureOptions::new()
                        .with_sampling(ImageSampling::Nearest)
                        .with_turn(QuarterTurn::Left)
                        .with_alpha(ExternalTextureAlpha::Opaque)
                        .with_tint(tint),
                );
                // Fully clipped away by local clip -> culled during composition.
                p.draw_external_texture(
                    id,
                    Rect::new(40.0, 0.0, 10.0, 10.0)?,
                    ExternalTextureOptions::default(),
                );
                Ok(())
            })
        }),
    );
    ui.mount_tree(Element::new(
        "box",
        OffsetBox {
            child: Some(child),
            offset: Point::new(10.0, 20.0)?,
            child_size: Size::new(50.0, 40.0)?,
            transform: None,
            clips: true,
        },
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    assert_eq!(scene.commands().len(), 1);
    assert_eq!(
        scene.commands()[0],
        DrawCommand::draw_external_texture(
            Rect::new(10.0, 20.0, 50.0, 40.0)?,
            id,
            ImageSampling::Nearest,
            QuarterTurn::Left,
            ExternalTextureAlpha::Opaque,
            tint,
            Some(Rect::new(14.0, 25.0, 30.0, 20.0)?),
        )
    );
    Ok(())
}

#[test]
fn draw_external_texture_follows_view_transform() -> Result<(), Box<dyn std::error::Error>> {
    let id = ExternalTextureId::from_raw(22).unwrap();
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(200.0, 200.0, 1.0)?)?;
    let child = Element::new(
        "tex",
        DrawFn(move |p: &mut Painter| {
            p.draw_external_texture(
                id,
                Rect::new(5.0, 10.0, 20.0, 15.0)?,
                ExternalTextureOptions::new(),
            );
            Ok(())
        }),
    );
    let transform = ViewTransform::new(ViewScale::new(2.0)?, Point::new(10.0, 5.0)?);
    ui.mount_tree(Element::new(
        "zoom",
        OffsetBox {
            child: Some(child),
            offset: Point::new(3.0, 4.0)?,
            child_size: Size::new(40.0, 40.0)?,
            transform: Some(transform),
            clips: true,
        },
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    assert_eq!(scene.commands().len(), 1);
    let DrawCommand::DrawExternalTexture {
        rect,
        texture,
        clip,
        ..
    } = scene.commands()[0]
    else {
        panic!("expected DrawExternalTexture");
    };
    assert_eq!(texture, id);
    // Child origin (3, 4) + local (5, 10) = (8, 14) -> * 2 + (10, 5) = (26, 33), size (40, 30).
    assert_eq!(rect, Rect::new(26.0, 33.0, 40.0, 30.0)?);
    // Clipped to child's transformed box: (3*2+10, 4*2+5, 80, 80) = (16, 13, 80, 80).
    assert_eq!(clip, Some(Rect::new(16.0, 13.0, 80.0, 80.0)?));
    Ok(())
}

#[test]
fn draw_external_texture_participates_in_isolated_layer_bounds_and_culling()
-> Result<(), Box<dyn std::error::Error>> {
    let id = ExternalTextureId::from_raw(33).unwrap();
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "layers",
        DrawFn(move |p: &mut Painter| {
            // Opacity layer tight-bounds around the external texture (including its clip).
            p.with_opacity(Opacity::new(0.5)?, |p| -> Result<(), DrawError> {
                p.with_clip(Rect::new(10.0, 15.0, 20.0, 25.0)?, |p| {
                    p.draw_external_texture(
                        id,
                        Rect::new(5.0, 10.0, 40.0, 40.0)?,
                        ExternalTextureOptions::new(),
                    );
                    Ok(())
                })
            })?;
            // Rounded clip layer touching corners must NOT be elided.
            p.with_shape_clip(
                Rect::new(50.0, 50.0, 40.0, 40.0)?,
                Shape::rounded(Length::from(10)),
                |p| -> Result<(), DrawError> {
                    p.draw_external_texture(
                        id,
                        Rect::new(50.0, 50.0, 40.0, 40.0)?,
                        ExternalTextureOptions::new(),
                    );
                    Ok(())
                },
            )?;
            // Rounded clip layer strictly clear of corners IS elided.
            p.with_shape_clip(
                Rect::new(0.0, 50.0, 40.0, 40.0)?,
                Shape::rounded(Length::from(4)),
                |p| {
                    p.draw_external_texture(
                        id,
                        Rect::new(10.0, 60.0, 20.0, 20.0)?,
                        ExternalTextureOptions::new(),
                    );
                    Ok(())
                },
            )
        }),
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;

    // 1st group: PushLayer with tight bounds (10, 15, 20, 25), DrawExternalTexture, PopLayer.
    let DrawCommand::PushLayer {
        bounds,
        clip: None,
        opacity,
        ..
    } = scene.commands()[0]
    else {
        panic!("expected opacity PushLayer, got {:?}", scene.commands());
    };
    assert_eq!(bounds, Rect::new(10.0, 15.0, 20.0, 25.0)?);
    assert_eq!(opacity, Opacity::new(0.5)?);
    assert!(matches!(
        scene.commands()[1],
        DrawCommand::DrawExternalTexture { texture, .. } if texture == id
    ));
    assert_eq!(scene.commands()[2], DrawCommand::PopLayer);

    // 2nd group: rounded PushLayer retained because texture touches corners.
    assert!(matches!(
        scene.commands()[3],
        DrawCommand::PushLayer { clip: Some(_), .. }
    ));
    assert!(matches!(
        scene.commands()[4],
        DrawCommand::DrawExternalTexture { texture, .. } if texture == id
    ));
    assert_eq!(scene.commands()[5], DrawCommand::PopLayer);

    // 3rd group: rounded clip elided -> bare DrawExternalTexture.
    assert!(matches!(
        scene.commands()[6],
        DrawCommand::DrawExternalTexture { texture, .. } if texture == id
    ));
    assert_eq!(scene.commands().len(), 7);
    Ok(())
}

#[test]
fn a_transparent_group_records_nothing_even_when_its_drawing_panics()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "group",
        DrawFn(|p: &mut Painter| {
            let area = Rect::new(0.0, 0.0, 30.0, 30.0)?;
            p.fill_rect(area, Color::WHITE);
            p.with_opacity(Opacity::TRANSPARENT, |p| {
                // No layer is opened for commands that are taken back.
                assert_eq!(p.list.len(), 1);
                p.fill_rect(area, Color::ACCENT);
            });
            let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                p.with_opacity(Opacity::TRANSPARENT, |p| {
                    p.fill_rect(area, Color::ACCENT);
                    panic!("the drawing fails");
                })
            }));
            assert!(panicked.is_err());
            assert_eq!(p.list.len(), 1);
            Ok(())
        }),
    ))?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(ui.paint()?.commands().len(), 1);
    Ok(())
}
