use super::super::{
    geometry::{Output, Source, encode_command, frame_mapping, prepared_for},
    retained::RetainedGeometry,
};
use super::*;
use pert_ui_runtime::{
    Component, Corner, CornerPosition, DrawError, Element, Length, Painter, Point, RuntimeError,
    Shape, ShapePrepareError, ShapeStyle, UpdateContext, Viewport,
};
use pert_ui_scene::{Color, DisplayList, DrawCommand, PhysicalExtent};

type Outcome = Result<(), Box<dyn std::error::Error>>;
type Paints = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;

struct Drawn(Paints);
impl Component for Drawn {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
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
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(width, height, scale)?)?;
    ui.mount_tree(Element::new("scene", Drawn(Box::new(paint))))?;
    ui.flush(std::time::Duration::ZERO)?;
    Ok(ui.paint()?)
}

fn floats(record: &[u8], group: usize) -> [f32; 4] {
    std::array::from_fn(|index| {
        let start = group * 16 + index * 4;
        f32::from_le_bytes(record[start..start + 4].try_into().expect("four bytes"))
    })
}

fn flags(record: &[u8]) -> [u32; 4] {
    std::array::from_fn(|index| {
        let start = 128 + index * 4;
        u32::from_le_bytes(record[start..start + 4].try_into().expect("four bytes"))
    })
}

fn records(scene: &DisplayList, extent: PhysicalExtent) -> Result<Vec<u8>, RenderError> {
    Ok(RetainedGeometry::default()
        .prepare_for(scene, frame_mapping(scene, extent), u64::MAX)?
        .records)
}

#[test]
fn a_rectangle_record_holds_its_span_paints_and_boundaries() -> Outcome {
    let fill = Color::from_linear(0.0, 0.0, 1.0, 0.5)?;
    let line = Color::from_linear(1.0, 0.0, 0.0, 1.0)?;
    let scene = scene(100.0, 50.0, 1.0, move |p| {
        let shape = Shape::rounded(Length::new(4.0)?)
            .with_corner(CornerPosition::TopRight, Corner::cut(Length::new(6.0)?))
            .with_corner(CornerPosition::BottomLeft, Corner::SQUARE);
        p.draw_shape(
            Rect::new(10.0, 5.0, 40.0, 20.0)?,
            shape,
            ShapeStyle::fill(fill).with_border(Length::new(2.0)?, line),
        )
    })?;
    let extent = PhysicalExtent::new(100, 50);
    let encoded =
        RetainedGeometry::default().prepare_for(&scene, frame_mapping(&scene, extent), u64::MAX)?;
    let records = encoded.records;
    // The span is the rectangle grown by one pixel: 9..51 × 4..26. Its
    // solid box, the inner area below the rows its cut corner reaches
    // and above those of its round one, is 12..48 × 13..21: 288 pixels,
    // at least the tests' `MIN_SOLID_BOX_PIXELS`. So four strips around
    // it are records, and the box is a fill.
    assert_eq!(records.len(), 4 * RECORD_BYTES);
    let parts: Vec<_> = records
        .chunks(RECORD_BYTES)
        .map(|record| floats(record, 0))
        .collect();
    assert_eq!(
        parts,
        [
            [-0.82, 0.84, 0.02, 0.48],
            [-0.82, 0.16, 0.02, -0.04],
            [-0.82, 0.48, -0.76, 0.16],
            [-0.04, 0.48, 0.02, 0.16],
        ]
    );
    assert_eq!(encoded.bytes.len(), 6 * 32);
    // The strips have the same parameters.
    for strip in records.chunks(RECORD_BYTES) {
        assert_eq!(strip[16..], records[16..RECORD_BYTES]);
    }
    assert_eq!(floats(&records, 1), [9.0, 4.0, 1.0, 0.0]);
    // Premultiplied paints.
    assert_eq!(floats(&records, 2), [0.0, 0.0, 0.5, 0.5]);
    assert_eq!(floats(&records, 3), [1.0, 0.0, 0.0, 1.0]);
    // Edges relative to the span origin, and the corner sizes.
    assert_eq!(floats(&records, 4), [1.0, 1.0, 41.0, 21.0]);
    assert_eq!(floats(&records, 5), [4.0, 6.0, 4.0, 0.0]);
    // The inner boundary: inset by the border, corners by their offsets.
    assert_eq!(floats(&records, 6), [3.0, 3.0, 39.0, 19.0]);
    let inner = floats(&records, 7);
    assert_eq!((inner[0], inner[2], inner[3]), (2.0, 2.0, 0.0));
    assert!((inner[1] - (6.0 - (2.0 - std::f32::consts::SQRT_2) * 2.0)).abs() < 1e-5);
    // A rectangle with an inner area; round, cut, round, square.
    assert_eq!(flags(&records), [0, 2, 0b00_01_10_01, 0]);
    Ok(())
}

