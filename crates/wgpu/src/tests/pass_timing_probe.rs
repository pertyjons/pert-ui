//! Native measurement of where the scene pass's GPU time goes, by kind of
//! batch, with GPU timestamp queries.
//!
//! Test evidence only: it locates cost before renderer work is tried and sets
//! no pass/fail performance threshold. The workload is the gallery's zoom
//! workload rebuilt from the same built-in controls: sixty-four cards of a
//! heading, a checkbox, a labeled text field and a button in a `ZoomView`,
//! shown at several view scales.
//!
//! The pass's begin and end timestamps bound the GPU's own execution of the
//! scene pass, so neither encoding, submission nor a read-back is in the
//! time. Batches of different kinds interleave in drawing order inside that
//! one pass, so a kind's share is measured by leaving batches out: `without`
//! is the whole pass less the pass with that kind left out (what the kind
//! adds to the frame), and `alone` is the pass with only that kind, less the
//! pass with no batch at all (the clear and the pass's fixed cost). The two
//! differ where kinds overlap or share state changes; neither is a sum that
//! must add up to the whole.
//!
//! `grouped` draws every batch of the frame, but kind by kind instead of in
//! drawing order. Where items of different kinds overlap that picture is
//! wrong, so it is a measurement only: the same draw calls and nearly the
//! same pixels with far fewer changes of kind. It shows what the alternation
//! of kinds costs. It does not show what merging draws would save: every
//! batch is still a draw call of its own with its own state calls, plain
//! and gradient shapes count as one kind although they are two pipelines,
//! and text batches keep their order, so their mask bindings still change.
use super::*;
use crate::{Notice, backend31::imp::pipelines::PassState};
use pert_ui_scene::PhysicalExtent;
use pert_ui_widgets::{
    Button, Checkbox, ColorRole, Column, Container, Element, Label, Length, Point, Runtime,
    TextField, TextStyle, ViewScale, ViewTransform, Viewport, ZoomController, ZoomView,
};
use std::sync::Arc;
use std::time::Duration;
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{Window, WindowId},
};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 640;
const WARMUP: usize = 20;
const ROUNDS: usize = 200;
const COLUMNS: usize = 8;
const ROWS: usize = 8;

/// The kinds of batch the scene pass draws, as the probe groups them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Fill,
    Shape,
    Shadow,
    Stroke,
    Mask,
    Text,
    Image,
}
impl Kind {
    const ALL: [Self; 7] = [
        Self::Fill,
        Self::Shape,
        Self::Shadow,
        Self::Stroke,
        Self::Mask,
        Self::Text,
        Self::Image,
    ];
    const fn of(source: Source) -> Self {
        match source {
            Source::Fill => Self::Fill,
            Source::Shape | Source::GradientShape => Self::Shape,
            Source::Shadow => Self::Shadow,
            Source::Stroke(_) | Source::GradientStroke(_) => Self::Stroke,
            Source::Mask { variant, .. } => match variant.blend {
                pert_ui_scene::MaskBlend::Text => Self::Text,
                _ => Self::Mask,
            },
            Source::Image { .. } | Source::ExternalTexture { .. } | Source::Layer(_) => Self::Image,
        }
    }
}

/// Which batches one timed pass draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selection {
    All,
    /// Every batch, kind by kind instead of in drawing order.
    Grouped,
    None,
    Without(Kind),
    Only(Kind),
}
impl Selection {
    fn draws(self, kind: Kind) -> bool {
        match self {
            Self::All | Self::Grouped => true,
            Self::None => false,
            Self::Without(left_out) => kind != left_out,
            Self::Only(only) => kind == only,
        }
    }
}

fn median(samples: &mut [f64]) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

/// The timestamp queries of one pass and the buffers their values are read
/// back through.
struct Timer {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    read: wgpu::Buffer,
    /// Nanoseconds per timestamp tick.
    period: f64,
}
impl Timer {
    const BYTES: u64 = 2 * size_of::<u64>() as u64;

    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: Self::BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass timing probe"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolved: buffer(
                "pass timing probe resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buffer(
                "pass timing probe read",
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            period: f64::from(queue.get_timestamp_period()),
        }
    }
}

