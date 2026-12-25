use super::super::geometry::{Batch, Source, frame_mapping};
use super::*;
use pert_ui_runtime::{
    Component, DrawError, Element, Length, LineCap, LineJoin, Painter, RuntimeError, StrokeStyle,
    UpdateContext, Viewport,
};
use pert_ui_scene::{Color, DisplayList, DrawCommand};

struct Lines(LineCap, LineJoin);
impl Component for Lines {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let style = StrokeStyle::new(Length::new(4.0)?)
            .with_cap(self.0)
            .with_join(self.1);
        p.stroke_polyline(
            &[
                Point::new(8.0, 8.0)?,
                Point::new(40.0, 12.0)?,
                Point::new(20.0, 40.0)?,
            ],
            style,
            Color::WHITE,
        )
    }
}

/// Strokes each polyline, two pixels wide, in a square viewport.
struct Polylines(Vec<Vec<(f32, f32)>>);
impl Component for Polylines {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        for line in &self.0 {
            let points = line
                .iter()
                .map(|&(x, y)| Point::new(x, y))
                .collect::<Result<Vec<_>, _>>()?;
            p.stroke_polyline(&points, StrokeStyle::new(Length::new(2.0)?), Color::WHITE)?;
        }
        Ok(())
    }
}

fn polylines(
    side: f32,
    lines: &[&[(f32, f32)]],
) -> Result<DisplayList, Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(side, side, 1.0)?)?;
    let lines = lines.iter().map(|line| line.to_vec()).collect();
    ui.mount_tree(Element::new("lines", Polylines(lines)))?;
    ui.flush(std::time::Duration::ZERO)?;
    // As the renderer prepares it: strokes stay vectors.
    Ok(pert_ui_runtime::VectorRasterizer::default().prepare_fills(&ui.paint()?)?)
}

#[test]
fn a_stroke_is_encoded_again_when_its_geometry_changes() -> Result<(), Box<dyn std::error::Error>> {
    use super::super::retained::RetainedGeometry;
    let first = polylines(
        64.0,
        &[&[(4.0, 8.0), (60.0, 8.0)], &[(4.0, 40.0), (60.0, 44.0)]],
    )?;
    let cache = RetainedGeometry::default().prepare(&first)?;
    assert_eq!(cache.encoded_commands(), 2);
    assert_eq!(cache.strokes.pages(), 1);
    // The same scene reuses both strokes and places them alike.
    let again = cache.prepare(&first)?;
    assert_eq!(again.encoded_commands(), 0);
    assert_eq!(again.strokes, cache.strokes);
    assert_eq!(
        (&again.bytes, &again.batches),
        (&cache.bytes, &cache.batches)
    );
    // Other points in the second stroke: its command is equal, since a
    // vector's ID is its index in its own scene, but its geometry is not.
    let moved = polylines(
        64.0,
        &[&[(4.0, 8.0), (60.0, 8.0)], &[(4.0, 40.0), (60.0, 50.0)]],
    )?;
    assert_eq!(moved.commands(), first.commands());
    let next = cache.prepare(&moved)?;
    assert_eq!(next.encoded_commands(), 1);
    assert_ne!(next.strokes.segments, cache.strokes.segments);
    assert_eq!(
        next.strokes,
        RetainedGeometry::default().prepare(&moved)?.strokes
    );
    Ok(())
}