#[test]
fn a_large_solid_box_is_a_fill_quad_after_the_strips_around_it() -> Outcome {
    let fill = Color::from_linear(0.0, 0.0, 1.0, 0.5)?;
    let line = Color::from_linear(1.0, 0.0, 0.0, 1.0)?;
    let style = ShapeStyle::fill(fill).with_border(Length::new(2.0)?, line);
    let shape = Shape::rounded(Length::new(6.0)?);
    let rect = Rect::new(10.3, 5.0, 150.0, 80.0)?;
    let scene = scene(200.0, 100.0, 1.0, move |p| {
        p.draw_shape(rect, shape, style.clone())
    })?;
    let extent = PhysicalExtent::new(200, 100);
    let mapping = frame_mapping(&scene, extent).ok_or("no frame mapping")?;
    let encoded = RetainedGeometry::default().prepare_for(&scene, Some(mapping), u64::MAX)?;
    let DrawCommand::DrawShape {
        geometry,
        border,
        clip,
        ..
    } = scene.commands()[0]
    else {
        return Err("not a shape".into());
    };
    let prepared = PreparedShape::new(&geometry, border.as_ref(), clip, &mapping)?
        .ok_or("the shape draws nothing")?;
    let [left, top, right, bottom] = prepared.solid_box().ok_or("no solid box")?;
    assert!(u64::from(right - left) * u64::from(bottom - top) >= MIN_SOLID_BOX_PIXELS);
    // Four strips that, with the box, tile the span exactly.
    assert_eq!(encoded.records.len(), 4 * RECORD_BYTES);
    let pixels = |[l, t, r, b]: [f32; 4]| {
        let x = |ndc: f32| f64::from(ndc + 1.0) * 100.0;
        let y = |ndc: f32| f64::from(1.0 - ndc) * 50.0;
        ((x(r) - x(l)) * (y(b) - y(t))).round() as u64
    };
    let strips: u64 = encoded
        .records
        .chunks(RECORD_BYTES)
        .map(|record| pixels(floats(record, 0)))
        .sum();
    let [x0, y0, x1, y1] = prepared.span();
    let solid = u64::from(right - left) * u64::from(bottom - top);
    assert_eq!(strips + solid, u64::from(x1 - x0) * u64::from(y1 - y0));
    // The box after the strips: one quad of the fill pipeline, in the
    // fill's color as straight alpha, since no border reaches it.
    let batches: Vec<_> = encoded
        .batches
        .iter()
        .map(|batch| (batch.source, batch.range.clone()))
        .collect();
    assert_eq!(batches, [(Source::Shape, 0..4), (Source::Fill, 0..6)]);
    let vertex = |index: usize| -> [f32; 6] {
        std::array::from_fn(|value| {
            let start = index * 32 + value * 4;
            f32::from_ne_bytes(
                encoded.bytes[start..start + 4]
                    .try_into()
                    .expect("four bytes"),
            )
        })
    };
    let ndc_x = |x: u32| (2.0 * f64::from(x) / 200.0 - 1.0) as f32;
    let ndc_y = |y: u32| (1.0 - 2.0 * f64::from(y) / 100.0) as f32;
    assert_eq!(vertex(0), [ndc_x(left), ndc_y(top), 0.0, 0.0, 1.0, 0.5]);
    assert_eq!(vertex(5), [ndc_x(right), ndc_y(bottom), 0.0, 0.0, 1.0, 0.5]);
    Ok(())
}

