//! A pixel scroller wrapped around a horizontal, invisible cylinder.
use crate::pages::bitmap_font::glyph;
use pert_ui::{MotionPreference, component::*, prelude::*};
use std::{f32::consts::TAU, time::Duration};

const HEIGHT: usize = 96;
const MESSAGE: &str = concat!(
    "  DeadZone presents pert-ui... ",
    "From a single slider to a whole studio, built in Rust. ",
    "Hook a knob up to a signal and watch the meters dance. ",
    "Draw your own controls with the same tools we use for ours. ",
    "One gallery, on the desktop and in your browser... ",
    "Greetings to Sunbuzz and Icepic! ",
    "Thanx to Budwizer for testing on Mac! Keep the scene alive! ***",
);

pub(super) fn banner(ui: &Runtime) -> Result<Element, RuntimeError> {
    Ok(Element::new(
        "tube-scroll",
        Intro {
            motion: ui.ui_settings().motion_binding()?,
            last: None,
            elapsed: Duration::ZERO,
        },
    ))
}

struct Intro {
    motion: ReadSignal<MotionPreference>,
    last: Option<Duration>,
    elapsed: Duration,
}

impl Component for Intro {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if cx.read_paint(&self.motion)? == MotionPreference::Reduced {
            self.last = None;
            self.elapsed = Duration::ZERO;
        } else {
            let now = cx.now();
            if let Some(last) = self.last.replace(now) {
                self.elapsed += now.saturating_sub(last).min(Duration::from_millis(100));
            }
            cx.animate()?;
        }
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(640.), HEIGHT as f32)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let bounds = Rect::from_size(p.size());
        if bounds.width() < 1. || bounds.height() < 1. {
            return Ok(());
        }
        let width = bounds.width().ceil().min(4096.) as usize;
        let pixels = render(width, self.elapsed.as_secs_f64(), self.last.is_none());
        let image = RasterImage::from_srgba8(width as u32, HEIGHT as u32, pixels)?;
        p.with_shape_clip(bounds, Shape::rounded(Length::from(6)), |p| {
            p.draw_image(&image, bounds, ImageSampling::Linear);
            Ok(())
        })
    }
}

type Rgb = [u8; 3];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t) as u8)
}

fn render(width: usize, time: f64, still: bool) -> Vec<u8> {
    let mut pixels = vec![0; width * HEIGHT * 4];
    let sky = [
        [5, 5, 24],
        [21, 16, 68],
        [53, 32, 107],
        [16, 27, 70],
        [3, 4, 16],
    ];
    for (y, line) in pixels.chunks_exact_mut(width * 4).enumerate() {
        let i = y / 24;
        let [r, g, b] = mix(sky[i], sky[i + 1], (y % 24) as f32 / 24.);
        line.as_chunks_mut::<4>().0.fill([r, g, b, 255]);
    }
    let mut dot = |x: usize, y: usize, rgb: Rgb| {
        if x < width && y < HEIGHT {
            let offset = 4 * (y * width + x);
            pixels[offset..offset + 3].copy_from_slice(&rgb);
        }
    };
    stars(width, time, &mut dot);
    scroll(width, time, still, &mut pixels);
    pixels
}

fn stars(width: usize, time: f64, mut dot: impl FnMut(usize, usize, Rgb)) {
    // Replay the same star positions on every frame, moving each plane independently.
    let mut seed = 42u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as usize
    };
    for (speed, spacing, size, color) in [
        (12., 6, 1, [103, 119, 215]),
        (30., 12, 1, [172, 207, 255]),
        (65., 30, 2, [225, 237, 255]),
        (120., 80, 3, [255, 255, 255]),
    ] {
        for _ in 0..width.div_ceil(spacing) {
            let x = (random() as f64 + speed * time).rem_euclid(width as f64) as usize;
            let y = random() % HEIGHT;
            let pulse = 0.84 + 0.16 * (time * 2. + random() as f64).sin() as f32;
            let rgb = mix([0; 3], color, pulse);
            let next = (x + 1) % width;
            dot(x, y, rgb);
            if size > 1 {
                dot(next, y, rgb);
                dot(x, y + 1, rgb);
                dot(next, y + 1, rgb);
            }
            if size == 3 {
                let glow = mix([30, 23, 70], rgb, 0.5);
                dot((x + width - 1) % width, y, glow);
                dot((x + 2 * width - 2) % width, y, glow);
                dot(x, y + 2, glow);
                dot(x, y.saturating_sub(1), glow);
            }
        }
    }
}

