//! CPU encoding retention; unchanged command slots retain their encoded quad,
//! shape records or prepared stroke.
use super::{
    geometry::{
        Batch, Output, Source, VERTEX_BYTES, count, encode_command, gradient_draws_nothing,
        push_batch, validate_command_gradients,
    },
    layers, shadows, shapes, strokes, wgpu,
};
use crate::{RenderError, TargetSpec};
use pert_ui_scene::{DisplayList, DrawCommand, FrameMapping, LimitError, VectorGeometry, Viewport};
use std::{ops::Range, sync::Arc};

// One command as the frame accepted it, and what a later frame needs to tell
// whether it is still the same command.
struct Slot {
    command: DrawCommand,
    // The geometry of a stroke: a vector's ID is an index into its own scene,
    // so an equal command may name other geometry.
    vector: Option<VectorGeometry>,
    // Whether a stroke's gradient draws nothing, which its command does not tell.
    unpainted: bool,
    // `None` for a layer's own commands and for what lies in a skipped layer.
    chunk: Option<Chunk>,
}

// One command's encoding: where its vertices and its shape records lie in the
// frame's bytes and records, and their batches in draw order, counted from
// there (a rectangle's strips are records and its solid box a fill quad); or
// its prepared stroke, whose vertices and batch depend on where the frame
// places it.
#[derive(Clone)]
struct Chunk {
    bytes: Range<usize>,
    records: Range<usize>,
    shadow_records: Range<usize>,
    batches: [Option<Batch>; 2],
    stroke: Option<Arc<strokes::Encoded>>,
    target: layers::TargetPlacement,
}

impl Chunk {
    // The first vertex or record of what a batch of `source` counts.
    fn first(&self, source: Source) -> Result<u32, LimitError> {
        if source.counts_records() {
            count(self.records.start, shapes::RECORD_BYTES)
        } else if source.counts_shadows() {
            count(self.shadow_records.start, shadows::RECORD_BYTES)
        } else {
            count(self.bytes.start, VERTEX_BYTES)
        }
    }
}

// Buffers that encoding one command after another reuses. A command's records
// are held here until they are within the budget.
#[derive(Default)]
struct Scratch {
    // Vertices of invisible commands, encoded only to validate them.
    dropped: Vec<u8>,
    records: Vec<u8>,
    shadow_records: Vec<u8>,
    batches: Vec<Batch>,
}