#[test]
fn a_solid_box_splits_out_from_the_threshold() -> Outcome {
    // Rounded rectangles whose solid boxes have exactly the threshold's
    // pixels, and one fewer.
    let extent = PhysicalExtent::new(100, 100);
    let encode = |width: f32, height: f32| -> Result<_, Box<dyn std::error::Error>> {
        let scene = scene(100.0, 100.0, 1.0, move |p| {
            p.draw_shape(
                Rect::new(2.0, 2.0, width, height)?,
                Shape::rounded(Length::new(2.0)?),
                ShapeStyle::fill(Color::WHITE),
            )
        })?;
        let mapping = frame_mapping(&scene, extent).ok_or("no frame mapping")?;
        let DrawCommand::DrawShape {
            geometry,
            border,
            clip,
            ..
        } = scene.commands()[0]
        else {
            return Err("not a shape".into());
        };
        let area = PreparedShape::new(&geometry, border.as_ref(), clip, &mapping)?
            .and_then(|shape| shape.solid_box())
            .map_or(0, |[l, t, r, b]| u64::from(r - l) * u64::from(b - t));
        let encoded = RetainedGeometry::default().prepare_for(&scene, Some(mapping), u64::MAX)?;
        Ok((
            area,
            encoded.records.len() / RECORD_BYTES,
            encoded.bytes.len() / 32,
        ))
    };
    let mut found = [false; 2];
    for width in 1..60u8 {
        for height in 1..60u8 {
            let (area, records, vertices) = encode(f32::from(width), f32::from(height))?;
            if area == MIN_SOLID_BOX_PIXELS {
                assert_eq!((records, vertices), (4, 6), "{width}×{height}");
                found[0] = true;
            } else if area == MIN_SOLID_BOX_PIXELS - 1 {
                assert_eq!((records, vertices), (1, 0), "{width}×{height}");
                found[1] = true;
            }
        }
    }
    assert_eq!(found, [true, true]);
    Ok(())
}

#[test]
fn a_solid_box_color_is_straight_and_takes_a_border_that_covers_it() -> Outcome {
    // Subnormal, tiny and ordinary alphas with channels up to the alpha.
    for alpha in [f32::from_bits(1), 1.0e-38, 1.0e-20, 0.25, 1.0] {
        let solid = SolidBox {
            ndc: [0.0; 4],
            color: [alpha, alpha * 0.5, 0.0, alpha],
        };
        let straight = solid.straight();
        assert!(straight.iter().all(|value| (0.0..=1.0).contains(value)));
        assert_eq!((straight[0], straight[3]), (1.0, alpha));
    }
    // A border wider than half the rectangle covers all of it, its box
    // included, which takes the border's color over the fill.
    let border = Color::from_linear(1.0, 0.0, 0.0, 0.5)?;
    let scene = scene(100.0, 100.0, 1.0, move |p| {
        p.draw_shape(
            Rect::new(2.0, 2.0, 60.0, 60.0)?,
            Shape::rounded(Length::new(2.0)?),
            ShapeStyle::fill(Color::WHITE).with_border(Length::new(40.0)?, border),
        )
    })?;
    let encoded = RetainedGeometry::default().prepare_for(
        &scene,
        frame_mapping(&scene, PhysicalExtent::new(100, 100)),
        u64::MAX,
    )?;
    assert_eq!(encoded.bytes.len(), 6 * 32);
    let channel = |index: usize| {
        let start = 8 + index * 4;
        f32::from_ne_bytes(
            encoded.bytes[start..start + 4]
                .try_into()
                .expect("four bytes"),
        )
    };
    // Premultiplied `B·1 + F·(1 − B.a·1)` is (0.5 + 0.5, 0.5, 0.5, 1).
    assert_eq!([0, 1, 2, 3].map(channel), [1.0, 0.5, 0.5, 1.0]);
    Ok(())
}

