//! Public drawing extensions and retained cache behavior without a window/GPU.
use pert_ui_widgets::testing::Driver;
use pert_ui_widgets::*;
use std::{cell::Cell, rc::Rc, time::Duration};
type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn scene_keeps_parent_body_child_and_foreground_order() -> TestResult {
    struct LayeredParent(Vec<Element>);
    impl Component for LayeredParent {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn take_children(&mut self) -> Vec<Element> {
            std::mem::take(&mut self.0)
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0)?, Color::SURFACE);
            Ok(())
        }
        fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0)?, Color::ACCENT);
            Ok(())
        }
    }
    struct Child;
    impl Component for Child {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0)?, Color::TEXT);
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(20.0, 20.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "parent",
        LayeredParent(vec![Element::new("child", Child)]),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert_eq!(scene.commands().len(), 3);
    let colors = scene
        .commands()
        .iter()
        .filter_map(|command| match command {
            DrawCommand::FillRect { color, .. } => Some(*color),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(colors, [Color::SURFACE, Color::TEXT, Color::ACCENT]);
    Ok(())
}

struct Rectangle {
    value: ReadSignal<i32>,
    paints: Rc<Cell<usize>>,
    writer: Signal<i32>,
    fail: Rc<Cell<bool>>,
}
impl Component for Rectangle {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        cx.read_paint(&self.value)?;
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        assert_eq!(self.writer.set(99), Err(RuntimeError::WriteDuringPaint));
        self.paints.set(self.paints.get() + 1);
        if self.fail.get() {
            return Err(DrawError::Scene(SceneError::InvalidColor));
        }
        painter.fill_rect(
            Rect::new(0.0, 0.0, painter.viewport().width(), 10.0)?,
            Color::ACCENT,
        );
        Ok(())
    }
}

#[test]
fn paint_settles_mapped_values_before_checking_for_pending_updates() -> TestResult {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100., 40., 1.)?)?;
    let value = ui.signal(0);
    let paints = Rc::new(Cell::new(0));
    ui.mount_tree(Element::new(
        "mapped",
        Rectangle {
            value: value.map(|n| n % 2)?,
            paints: paints.clone(),
            writer: value.clone(),
            fail: Rc::new(Cell::new(false)),
        },
    ))?;
    ui.flush(ui.now())?;
    let initial = ui.paint()?;
    value.set(2)?;
    assert_eq!(ui.paint()?, initial);
    assert_eq!(paints.get(), 1);
    value.set(3)?;
    assert_eq!(ui.paint(), Err(DrawError::PendingUpdates));
    ui.flush(ui.now())?;
    ui.paint()?;
    assert_eq!(paints.get(), 2);
    Ok(())
}

#[test]
fn unchanged_components_keep_drawing_across_other_updates_and_exposure() -> TestResult {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.5)?)?;
    let value = ui.signal(0);
    let other = ui.signal(0);
    let counts = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let mut ids = Vec::new();
    for (index, signal) in [&value, &other].into_iter().enumerate() {
        ids.push(ui.mount_tree(Element::new(
            index.to_string(),
            Rectangle {
                value: signal.read_only(),
                paints: counts[index].clone(),
                writer: signal.clone(),
                fail: Rc::new(Cell::new(false)),
            },
        ))?);
    }
    assert_eq!(ui.paint(), Err(DrawError::PendingUpdates));
    ui.flush(ui.now())?;
    assert_eq!(ui.paint()?.len(), 2);
    ui.paint()?;
    assert_eq!([counts[0].get(), counts[1].get()], [1, 1]);
    value.set(1)?;
    ui.flush(ui.now())?;
    ui.paint()?;
    assert_eq!([counts[0].get(), counts[1].get()], [2, 1]);
    ui.set_visible(&ids[0], false)?;
    assert_eq!(ui.paint()?.len(), 1);
    ui.set_viewport(Viewport::new(800.0, 600.0, 2.0)?)?;
    ui.flush(ui.now())?;
    ui.paint()?;
    assert_eq!([counts[0].get(), counts[1].get()], [2, 2]);
    ui.set_visible(&ids[0], true)?;
    ui.flush(ui.now())?;
    ui.paint()?;
    assert_eq!([counts[0].get(), counts[1].get()], [3, 2]);
    assert_eq!(ui.next_deadline(), None);
    Ok(())
}