#[test]
fn runs_merge_tiles_along_a_row_and_read_the_strokes_region()
-> Result<(), Box<dyn std::error::Error>> {
    use super::super::retained::RetainedGeometry;
    // Two horizontal lines: each covers one row of tiles across its span.
    let scene = polylines(
        64.0,
        &[&[(4.0, 8.0), (60.0, 8.0)], &[(4.0, 40.0), (60.0, 40.0)]],
    )?;
    let frame = RetainedGeometry::default().prepare(&scene)?;
    assert_eq!(frame.strokes.places.len(), 2);
    // One run of six vertices per stroke, in one batch on page 0.
    assert_eq!(frame.bytes.len(), 2 * 6 * 32);
    assert_eq!(
        frame.batches,
        [Batch {
            range: 0..12,
            source: Source::Stroke(0)
        }]
    );
    // The second stroke lies beside the first on the page's first shelf,
    // and its vertices carry the step from its span to its region.
    let [first, second] = [&frame.strokes.places[0], &frame.strokes.places[1]];
    assert_eq!(first.at, [0, 0]);
    assert_eq!(second.at, [first.size[0], 0]);
    let value = |vertex: usize, at: usize| {
        let start = vertex * 32 + at * 4;
        f32::from_ne_bytes([
            frame.bytes[start],
            frame.bytes[start + 1],
            frame.bytes[start + 2],
            frame.bytes[start + 3],
        ])
    };
    // Both spans start at x = 1 (4 less the support of 3), rows 5 and 37.
    assert_eq!([value(0, 6), value(0, 7)], [-1.0, -5.0]);
    assert_eq!(
        [value(6, 6), value(6, 7)],
        [second.at[0] as f32 - 1.0, -37.0]
    );
    // The stroke records: half width, thin factor, place, page scale.
    let words = frame.strokes.strokes.as_chunks::<4>().0;
    let record: Vec<f32> = words[8..16]
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    assert_eq!(
        record,
        [
            1.0,
            1.0,
            second.at[0] as f32,
            0.0,
            2.0 / 2048.0,
            2.0 / 2048.0,
            0.0,
            0.0
        ]
    );
    Ok(())
}

#[test]
fn strokes_fill_shelves_and_pages_until_the_coverage_budget()
-> Result<(), Box<dyn std::error::Error>> {
    use super::super::retained::RetainedGeometry;
    // Diagonals across a frame as large as a page: one page each.
    let diagonal: &[(f32, f32)] = &[(0.0, 0.0), (2048.0, 2048.0)];
    let pages = (COVERAGE_BUDGET / (2048 * 2048 * 2)) as usize;
    let full = polylines(2048.0, &vec![diagonal; pages])?;
    let frame = RetainedGeometry::default().prepare(&full)?;
    assert_eq!(frame.strokes.pages() as usize, pages);
    assert_eq!(frame.batches.len(), pages);
    let over = polylines(2048.0, &vec![diagonal; pages + 1])?;
    assert!(matches!(
        RetainedGeometry::default().prepare(&over),
        Err(RenderError::Limit(LimitError::StrokeCoverage {
            bytes,
            max: COVERAGE_BUDGET
        })) if bytes > COVERAGE_BUDGET
    ));
    // A frame whose single page exceeds the budget still has that page.
    let wide = Viewport::new(8192.0, 8192.0, 1.0)?;
    let mapping = FrameMapping::new(8192, 8192, wide)?;
    let (small, _) = scene(LineCap::Butt, LineJoin::Round)?;
    let DrawCommand::DrawVector {
        vector,
        origin,
        scale,
        paint,
        clip,
    } = small.commands()[0]
    else {
        return Err("the stroke is recorded as a vector".into());
    };
    let vector = small.vector(vector).ok_or("the scene holds its vector")?;
    let encoded =
        encode(vector, origin, scale, paint, clip, &mapping)?.ok_or("the stroke is visible")?;
    let mut frame = Frame::new(Some(&mapping));
    let root = layers::TargetPlacement::root(Some(&mapping));
    assert_eq!(
        frame.push(&encoded, root, u64::MAX, &mut Vec::new())?,
        (0, false)
    );
    assert_eq!(frame.side, [8192, 8192]);
    // Short strokes share a page: a second shelf begins where the first
    // is full.
    let short: Vec<Vec<(f32, f32)>> = (0..3)
        .map(|i| {
            vec![
                (10.0, 100.0 + 300.0 * i as f32),
                (900.0, 300.0 + 300.0 * i as f32),
            ]
        })
        .collect();
    let short: Vec<&[(f32, f32)]> = short.iter().map(Vec::as_slice).collect();
    let frame = RetainedGeometry::default().prepare(&polylines(2048.0, &short)?)?;
    assert_eq!(frame.strokes.pages(), 1);
    let places = &frame.strokes.places;
    assert_eq!(places[1].at, [places[0].size[0], 0]);
    assert_eq!(places[2].at, [0, places[0].size[1].max(places[1].size[1])]);
    Ok(())
}