#[test]
fn arc_and_triangle_records_hold_their_parameters() -> Outcome {
    let scene = scene(64.0, 64.0, 1.0, |p| {
        p.stroke_arc(
            Point::new(20.5, 20.5)?,
            Length::new(8.0)?,
            0.0,
            360.0,
            Length::new(0.5)?,
            Color::WHITE,
        )?;
        p.fill_triangle(
            [
                Point::new(40.0, 40.0)?,
                Point::new(50.0, 40.0)?,
                Point::new(40.0, 50.0)?,
            ],
            Color::WHITE,
        )
    })?;
    let records = records(&scene, PhysicalExtent::new(64, 64))?;
    assert_eq!(records.len(), 2 * RECORD_BYTES);
    let (arc, triangle) = records.split_at(RECORD_BYTES);
    // A full circle, thinner than a pixel: evaluated one pixel wide with
    // its coverage scaled by the width.
    assert_eq!(flags(arc), [1, 1, 0, 0]);
    // The span starts one pixel beyond the stroke's box: 20.5 − 8.5 − 1.
    assert_eq!(floats(arc, 1), [11.0, 11.0, 0.5, 0.0]);
    assert_eq!(floats(arc, 4), [9.5, 9.5, 8.0, 0.5]);
    assert_eq!(floats(arc, 3), [0.0; 4]);
    assert_eq!(flags(triangle), [2, 0, 0, 0]);
    assert_eq!(floats(triangle, 4), [1.0, 1.0, 11.0, 1.0]);
    assert_eq!(floats(triangle, 5), [1.0, 11.0, 1.0, 0.0]);
    Ok(())
}

#[test]
fn shapes_batch_as_record_ranges_in_draw_order() -> Outcome {
    let scene = scene(64.0, 64.0, 1.0, |p| {
        let shape = Shape::rounded(Length::new(3.0)?);
        p.draw_shape(
            Rect::new(1.0, 1.0, 10.0, 10.0)?,
            shape,
            ShapeStyle::fill(Color::WHITE),
        )?;
        p.draw_shape(
            Rect::new(12.0, 1.0, 10.0, 10.0)?,
            shape,
            ShapeStyle::fill(Color::WHITE),
        )?;
        p.fill_rect(Rect::new(30.0, 1.0, 5.0, 5.0)?, Color::WHITE);
        p.draw_shape(
            Rect::new(40.0, 1.0, 10.0, 10.0)?,
            shape,
            ShapeStyle::fill(Color::WHITE),
        )?;
        // Clipped away and fully transparent shapes leave no record.
        p.draw_shape(
            Rect::new(100.0, 1.0, 10.0, 10.0)?,
            shape,
            ShapeStyle::fill(Color::WHITE),
        )?;
        p.draw_shape(
            Rect::new(1.0, 20.0, 10.0, 10.0)?,
            shape,
            ShapeStyle::fill(Color::from_linear(1.0, 1.0, 1.0, 0.0)?),
        )
    })?;
    let encoded = RetainedGeometry::default().prepare(&scene)?;
    // Each drawn shape, too small for a solid box of its own, has one
    // record, and consecutive shapes are one batch.
    assert_eq!(encoded.records.len(), 3 * RECORD_BYTES);
    let batches: Vec<_> = encoded
        .batches
        .iter()
        .map(|batch| (batch.source, batch.range.clone()))
        .collect();
    assert_eq!(
        batches,
        [
            (Source::Shape, 0..2),
            (Source::Fill, 0..6),
            (Source::Shape, 2..3)
        ]
    );
    Ok(())
}