#[test]
fn failed_paint_is_retryable_and_restores_write_phase() -> TestResult {
    let mut ui = crate::noto_runtime();
    // A real viewport, so the retried drawing lands in the scene: the default
    // zero-sized one clips every component away and composes nothing.
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    let value = ui.signal(0);
    let fail = Rc::new(Cell::new(true));
    let paints = Rc::new(Cell::new(0));
    ui.mount_tree(Element::new(
        "rectangle",
        Rectangle {
            value: value.read_only(),
            paints: paints.clone(),
            writer: value.clone(),
            fail: fail.clone(),
        },
    ))?;
    ui.flush(ui.now())?;
    assert_eq!(ui.paint(), Err(DrawError::Scene(SceneError::InvalidColor)));
    value.set(1)?;
    fail.set(false);
    ui.flush(ui.now())?;
    assert_eq!(ui.paint()?.len(), 1);
    assert_eq!(paints.get(), 2);
    Ok(())
}

#[test]
fn drawing_rejects_invalid_numeric_data() {
    assert!(Rect::new(0.0, 0.0, -1.0, 1.0).is_err());
    assert!(Rect::new(f32::NAN, 0.0, 1.0, 1.0).is_err());
    assert!(Rect::new(-1.0, -1.0, 0.0, 0.0).is_ok());
    assert!(Color::from_linear(f32::INFINITY, 0.0, 0.0, 1.0).is_err());
    assert!(Color::from_linear(0.0, 0.0, 0.0, 1.1).is_err());
    assert!(Viewport::new(100.0, 100.0, 0.0).is_err());
    assert!(Viewport::new(100.0, 100.0, f64::NAN).is_err());
}

#[test]
fn raster_dimensions_are_rejected_before_byte_count_overflow() {
    for (width, height, bytes) in [
        (u32::MAX, u32::MAX, 0),
        (2_147_529_989, 2_147_437_308, 166_832),
    ] {
        assert_eq!(
            RasterImage::from_srgba8(width, height, vec![0; bytes]),
            Err(SceneError::InvalidImage {
                width,
                height,
                bytes
            })
        );
    }
}

/// Paints text it prepared only in `measure`, upright and turned, and an icon.
struct MeasuredText {
    layout: std::cell::RefCell<Option<TextLayout>>,
}
impl Component for MeasuredText {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let layout = cx.text("Measured only", None, TextStyle::Body)?;
        let size = layout.size();
        *self.layout.borrow_mut() = Some(layout);
        Ok(Size::new(
            size.width() + 40.0,
            size.width() + size.height(),
        )?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let layout = self
            .layout
            .borrow()
            .clone()
            .ok_or(DrawError::PendingUpdates)?;
        let height = layout.size().height();
        layout.paint(painter, Point::new(0.0, 0.0)?, Color::TEXT)?;
        layout.paint_turned(
            painter,
            Point::new(0.0, height)?,
            QuarterTurn::Left,
            Color::TEXT,
        )?;
        painter.icon(
            Icon::Close,
            Rect::new(height + 4.0, height, 16.0, 16.0)?,
            Color::TEXT,
        )?;
        Ok(())
    }
}

#[test]
fn text_prepared_in_measure_paints_its_coverage_in_every_mode() -> TestResult {
    for mode in [TextRenderingMode::LineMask, TextRenderingMode::PhaseLine] {
        let mut ui = crate::noto_runtime();
        ui.ui_settings().set_text_rendering(mode)?;
        ui.set_viewport(Viewport::new(300.0, 300.0, 1.5)?)?;
        ui.mount_tree(Element::new(
            "text",
            MeasuredText {
                layout: std::cell::RefCell::new(None),
            },
        ))?;
        ui.flush(ui.now())?;
        let scene = ui.paint()?;
        let masks: Vec<_> = scene
            .commands()
            .iter()
            .filter_map(|command| match command {
                DrawCommand::DrawMask { mask, turn, .. } => Some((*turn, scene.mask(*mask))),
                _ => None,
            })
            .collect();
        // Upright text, turned text and the icon each draw inked coverage.
        assert!(masks.len() >= 3, "{mode:?}: {} masks", masks.len());
        assert!(masks.iter().any(|(turn, _)| *turn == QuarterTurn::Left));
        for (_, mask) in &masks {
            let mask = mask.ok_or("a mask command without its mask")?;
            assert!(
                mask.pixels().iter().any(|&p| p > 0),
                "{mode:?}: an empty mask"
            );
        }
    }
    Ok(())
}

