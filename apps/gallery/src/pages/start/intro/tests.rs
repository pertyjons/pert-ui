use super::*;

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