#[test]
fn an_unchanged_shape_is_not_encoded_again() -> Outcome {
    let paint = |x: f32| {
        move |p: &mut Painter| -> Result<(), DrawError> {
            let shape = Shape::rounded(Length::new(3.0)?);
            p.draw_shape(
                Rect::new(1.0, 1.0, 10.0, 10.0)?,
                shape,
                ShapeStyle::fill(Color::WHITE),
            )?;
            p.draw_shape(
                Rect::new(x, 20.0, 10.0, 10.0)?,
                shape,
                ShapeStyle::fill(Color::WHITE),
            )
        }
    };
    let extent = PhysicalExtent::new(64, 64);
    let first = scene(64.0, 64.0, 1.0, paint(5.0))?;
    let cache =
        RetainedGeometry::default().prepare_for(&first, frame_mapping(&first, extent), u64::MAX)?;
    assert_eq!(cache.encoded_commands(), 2);
    // An equal scene at the same extent encodes nothing.
    let same = cache.prepare_for(&first, frame_mapping(&first, extent), u64::MAX)?;
    assert_eq!(same.encoded_commands(), 0);
    assert_eq!(same.records, cache.records);
    // A moved shape encodes only its own records.
    let moved = scene(64.0, 64.0, 1.0, paint(6.0))?;
    let next = same.prepare_for(&moved, frame_mapping(&moved, extent), u64::MAX)?;
    assert_eq!(next.encoded_commands(), 1);
    let first = RECORD_BYTES;
    assert_eq!(next.records[..first], cache.records[..first]);
    assert_ne!(next.records[first..], cache.records[first..]);
    Ok(())
}

#[test]
fn a_command_whose_record_count_changes_keeps_later_commands_in_place() -> Outcome {
    // A fill and a small shape come first, so the varying command starts
    // at nonzero vertex and record offsets. It is a filled frame (strips,
    // and a box drawn as a fill quad), a frame without fill (strips only,
    // its transparent box left out), a pill (one record) or absent. The
    // commands after it are unchanged, among them two shapes clipped to
    // their boxes, which leave no strip and are only fill quads; their
    // records, quads and batches stay in place.
    let paint = |first: u8| {
        move |p: &mut Painter| -> Result<(), DrawError> {
            let frame = Rect::new(2.0, 2.0, 100.0, 80.0)?;
            let line = Length::new(1.0)?;
            p.fill_rect(Rect::new(150.0, 2.0, 5.0, 5.0)?, Color::WHITE);
            p.draw_shape(
                Rect::new(150.0, 20.0, 12.0, 12.0)?,
                Shape::rounded(Length::new(3.0)?),
                ShapeStyle::fill(Color::WHITE),
            )?;
            match first {
                0 => p.draw_shape(
                    frame,
                    Shape::rounded(Length::new(3.0)?),
                    ShapeStyle::fill(Color::WHITE)
                        .with_border(line, Color::from_linear(0.0, 0.0, 0.0, 1.0)?),
                )?,
                1 => p.draw_shape(
                    frame,
                    Shape::rounded(Length::new(3.0)?),
                    ShapeStyle::border(line, Color::from_linear(0.0, 0.0, 0.0, 1.0)?),
                )?,
                2 => p.draw_shape(
                    Rect::new(2.0, 2.0, 30.0, 8.0)?,
                    Shape::rounded(Length::new(4.0)?),
                    ShapeStyle::fill(Color::WHITE),
                )?,
                _ => {}
            }
            p.fill_rect(Rect::new(110.0, 2.0, 5.0, 5.0)?, Color::WHITE);
            p.draw_shape(
                Rect::new(2.0, 100.0, 12.0, 12.0)?,
                Shape::rounded(Length::new(3.0)?),
                ShapeStyle::fill(Color::WHITE),
            )?;
            p.fill_triangle(
                [
                    Point::new(140.0, 140.0)?,
                    Point::new(150.0, 140.0)?,
                    Point::new(140.0, 150.0)?,
                ],
                Color::WHITE,
            )?;
            for y in [125.0, 160.0] {
                p.with_clip(Rect::new(30.0, y, 40.0, 30.0)?, |p| {
                    p.draw_shape(
                        Rect::new(10.0, 120.0, 100.0, 75.0)?,
                        Shape::rounded(Length::new(3.0)?),
                        ShapeStyle::fill(Color::WHITE),
                    )
                })?;
            }
            Ok(())
        }
    };
    let extent = PhysicalExtent::new(200, 200);
    let scenes = [0, 1, 2, 3, 0, 2, 1, 3, 1, 0]
        .into_iter()
        .map(|first| scene(200.0, 200.0, 1.0, paint(first)))
        .collect::<Result<Vec<_>, _>>()?;
    let mut counts = Vec::new();
    let mut cache = RetainedGeometry::default();
    for scene in &scenes {
        let mapping = frame_mapping(scene, extent);
        let fresh = RetainedGeometry::default().prepare_for(scene, mapping, u64::MAX)?;
        cache = cache.prepare_for(scene, mapping, u64::MAX)?;
        assert_eq!(cache.records, fresh.records);
        assert_eq!(cache.bytes, fresh.bytes);
        let ranges = |geometry: &RetainedGeometry| -> Vec<_> {
            geometry
                .batches
                .iter()
                .map(|batch| (batch.source, batch.range.clone()))
                .collect()
        };
        assert_eq!(ranges(&cache), ranges(&fresh));
        // Both match encoding the whole scene at once, which places
        // every batch without rebasing a retained slot.
        let (mut bytes, mut records, mut shadow_records, mut batches) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mapping = mapping.ok_or("no frame mapping")?;
        for command in scene.commands() {
            encode_command(
                scene,
                command,
                &mapping,
                layers::TargetPlacement::root(Some(&mapping)),
                Output {
                    bytes: &mut bytes,
                    records: &mut records,
                    shadow_records: &mut shadow_records,
                    batches: &mut batches,
                },
            )?;
        }
        let whole: Vec<_> = batches
            .iter()
            .map(|batch| (batch.source, batch.range.clone()))
            .collect();
        assert_eq!(ranges(&cache), whole);
        assert_eq!(cache.bytes, bytes);
        assert_eq!(cache.records, records);
        if std::ptr::eq(scene, &scenes[0]) {
            // The frame's strips join the small shape's record, its box
            // the fill before it and the one after, and the clipped
            // shapes' boxes are one fill batch.
            assert_eq!(
                whole,
                [
                    (Source::Fill, 0..6),
                    (Source::Shape, 0..5),
                    (Source::Fill, 6..18),
                    (Source::Shape, 5..7),
                    (Source::Fill, 18..30),
                ]
            );
        }
        counts.push(fresh.records.len() / RECORD_BYTES);
    }
    // The small shapes' records and the triangle's surround four, one or
    // no record of the varying command; the clipped shapes have none.
    assert_eq!(counts, [7, 7, 4, 3, 7, 4, 7, 3, 7, 7]);
    Ok(())
}