impl Renderer {
    /// Draws the prepared scene's selected batches in one pass and returns
    /// the GPU time between the pass's begin and end, in milliseconds.
    fn timed_pass(
        &mut self,
        view: &wgpu::TextureView,
        timer: &Timer,
        selection: Selection,
    ) -> Result<f64, Box<dyn std::error::Error>> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        // The strokes' coverage has passes of its own before the scene's, as
        // in a frame; they are outside the timed pass.
        self.scene_renderer.atlas.encode(
            &mut encoder,
            &self.scene_renderer.pipelines.strokes,
            &self.scene_renderer.encoded.strokes,
        )?;
        let clear = crate::backend31::imp::scene_renderer::clear_color(
            self.scene_renderer.background(),
            crate::target::ClearKind::Premultiplied,
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pass timing probe scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                    query_set: &timer.queries,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
                ..Default::default()
            });
            if let Some(vertices) = &self.scene_renderer.vertices {
                pass.set_vertex_buffer(0, vertices.slice(..));
            }
            let mut state = PassState::default();
            if selection == Selection::Grouped {
                for kind in Kind::ALL {
                    for batch in &self.scene_renderer.encoded.batches {
                        if Kind::of(batch.source) == kind {
                            self.scene_renderer
                                .draw_batch(&mut pass, &mut state, batch, 0)?;
                        }
                    }
                }
            } else {
                for batch in &self.scene_renderer.encoded.batches {
                    if selection.draws(Kind::of(batch.source)) {
                        self.scene_renderer
                            .draw_batch(&mut pass, &mut state, batch, 0)?;
                    }
                }
            }
        }
        encoder.resolve_query_set(&timer.queries, 0..2, &timer.resolved, 0);
        encoder.copy_buffer_to_buffer(&timer.resolved, 0, &timer.read, 0, Timer::BYTES);
        let submission = self.queue.submit([encoder.finish()]);
        if submission.is_none() {
            return Err("pass timing probe submission failed validation".into());
        }
        self.scene_renderer.mark_current_submitted();
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        timer
            .read
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        self.device.poll(wgpu::PollType::Wait {
            submission_index: submission,
            timeout: Some(Duration::from_secs(5)),
        })?;
        receive.recv_timeout(Duration::from_secs(5))??;
        let ticks = {
            let bytes = timer.read.slice(..).get_mapped_range()?;
            let tick = |index: usize| {
                let mut value = [0; 8];
                value.copy_from_slice(&bytes[index * 8..][..8]);
                u64::from_le_bytes(value)
            };
            tick(1).checked_sub(tick(0))
        };
        timer.read.unmap();
        let ticks = ticks.ok_or("the pass's end timestamp precedes its beginning")?;
        Ok(ticks as f64 * timer.period / 1e6)
    }

    fn measure_pass_shares(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if self.extent != Some(PhysicalExtent::new(WIDTH, HEIGHT)) {
            return Err(format!(
                "pass timing probe needs a {WIDTH}x{HEIGHT} physical surface, got {:?}",
                self.extent
            )
            .into());
        }
        if !self
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            return Err("this adapter has no timestamp queries".into());
        }
        let timer = Timer::new(&self.device, &self.queue);
        if timer.period <= 0.0 {
            return Err("this adapter reports no timestamp period".into());
        }
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pass timing probe target"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = target.create_view(&Default::default());

        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(WIDTH as f32, HEIGHT as f32, 1.0)?)?;
        let status = ui.signal(String::new());
        let mut cards = Vec::new();
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let index = row * COLUMNS + column;
                let origin = Point::new(40.0 + 280.0 * column as f32, 40.0 + 200.0 * row as f32)?;
                cards.push((origin, card(&ui, index, &status)));
            }
        }
        let zoom = ZoomController::new(&ui);
        ui.mount_tree(Element::new(
            "canvas",
            ZoomView::new(cards).controller(&zoom),
        ))?;
        let info = self.adapter.get_info();
        // `pert-ui-native-checks` finds the adapter by this `Hardware: ` prefix.
        println!("Hardware: {info:?}");
        println!(
            "Pass timing probe: {} cards in a zoom view, {WIDTH}x{HEIGHT} at scale 1, median GPU time of the scene pass over {ROUNDS} rounds after {WARMUP} warm-up rounds, every selection once per round; timestamp period {} ns. `without` = whole pass less the pass with the kind left out; `alone` = the pass with only the kind less the empty pass.",
            COLUMNS * ROWS,
            timer.period
        );
        let mut now = Duration::ZERO;
        for scale in [1.0, 2.0, 0.5, 0.25] {
            zoom.set(ViewTransform::new(
                ViewScale::new(scale)?,
                Point::new(0.0, 0.0)?,
            ))?;
            now += Duration::from_secs(1);
            // A second flush settles a view whose preparation was deferred.
            ui.flush(now)?;
            now += Duration::from_secs(1);
            ui.flush(now)?;
            self.prepare_scene(ui.paint()?)?;
            let kinds: Vec<Kind> = Kind::ALL
                .into_iter()
                .filter(|kind| {
                    self.scene_renderer
                        .encoded
                        .batches
                        .iter()
                        .any(|b| Kind::of(b.source) == *kind)
                })
                .collect();
            let mut selections = vec![Selection::All, Selection::None, Selection::Grouped];
            for kind in &kinds {
                selections.push(Selection::Without(*kind));
                selections.push(Selection::Only(*kind));
            }
            let mut samples = vec![Vec::with_capacity(ROUNDS); selections.len()];
            for round in 0..WARMUP + ROUNDS {
                for (selection, samples) in selections.iter().zip(&mut samples) {
                    let time = self.timed_pass(&view, &timer, *selection)?;
                    if round >= WARMUP {
                        samples.push(time);
                    }
                }
            }
            let medians: Vec<f64> = samples.iter_mut().map(|s| median(s)).collect();
            let of = |selection: Selection| {
                selections
                    .iter()
                    .position(|s| *s == selection)
                    .map(|index| medians[index])
                    .ok_or("a selection was not measured")
            };
            let (all, none) = (of(Selection::All)?, of(Selection::None)?);
            let grouped = of(Selection::Grouped)?;
            let changes = self
                .scene_renderer
                .encoded
                .batches
                .windows(2)
                .filter(|pair| Kind::of(pair[0].source) != Kind::of(pair[1].source))
                .count();
            println!(
                "Pass timing at view scale {scale}: {} batches, {changes} changes of kind; whole pass {all:.4} ms, grouped by kind {grouped:.4} ms, empty pass {none:.4} ms",
                self.scene_renderer.encoded.batches.len()
            );
            for kind in kinds {
                let batches = self
                    .scene_renderer
                    .encoded
                    .batches
                    .iter()
                    .filter(|b| Kind::of(b.source) == kind);
                let draws: u64 = batches
                    .clone()
                    .map(|b| u64::from(b.range.end - b.range.start))
                    .sum();
                let unit = if matches!(kind, Kind::Shape | Kind::Shadow) {
                    "records"
                } else {
                    "vertices"
                };
                let without = all - of(Selection::Without(kind))?;
                let alone = of(Selection::Only(kind))? - none;
                println!(
                    "Pass timing at view scale {scale}: {kind:?}: {} batches, {draws} {unit}; without {without:.4} ms ({:.0} % of the pass above empty), alone {alone:.4} ms",
                    batches.count(),
                    100.0 * without / (all - none).max(f64::MIN_POSITIVE),
                );
            }
        }
        Ok(())
    }
}