#[test]
fn shape_clips_elide_soundly_and_layers_restore_on_panic() -> TestResult {
    struct ClipScene {
        clip_shape: Shape,
        inner: Rect,
        inset: Length,
    }
    impl Component for ClipScene {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let outer = Rect::new(0.0, 0.0, 100.0, 100.0)?;
            if self.inset.get() > 0.0 {
                painter.clip_children_shape(
                    LayerClip::new(outer, self.clip_shape).with_inset(self.inset),
                );
            } else {
                painter.with_shape_clip(outer, self.clip_shape, |p| {
                    p.fill_rect(self.inner, Color::WHITE);
                });
            }
            Ok(())
        }
        fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
            // Calling clip_children_shape during paint_foreground is a no-op.
            painter.clip_children_shape(LayerClip::new(
                Rect::new(0.0, 0.0, 100.0, 100.0)?,
                Shape::rounded(Length::from(20)),
            ));
            Ok(())
        }
    }
    struct FillChild(Rect);
    impl Component for FillChild {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(self.0, Color::ACCENT);
            Ok(())
        }
    }

    let has_layer = |scene: &DisplayList| {
        scene
            .commands()
            .iter()
            .any(|c| matches!(c, DrawCommand::PushLayer { .. }))
    };
    let run = |clip_shape: Shape,
               inner: Rect,
               inset: Length|
     -> Result<DisplayList, Box<dyn std::error::Error>> {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
        let elem = if inset.get() > 0.0 {
            struct Parent(Shape, Length, Option<Element>);
            impl Component for Parent {
                fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                    Ok(())
                }
                fn take_children(&mut self) -> Vec<Element> {
                    self.2.take().into_iter().collect()
                }
                fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                    painter.clip_children_shape(
                        LayerClip::new(Rect::new(0.0, 0.0, 100.0, 100.0)?, self.0)
                            .with_inset(self.1),
                    );
                    Ok(())
                }
            }
            Element::new(
                "root",
                Parent(
                    clip_shape,
                    inset,
                    Some(Element::new("child", FillChild(inner))),
                ),
            )
        } else {
            Element::new(
                "root",
                ClipScene {
                    clip_shape,
                    inner,
                    inset,
                },
            )
        };
        ui.mount_tree(elem)?;
        ui.flush(ui.now())?;
        Ok(ui.paint()?)
    };

    // Shape::RECTANGLE never opens a layer.
    assert!(!has_layer(&run(
        Shape::RECTANGLE,
        Rect::new(0.0, 0.0, 100.0, 100.0)?,
        Length::from(0),
    )?));
    // Round r=12: clear of [0..13]x[0..13] elides; touching (12, 12) keeps layer.
    let round = Shape::rounded(Length::from(12));
    assert!(!has_layer(&run(
        round,
        Rect::new(14.0, 14.0, 72.0, 72.0)?,
        Length::from(0),
    )?));
    assert!(has_layer(&run(
        round,
        Rect::new(12.0, 12.0, 20.0, 20.0)?,
        Length::from(0),
    )?));
    // Cut r=10: exclusion margin is ceil(10)+1 = 11.
    let cut = Shape::RECTANGLE.with_corner(CornerPosition::TopLeft, Corner::cut(Length::from(10)));
    assert!(!has_layer(&run(
        cut,
        Rect::new(12.0, 12.0, 76.0, 76.0)?,
        Length::from(0),
    )?));
    assert!(has_layer(&run(
        cut,
        Rect::new(10.0, 10.0, 20.0, 20.0)?,
        Length::from(0),
    )?));
    // InsetRect (inset=2) keeps layer when child touches the 2px straight border band.
    assert!(has_layer(&run(
        round,
        Rect::new(20.0, 1.0, 40.0, 20.0)?,
        Length::from(2),
    )?));
    assert!(!has_layer(&run(
        round,
        Rect::new(20.0, 3.0, 40.0, 20.0)?,
        Length::from(2),
    )?));

    // Opacity::TRANSPARENT discards commands while still running the closure.
    struct TransparentGroup(Rc<Cell<bool>>);
    impl Component for TransparentGroup {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.with_opacity(Opacity::TRANSPARENT, |p| {
                self.0.set(true);
                p.fill_rect(Rect::new(0.0, 0.0, 50.0, 50.0).unwrap(), Color::WHITE);
            });
            Ok(())
        }
    }
    let ran = Rc::new(Cell::new(false));
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.mount_tree(Element::new("t", TransparentGroup(ran.clone())))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert!(ran.get());
    assert!(scene.is_empty());

    // Panics inside with_shape_clip / with_opacity restore prior clip and roll back partial layer.
    struct PanicRecover;
    impl Component for PanicRecover {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                painter.with_shape_clip(
                    Rect::new(0.0, 0.0, 20.0, 20.0).unwrap(),
                    Shape::rounded(Length::from(6)),
                    |p| {
                        p.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0).unwrap(), Color::ACCENT);
                        panic!("boom");
                    },
                );
            }));
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                painter.with_opacity(Opacity::new(0.5).unwrap(), |p| {
                    p.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0).unwrap(), Color::ACCENT);
                    panic!("boom");
                });
            }));
            painter.fill_rect(Rect::new(30.0, 30.0, 40.0, 40.0)?, Color::WHITE);
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.mount_tree(Element::new("recover", PanicRecover))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert_eq!(scene.commands().len(), 1);
    assert!(matches!(scene.commands()[0], DrawCommand::FillRect { .. }));
    Ok(())
}