#[test]
fn an_equal_scene_is_encoded_again_for_another_extent() -> Outcome {
    // A viewport 33.4 logical pixels wide: frames of 33 and of 34 pixels
    // map it with different factors, so the same command gets different
    // records, and a cache from one extent is not reused for the other.
    let scene = scene(33.4, 20.0, 1.0, |p| {
        p.draw_shape(
            Rect::new(3.3, 2.0, 25.2, 12.0)?,
            Shape::rounded(Length::new(3.0)?),
            ShapeStyle::fill(Color::WHITE),
        )
    })?;
    let narrow = PhysicalExtent::new(33, 20);
    let wide = PhysicalExtent::new(34, 20);
    let cache =
        RetainedGeometry::default().prepare_for(&scene, frame_mapping(&scene, narrow), u64::MAX)?;
    let again = cache.prepare_for(&scene, frame_mapping(&scene, narrow), u64::MAX)?;
    assert_eq!(again.encoded_commands(), 0);
    let resized = again.prepare_for(&scene, frame_mapping(&scene, wide), u64::MAX)?;
    assert_eq!(resized.encoded_commands(), 1);
    assert_ne!(resized.records, cache.records);
    assert_eq!(resized.records, records(&scene, wide)?);
    // And back: nothing of the other extent's encoding is kept.
    let back = resized.prepare_for(&scene, frame_mapping(&scene, narrow), u64::MAX)?;
    assert_eq!(back.encoded_commands(), 1);
    assert_eq!(back.records, cache.records);
    // Without an extent nothing is drawn.
    assert!(
        RetainedGeometry::default()
            .prepare_for(&scene, None, u64::MAX)?
            .records
            .is_empty()
    );
    Ok(())
}