#[test]
fn segment_records_beyond_the_binding_limit_are_refused() -> Result<(), Box<dyn std::error::Error>>
{
    use super::super::retained::RetainedGeometry;
    let scene = polylines(64.0, &[&[(4.0, 8.0), (30.0, 20.0), (60.0, 8.0)]])?;
    let mapping = frame_mapping(&scene, scene.viewport().frame_extent());
    let refused = RetainedGeometry::default().prepare_for(&scene, mapping, 100);
    assert!(matches!(
        refused,
        Err(RenderError::Limit(LimitError::StrokeRecords {
            bytes: 128,
            max: 100
        }))
    ));
    assert!(
        RetainedGeometry::default()
            .prepare_for(&scene, mapping, 128)
            .is_ok()
    );
    Ok(())
}

// The scene of one stroke and its frame mapping.
fn scene(
    cap: LineCap,
    join: LineJoin,
) -> Result<(DisplayList, FrameMapping), Box<dyn std::error::Error>> {
    let viewport = Viewport::new(64.0, 64.0, 1.0)?;
    let mut ui = crate::noto_runtime();
    ui.set_viewport(viewport)?;
    ui.mount_tree(Element::new("lines", Lines(cap, join)))?;
    ui.flush(std::time::Duration::ZERO)?;
    Ok((ui.paint()?, FrameMapping::new(64, 64, viewport)?))
}

#[test]
fn a_record_holds_its_segment_and_its_strokes_index() -> Result<(), Box<dyn std::error::Error>> {
    for cap in [LineCap::Butt, LineCap::Round, LineCap::Square] {
        for join in [LineJoin::Round, LineJoin::Bevel, LineJoin::Miter] {
            let (scene, mapping) = scene(cap, join)?;
            let DrawCommand::DrawVector {
                vector,
                origin,
                scale,
                paint,
                clip,
            } = scene.commands()[0]
            else {
                return Err("the stroke is recorded as a vector".into());
            };
            let vector = scene.vector(vector).ok_or("the scene holds its vector")?;
            let encoded = encode(vector, origin, scale, paint, clip, &mapping)?
                .ok_or("the stroke is visible")?;
            let stroke = PreparedStroke::new(vector, origin, scale, clip, &mapping)?
                .ok_or("the stroke is visible")?;
            assert_eq!(encoded.miters, join == LineJoin::Miter);
            let mut frame = Frame::new(Some(&mapping));
            let mut vertices = Vec::new();
            // A second stroke of the frame has index one.
            let root = layers::TargetPlacement::root(Some(&mapping));
            frame.push(&encoded, root, u64::MAX, &mut vertices)?;
            frame.push(&encoded, root, u64::MAX, &mut vertices)?;
            let records = frame.segments.as_chunks::<SEGMENT_BYTES>().0;
            assert_eq!(records.len(), 2 * stroke.segments().len());
            for (index, record) in records.iter().enumerate() {
                let segment = &stroke.segments()[index % stroke.segments().len()];
                let word = |at: usize| {
                    u32::from_le_bytes([
                        record[at * 4],
                        record[at * 4 + 1],
                        record[at * 4 + 2],
                        record[at * 4 + 3],
                    ])
                };
                assert_eq!(word(0), segment.a[0].to_bits());
                assert_eq!(word(3), segment.b[1].to_bits());
                assert_eq!(word(10), segment.end_k.to_bits());
                assert_eq!(word(11), segment.start_k.to_bits());
                assert_eq!(word(12), segment.start_m[0].to_bits());
                assert_eq!(word(14), segment.flags, "{cap:?} {join:?}");
                assert_eq!(word(15), (index / stroke.segments().len()) as u32);
            }
        }
    }
    Ok(())
}

#[test]
fn atlas_mark_drawn_tracks_submitted_places_without_interior_mutability()
-> Result<(), Box<dyn std::error::Error>> {
    use super::super::retained::RetainedGeometry;
    let scene = polylines(64.0, &[&[(4.0, 8.0), (60.0, 8.0)]])?;
    let frame = RetainedGeometry::default().prepare(&scene)?.strokes;
    let mut atlas = Atlas::default();
    assert!(atlas.drawn.is_none());
    atlas.mark_drawn(&Frame::default());
    assert!(atlas.drawn.is_none());
    atlas.mark_drawn(&frame);
    assert_eq!(atlas.drawn.as_ref(), Some(&frame.places));
    // Marking the same submitted places again is idempotent.
    atlas.mark_drawn(&frame);
    assert_eq!(atlas.drawn.as_ref(), Some(&frame.places));
    Ok(())
}