impl Scratch {
    fn clear(&mut self) {
        self.dropped.clear();
        self.records.clear();
        self.shadow_records.clear();
        self.batches.clear();
    }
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

#[derive(Default)]
pub(crate) struct RetainedGeometry {
    viewport: Option<Viewport>,
    // Shape records are in frame pixels, so a slot is reused only for the
    // same mapping onto the same physical extent.
    mapping: Option<FrameMapping>,
    // Root attachment placement; changing attachment size or origin invalidates
    // baked NDC and offsets even when `mapping` is unchanged.
    target: Option<TargetSpec>,
    // One for each command.
    slots: Vec<Slot>,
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
        mapping: Option<FrameMapping>,
        record_budget: u64,
    ) -> Result<Self, RenderError> {
        let extent = mapping.map_or(pert_ui_scene::PhysicalExtent::new(0, 0), |m| {
            pert_ui_scene::PhysicalExtent::new(m.frame_width(), m.frame_height())
        });
        let target = TargetSpec::full(extent);
        let root_target = layers::TargetPlacement::from_target(target);
        let plan = layers::plan(scene, mapping.as_ref(), root_target, u32::MAX)?;
        self.prepare_with_layers(scene, mapping, target, &plan, record_budget)
    }
    /// Test helper: builds a layer plan and encodes `scene` for `target`.
    #[cfg(test)]
    pub(super) fn prepare_for_target(
        &self,
        scene: &DisplayList,
        target: TargetSpec,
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
        mapping: Option<FrameMapping>,
        target: TargetSpec,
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
            slots: Vec::with_capacity(scene.commands().len()),
            max_layer_depth: plan.max_depth,
            ..Default::default()
        };
        let Some(mapping) = mapping else {
            return Ok(next);
        };
        let root_target = layers::TargetPlacement::from_target(target);
        let mut pass_batches: Vec<Vec<Batch>> = vec![Vec::new(); plan.layers.len() + 1];
        let mut scratch = Scratch::default();
        let same_frame = self.viewport == next.viewport
            && self.mapping == next.mapping
            && self.target == next.target;
        for (index, command) in scene.commands().iter().enumerate() {
            validate_command_gradients(scene, command)?;
            let (vector, unpainted) = match *command {
                DrawCommand::DrawVector { vector, paint, .. } => (
                    scene.vector(vector),
                    gradient_draws_nothing(scene, paint, &mapping),
                ),
                _ => (None, false),
            };
            // The slot of the frame before, if it accepted this very command.
            let unchanged = self.slots.get(index).filter(|slot| {
                same_frame
                    && slot.command == *command
                    && slot.vector.as_ref() == vector
                    && slot.unpainted == unpainted
            });
            let command_target = if plan.has_layers() {
                plan.command_targets[index]
            } else {
                layers::CommandTarget::Draw {
                    pass_id: 0,
                    placement: root_target,
                }
            };
            let chunk = match command_target {
                layers::CommandTarget::Draw { pass_id, placement } => {
                    let kept = unchanged
                        .and_then(|slot| slot.chunk.as_ref())
                        .filter(|chunk| chunk.target == placement);
                    let chunk = match kept {
                        Some(chunk) => next.keep(self, chunk, record_budget)?,
                        None => next.encode(
                            scene,
                            command,
                            &mapping,
                            placement,
                            record_budget,
                            &mut scratch,
                        )?,
                    };
                    next.place(&chunk, record_budget, &mut pass_batches[pass_id])?;
                    Some(chunk)
                }
                layers::CommandTarget::PopVisible { layer_index } => {
                    let layer = &plan.layers[layer_index];
                    let start = count(next.layer_records.len(), layers::RECORD_BYTES)?;
                    append_records(
                        &mut next.layer_records,
                        &layer.record,
                        layers::check_records,
                        record_budget,
                    )?;
                    let end = start.checked_add(1).ok_or(LimitError::VertexCount)?;
                    push_batch(
                        &mut pass_batches[layer.parent_pass_id],
                        Batch {
                            range: start..end,
                            source: Source::Layer(layer.page_id),
                        },
                    );
                    None
                }
                layers::CommandTarget::Skip => {
                    // An invisible command is refused like a visible one, as
                    // the CPU renderer does; what it encodes is dropped. An
                    // unchanged one was accepted in the frame before.
                    if unchanged.is_none() {
                        scratch.clear();
                        encode_command(
                            scene,
                            command,
                            &mapping,
                            root_target,
                            Output {
                                bytes: &mut scratch.dropped,
                                records: &mut scratch.records,
                                shadow_records: &mut scratch.shadow_records,
                                batches: &mut scratch.batches,
                            },
                        )?;
                    }
                    None
                }
                layers::CommandTarget::Push | layers::CommandTarget::PopSkipped => None,
            };
            next.slots.push(Slot {
                command: *command,
                vector: vector.cloned(),
                unpainted,
                chunk,
            });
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

    // Appends what `before` encoded for `chunk`'s command.
    fn keep(
        &mut self,
        before: &Self,
        chunk: &Chunk,
        record_budget: u64,
    ) -> Result<Chunk, RenderError> {
        let bytes = self.bytes.len();
        self.bytes
            .extend_from_slice(&before.bytes[chunk.bytes.clone()]);
        let records = append_records(
            &mut self.records,
            &before.records[chunk.records.clone()],
            shapes::check_records,
            record_budget,
        )?;
        let shadow_records = append_records(
            &mut self.shadow_records,
            &before.shadow_records[chunk.shadow_records.clone()],
            shadows::check_records,
            record_budget,
        )?;
        Ok(Chunk {
            bytes: bytes..self.bytes.len(),
            records,
            shadow_records,
            ..chunk.clone()
        })
    }

    // Encodes `command` for `target` and appends the result.
    fn encode(
        &mut self,
        scene: &DisplayList,
        command: &DrawCommand,
        mapping: &FrameMapping,
        target: layers::TargetPlacement,
        record_budget: u64,
        scratch: &mut Scratch,
    ) -> Result<Chunk, RenderError> {
        #[cfg(test)]
        {
            self.encoded_commands += 1;
        }
        scratch.clear();
        let bytes = self.bytes.len();
        let stroke = encode_command(
            scene,
            command,
            mapping,
            target,
            Output {
                bytes: &mut self.bytes,
                records: &mut scratch.records,
                shadow_records: &mut scratch.shadow_records,
                batches: &mut scratch.batches,
            },
        )?;
        let records = append_records(
            &mut self.records,
            &scratch.records,
            shapes::check_records,
            record_budget,
        )?;
        let shadow_records = append_records(
            &mut self.shadow_records,
            &scratch.shadow_records,
            shadows::check_records,
            record_budget,
        )?;
        // A shape or shadow with a solid box has two batches, any other
        // command at most one.
        debug_assert!(scratch.batches.len() <= 2);
        let vertices = count(bytes, VERTEX_BYTES)?;
        let mut relative = scratch.batches.drain(..).map(|Batch { range, source }| {
            // The scratch records are this command's alone.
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
        Ok(Chunk {
            bytes: bytes..self.bytes.len(),
            records,
            shadow_records,
            batches: [relative.next(), relative.next()],
            stroke: stroke.map(Arc::new),
            target,
        })
    }

    // Appends `chunk`'s batches to those of its pass, and its stroke's quads
    // where the frame places it.
    fn place(
        &mut self,
        chunk: &Chunk,
        record_budget: u64,
        pass: &mut Vec<Batch>,
    ) -> Result<(), RenderError> {
        if let Some(stroke) = &chunk.stroke {
            let start = count(self.bytes.len(), VERTEX_BYTES)?;
            let (page, is_gradient) =
                self.strokes
                    .push(stroke, chunk.target, record_budget, &mut self.bytes)?;
            let range = start..count(self.bytes.len(), VERTEX_BYTES)?;
            let source = if is_gradient {
                Source::GradientStroke(page)
            } else {
                Source::Stroke(page)
            };
            if !range.is_empty() {
                push_batch(pass, Batch { range, source });
            }
        }
        for Batch { range, source } in chunk.batches.iter().flatten() {
            let first = chunk.first(*source)?;
            let start = first
                .checked_add(range.start)
                .ok_or(LimitError::VertexCount)?;
            let end = first
                .checked_add(range.end)
                .ok_or(LimitError::VertexCount)?;
            push_batch(
                pass,
                Batch {
                    range: start..end,
                    source: *source,
                },
            );
        }
        Ok(())
    }
}

// Appends `records` to `frame`'s unless `check` refuses what it would hold.
fn append_records(
    frame: &mut Vec<u8>,
    records: &[u8],
    check: fn(usize, u64) -> Result<(), LimitError>,
    budget: u64,
) -> Result<Range<usize>, LimitError> {
    let start = frame.len();
    check(start + records.len(), budget)?;
    frame.extend_from_slice(records);
    Ok(start..frame.len())
}

// Queue writes require 4-byte alignment. Deletion at the end needs no upload:
// draw ranges, not stale capacity, decide which vertices are visible.
pub(super) fn changed_bytes(before: &[u8], after: &[u8]) -> Range<usize> {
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