#[test]
fn container_opacity_signal_merging_non_drawing_wrappers_and_view_scaling() -> TestResult {
    // Non-drawing opacity wrapper with clips_children() == false wraps its child.
    struct NonClippingWrapper {
        opacity: Opacity,
        child: Option<Element>,
    }
    impl Component for NonClippingWrapper {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn clips_children(&self) -> bool {
            false
        }
        fn opacity(&self) -> Opacity {
            self.opacity
        }
        fn take_children(&mut self) -> Vec<Element> {
            self.child.take().into_iter().collect()
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::ZERO)
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
            if !cx.is_empty() {
                cx.place(0, Rect::new(5.0, 5.0, 30.0, 30.0)?)?;
            }
            Ok(())
        }
    }
    struct CountedFill(Rc<Cell<usize>>);
    impl Component for CountedFill {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            self.0.set(self.0.get() + 1);
            painter.fill_rect(Rect::from_size(painter.size()), Color::WHITE);
            Ok(())
        }
    }

    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "wrapper",
        NonClippingWrapper {
            opacity: Opacity::new(0.4)?,
            child: Some(Element::new("child", CountedFill(Rc::new(Cell::new(0))))),
        },
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert!(matches!(
        scene.commands(),
        [
            DrawCommand::PushLayer { opacity, clip: None, .. },
            DrawCommand::FillRect { .. },
            DrawCommand::PopLayer,
        ] if *opacity == Opacity::new(0.4)?
    ));

    // Container opacity + clip_shape without outer fill merges into ONE PushLayer.
    // Reactive opacity_signal invalidates paint only without repainting the child.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let child_paints = Rc::new(Cell::new(0));
    let op = ui.signal(Opacity::new(0.6)?);
    ui.mount_tree(Element::new(
        "card",
        Container::new(Element::new("body", CountedFill(child_paints.clone())))
            .preferred_size(Size::new(80.0, 80.0)?)
            .clip_shape(Shape::rounded(Length::from(12)))
            .opacity_signal(op.read_only()),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert_eq!(child_paints.get(), 1);
    assert!(matches!(
        scene.commands(),
        [
            DrawCommand::PushLayer {
                opacity,
                clip: Some(_),
                ..
            },
            DrawCommand::FillRect { .. },
            DrawCommand::PopLayer,
        ] if *opacity == Opacity::new(0.6)?
    ));
    op.set(Opacity::new(0.3)?)?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert_eq!(
        child_paints.get(),
        1,
        "opacity signal must not repaint child"
    );
    assert!(matches!(
        scene.commands()[0],
        DrawCommand::PushLayer { opacity, clip: Some(_), .. } if opacity == Opacity::new(0.3)?
    ));

    // ViewTransform scales LayerClip rect and corner radii.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 200.0, 1.0)?)?;
    let zoom = ZoomController::new(&ui);
    zoom.set(ViewTransform::new(
        ViewScale::new(2.0)?,
        Point::new(10.0, 20.0)?,
    ))?;
    ui.mount_tree(Element::new(
        "zoom",
        ZoomView::new([(
            Point::ZERO,
            Element::new(
                "card",
                Container::new(Element::new("body", CountedFill(Rc::new(Cell::new(0)))))
                    .preferred_size(Size::new(40.0, 30.0)?)
                    .clip_shape(Shape::rounded(Length::from(5))),
            ),
        )])
        .controller(&zoom),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let Some(DrawCommand::PushLayer {
        clip: Some(layer_clip),
        ..
    }) = scene.commands().first()
    else {
        panic!("expected scaled PushLayer, got {:?}", scene.commands());
    };
    assert_eq!(layer_clip.rect(), Rect::new(10.0, 20.0, 80.0, 60.0)?);
    assert_eq!(layer_clip.shape(), Shape::rounded(Length::new(10.0)?));
    Ok(())
}

#[test]
fn promoted_overlay_escapes_ancestor_layer_and_transparent_skips_subtree() -> TestResult {
    // A real promoted `Popover` paints outside an ancestor `Container`'s
    // `clip_shape` + `opacity` layer.
    struct PopupFill;
    impl Component for PopupFill {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(120.0, 32.0)?)
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::from_size(painter.size()), Color::ACCENT);
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 160.0, 1.0)?)?;
    let open = ui.signal(true);
    ui.mount_tree(Element::new(
        "root",
        Column::new([Element::new(
            "card",
            Container::new(Element::new(
                "popover",
                Popover::new(
                    open,
                    Element::new("anchor", Label::new("Anchor")),
                    Element::new("content", PopupFill),
                ),
            ))
            .preferred_size(Size::new(80.0, 40.0)?)
            .background(Color::SURFACE)
            .clip_shape(Shape::rounded(Length::from(10)))
            .opacity(Opacity::new(0.5)?),
        )]),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    // The card's PushLayer/PopLayer closes before the promoted popover's FillRect.
    let commands = scene.commands();
    let pop_idx = commands
        .iter()
        .position(|c| matches!(c, DrawCommand::PopLayer))
        .expect("card opacity layer should emit PopLayer");
    let overlay_idx = commands
        .iter()
        .position(|c| matches!(c, DrawCommand::FillRect { color, .. } if *color == Color::ACCENT))
        .expect("promoted popover should paint");
    assert!(
        overlay_idx > pop_idx,
        "promoted popover must paint after ancestor PopLayer: {commands:?}"
    );

    // Opacity::TRANSPARENT suppresses subtree commands and resource interning while
    // still marking dirty presented components clean.
    struct ImageChild(Rc<Cell<usize>>);
    impl Component for ImageChild {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            self.0.set(self.0.get() + 1);
            let img = RasterImage::from_srgba8(1, 1, vec![255, 0, 0, 255]).unwrap();
            painter.draw_image(
                &img,
                Rect::new(0.0, 0.0, 10.0, 10.0)?,
                ImageSampling::Nearest,
            );
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
    let paints = Rc::new(Cell::new(0));
    ui.mount_tree(Element::new(
        "hidden",
        Container::new(Element::new("img", ImageChild(paints.clone())))
            .preferred_size(Size::new(40.0, 40.0)?)
            .opacity(Opacity::TRANSPARENT),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert_eq!(paints.get(), 1, "dirty presented child still paints once");
    assert!(
        scene.commands().is_empty(),
        "transparent subtree emits no commands"
    );
    assert!(
        scene.images().is_empty(),
        "transparent subtree interns no images"
    );
    // Second paint with no changes does not re-paint the child.
    let scene2 = ui.paint()?;
    assert_eq!(paints.get(), 1);
    assert!(scene2.commands().is_empty());
    Ok(())
}

#[test]
fn container_clip_shape_matches_border_and_non_presented_opacity_schedules_paint() -> TestResult {
    // 1. Container::clip_shape with border_role uses the same custom silhouette
    // for background fill, border stroke, and inset child clip.
    let custom = Shape::cut_top_right(Length::from(12));
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(80.0, 80.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "card",
        Container::new(Element::new("label", Label::new("Cut")))
            .preferred_size(Size::new(60.0, 40.0)?)
            .background(Color::SURFACE)
            .border_role(ColorRole::PanelBorder)
            .clip_shape(custom),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let shapes: Vec<Shape> = scene
        .commands()
        .iter()
        .filter_map(|c| match c {
            DrawCommand::DrawShape {
                geometry: ShapeGeometry::Rect { shape, .. },
                ..
            } => Some(*shape),
            _ => None,
        })
        .collect();
    assert!(
        shapes.len() >= 2 && shapes.iter().all(|&s| s == custom),
        "container background and border must both use clip_shape: {shapes:?}"
    );

    // 2. A non-presented, non-clipping opacity wrapper changing opacity (including
    // returning to opaque) must report `needs_paint() == true` after flush.
    struct ReactiveWrapper {
        opacity: ReadSignal<Opacity>,
        current: Opacity,
        child: Option<Element>,
    }
    impl Component for ReactiveWrapper {
        fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
            self.current = cx.read(&self.opacity)?;
            Ok(())
        }
        fn clips_children(&self) -> bool {
            false
        }
        fn opacity(&self) -> Opacity {
            self.current
        }
        fn take_children(&mut self) -> Vec<Element> {
            self.child.take().into_iter().collect()
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::ZERO)
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
            if !cx.is_empty() {
                cx.place(0, Rect::new(4.0, 4.0, 30.0, 30.0)?)?;
            }
            Ok(())
        }
    }
    struct Fill;
    impl Component for Fill {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::from_size(painter.size()), Color::WHITE);
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
    let alpha = ui.signal(Opacity::new(0.5)?);
    ui.mount_tree(Element::new(
        "wrap",
        ReactiveWrapper {
            opacity: alpha.read_only(),
            current: Opacity::OPAQUE,
            child: Some(Element::new("child", Fill)),
        },
    ))?;
    ui.flush(ui.now())?;
    let _ = ui.paint()?;
    assert!(!testing::HostIntegration::needs_paint(&ui));

    // Change 0.5 -> 0.8 on non-presented wrapper.
    alpha.set(Opacity::new(0.8)?)?;
    ui.flush(ui.now())?;
    assert!(
        testing::HostIntegration::needs_paint(&ui),
        "opacity change on non-presented wrapper must schedule paint"
    );
    let scene = ui.paint()?;
    assert!(matches!(
        scene.commands()[0],
        DrawCommand::PushLayer { opacity, .. } if opacity == Opacity::new(0.8)?
    ));
    assert!(!testing::HostIntegration::needs_paint(&ui));

    // Change 0.8 -> 1.0 (opaque) on non-presented wrapper.
    alpha.set(Opacity::OPAQUE)?;
    ui.flush(ui.now())?;
    assert!(
        testing::HostIntegration::needs_paint(&ui),
        "returning non-presented wrapper to OPAQUE must schedule paint"
    );
    let scene = ui.paint()?;
    assert!(
        scene
            .commands()
            .iter()
            .all(|c| !matches!(c, DrawCommand::PushLayer { .. })),
        "opaque wrapper should no longer emit PushLayer"
    );
    Ok(())
}

#[test]
fn bordered_container_and_group_clip_children_to_rounded_corners() -> TestResult {
    struct FullFill;
    impl Component for FullFill {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::from_size(painter.size()), Color::ACCENT);
            Ok(())
        }
    }

    // Bordered Container automatically clips children to rounded corners inset by BorderWidth.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(80.0, 80.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "card",
        Container::new(Element::new("body", FullFill))
            .preferred_size(Size::new(60.0, 60.0)?)
            .background(Color::SURFACE)
            .border_role(ColorRole::PanelBorder),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert!(
        scene.commands().iter().any(|c| matches!(
            c,
            DrawCommand::PushLayer {
                clip: Some(lc),
                ..
            } if lc.inset().get() > 0.0 && lc.shape() != Shape::RECTANGLE
        )),
        "bordered Container should clip children to rounded corners by default"
    );

    // Passing `clip_shape(Shape::RECTANGLE)` selects a square frame and rectangular child clip.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(80.0, 80.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "card",
        Container::new(Element::new("body", FullFill))
            .preferred_size(Size::new(60.0, 60.0)?)
            .background(Color::SURFACE)
            .border_role(ColorRole::PanelBorder)
            .clip_shape(Shape::RECTANGLE),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert!(
        scene
            .commands()
            .iter()
            .all(|c| !matches!(c, DrawCommand::PushLayer { .. })),
        "clip_shape(Shape::RECTANGLE) must opt out of rounded child clipping"
    );

    // Group has `clips_children() == false` so neither framed nor frameless Group
    // opens a child clip layer.
    for frameless in [false, true] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(80.0, 80.0, 1.0)?)?;
        let mut group = Group::new(Element::new("body", FullFill)).padding(Length::from(0));
        if frameless {
            group = group.frameless();
        }
        ui.mount_tree(Element::new("group", group))?;
        ui.flush(ui.now())?;
        let scene = ui.paint()?;
        assert!(
            scene
                .commands()
                .iter()
                .all(|c| !matches!(c, DrawCommand::PushLayer { .. })),
            "Group (frameless={frameless}) has clips_children()==false and must not clip children"
        );
    }
    Ok(())
}

