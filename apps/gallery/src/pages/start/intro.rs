//! A pixel scroller wrapped around a horizontal, invisible cylinder.
use crate::pages::bitmap_font::glyph;
use pert_ui::{MotionPreference, component::*, prelude::*};
use std::{f32::consts::TAU, time::Duration};

const SKY_HEIGHT: usize = 96;
const WATER_HEIGHT: usize = 36;
const HEIGHT: usize = SKY_HEIGHT + WATER_HEIGHT;
const MESSAGE: &str = concat!(
    "  DeadZone presents pert-ui... ",
    "From a single slider to a whole studio, built in Rust. ",
    "Hook a knob up to a signal and watch the meters dance. ",
    "Draw your own controls with the same tools we use for ours. ",
    "One gallery, on the desktop and in your browser... ",
    "Thanx to Budwizer for testing on Mac! ",
    "Greetings to Sunbuzz, Icepic and Morpheus! ",
    "Keep the scene alive! ***",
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
    let channel = |x: u8, y: u8| (x as f32 * (1. - t) + y as f32 * t) as u8;
    [
        channel(a[0], b[0]),
        channel(a[1], b[1]),
        channel(a[2], b[2]),
    ]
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
    for (y, line) in pixels
        .chunks_exact_mut(width * 4)
        .take(SKY_HEIGHT)
        .enumerate()
    {
        let i = y / 24;
        let [r, g, b] = mix(sky[i], sky[i + 1], (y % 24) as f32 / 24.);
        line.as_chunks_mut::<4>().0.fill([r, g, b, 255]);
    }
    let mut dot = |x: usize, y: usize, rgb: Rgb| {
        if x < width && y < SKY_HEIGHT {
            let offset = 4 * (y * width + x);
            pixels[offset..offset + 3].copy_from_slice(&rgb);
        }
    };
    stars(width, time, &mut dot);
    scroll(width, time, still, &mut pixels);
    reflect(width, time, &mut pixels);
    pixels
}

