use super::*;
use crate::retained::RetainedGeometry;
use pert_ui_runtime::{
    Color, Component, DrawError, Element, Length, Opacity, Painter, Rect, RuntimeError, Shape,
    ShapeStyle, UpdateContext, Viewport,
};
use std::time::Duration;

type PaintFn = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;

fn scene_of(
    width: f32,
    height: f32,
    paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
) -> Result<DisplayList, Box<dyn std::error::Error>> {
    struct F(PaintFn);
    impl Component for F {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            (self.0)(painter)
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(width, height, 1.0)?)?;
    ui.mount_tree(Element::new("f", F(Box::new(paint))))?;
    ui.flush(Duration::ZERO)?;
    Ok(ui.paint()?)
}

#[test]
fn rejects_exceeding_max_layer_depth_and_budget() -> Result<(), Box<dyn std::error::Error>> {
    // 1. Depth > MAX_LAYER_DEPTH returns LimitError::LayerDepth.
    let deep = scene_of(64.0, 64.0, |p| {
        fn nest(p: &mut Painter, remaining: u32) {
            if remaining == 0 {
                p.fill_rect(Rect::new(0.0, 0.0, 16.0, 16.0).unwrap(), Color::WHITE);
            } else {
                p.with_opacity(Opacity::new(0.9).unwrap(), |p| nest(p, remaining - 1));
            }
        }
        nest(p, DisplayList::MAX_LAYER_DEPTH + 1);
        Ok(())
    })?;
    let mapping = FrameMapping::new(64, 64, deep.viewport())?;
    assert!(matches!(
        plan(&deep, Some(&mapping), 8192),
        Err(RenderError::Limit(LimitError::LayerDepth {
            depth: 17,
            max: 16
        }))
    ));

    // 2. Five full-frame 4096×4096 depth-1 layers (320 MiB) exceed LAYER_BUDGET (256 MiB).
    let huge = scene_of(4096.0, 4096.0, |p| {
        for _ in 0..5 {
            p.with_opacity(Opacity::new(0.5).unwrap(), |p| {
                p.fill_rect(Rect::new(0.0, 0.0, 4096.0, 4096.0).unwrap(), Color::WHITE);
            });
        }
        Ok(())
    })?;
    let big_map = FrameMapping::new(4096, 4096, huge.viewport())?;
    assert!(matches!(
        plan(&huge, Some(&big_map), 8192),
        Err(RenderError::Limit(LimitError::LayerBudget { max, .. })) if max == LAYER_BUDGET
    ));
    Ok(())
}

#[test]
fn layer_record_budget_and_stationary_layer_retention() -> Result<(), Box<dyn std::error::Error>> {
    let scene = scene_of(128.0, 128.0, |p| {
        p.with_shape_clip(
            Rect::new(8.0, 8.0, 60.0, 60.0)?,
            Shape::rounded(Length::from(10)),
            |p| {
                p.draw_shape(
                    Rect::new(12.0, 12.0, 40.0, 40.0)?,
                    Shape::rounded(Length::from(4)),
                    ShapeStyle::fill(Color::ACCENT),
                )
            },
        )
    })?;
    let mapping = FrameMapping::new(128, 128, scene.viewport())?;
    let layer_plan = plan(&scene, Some(&mapping), 8192)?;
    assert_eq!(layer_plan.layers.len(), 1);
    assert_eq!(layer_plan.pages.len(), 1);
    assert_eq!(layer_plan.pages[0].width, 64);
    assert_eq!(layer_plan.pages[0].height, 64);

    // Exceeding layer record budget (using a vertex-only FillRect inside
    // the layer so shape record checks do not trigger first) returns
    // LimitError::LayerRecords.
    let rect_scene = scene_of(128.0, 128.0, |p| {
        p.with_opacity(Opacity::new(0.5)?, |p| {
            p.fill_rect(Rect::new(12.0, 12.0, 40.0, 40.0)?, Color::ACCENT);
            Ok(())
        })
    })?;
    let rect_plan = plan(&rect_scene, Some(&mapping), 8192)?;
    let retained = RetainedGeometry::default();
    assert!(matches!(
        retained.prepare_with_layers(&rect_scene, Some(mapping), &rect_plan, 32),
        Err(RenderError::Limit(LimitError::LayerRecords { .. }))
    ));

    // Stationary layer retains encoded geometry across frames (0 re-encoded commands).
    let frame1 = retained.prepare_with_layers(&scene, Some(mapping), &layer_plan, 1 << 20)?;
    assert_eq!(frame1.encoded_commands(), 1);
    let frame2 = frame1.prepare_with_layers(&scene, Some(mapping), &layer_plan, 1 << 20)?;
    assert_eq!(
        frame2.encoded_commands(),
        0,
        "unchanged layer command should be retained without re-encoding"
    );

    // Shifting the layer bounds changes target placement and re-encodes the command.
    let shifted = scene_of(128.0, 128.0, |p| {
        p.with_shape_clip(
            Rect::new(16.0, 8.0, 60.0, 60.0)?,
            Shape::rounded(Length::from(10)),
            |p| {
                p.draw_shape(
                    Rect::new(12.0, 12.0, 40.0, 40.0)?,
                    Shape::rounded(Length::from(4)),
                    ShapeStyle::fill(Color::ACCENT),
                )
            },
        )
    })?;
    let shifted_plan = plan(&shifted, Some(&mapping), 8192)?;
    let frame3 = frame2.prepare_with_layers(&shifted, Some(mapping), &shifted_plan, 1 << 20)?;
    assert_eq!(
        frame3.encoded_commands(),
        1,
        "shifted layer target must invalidate retained chunk"
    );
    Ok(())
}