#[test]
fn preparation_refuses_records_beyond_the_budget_before_storing_them() -> Outcome {
    let scene = scene(64.0, 64.0, 1.0, |p| {
        let shape = Shape::rounded(Length::new(3.0)?);
        for x in [1.0, 12.0, 23.0] {
            p.draw_shape(
                Rect::new(x, 1.0, 10.0, 10.0)?,
                shape,
                ShapeStyle::fill(Color::WHITE),
            )?;
        }
        Ok(())
    })?;
    let mapping = frame_mapping(&scene, PhysicalExtent::new(64, 64));
    let exact = 3 * RECORD_BYTES as u64;
    assert!(
        RetainedGeometry::default()
            .prepare_for(&scene, mapping, exact)
            .is_ok()
    );
    let error = RetainedGeometry::default()
        .prepare_for(&scene, mapping, exact - 1)
        .err()
        .ok_or("the records exceed the budget")?;
    assert_eq!(
        error,
        RenderError::Limit(LimitError::ShapeRecords {
            bytes: exact,
            max: exact - 1
        })
    );
    Ok(())
}

#[test]
fn an_equal_scene_counts_as_prepared_only_for_the_same_extent() -> Outcome {
    let scene = scene(33.4, 20.0, 1.0, |p| {
        p.draw_shape(
            Rect::new(3.3, 2.0, 25.2, 12.0)?,
            Shape::rounded(Length::new(3.0)?),
            ShapeStyle::fill(Color::WHITE),
        )
    })?;
    let t_narrow = crate::TargetSpec::full(PhysicalExtent::new(33, 20));
    let t_wide = crate::TargetSpec::full(PhysicalExtent::new(34, 20));
    let t_shifted = crate::TargetSpec::sub_viewport(
        PhysicalExtent::new(64, 64),
        PhysicalExtent::new(33, 20),
        [4, 4],
    );
    let narrow = frame_mapping(&scene, PhysicalExtent::new(33, 20));
    let wide = frame_mapping(&scene, PhysicalExtent::new(34, 20));
    assert!(narrow.is_some() && wide.is_some() && narrow != wide);
    assert!(prepared_for(
        Some(&scene),
        narrow,
        Some(t_narrow),
        &scene,
        narrow,
        t_narrow
    ));
    assert!(!prepared_for(
        Some(&scene),
        narrow,
        Some(t_narrow),
        &scene,
        wide,
        t_wide
    ));
    assert!(!prepared_for(
        Some(&scene),
        narrow,
        Some(t_narrow),
        &scene,
        narrow,
        t_shifted
    ));
    assert!(!prepared_for(
        Some(&scene),
        None,
        Some(t_narrow),
        &scene,
        narrow,
        t_narrow
    ));
    assert!(!prepared_for(
        None,
        narrow,
        Some(t_narrow),
        &scene,
        narrow,
        t_narrow
    ));
    let other = self::scene(33.4, 20.0, 1.0, |_| Ok(()))?;
    assert!(!prepared_for(
        Some(&other),
        narrow,
        Some(t_narrow),
        &scene,
        narrow,
        t_narrow
    ));
    Ok(())
}

#[test]
fn records_beyond_the_binding_limit_are_refused_before_any_upload() {
    assert_eq!(check_records(0, 0), Ok(()));
    assert_eq!(check_records(RECORD_BYTES, RECORD_BYTES as u64), Ok(()));
    assert_eq!(
        check_records(2 * RECORD_BYTES, RECORD_BYTES as u64),
        Err(LimitError::ShapeRecords {
            bytes: 2 * RECORD_BYTES as u64,
            max: RECORD_BYTES as u64
        })
    );
}

#[test]
fn a_shape_that_cannot_be_prepared_is_a_typed_error() -> Outcome {
    let scene = scene(64.0, 64.0, 1.0, |p| {
        p.draw_shape(
            Rect::new(-1.0e6, -1.0e6, 2.0e6, 2.0e6)?,
            Shape::rounded(Length::new(5.0e5)?),
            ShapeStyle::fill(Color::WHITE),
        )
    })?;
    let error = RetainedGeometry::default()
        .prepare(&scene)
        .err()
        .ok_or("the corner is far larger than the range")?;
    assert_eq!(error, RenderError::Shape(ShapePrepareError::OutOfRange));
    Ok(())
}