// Amiga-style raster effect. Each water scanline samples the finished sky
// backwards, with wider ripples and less reflected light towards the viewer.
fn reflect(width: usize, time: f64, pixels: &mut [u8]) {
    let stride = width * 4;
    let (sky, water) = pixels.split_at_mut(SKY_HEIGHT * stride);
    let phase = (time % 8.) as f32 * TAU / 8.;
    for (row, line) in water.chunks_exact_mut(stride).enumerate() {
        let d = (row as f32 + 0.5) / WATER_HEIGHT as f32;
        let wave = (TAU * (8. * d - 2.5 * d * d) - 3. * phase).sin();
        let ripple = (TAU * 12. * d + 2. * phase).sin();
        let shift = ((1. + 6. * d) * (wave + 0.45 * ripple)).round() as isize;
        let y =
            ((1. - d) * (SKY_HEIGHT - 1) as f32 + 1.6 * wave).clamp(0., (SKY_HEIGHT - 1) as f32);
        let source = |row: usize| sky[row * stride..(row + 1) * stride].as_chunks::<4>().0;
        let upper = source(y.floor() as usize);
        let lower = source(y.ceil() as usize);
        let fraction = y.fract();
        let light = (0.78 - 0.52 * d) * (0.9 + 0.1 * ripple);
        let base = mix([20, 42, 87], [3, 5, 25], d.sqrt());
        let shade = |a: [u8; 4], b: [u8; 4]| {
            let [r, g, b] = mix([a[0], a[1], a[2]], [b[0], b[1], b[2]], fraction);
            [
                (base[0] as f32 + r as f32 * light * 0.75) as u8,
                (base[1] as f32 + g as f32 * light) as u8,
                (base[2] as f32 + b as f32 * light) as u8,
                255,
            ]
        };
        // Most pairs are the same two sky colours. Reuse the shaded pixel
        // until a star or letter breaks the run.
        let mut previous = (upper[0], lower[0]);
        let mut shaded = shade(previous.0, previous.1);
        for (x, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let i = x.saturating_add_signed(shift).min(width - 1);
            let pair = (upper[i], lower[i]);
            if pair != previous {
                shaded = shade(pair.0, pair.1);
                previous = pair;
            }
            *pixel = shaded;
        }
    }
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
            let y = random() % SKY_HEIGHT;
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
    // Every column uses the same strip angles and unlit chrome gradient.
    let edges: [_; 43] = std::array::from_fn(|i| ((i as f32 - 21.) / 29.).sin_cos());
    let colors: [_; 42] = std::array::from_fn(chrome_color);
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
        let (sin, cos) = angle.sin_cos();
        let reverse = sin < 0.;
        // Rotate the shared edge coordinates once per sampled boundary.
        let project = |edge: usize| {
            let (s, c) = edges[if reverse { 42 - edge } else { edge }];
            let height = sin * c + cos * s;
            let depth = cos * c - sin * s;
            (center + 29. * height, depth)
        };
        let mut samples = [([0_f32; 3], 0_f32); SKY_HEIGHT];
        let mut touched = std::ops::Range {
            start: SKY_HEIGHT,
            end: 0,
        };
        // Each bitmap row covers six strips. Skip the entire band when blank.
        for band in 0..7 {
            let mask = 1 << if reverse { 6 - band } else { band };
            let weight = f32::from(left & mask != 0) * (1. - fraction)
                + f32::from(right & mask != 0) * fraction;
            if weight == 0. {
                continue;
            }
            let start_edge = band * 6;
            let (mut y0, mut z0) = project(start_edge);
            for edge in start_edge + 1..=start_edge + 6 {
                let row = if reverse { 42 - edge } else { edge - 1 };
                let (y1, z1) = project(edge);
                let top = y0.min(y1);
                let bottom = y0.max(y1);
                let color = chrome(colors[row], (z0 + z1) * 0.5);
                let first = top as usize;
                let end = bottom.ceil() as usize;
                touched.start = touched.start.min(first);
                touched.end = touched.end.max(end);
                for (j, (rgb, coverage)) in samples[first..end].iter_mut().enumerate() {
                    let y = first + j;
                    let span = bottom.min(y as f32 + 1.) - top.max(y as f32);
                    let area = (span * weight).min(1. - *coverage);
                    rgb[0] += color[0] as f32 * area;
                    rgb[1] += color[1] as f32 * area;
                    rgb[2] += color[2] as f32 * area;
                    *coverage += area;
                }
                (y0, z0) = (y1, z1);
            }
        }
        for y in touched {
            let (rgb, coverage) = &samples[y];
            if *coverage > 0. {
                let i = 4 * (y * width + x);
                for c in 0..3 {
                    pixels[i + c] = (pixels[i + c] as f32 * (1. - coverage) + rgb[c]).round() as u8;
                }
            }
        }
    }
}

fn chrome_color(row: usize) -> Rgb {
    match row {
        0..=19 => mix([255, 255, 255], [33, 172, 255], row as f32 / 19.),
        20..=22 => [108, 94, 255],
        _ => mix([114, 52, 237], [255, 157, 236], (row - 23) as f32 / 18.),
    }
}

// Depth ranges from -1 on the far side to +1 directly facing the viewer.
fn chrome(color: Rgb, depth: f32) -> Rgb {
    mix([12, 8, 48], color, 0.63 + 0.37 * depth)
}

#[test]
fn every_chrome_band_darkens_continuously_around_the_tube() {
    for row in 0..42 {
        let mut previous = chrome(chrome_color(row), 1.);
        for depth in [0.5, 0., -0.5, -1.] {
            let next = chrome(chrome_color(row), depth);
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

#[test]
fn ripples_move_the_reflection_without_touching_the_sky() {
    // A bright band near the top should appear only in the lower half of the water.
    let mut pixels = vec![0; HEIGHT * 4];
    pixels[12 * 4..24 * 4].fill(255);
    let horizon = SKY_HEIGHT * 4;
    let sky = pixels[..horizon].to_vec();
    reflect(1, 0., &mut pixels);
    let first = pixels[horizon..].to_vec();
    let (near_horizon, foreground) = first.split_at(WATER_HEIGHT * 2);
    assert!(near_horizon.iter().step_by(4).all(|&r| r <= 20));
    assert!(foreground.iter().step_by(4).any(|&r| r > 20));
    reflect(1, 0.5, &mut pixels);
    assert_ne!(pixels[horizon..], first);
    assert_eq!(pixels[..horizon], sky);
}