#[test]
fn floating_window_and_tool_window_clip_children_and_round_title_hover() -> TestResult {
    struct FullFill;
    impl Component for FullFill {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::from_size(painter.size()), Color::ACCENT);
            Ok(())
        }
    }

    // 1. Resizable FloatingWindow keeps body clear of corners (header + grip) so clip elides.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(320.0, 240.0, 1.0)?)?;
    let resizable_win = FloatingWindow::new(
        &ui,
        "win",
        "Inspector",
        Element::new(
            "body",
            Container::new(Element::new("fill", FullFill)).preferred_size(Size::new(160.0, 80.0)?),
        ),
    );
    ui.mount_tree(Element::new("layer", WindowLayer::new([resizable_win])))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert!(
        scene
            .commands()
            .iter()
            .all(|c| !matches!(c, DrawCommand::PushLayer { .. })),
        "resizable FloatingWindow with grip and header should elide its clip layer"
    );

    // 2. Non-resizable FloatingWindow has content reaching bottom corners and emits PushLayer.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(320.0, 240.0, 1.0)?)?;
    let fixed_win = FloatingWindow::new(
        &ui,
        "win",
        "Inspector",
        Element::new(
            "body",
            Container::new(Element::new("fill", FullFill)).preferred_size(Size::new(160.0, 80.0)?),
        ),
    )
    .resizable(false);
    ui.mount_tree(Element::new("layer", WindowLayer::new([fixed_win])))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert!(
        scene.commands().iter().any(|c| matches!(
            c,
            DrawCommand::PushLayer {
                clip: Some(lc),
                ..
            } if lc.inset().get() > 0.0 && lc.shape() != Shape::RECTANGLE
        )),
        "non-resizable FloatingWindow should clip children reaching its rounded corners"
    );

    // 3. Hovered title overlay rounds TopLeft only when title-bar actions exist,
    // and both top corners when there are no actions.
    for (closable, expect_top_right_round) in [(true, false), (false, true)] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(320.0, 240.0, 1.0)?)?;
        let win = FloatingWindow::new(
            &ui,
            "win",
            "Inspector",
            Element::new("body", Label::new("Body")),
        )
        .closable(closable);
        ui.mount_tree(Element::new("layer", WindowLayer::new([win])))?;
        ui.flush(ui.now())?;
        // Hover over the title bar (near top-left inside the window border).
        let bounds = ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.key == "win")
            .and_then(|c| c.details.box_model.border_box)
            .expect("floating window bounds");
        Driver::new(&mut ui).pointer(
            Point::new(bounds[0] + 20.0, bounds[1] + 10.0)?,
            PointerKind::Move,
        )?;
        let scene = ui.paint()?;
        // Find the hovered title overlay DrawShape (smallest width <= full window width,
        // non-square top-left corner, y inside border).
        let title_hover = scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::DrawShape {
                    geometry: ShapeGeometry::Rect { rect, shape },
                    border: None,
                    ..
                } if rect.y() > bounds[1] && rect.y() < bounds[1] + 4.0 => Some(*shape),
                _ => None,
            })
            .next()
            .expect("hovered title overlay DrawShape");
        assert_eq!(
            title_hover.corner(CornerPosition::TopLeft).kind(),
            CornerKind::Round
        );
        assert_eq!(
            title_hover.corner(CornerPosition::TopRight).kind() == CornerKind::Round,
            expect_top_right_round,
            "closable={closable} title hover shape: {title_hover:?}"
        );
    }

    // 4. Floating ToolWindow clips full-bleed child content to rounded corners inset by border.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let layout = ToolWindowLayout::new(Element::new("editor", Label::new("Main")))
        .window(
            ToolWindow::new("files", "Files", Element::new("fill", FullFill))
                .mode(ToolWindowMode::Floating),
        )
        .controller(&controller);
    ui.mount_tree(Element::new("frame", layout))?;
    ui.flush(ui.now())?;
    controller.expand("files")?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    assert!(
        scene.commands().iter().any(|c| matches!(
            c,
            DrawCommand::PushLayer {
                clip: Some(lc),
                ..
            } if lc.inset().get() > 0.0 && lc.shape() != Shape::RECTANGLE
        )),
        "floating ToolWindow should clip full-bleed content to its rounded frame"
    );
    Ok(())
}