#[test]
fn sibling_then_nested_batches_do_not_merge_and_skipped_chunks_do_not_poison_retention()
-> Result<(), Box<dyn std::error::Error>> {
    // 1. Sibling A followed by C containing nested D, with NO root command
    // between A and C: root must emit TWO separate Layer batches (0..1 and
    // 2..3), NOT a merged 0..3 that drags D's record (1..2) into root.
    let nested_sibling = scene_of(128.0, 128.0, |p| {
        p.with_opacity(Opacity::new(0.5)?, |p| {
            p.fill_rect(Rect::new(4.0, 4.0, 30.0, 30.0)?, Color::ACCENT);
            Ok::<(), DrawError>(())
        })?;
        p.with_opacity(Opacity::new(0.6)?, |p| {
            p.fill_rect(Rect::new(40.0, 4.0, 40.0, 40.0)?, Color::SURFACE);
            p.with_shape_clip(
                Rect::new(44.0, 8.0, 28.0, 28.0)?,
                Shape::rounded(Length::from(6)),
                |p| {
                    p.fill_rect(Rect::new(44.0, 8.0, 28.0, 28.0)?, Color::WHITE);
                    Ok::<(), DrawError>(())
                },
            )
        })
    })?;
    let mapping = FrameMapping::new(128, 128, nested_sibling.viewport())?;
    let layer_plan = plan(&nested_sibling, Some(&mapping), 8192)?;
    assert_eq!(layer_plan.layers.len(), 3);
    let retained = RetainedGeometry::default().prepare_with_layers(
        &nested_sibling,
        Some(mapping),
        &layer_plan,
        1 << 20,
    )?;
    assert_eq!(
        retained.batches.len(),
        2,
        "root layer batches must stay split around nested child record: {:?}",
        retained.batches
    );
    assert_eq!(retained.batches[0].range, 0..1);
    assert_eq!(retained.batches[1].range, 2..3);

    // 2. A LayerClip whose 2 * inset >= min(w, h) prepares to None and skips
    // the whole layer; then switching the same full-frame slot to a visible
    // layer with identical inner command must NOT reuse the skipped empty chunk.
    struct InsetBox {
        inset: f32,
        child: Option<Element>,
    }
    impl Component for InsetBox {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn take_children(&mut self) -> Vec<Element> {
            self.child.take().into_iter().collect()
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let r = Rect::from_size(painter.size());
            painter.clip_children_shape(
                pert_ui_runtime::LayerClip::new(r, Shape::rounded(Length::from(8)))
                    .with_inset(Length::new(self.inset)?),
            );
            Ok(())
        }
    }
    let build_inset = |inset: f32| -> Result<DisplayList, Box<dyn std::error::Error>> {
        struct Fill;
        impl Component for Fill {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                p.fill_rect(Rect::from_size(p.size()), Color::ACCENT);
                Ok(())
            }
        }
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
        ui.mount_tree(Element::new(
            "box",
            InsetBox {
                inset,
                child: Some(Element::new("fill", Fill)),
            },
        ))?;
        ui.flush(Duration::ZERO)?;
        Ok(ui.paint()?)
    };
    let collapsed = build_inset(40.0)?;
    let m64 = FrameMapping::new(64, 64, collapsed.viewport())?;
    let p_collapsed = plan(&collapsed, Some(&m64), 8192)?;
    assert!(
        p_collapsed.layers.is_empty(),
        "collapsed inset clip must produce zero visible layers"
    );
    let f_collapsed = RetainedGeometry::default().prepare_with_layers(
        &collapsed,
        Some(m64),
        &p_collapsed,
        1 << 20,
    )?;

    let visible = build_inset(2.0)?;
    let p_visible = plan(&visible, Some(&m64), 8192)?;
    assert_eq!(p_visible.layers.len(), 1);
    let f_visible = f_collapsed.prepare_with_layers(&visible, Some(m64), &p_visible, 1 << 20)?;
    assert_eq!(
        f_visible.encoded_commands(),
        1,
        "transitioning from skipped chunk to visible full-frame layer must encode the command"
    );
    assert!(
        !f_visible.layer_passes[0].batches.is_empty(),
        "visible layer pass must draw its fill"
    );
    Ok(())
}