/// One card of the gallery's zoom workload.
fn card(ui: &Runtime, index: usize, status: &pert_ui_runtime::Signal<String>) -> Element {
    let title = format!("Module {index}");
    let enabled = ui.signal(true);
    let name = ui.signal(title.clone());
    let pressed = format!("{title}: pressed");
    let status = status.clone();
    Element::new(
        format!("card-{index}"),
        Container::new(Element::new(
            "rows",
            Column::new([
                Element::new("title", Label::new(title).style(TextStyle::Heading)),
                Element::new("enabled", Checkbox::new(enabled, "Enabled")),
                Element::new("name", TextField::new(name)).with_label("Name"),
                Element::new(
                    "press",
                    Button::new("Press", move |_| status.set(pressed.clone())),
                ),
            ]),
        ))
        .padding(Length::from(12))
        .background_role(ColorRole::Surface),
    )
}

struct Harness {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    error: Option<Box<dyn std::error::Error>>,
    proxy: winit::event_loop::EventLoopProxy<Notice>,
}
impl ApplicationHandler<Notice> for Harness {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let window = Arc::new(
                event_loop.create_window(
                    Window::default_attributes()
                        .with_title("pert-ui pass timing probe")
                        .with_inner_size(winit::dpi::PhysicalSize::new(WIDTH, HEIGHT)),
                )?,
            );
            let proxy = self.proxy.clone();
            self.renderer = Some(Renderer::new(
                window.clone(),
                PhysicalExtent::new(WIDTH, HEIGHT),
                move |notice| {
                    let _ = proxy.send_event(notice);
                },
            )?);
            window.request_redraw();
            self.window = Some(window);
            Ok(())
        })();
        if let Err(error) = result {
            self.error = Some(error);
            event_loop.exit();
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested)
            && let Some(renderer) = &mut self.renderer
        {
            if let Err(error) = renderer.measure_pass_shares() {
                self.error = Some(error);
            }
            event_loop.exit();
        }
    }
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Notice) {
        let (Notice::Error(message) | Notice::Lost(message)) = event;
        self.error = Some(RenderError::Graphics(message).into());
        event_loop.exit();
    }
}

/// Measures the scene pass's GPU time by kind of batch.
pub(super) fn pass_timing_probe() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = super::native_smoke::native_test_event_loop()?;
    let mut harness = Harness {
        window: None,
        renderer: None,
        error: None,
        proxy: event_loop.create_proxy(),
    };
    event_loop.run_app(&mut harness)?;
    match harness.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
