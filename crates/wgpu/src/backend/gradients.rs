//! The side buffer bound only for shapes with spatial paint.
use super::{retained::upload_retained_buffer, wgpu};
use crate::RenderError;
use pert_ui_scene::LimitError;
use pert_ui_scene::{FrameMapping, Gradient, GradientExtend, GradientGeometry, GradientSpace};

#[derive(Default)]
struct Storage {
    buffer: Option<wgpu::Buffer>,
    previous: Vec<u8>,
    #[cfg(test)]
    uploaded: usize,
}

impl Storage {
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: Vec<u8>,
        max: u64,
    ) -> bool {
        let (allocate, uploaded) = upload_retained_buffer(
            device,
            queue,
            &mut self.buffer,
            "gradient storage",
            wgpu::BufferUsages::STORAGE,
            &self.previous,
            &bytes,
            max,
        );
        #[cfg(test)]
        {
            self.uploaded = uploaded;
        }
        let _ = uploaded;
        self.previous = bytes;
        allocate
    }
}
#[derive(Default)]
pub(crate) struct Table {
    binding: Option<wgpu::BindGroup>,
    paints: Storage,
    ramps: Storage,
    offsets: Option<wgpu::Buffer>,
    previous_shifts: Vec<[f32; 2]>,
    offset_stride: u32,
}
impl Table {
    pub(super) fn offset_stride(&self) -> u32 {
        self.offset_stride
    }
    pub(super) fn shifts_changed(&self, shifts: &[[f32; 2]]) -> bool {
        let effective = if shifts.is_empty() {
            &[[0.0f32, 0.0]][..]
        } else {
            shifts
        };
        self.binding.is_some() && self.previous_shifts.as_slice() != effective
    }
    /// Updates only the dynamic `layer_offset` uniform buffer when gradient
    /// definitions and viewport mapping are unchanged across frames.
    pub(super) fn update_shifts(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        layout: &wgpu::BindGroupLayout,
        layer_shifts: &[[f32; 2]],
    ) -> Result<(), RenderError> {
        if self.binding.is_none() {
            return Ok(());
        }
        let shifts = if layer_shifts.is_empty() {
            &[[0.0f32, 0.0]][..]
        } else {
            layer_shifts
        };
        let offsets_reallocated = self.write_shifts(device, queue, shifts)?;
        if offsets_reallocated
            && let (Some(paints), Some(ramps), Some(offsets)) =
                (&self.paints.buffer, &self.ramps.buffer, &self.offsets)
        {
            self.binding = Some(Self::create_bind_group(
                device, layout, paints, ramps, offsets,
            ));
        }
        Ok(())
    }
    fn write_shifts(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shifts: &[[f32; 2]],
    ) -> Result<bool, RenderError> {
        let limits = device.limits();
        let stride = limits.min_uniform_buffer_offset_alignment.max(16);
        let needed_offsets =
            check_shift_buffer_bytes(shifts.len(), stride, limits.max_buffer_size)?;
        let offsets_reallocated = self
            .offsets
            .as_ref()
            .is_none_or(|b| b.size() < needed_offsets)
            || self.offset_stride != stride;
        if offsets_reallocated {
            let cap = needed_offsets
                .checked_next_power_of_two()
                .map_or(limits.max_buffer_size, |pow2| {
                    pow2.min(limits.max_buffer_size)
                })
                .max(needed_offsets)
                .max(u64::from(stride));
            self.offsets = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gradient layer offsets"),
                size: cap,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.offset_stride = stride;
        }
        if (offsets_reallocated || self.previous_shifts.as_slice() != shifts)
            && let Some(buffer) = &self.offsets
        {
            let mut bytes = vec![0u8; shifts.len() * stride as usize];
            for (i, [sx, sy]) in shifts.iter().enumerate() {
                let base = i * stride as usize;
                bytes[base..base + 4].copy_from_slice(&sx.to_le_bytes());
                bytes[base + 4..base + 8].copy_from_slice(&sy.to_le_bytes());
            }
            queue.write_buffer(buffer, 0, &bytes);
            self.previous_shifts.clear();
            self.previous_shifts.extend_from_slice(shifts);
        }
        Ok(offsets_reallocated)
    }
    fn create_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        paints: &wgpu::Buffer,
        ramps: &wgpu::Buffer,
        offsets: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gradient paints"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: paints.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: ramps.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: offsets,
                        offset: 0,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        })
    }
    pub(crate) fn prepare(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        layout: &wgpu::BindGroupLayout,
        gradients: &[Gradient],
        mapping: Option<&FrameMapping>,
        layer_shifts: &[[f32; 2]],
        max: u64,
    ) -> Result<(), RenderError> {
        let Some(mapping) = mapping.filter(|_| !gradients.is_empty()) else {
            *self = Self::default();
            return Ok(());
        };
        let mut paints = Vec::new();
        let mut ramps = Vec::new();
        let mut indices = std::collections::HashMap::<u64, Vec<(&Gradient, u32)>>::new();
        for gradient in gradients {
            let mapping = gradient
                .prepare_paint(mapping)
                .map_err(pert_ui_scene::SceneError::from)?;
            let entries = indices.entry(gradient.ramp_key()).or_default();
            let first = if let Some((_, first)) = entries
                .iter()
                .find(|(g, _)| g.space() == gradient.space() && g.stops() == gradient.stops())
            {
                *first
            } else {
                let first = u32::try_from(ramps.len() / 48).map_err(|_| LimitError::VertexCount)?;
                for ((offset, color), components) in
                    gradient.stops().iter().zip(gradient.components())
                {
                    for value in [*components, color.channels(), [*offset, 0., 0., 0.]]
                        .into_iter()
                        .flatten()
                    {
                        ramps.extend(value.to_le_bytes());
                    }
                }
                entries.push((gradient, first));
                first
            };
            let (coefficients, parameters, count) = match mapping {
                pert_ui_scene::PreparedPaint::Gradient(params) => (
                    params.coefficients(),
                    params.parameters(),
                    gradient.stops().len() as u32,
                ),
                pert_ui_scene::PreparedPaint::Solid(color) => (color.channels(), [0.; 4], 0),
            };
            paints.extend(
                coefficients
                    .into_iter()
                    .chain(parameters)
                    .flat_map(f32::to_le_bytes),
            );
            let space: u32 = match gradient.space() {
                GradientSpace::Oklab => 0,
                GradientSpace::Linear => 1,
                GradientSpace::Srgb => 2,
            };
            let kind: u32 = match gradient.geometry() {
                GradientGeometry::Linear { .. } => 0,
                GradientGeometry::Radial { .. } => 1,
                GradientGeometry::Sweep { .. } => 2,
                _ => {
                    return Err(RenderError::UnsupportedGraphics(
                        "unsupported gradient geometry".into(),
                    ));
                }
            };
            let extend = match gradient.extend() {
                GradientExtend::Pad => 0,
                GradientExtend::Repeat => 1,
                GradientExtend::Reflect => 2,
            };
            paints.extend(
                [count, space | (kind << 2), extend, first]
                    .into_iter()
                    .flat_map(u32::to_le_bytes),
            );
        }
        for bytes in [&paints, &ramps] {
            if bytes.len() as u64 > max {
                return Err(LimitError::GradientRecords {
                    bytes: bytes.len() as u64,
                    max,
                }
                .into());
            }
        }
        let shifts = if layer_shifts.is_empty() {
            &[[0.0f32, 0.0]][..]
        } else {
            layer_shifts
        };
        // Validate shift uniform buffer size before mutating GPU storage buffers.
        let limits = device.limits();
        let stride = limits.min_uniform_buffer_offset_alignment.max(16);
        check_shift_buffer_bytes(shifts.len(), stride, limits.max_buffer_size)?;
        let paints_changed = self.paints.upload(device, queue, paints, max);
        let ramps_changed = self.ramps.upload(device, queue, ramps, max);
        let offsets_reallocated = self.write_shifts(device, queue, shifts)?;
        if (paints_changed || ramps_changed || offsets_reallocated || self.binding.is_none())
            && let (Some(paints), Some(ramps), Some(offsets)) =
                (&self.paints.buffer, &self.ramps.buffer, &self.offsets)
        {
            self.binding = Some(Self::create_bind_group(
                device, layout, paints, ramps, offsets,
            ));
        }
        Ok(())
    }
    #[cfg(all(test, feature = "surface"))]
    #[allow(dead_code)]
    pub(crate) fn record_sizes(&self) -> (usize, usize) {
        (self.paints.previous.len(), self.ramps.previous.len())
    }
    #[cfg(all(test, feature = "surface"))]
    #[allow(dead_code)]
    pub(crate) fn uploaded(&self) -> (usize, usize) {
        (self.paints.uploaded, self.ramps.uploaded)
    }
    pub(super) fn binding(&self) -> Result<&wgpu::BindGroup, RenderError> {
        self.binding
            .as_ref()
            .ok_or_else(|| RenderError::Graphics("gradient records are missing".into()))
    }
}

pub(crate) fn check_shift_buffer_bytes(
    shift_count: usize,
    stride: u32,
    max_buffer_size: u64,
) -> Result<u64, RenderError> {
    let bytes = (shift_count as u64).saturating_mul(u64::from(stride));
    if bytes > max_buffer_size {
        return Err(LimitError::GradientRecords {
            bytes,
            max: max_buffer_size,
        }
        .into());
    }
    Ok(bytes)
}