#[test]
fn drag_preview_defaults_to_translucent_group_and_accepts_opacity_override() -> TestResult {
    struct FullFill;
    impl Component for FullFill {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::from_size(painter.size()), Color::ACCENT);
            Ok(())
        }
    }
    struct DragSource {
        armed: Option<Point>,
        preview_opacity: Option<Opacity>,
    }
    impl Component for DragSource {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn pointer_input(
            &mut self,
            cx: &mut EventContext,
            event: PointerEvent,
        ) -> Result<InputOutcome, RuntimeError> {
            match event.kind() {
                PointerKind::Press(PointerButton::Primary) => {
                    self.armed = Some(event.position());
                    cx.capture_pointer()?;
                    Ok(InputOutcome::Handled)
                }
                PointerKind::Move => {
                    if let Some(start) = self.armed
                        && event.position().distance(start) >= DRAG_THRESHOLD
                    {
                        self.armed = None;
                        let mut preview = DragPreview::element(Element::new(
                            "chip",
                            Container::new(Element::new("fill", FullFill))
                                .preferred_size(Size::new(32.0, 20.0)?),
                        ));
                        if let Some(op) = self.preview_opacity {
                            preview = preview.opacity(op);
                        }
                        cx.start_drag(DragPayload::new(1u32), DropOperations::COPY, preview)?;
                    }
                    Ok(InputOutcome::Handled)
                }
                _ => Ok(InputOutcome::Ignored),
            }
        }
    }

    let cases = [
        (None, Some(DragPreview::DEFAULT_OPACITY), Some(0.85), true),
        (
            Some(Opacity::new(0.4)?),
            Some(Opacity::new(0.4)?),
            Some(0.4),
            true,
        ),
        (Some(Opacity::OPAQUE), None, None, true),
        (Some(Opacity::TRANSPARENT), None, Some(0.0), false),
    ];
    for (override_op, expected_layer, expected_inspect, expect_fill) in cases {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(120.0, 120.0, 1.0)?)?;
        ui.mount_tree(Element::new(
            "src",
            DragSource {
                armed: None,
                preview_opacity: override_op,
            },
        ))?;
        ui.flush(ui.now())?;
        Driver::new(&mut ui).pointer(
            Point::new(10.0, 10.0)?,
            PointerKind::Press(PointerButton::Primary),
        )?;
        Driver::new(&mut ui).pointer(Point::new(30.0, 10.0)?, PointerKind::Move)?;
        let scene = ui.paint()?;
        let found_layer = scene.commands().iter().find_map(|c| match *c {
            DrawCommand::PushLayer { opacity, .. } if !opacity.is_opaque() => Some(opacity),
            _ => None,
        });
        assert_eq!(found_layer, expected_layer);
        let has_fill = scene
            .commands()
            .iter()
            .any(|c| matches!(c, DrawCommand::FillRect { color, .. } if *color == Color::ACCENT));
        assert_eq!(has_fill, expect_fill);
        let snapshot = ui.inspect();
        let preview_opacity = snapshot
            .components
            .iter()
            .find_map(|c| c.details.box_model.opacity);
        assert_eq!(preview_opacity, expected_inspect);
    }
    Ok(())
}