fn scroll(width: usize, time: f64, still: bool, pixels: &mut [u8]) {
    let message = if still { "PERT-UI" } else { MESSAGE };
    let scale = if still { (width / 44).clamp(1, 6) } else { 6 };
    let pitch = 6 * scale;
    let period = pitch * message.len();
    let start = if still {
        width.saturating_sub(period - scale) / 2
    } else {
        0
    };
    let offset = (time * 85.).rem_euclid(period as f64);
    let fraction = offset.fract() as f32;
    let column = |u: usize| {
        let i = (u % pitch) / scale;
        if i == 5 {
            0
        } else {
            glyph(message.as_bytes()[u % period / pitch] as char)[i]
        }
    };
    let spin = (time % 6.) as f32 * TAU / 6.;
    for x in start..width {
        let u = x - start + offset as usize;
        if still && u >= period {
            break;
        }
        let left = column(u);
        let right = column(u + 1);
        if left | right == 0 {
            continue;
        }
        let center = 48. + 12. * (x as f32 * TAU / 480. + spin).sin();
        let phase = (x as f32 - 430.) * TAU / 1200. + spin;
        // Slow the twist on the near side to leave a broad readable face.
        let angle = if still { 0. } else { phase - 0.9 * phase.sin() };

        // Walk from the nearer edge so a fold only fills uncovered pixels.
        // Project both boundaries of each strip and integrate its area instead
        // of rounding the sine to a scanline. This also filters fractional travel.
        let reverse = angle.sin() < 0.;
        let project = |edge: usize| {
            let v = edge as f32 - 21.;
            let (height, depth) = (angle + if reverse { -v } else { v } / 29.).sin_cos();
            (center + 29. * height, depth)
        };
        let mut samples = [([0_f32; 3], 0_f32); HEIGHT];
        let (mut y0, mut z0) = project(0);
        for edge in 1..=42 {
            let row = if reverse { 42 - edge } else { edge - 1 };
            let mask = 1 << (row / 6);
            let weight = f32::from(left & mask != 0) * (1. - fraction)
                + f32::from(right & mask != 0) * fraction;
            let (y1, z1) = project(edge);
            if weight > 0. {
                let top = y0.min(y1);
                let bottom = y0.max(y1);
                let color = chrome(row, (z0 + z1) * 0.5);
                for (y, (rgb, coverage)) in samples
                    .iter_mut()
                    .enumerate()
                    .take(bottom.ceil() as usize)
                    .skip(top as usize)
                {
                    let span = bottom.min(y as f32 + 1.) - top.max(y as f32);
                    let area = (span * weight).min(1. - *coverage);
                    for (channel, value) in rgb.iter_mut().zip(color) {
                        *channel += value as f32 * area;
                    }
                    *coverage += area;
                }
            }
            (y0, z0) = (y1, z1);
        }
        for (y, (rgb, coverage)) in samples.iter().enumerate() {
            if *coverage > 0. {
                let i = 4 * (y * width + x);
                for (channel, value) in pixels[i..i + 3].iter_mut().zip(rgb) {
                    *channel = (*channel as f32 * (1. - coverage) + value).round() as u8;
                }
            }
        }
    }
}

// Depth ranges from -1 on the far side to +1 directly facing the viewer.
fn chrome(row: usize, depth: f32) -> Rgb {
    let color = match row {
        0..=19 => mix([255, 255, 255], [33, 172, 255], row as f32 / 19.),
        20..=22 => [108, 94, 255],
        _ => mix([114, 52, 237], [255, 157, 236], (row - 23) as f32 / 18.),
    };
    mix([12, 8, 48], color, 0.63 + 0.37 * depth)
}

#[test]
fn every_chrome_band_darkens_continuously_around_the_tube() {
    for row in 0..42 {
        let mut previous = chrome(row, 1.);
        for depth in [0.5, 0., -0.5, -1.] {
            let next = chrome(row, depth);
            assert!(next.into_iter().zip(previous).all(|(a, b)| a < b));
            previous = next;
        }
    }
}

#[test]
fn the_leading_edge_moves_by_fractions_of_a_pixel() {
    // The D enters the last column of the opening space over one pixel of travel.
    let brightness = |travel: f64| {
        let width = 72;
        let mut pixels = vec![0; width * HEIGHT * 4];
        scroll(width, travel / 85., false, &mut pixels);
        pixels
            .chunks_exact(width * 4)
            .map(|line| u32::from(line[(width - 1) * 4 + 2]))
            .sum::<u32>()
    };
    let full = brightness(1.);
    assert_eq!(brightness(0.), 0);
    assert!((0.45..0.55).contains(&(brightness(0.5) as f64 / full as f64)));
}

#[test]
fn star_layers_travel_right_and_wrap_without_changing_height() {
    let positions = |time| {
        let mut points = Vec::new();
        stars(960, time, |x, y, _| points.push((x, y)));
        points
    };
    let mut distances = std::collections::BTreeSet::new();
    for ((x, y), (next_x, next_y)) in positions(0.).into_iter().zip(positions(1.)) {
        assert_eq!(y, next_y);
        assert!(next_x < 960);
        distances.insert((next_x + 960 - x) % 960);
    }
    assert_eq!(distances, [12, 30, 65, 120].into());
}
