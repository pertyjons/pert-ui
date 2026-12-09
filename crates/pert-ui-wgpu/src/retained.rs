//! CPU encoding retention; unchanged command slots retain their encoded quad,
//! shape records or prepared stroke.
use super::*;

// One command's encoding: where its vertices and its shape records lie in the
// frame's bytes and records, and their batches in draw order, counted from
// there (a rectangle's strips are records and its solid box a fill quad); or
// its prepared stroke, whose vertices and batch depend on where the frame
// places it.
#[derive(Clone)]
struct Chunk {
    bytes: std::ops::Range<usize>,
    records: std::ops::Range<usize>,
    shadow_records: std::ops::Range<usize>,
    batches: [Option<Batch>; 2],
    stroke: Option<std::sync::Arc<strokes::Encoded>>,
    target: layers::TargetPlacement,
    skipped: bool,
}

/// Encoded render pass work for one visible isolated layer.
#[derive(Clone)]
pub(super) struct LayerPass {
    pub(super) depth: u32,
    pub(super) page_id: usize,
    pub(super) scissor: [u32; 4],
    pub(super) gradient_slot: u32,
    pub(super) batches: Vec<Batch>,
}

// How many vertices or shape records a buffer holds.
fn count(bytes: usize, size: usize) -> Result<u32, LimitError> {
    u32::try_from(bytes / size).map_err(|_| LimitError::VertexCount)
}