#[test]
fn a_shape_under_a_view_transform_is_composed_at_its_displayed_size()
-> Result<(), Box<dyn std::error::Error>> {
    struct Tile {
        paints: std::rc::Rc<std::cell::Cell<usize>>,
    }
    impl Component for Tile {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(40.0, 40.0)?)
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            self.paints.set(self.paints.get() + 1);
            let color = p.color(ColorRole::Primary);
            p.draw_shape(
                Rect::new(2.0, 3.0, 10.0, 20.0)?,
                Shape::rounded(Length::new(4.0)?),
                ShapeStyle::fill(color).with_border(Length::new(1.5)?, color),
            )?;
            p.fill_shape(
                Rect::new(20.0, 3.0, 10.0, 20.0)?,
                Shape::rounded(Length::new(4.0)?),
                color,
            )
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    let zoom = ZoomController::new(&ui);
    let paints = std::rc::Rc::new(std::cell::Cell::new(0));
    ui.mount_tree(Element::new(
        "canvas",
        ZoomView::new([(
            Point::new(10.0, 5.0)?,
            Element::new(
                "tile",
                Tile {
                    paints: paints.clone(),
                },
            ),
        )])
        .controller(&zoom),
    ))?;
    ui.flush(ui.now())?;
    let shapes = |ui: &mut Runtime| -> Result<Vec<(ShapeGeometry, Option<Border>)>, DrawError> {
        Ok(ui
            .paint()?
            .commands()
            .iter()
            .filter_map(|command| match command {
                DrawCommand::DrawShape {
                    geometry,
                    border: border @ Some(_),
                    ..
                } => Some((*geometry, *border)),
                _ => None,
            })
            .collect())
    };
    let [(ShapeGeometry::Rect { rect, shape }, Some(border))] = shapes(&mut ui)?[..] else {
        return Err("not one bordered rectangle".into());
    };
    assert_eq!(rect.values(), [12.0, 8.0, 10.0, 20.0]);
    assert_eq!(shape, Shape::rounded(Length::new(4.0)?));
    assert_eq!(border.width().get(), 1.5);
    zoom.set(ViewTransform::new(
        ViewScale::new(3.0)?,
        Point::new(7.0, 11.0)?,
    ))?;
    ui.flush(Duration::from_secs(1))?;
    let [(ShapeGeometry::Rect { rect, shape }, Some(border))] = shapes(&mut ui)?[..] else {
        return Err("not one bordered rectangle".into());
    };
    assert_eq!(
        rect.values(),
        [7.0 + 3.0 * 12.0, 11.0 + 3.0 * 8.0, 30.0, 60.0]
    );
    assert_eq!(shape, Shape::rounded(Length::new(12.0)?));
    assert_eq!(border.width().get(), 4.5);
    zoom.set(ViewTransform::new(
        ViewScale::new(16.0)?,
        Point::new(-150.0, -100.0)?,
    ))?;
    ui.flush(Duration::from_secs(2))?;
    let [(ShapeGeometry::Rect { rect, shape }, Some(border))] = shapes(&mut ui)?[..] else {
        return Err("not one bordered rectangle".into());
    };
    assert_eq!(
        rect.values(),
        [-150.0 + 16.0 * 12.0, -100.0 + 16.0 * 8.0, 160.0, 320.0]
    );
    assert_eq!(shape, Shape::rounded(Length::new(64.0)?));
    assert_eq!(border.width().get(), 24.0);
    let painted = paints.get();
    zoom.set(ViewTransform::new(
        ViewScale::new(8.0)?,
        Point::new(-150.0, -100.0)?,
    ))?;
    ui.flush(Duration::from_millis(2010))?;
    let [(ShapeGeometry::Rect { rect, shape }, Some(border))] = shapes(&mut ui)?[..] else {
        return Err("not one bordered rectangle".into());
    };
    assert_eq!(
        rect.values(),
        [-150.0 + 8.0 * 12.0, -100.0 + 8.0 * 8.0, 80.0, 160.0]
    );
    assert_eq!(shape, Shape::rounded(Length::new(32.0)?));
    assert_eq!(border.width().get(), 12.0);
    assert_eq!(paints.get(), painted, "the tile was not painted again");
    Ok(())
}
