use super::*;
use crate::{Color, LayerClip, Length, Shape, Viewport};

const HALF: f32 = 0.5;

fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}
fn push(bounds: Rect, clip: Option<LayerClip>, opacity: f32) -> DrawCommand {
    DrawCommand::push_layer(bounds, clip, Opacity::new(opacity).unwrap())
}
fn prepare(
    commands: impl IntoIterator<Item = DrawCommand>,
    mapped: bool,
) -> Result<Vec<PreparedLayer>, LayerPrepareError> {
    let viewport = Viewport::new(100.0, 50.0, 2.0).unwrap();
    let mut scene = DisplayList::new(viewport, Color::BACKGROUND);
    for command in commands {
        scene.push(command);
    }
    let mapping = FrameMapping::new(200, 100, viewport).unwrap();
    PreparedLayer::of_scene(&scene, mapped.then_some(&mapping))
}

#[test]
fn a_layer_shows_only_inside_its_parent_and_the_frame() {
    let layers = prepare(
        [
            push(area(80.0, 10.0, 40.0, 20.0), None, HALF),
            push(area(0.0, 20.0, 90.0, 20.0), None, HALF),
            DrawCommand::PopLayer,
            DrawCommand::PopLayer,
            push(area(0.0, 0.0, 5.0, 5.0), None, HALF),
            DrawCommand::PopLayer,
        ],
        true,
    )
    .unwrap();
    let seen: Vec<_> = layers
        .iter()
        .map(|layer| (layer.parent(), layer.depth(), layer.span()))
        .collect();
    assert_eq!(
        seen,
        [
            (None, 1, Some([160, 20, 200, 60])),
            (Some(0), 2, Some([160, 40, 180, 60])),
            (None, 1, Some([0, 0, 10, 10])),
        ]
    );
}

#[test]
fn nothing_shows_inside_a_layer_that_draws_nothing() {
    let bounds = area(0.0, 0.0, 40.0, 40.0);
    let gone = LayerClip::new(bounds, Shape::rounded(Length::from(4))).with_inset(Length::from(30));
    for outer in [
        push(bounds, None, 0.0),
        push(area(100.0, 0.0, 40.0, 40.0), None, HALF),
        push(bounds, Some(gone), 1.0),
    ] {
        let layers = prepare(
            [
                outer,
                push(bounds, None, HALF),
                DrawCommand::PopLayer,
                DrawCommand::PopLayer,
            ],
            true,
        )
        .unwrap();
        assert!(
            layers.iter().all(|layer| layer.span().is_none()),
            "{outer:?}"
        );
    }
}

#[test]
fn nesting_is_checked_with_and_without_a_frame() {
    let bounds = area(0.0, 0.0, 40.0, 40.0);
    let deep = DisplayList::MAX_LAYER_DEPTH as usize;
    let nested = |depth: usize| {
        std::iter::repeat_n(push(bounds, None, HALF), depth)
            .chain(std::iter::repeat_n(DrawCommand::PopLayer, depth))
    };
    for mapped in [true, false] {
        let layers = prepare(nested(deep), mapped).unwrap();
        assert_eq!(layers.len(), deep);
        assert_eq!(layers[0].span().is_some(), mapped);
        assert!(matches!(
            prepare(nested(deep + 1), mapped),
            Err(LayerPrepareError::Limit(LimitError::LayerDepth {
                depth: 17,
                max: 16
            }))
        ));
        for unbalanced in [push(bounds, None, HALF), DrawCommand::PopLayer] {
            assert_eq!(
                prepare([unbalanced], mapped),
                Err(LayerPrepareError::Scene(SceneError::InvalidLayer))
            );
        }
    }
}