#[derive(Default)]
pub(super) struct RetainedGeometry {
    viewport: Option<pert_ui_runtime::Viewport>,
    // Shape records are in frame pixels, so a slot is reused only for the
    // same mapping onto the same physical extent.
    mapping: Option<pert_ui_runtime::FrameMapping>,
    commands: Vec<DrawCommand>,
    // The geometry of each slot's stroke: a vector's ID is an index into its
    // own scene, so an equal command may name other geometry.
    vectors: Vec<Option<pert_ui_runtime::VectorGeometry>>,
    chunks: Vec<Chunk>,
    pub(super) bytes: Vec<u8>,
    // The frame's shape records, `shapes::RECORD_BYTES` each.
    pub(super) records: Vec<u8>,
    // The frame's shadow records, `shadows::RECORD_BYTES` each.
    pub(super) shadow_records: Vec<u8>,
    // The frame's layer composite records, `layers::RECORD_BYTES` each.
    pub(super) layer_records: Vec<u8>,
    // The frame's strokes, placed in coverage pages.
    pub(super) strokes: strokes::Frame,
    pub(super) batches: Vec<Batch>,
    pub(super) layer_passes: Vec<LayerPass>,
    pub(super) max_layer_depth: u32,
    #[cfg(test)]
    encoded_commands: usize,
}
impl RetainedGeometry {
    /// How many commands the last preparation encoded instead of reusing.
    #[cfg(test)]
    pub(super) fn encoded_commands(&self) -> usize {
        self.encoded_commands
    }
    /// Encodes `scene` for a frame of its viewport's own physical extent.
    #[cfg(test)]
    pub(super) fn prepare(&self, scene: &DisplayList) -> Result<Self, RenderError> {
        self.prepare_for(
            scene,
            frame_mapping(scene, scene.viewport().frame_extent()),
            u64::MAX,
        )
    }
    /// Test helper: builds a layer plan and encodes `scene` for `mapping`.
    #[cfg(test)]
    pub(super) fn prepare_for(
        &self,
        scene: &DisplayList,
        mapping: Option<pert_ui_runtime::FrameMapping>,
        record_budget: u64,
    ) -> Result<Self, RenderError> {
        let plan = layers::plan(scene, mapping.as_ref(), u32::MAX)?;
        self.prepare_with_layers(scene, mapping, &plan, record_budget)
    }
    /// Encodes `scene` for the frame `mapping` describes; `None` when the
    /// frame or the viewport has no extent, where nothing is drawn. Shape
    /// records beyond `record_budget` bytes are refused before they are
    /// stored.
    pub(super) fn prepare_with_layers(
        &self,
        scene: &DisplayList,
        mapping: Option<pert_ui_runtime::FrameMapping>,
        plan: &layers::Plan,
        record_budget: u64,
    ) -> Result<Self, RenderError> {
        let mut next = Self {
            viewport: Some(scene.viewport()),
            mapping,
            bytes: Vec::with_capacity(self.bytes.len()),
            records: Vec::with_capacity(self.records.len()),
            shadow_records: Vec::with_capacity(self.shadow_records.len()),
            layer_records: Vec::with_capacity(plan.layers.len() * layers::RECORD_BYTES),
            strokes: strokes::Frame::new(mapping.as_ref()),
            chunks: Vec::with_capacity(scene.commands().len()),
            commands: Vec::with_capacity(scene.commands().len()),
            vectors: Vec::with_capacity(scene.commands().len()),
            max_layer_depth: plan.max_depth,
            ..Default::default()
        };
        let root_target = layers::TargetPlacement::root(mapping.as_ref());
        let mut pass_batches: Vec<Vec<Batch>> = vec![Vec::new(); plan.layers.len() + 1];
        // A command's records are held here until they are within the budget.
        let mut fresh = Vec::new();
        let mut fresh_shadows = Vec::new();
        let mut batches = Vec::with_capacity(2);
        let push_batch = |list: &mut Vec<Batch>, batch: Batch| {
            if let Some(last) = list.last_mut()
                && last.source == batch.source
                && last.range.end == batch.range.start
            {
                last.range.end = batch.range.end;
            } else {
                list.push(batch);
            }
        };
        for (index, command) in scene.commands().iter().enumerate() {
            crate::validate_command_gradients(scene, command)?;
            let cmd_target = if plan.has_layers() {
                plan.command_targets[index]
            } else {
                layers::CommandTarget::Draw {
                    pass_id: 0,
                    placement: root_target,
                }
            };
            let (pass_id, target) = match cmd_target {
                layers::CommandTarget::Draw { pass_id, placement } => (pass_id, placement),
                layers::CommandTarget::PopVisible { layer_index } => {
                    let layer = &plan.layers[layer_index];
                    let rec_index = count(next.layer_records.len(), layers::RECORD_BYTES)?;
                    let next_len = next.layer_records.len() + layers::RECORD_BYTES;
                    layers::check_records(next_len, record_budget)?;
                    next.layer_records.extend_from_slice(&layer.record);
                    let end = rec_index.checked_add(1).ok_or(LimitError::VertexCount)?;
                    push_batch(
                        &mut pass_batches[layer.parent_pass_id],
                        Batch {
                            range: rec_index..end,
                            source: Source::Layer(layer.page_id),
                        },
                    );
                    next.commands.push(*command);
                    next.vectors.push(None);
                    next.chunks.push(Chunk {
                        bytes: next.bytes.len()..next.bytes.len(),
                        records: next.records.len()..next.records.len(),
                        shadow_records: next.shadow_records.len()..next.shadow_records.len(),
                        batches: [None, None],
                        stroke: None,
                        target: root_target,
                        skipped: true,
                    });
                    continue;
                }
                layers::CommandTarget::Push
                | layers::CommandTarget::PopSkipped
                | layers::CommandTarget::Skip => {
                    next.commands.push(*command);
                    next.vectors.push(None);
                    next.chunks.push(Chunk {
                        bytes: next.bytes.len()..next.bytes.len(),
                        records: next.records.len()..next.records.len(),
                        shadow_records: next.shadow_records.len()..next.shadow_records.len(),
                        batches: [None, None],
                        stroke: None,
                        target: root_target,
                        skipped: true,
                    });
                    continue;
                }
            };
            let vector = match command {
                DrawCommand::DrawVector { vector, .. } => scene.vector(*vector),
                _ => None,
            };
            let (bytes, records, shadow_records) = (
                next.bytes.len(),
                next.records.len(),
                next.shadow_records.len(),
            );
            let chunk = if self.viewport == next.viewport
                && self.mapping == next.mapping
                && self.commands.get(index) == Some(command)
                && self.vectors.get(index).map(Option::as_ref) == Some(vector)
                && self
                    .chunks
                    .get(index)
                    .is_some_and(|c| !c.skipped && c.target == target)
            {
                let chunk = &self.chunks[index];
                next.bytes
                    .extend_from_slice(&self.bytes[chunk.bytes.clone()]);
                let kept = &self.records[chunk.records.clone()];
                shapes::check_records(records + kept.len(), record_budget)?;
                next.records.extend_from_slice(kept);
                let kept_shadows = &self.shadow_records[chunk.shadow_records.clone()];
                shadows::check_records(shadow_records + kept_shadows.len(), record_budget)?;
                next.shadow_records.extend_from_slice(kept_shadows);
                Chunk {
                    bytes: bytes..next.bytes.len(),
                    records: records..next.records.len(),
                    shadow_records: shadow_records..next.shadow_records.len(),
                    ..chunk.clone()
                }
            } else {
                #[cfg(test)]
                {
                    next.encoded_commands += 1;
                }
                batches.clear();
                fresh.clear();
                fresh_shadows.clear();
                let mut stroke = None;
                geometry_commands(
                    scene,
                    std::slice::from_ref(command),
                    mapping.as_ref(),
                    target,
                    &mut next.bytes,
                    &mut fresh,
                    &mut fresh_shadows,
                    &mut batches,
                    &mut stroke,
                )?;
                // A shape or shadow with a solid box has two batches, any
                // other command at most one.
                debug_assert!(batches.len() <= 2);
                shapes::check_records(records + fresh.len(), record_budget)?;
                next.records.extend_from_slice(&fresh);
                shadows::check_records(shadow_records + fresh_shadows.len(), record_budget)?;
                next.shadow_records.extend_from_slice(&fresh_shadows);
                let vertices = count(bytes, 32)?;
                let mut relative = batches.drain(..).map(|Batch { range, source }| {
                    // `fresh` and `fresh_shadows` hold this command's records alone.
                    let start = if source.counts_records() || source.counts_shadows() {
                        0
                    } else {
                        vertices
                    };
                    Batch {
                        range: range.start - start..range.end - start,
                        source,
                    }
                });
                Chunk {
                    bytes: bytes..next.bytes.len(),
                    records: records..next.records.len(),
                    shadow_records: shadow_records..next.shadow_records.len(),
                    batches: [relative.next(), relative.next()],
                    stroke: stroke.map(std::sync::Arc::new),
                    target,
                    skipped: false,
                }
            };
            // A stroke's quads are appended where the frame places it, and
            // its batch is the range they take.
            let placed = match (&chunk.stroke, mapping.as_ref()) {
                (Some(stroke), Some(_)) => {
                    let start = next.bytes.len() / 32;
                    let (page, is_gradient) =
                        next.strokes
                            .push(stroke, target, record_budget, &mut next.bytes)?;
                    let range = u32::try_from(start).map_err(|_| LimitError::VertexCount)?
                        ..u32::try_from(next.bytes.len() / 32)
                            .map_err(|_| LimitError::VertexCount)?;
                    let source = if is_gradient {
                        Source::GradientStroke(page)
                    } else {
                        Source::Stroke(page)
                    };
                    (!range.is_empty()).then_some(Batch { range, source })
                }
                _ => None,
            };
            if let Some(batch) = placed {
                push_batch(&mut pass_batches[pass_id], batch);
            }
            // A shape's batch counts shape records, a shadow's shadow records,
            // and any other batch vertices.
            let first = count(chunk.records.start, shapes::RECORD_BYTES)?;
            let first_shadow = count(chunk.shadow_records.start, shadows::RECORD_BYTES)?;
            let vertices = count(chunk.bytes.start, 32)?;
            for batch in chunk.batches.iter().flatten() {
                let offset = if batch.source.counts_records() {
                    first
                } else if batch.source.counts_shadows() {
                    first_shadow
                } else {
                    vertices
                };
                let start = offset
                    .checked_add(batch.range.start)
                    .ok_or(LimitError::VertexCount)?;
                let end = offset
                    .checked_add(batch.range.end)
                    .ok_or(LimitError::VertexCount)?;
                push_batch(
                    &mut pass_batches[pass_id],
                    Batch {
                        range: start..end,
                        source: batch.source,
                    },
                );
            }
            next.commands.push(*command);
            next.vectors.push(vector.cloned());
            next.chunks.push(chunk);
        }
        let mut iter = pass_batches.into_iter();
        next.batches = iter.next().unwrap_or_default();
        next.layer_passes = plan
            .layers
            .iter()
            .zip(iter)
            .map(|(layer, batches)| LayerPass {
                depth: layer.depth,
                page_id: layer.page_id,
                scissor: layer.scissor,
                gradient_slot: layer.gradient_slot,
                batches,
            })
            .collect();
        Ok(next)
    }
}
// Queue writes require 4-byte alignment. Deletion at the end needs no upload:
// draw ranges, not stale capacity, decide which vertices are visible.
pub(super) fn changed_bytes(before: &[u8], after: &[u8]) -> std::ops::Range<usize> {
    let prefix = common_prefix(before, after);
    if prefix == after.len() {
        return 0..0;
    }
    let suffix = if before.len() == after.len() {
        common_suffix(&before[prefix..], &after[prefix..])
    } else {
        0
    };
    let start = prefix / 4 * 4;
    let end = (after.len() - suffix).div_ceil(4) * 4;
    start..end.min(after.len())
}

