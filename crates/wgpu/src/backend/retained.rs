//! CPU encoding retention; unchanged command slots retain their encoded quad,
//! shape records or prepared stroke.
use super::{
    geometry::{Batch, Source, geometry_commands, push_batch, validate_command_gradients},
    layers, shadows, shapes, strokes, wgpu,
};
use crate::RenderError;
use pert_ui_scene::{DisplayList, DrawCommand, LimitError};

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
    // Whether a stroke's gradient draws nothing, which its command does not tell.
    unpainted: bool,
}

/// Encoded render pass work for one visible isolated layer.
#[derive(Clone)]
pub(crate) struct LayerPass {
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
pub(crate) struct RetainedGeometry {
    viewport: Option<pert_ui_scene::Viewport>,
    // Shape records are in frame pixels, so a slot is reused only for the
    // same mapping onto the same physical extent.
    mapping: Option<pert_ui_scene::FrameMapping>,
    // Root attachment placement; changing attachment size or origin invalidates
    // baked NDC and offsets even when `mapping` is unchanged.
    target: Option<crate::TargetSpec>,
    commands: Vec<DrawCommand>,
    // The geometry of each slot's stroke: a vector's ID is an index into its
    // own scene, so an equal command may name other geometry.
    vectors: Vec<Option<pert_ui_scene::VectorGeometry>>,
    chunks: Vec<Chunk>,
    pub(crate) bytes: Vec<u8>,
    // The frame's shape records, `shapes::RECORD_BYTES` each.
    pub(super) records: Vec<u8>,
    // The frame's shadow records, `shadows::RECORD_BYTES` each.
    pub(super) shadow_records: Vec<u8>,
    // The frame's layer composite records, `layers::RECORD_BYTES` each.
    pub(super) layer_records: Vec<u8>,
    // The frame's strokes, placed in coverage pages.
    pub(crate) strokes: strokes::Frame,
    pub(crate) batches: Vec<Batch>,
    pub(crate) layer_passes: Vec<LayerPass>,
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
            super::geometry::frame_mapping(scene, scene.viewport().frame_extent()),
            u64::MAX,
        )
    }
    /// Test helper: builds a layer plan and encodes `scene` for `mapping`.
    #[cfg(test)]
    pub(crate) fn prepare_for(
        &self,
        scene: &DisplayList,
        mapping: Option<pert_ui_scene::FrameMapping>,
        record_budget: u64,
    ) -> Result<Self, RenderError> {
        let extent = mapping.map_or(pert_ui_scene::PhysicalExtent::new(0, 0), |m| {
            pert_ui_scene::PhysicalExtent::new(m.frame_width(), m.frame_height())
        });
        let target = crate::TargetSpec::full(extent);
        let root_target = layers::TargetPlacement::from_target(target);
        let plan = layers::plan(scene, mapping.as_ref(), root_target, u32::MAX)?;
        self.prepare_with_layers(scene, mapping, target, &plan, record_budget)
    }
    /// Test helper: builds a layer plan and encodes `scene` for `target`.
    #[cfg(test)]
    pub(super) fn prepare_for_target(
        &self,
        scene: &DisplayList,
        target: crate::TargetSpec,
        record_budget: u64,
    ) -> Result<(Self, layers::Plan), RenderError> {
        let mapping = target
            .visible_rect()
            .and_then(|_| super::geometry::frame_mapping(scene, target.frame_extent()));
        let root_target = layers::TargetPlacement::from_target(target);
        let plan = layers::plan(scene, mapping.as_ref(), root_target, u32::MAX)?;
        let encoded = self.prepare_with_layers(scene, mapping, target, &plan, record_budget)?;
        Ok((encoded, plan))
    }
    /// Encodes `scene` for the frame `mapping` and root attachment placement
    /// `target` describe; `None` when the frame or the viewport has no extent,
    /// where nothing is drawn. Shape records beyond `record_budget` bytes are
    /// refused before they are stored.
    pub(super) fn prepare_with_layers(
        &self,
        scene: &DisplayList,
        mapping: Option<pert_ui_scene::FrameMapping>,
        target: crate::TargetSpec,
        plan: &layers::Plan,
        record_budget: u64,
    ) -> Result<Self, RenderError> {
        let mut next = Self {
            viewport: Some(scene.viewport()),
            mapping,
            target: Some(target),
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
        if mapping.is_none() {
            return Ok(next);
        }
        let root_target = layers::TargetPlacement::from_target(target);
        let mut pass_batches: Vec<Vec<Batch>> = vec![Vec::new(); plan.layers.len() + 1];
        // A command's records are held here until they are within the budget.
        let mut fresh = Vec::new();
        let mut fresh_shadows = Vec::new();
        let mut batches = Vec::with_capacity(2);
        // Vertices of invisible commands, encoded only to validate them.
        let mut dropped = Vec::new();
        let same_frame = self.viewport == next.viewport
            && self.mapping == next.mapping
            && self.target == next.target;
        for (index, command) in scene.commands().iter().enumerate() {
            validate_command_gradients(scene, command)?;
            let cmd_target = if plan.has_layers() {
                plan.command_targets[index]
            } else {
                layers::CommandTarget::Draw {
                    pass_id: 0,
                    placement: root_target,
                }
            };
            let unpainted = match (command, mapping.as_ref()) {
                (DrawCommand::DrawVector { paint, .. }, Some(mapping)) => {
                    super::geometry::gradient_draws_nothing(scene, *paint, mapping)
                }
                _ => false,
            };
            // Whether the frame before accepted this very command.
            let unchanged = |vector: Option<&pert_ui_scene::VectorGeometry>| {
                same_frame
                    && self.commands.get(index) == Some(command)
                    && self.vectors.get(index).map(Option::as_ref) == Some(vector)
                    && self
                        .chunks
                        .get(index)
                        .is_some_and(|c| c.unpainted == unpainted)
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
                        unpainted,
                    });
                    continue;
                }
                layers::CommandTarget::Push
                | layers::CommandTarget::PopSkipped
                | layers::CommandTarget::Skip => {
                    // An invisible command is refused like a visible one, as
                    // the CPU renderer does; what it encodes is dropped. An
                    // unchanged one was accepted in the frame before.
                    let vector = match (cmd_target, command) {
                        (layers::CommandTarget::Skip, DrawCommand::DrawVector { vector, .. }) => {
                            scene.vector(*vector)
                        }
                        _ => None,
                    };
                    if matches!(cmd_target, layers::CommandTarget::Skip) && !unchanged(vector) {
                        batches.clear();
                        fresh.clear();
                        fresh_shadows.clear();
                        dropped.clear();
                        geometry_commands(
                            scene,
                            std::slice::from_ref(command),
                            mapping.as_ref(),
                            root_target,
                            &mut dropped,
                            &mut fresh,
                            &mut fresh_shadows,
                            &mut batches,
                            &mut None,
                        )?;
                    }
                    next.commands.push(*command);
                    next.vectors.push(vector.cloned());
                    next.chunks.push(Chunk {
                        bytes: next.bytes.len()..next.bytes.len(),
                        records: next.records.len()..next.records.len(),
                        shadow_records: next.shadow_records.len()..next.shadow_records.len(),
                        batches: [None, None],
                        stroke: None,
                        target: root_target,
                        skipped: true,
                        unpainted,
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
            let chunk = if unchanged(vector)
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
                    unpainted,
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

/// Uploads the changed byte range of `after` relative to `before` into `slot`,
/// growing the GPU buffer geometrically up to `max` when needed. Returns
/// `(replaced, uploaded_bytes)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn upload_retained_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<wgpu::Buffer>,
    label: &str,
    usage: wgpu::BufferUsages,
    before: &[u8],
    after: &[u8],
    max: u64,
) -> (bool, usize) {
    if after.is_empty() {
        return (false, 0);
    }
    let mut upload = changed_bytes(before, after);
    let required = after.len() as u64;
    let replaced = slot.as_ref().is_none_or(|buffer| buffer.size() < required);
    if replaced {
        let capacity = required
            .checked_next_power_of_two()
            .unwrap_or(required)
            .min(max)
            .max(required);
        upload = 0..after.len();
        *slot = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: capacity,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
    let uploaded = upload.len();
    if let Some(buffer) = slot.as_ref()
        && !upload.is_empty()
    {
        queue.write_buffer(buffer, upload.start as u64, &after[upload]);
    }
    (replaced, uploaded)
}

/// Uploads the changed part of a storage record buffer, growing it
/// geometrically and rebuilding its bind group whenever replaced.
#[allow(clippy::too_many_arguments)]
pub(crate) fn upload_storage_binding(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<(wgpu::Buffer, wgpu::BindGroup)>,
    label: &str,
    before: &[u8],
    after: &[u8],
    budget: u64,
    bind: impl FnOnce(&wgpu::Device, &wgpu::Buffer) -> wgpu::BindGroup,
) {
    if after.is_empty() {
        return;
    }
    let (mut buf, binding) = match slot.take() {
        Some((buf, binding)) => (Some(buf), Some(binding)),
        None => (None, None),
    };
    let (replaced, _) = upload_retained_buffer(
        device,
        queue,
        &mut buf,
        label,
        wgpu::BufferUsages::STORAGE,
        before,
        after,
        budget,
    );
    if let Some(buf) = buf {
        let binding = match binding {
            Some(bg) if !replaced => bg,
            _ => bind(device, &buf),
        };
        *slot = Some((buf, binding));
    }
}

#[cfg(test)]
mod tests;
