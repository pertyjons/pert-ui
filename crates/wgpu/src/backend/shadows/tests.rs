use super::super::{
    geometry::{Source, frame_mapping},
    retained::RetainedGeometry,
};
use super::*;
use pert_ui_runtime::{
    Component, DrawError, Element, Length, Painter, ReadSignal, RuntimeError, UpdateContext,
    Viewport,
};

#[test]
fn large_shadow_splits_into_perimeter_strips_and_solid_box_and_retains()
-> Result<(), Box<dyn std::error::Error>> {
    struct TwoShadows {
        x: ReadSignal<f32>,
        current: f32,
    }
    impl Component for TwoShadows {
        fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
            self.current = cx.read_paint(&self.x)?;
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            let s = Shadow::new(Length::new(4.0)?);
            // Large box: triggers solid_box (>= 256 px in test builds).
            p.shadow_shape(
                Rect::new(20.0, 20.0, 80.0, 80.0)?,
                Shape::rounded(Length::new(4.0)?),
                s,
                Color::from_linear(0.0, 0.0, 0.0, 0.5)?,
            );
            // Small box: stays a single shadow record.
            p.shadow_shape(
                Rect::new(self.current, 20.0, 12.0, 12.0)?,
                Shape::RECTANGLE,
                s,
                Color::from_linear(0.0, 0.0, 0.0, 0.5)?,
            );
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 140.0, 1.0)?)?;
    let x = ui.signal(130.0f32);
    ui.mount_tree(Element::new(
        "s",
        TwoShadows {
            x: x.read_only(),
            current: 130.0,
        },
    ))?;
    ui.flush(std::time::Duration::ZERO)?;
    let scene0 = ui.paint()?;
    let mapping = frame_mapping(&scene0, scene0.viewport().frame_extent());
    let first = RetainedGeometry::default().prepare_for(&scene0, mapping, u64::MAX)?;
    assert_eq!(first.encoded_commands(), 2);
    assert!(first.batches.iter().any(|b| b.source == Source::Shadow));
    assert!(first.batches.iter().any(|b| b.source == Source::Fill));
    // Enforcing a tiny budget reports LimitError::ShadowRecords.
    let err = RetainedGeometry::default()
        .prepare_for(&scene0, mapping, (RECORD_BYTES - 1) as u64)
        .err()
        .ok_or("expected ShadowRecords limit")?;
    assert!(matches!(
        err,
        RenderError::Limit(LimitError::ShadowRecords { .. })
    ));
    // Re-encoding with only the second shadow moved reuses the first slot.
    x.set(140.0)?;
    ui.flush(std::time::Duration::ZERO)?;
    let scene1 = ui.paint()?;
    let next = first.prepare_for(&scene1, mapping, u64::MAX)?;
    assert_eq!(next.encoded_commands(), 1);
    Ok(())
}