// Equal bytes are passed in blocks, and the first block that differs is
// searched byte by byte.
const BLOCK: usize = 64;

fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    let equal = |a: &[u8], b: &[u8]| a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let blocks = a.as_chunks::<BLOCK>().0.iter();
    let start = BLOCK
        * blocks
            .zip(b.as_chunks::<BLOCK>().0)
            .take_while(|(a, b)| a == b)
            .count();
    start + equal(&a[start..], &b[start..])
}

// `a` and `b` have the same length.
fn common_suffix(a: &[u8], b: &[u8]) -> usize {
    let blocks = a.as_rchunks::<BLOCK>().1.iter().rev();
    let end = BLOCK
        * blocks
            .zip(b.as_rchunks::<BLOCK>().1.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
    let (a, b) = (&a[..a.len() - end], &b[..b.len() - end]);
    let equal = a.iter().rev().zip(b.iter().rev());
    end + equal.take_while(|(a, b)| a == b).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pert_ui_runtime::*;
    use std::time::Duration;
    struct Scene {
        dynamic: ReadSignal<f32>,
    }
    impl Component for Scene {
        fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
            cx.read_paint(&self.dynamic)?;
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            for i in 0..1000 {
                p.fill_rect(
                    Rect::new((i % 100) as f32 * 4.0, (i / 100) as f32 * 4.0, 2.0, 2.0)?,
                    Color::WHITE,
                );
            }
            p.fill_rect(
                Rect::new(self.dynamic.get()?, 50.0, 3.0, 3.0)?,
                Color::ACCENT,
            );
            Ok(())
        }
    }
    #[test]
    fn mixed_scene_reencodes_and_uploads_only_the_changing_quad()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(500.0, 100.0, 1.0)?)?;
        let dynamic = ui.signal(0.0);
        ui.mount_tree(Element::new(
            "scene",
            Scene {
                dynamic: dynamic.read_only(),
            },
        ))?;
        ui.flush(Duration::ZERO)?;
        let mut cache = RetainedGeometry::default().prepare(&ui.paint()?)?;
        assert_eq!(cache.encoded_commands, 1001);
        let start = std::time::Instant::now();
        for i in 1..61 {
            dynamic.set(i as f32)?;
            ui.flush(Duration::ZERO)?;
            let scene = ui.paint()?;
            let next = cache.prepare(&scene)?;
            assert_eq!(next.encoded_commands, 1);
            assert_eq!(
                (next.bytes.clone(), next.batches.clone()),
                geometry(&scene)?
            );
            let upload = changed_bytes(&cache.bytes, &next.bytes);
            assert!(upload.start >= 1000 * 6 * 32);
            assert!(upload.len() <= 6 * 32);
            cache = next;
        }
        eprintln!(
            "mixed-scene CPU contract, 60 changes: {:?}; one quad encoded and <=192 bytes uploaded per change",
            start.elapsed()
        );
        Ok(())
    }
    // A scene of unit squares at the given x positions in a `width`×10 viewport.
    fn squares(width: f32, xs: &[f32]) -> Result<DisplayList, Box<dyn std::error::Error>> {
        struct Squares(Vec<f32>);
        impl Component for Squares {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                for &x in &self.0 {
                    p.fill_rect(Rect::new(x, 0.0, 1.0, 1.0)?, Color::WHITE);
                }
                Ok(())
            }
        }
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(width, 10.0, 1.0)?)?;
        ui.mount_tree(Element::new("squares", Squares(xs.to_vec())))?;
        ui.flush(Duration::ZERO)?;
        Ok(ui.paint()?)
    }

    #[test]
    fn slots_are_reused_until_their_command_or_the_viewport_changes()
    -> Result<(), Box<dyn std::error::Error>> {
        let cache = RetainedGeometry::default().prepare(&squares(10.0, &[0.0, 2.0, 4.0])?)?;
        assert_eq!(cache.encoded_commands, 3);
        // Appending keeps every existing slot.
        let scene = squares(10.0, &[0.0, 2.0, 4.0, 6.0])?;
        let appended = cache.prepare(&scene)?;
        assert_eq!(appended.encoded_commands, 1);
        assert_eq!(
            (appended.bytes.clone(), appended.batches.clone()),
            geometry(&scene)?
        );
        // Inserting at the front shifts, and so re-encodes, every later slot.
        let scene = squares(10.0, &[8.0, 0.0, 2.0, 4.0, 6.0])?;
        let inserted = appended.prepare(&scene)?;
        assert_eq!(inserted.encoded_commands, 5);
        assert_eq!(
            (inserted.bytes.clone(), inserted.batches.clone()),
            geometry(&scene)?
        );
        // A viewport change invalidates all geometry, even for equal commands.
        let scene = squares(20.0, &[8.0, 0.0, 2.0, 4.0, 6.0])?;
        let resized = inserted.prepare(&scene)?;
        assert_eq!(resized.encoded_commands, 5);
        assert_eq!(
            (resized.bytes.clone(), resized.batches.clone()),
            geometry(&scene)?
        );
        // An empty scene keeps nothing; its successor encodes from scratch.
        let empty = resized.prepare(&squares(20.0, &[])?)?;
        assert!(empty.bytes.is_empty() && empty.batches.is_empty());
        assert_eq!(empty.prepare(&squares(20.0, &[0.0])?)?.encoded_commands, 1);
        Ok(())
    }

    #[test]
    fn adjacent_equal_sources_merge_into_one_batch_across_slots()
    -> Result<(), Box<dyn std::error::Error>> {
        let cache = RetainedGeometry::default().prepare(&squares(10.0, &[0.0, 2.0])?)?;
        let next = cache.prepare(&squares(10.0, &[0.0, 2.0, 4.0])?)?;
        assert_eq!(next.batches.len(), 1);
        assert_eq!(next.batches[0].range, 0..18);
        Ok(())
    }

    #[test]
    fn changed_ranges_handle_shrink_growth_and_alignment() {
        assert_eq!(changed_bytes(&[1; 8], &[1; 4]), 0..0);
        assert_eq!(changed_bytes(&[1; 4], &[1; 8]), 4..8);
        assert_eq!(changed_bytes(&[0; 8], &[0, 1, 0, 0, 0, 0, 0, 0]), 0..4);
    }

    #[test]
    fn changed_ranges_are_exact_across_blocks() {
        for length in (0..=4 * BLOCK).step_by(4) {
            let before = vec![0; length];
            assert_eq!(changed_bytes(&before, &before), 0..0);
            for first in 0..length {
                for last in [first, first + 1, first + BLOCK, length - 1] {
                    let last = last.min(length - 1);
                    let mut after = before.clone();
                    (after[first], after[last]) = (1, 1);
                    assert_eq!(
                        changed_bytes(&before, &after),
                        first / 4 * 4..last / 4 * 4 + 4,
                        "{length}: {first} {last}"
                    );
                }
            }
        }
        // Growth uploads from the first difference, and shrinking nothing
        // when the rest is equal.
        assert_eq!(changed_bytes(&[1; 100], &[1; 200]), 100..200);
        assert_eq!(changed_bytes(&[1; 200], &[1; 100]), 0..0);
    }

    #[test]
    fn retained_shape_validates_gradient_references() -> Result<(), Box<dyn std::error::Error>> {
        struct GradientBox;
        impl Component for GradientBox {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                let rect = Rect::new(2.0, 2.0, 20.0, 20.0)?;
                let gradient = Gradient::linear(
                    Point::new(0.0, 0.0)?,
                    Point::new(20.0, 0.0)?,
                    [(0.0, Color::ACCENT), (1.0, Color::WHITE)],
                )?;
                p.fill_rect(rect, gradient);
                Ok(())
            }
        }
        let viewport = Viewport::new(40.0, 40.0, 1.0)?;
        let mut ui = Runtime::new();
        ui.set_viewport(viewport)?;
        ui.mount_tree(Element::new("box", GradientBox))?;
        ui.flush(Duration::ZERO)?;
        let scene = ui.paint()?;
        assert_eq!(scene.gradients().len(), 1);

        let cached = RetainedGeometry::default().prepare(&scene)?;
        assert_eq!(cached.encoded_commands, 1);
        let kept = cached.prepare(&scene)?;
        assert_eq!(kept.encoded_commands, 0);

        let mut empty = Runtime::new();
        empty.set_viewport(viewport)?;
        let empty_scene = empty.paint()?;
        assert!(empty_scene.gradients().is_empty());
        let err = crate::validate_command_gradients(&empty_scene, &scene.commands()[0])
            .expect_err("dangling gradient reference must be rejected");
        assert!(matches!(err, RenderError::Graphics(_)), "{err:?}");
        Ok(())
    }
}
