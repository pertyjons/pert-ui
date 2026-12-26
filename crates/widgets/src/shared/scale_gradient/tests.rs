use super::*;

fn at(place: f32) -> NormalizedValue {
    NormalizedValue::try_from(place).unwrap()
}

#[test]
fn stops_are_sorted_and_their_number_is_checked() {
    let gradient = ScaleGradient::new([
        (at(1.), ColorRole::Error),
        (at(0.), ColorRole::Primary),
        (at(0.), ColorRole::Success),
    ])
    .unwrap();
    let expected = [(at(0.), ColorRole::Success), (at(1.), ColorRole::Error)];
    assert_eq!(gradient.stops(), expected);
    let many = |count: usize| {
        ScaleGradient::new((0..count).map(|i| (at(i as f32 / 20.), ColorRole::Primary)))
    };
    assert_eq!(many(0), Err(GradientError::Stops));
    assert_eq!(many(1), Err(GradientError::Stops));
    assert!(many(2).is_ok() && many(ScaleGradient::MAX_STOPS).is_ok());
    let over = many(ScaleGradient::MAX_STOPS + 1);
    assert_eq!(over, Err(GradientError::Stops));
}

#[test]
fn sampled_colors_are_those_a_gradient_draws() {
    let (low, high) = (Color::from_srgb8(200, 30, 20, 255), Color::WHITE);
    let stops = [(0.2, low), (0.6, high.with_alpha(0.5).unwrap())];
    let near = |a: [f32; 4], b: [f32; 4]| (0..4).all(|i| (a[i] - b[i]).abs() < 0.01);
    let color = |place| color_at(&stops, place).unwrap().unwrap().channels();
    assert!(near(color(0.), low.channels()) && near(color(0.2), low.channels()));
    assert!(near(color(0.6), color(1.)) && (color(1.)[3] - 0.5).abs() < 1e-5);
    // A ramp over 101 pixels, whose pixel i has its center at i + 0.5.
    let ends = [Point::default(), Point::new(101., 0.).unwrap()];
    let ramp = Gradient::linear(ends[0], ends[1], stops).unwrap();
    let frame = FrameMapping::new(101, 1, Viewport::new(101., 1., 1.).unwrap()).unwrap();
    let mapping = ramp.prepare(&frame).unwrap();
    for x in [10, 25, 40, 50, 55, 90] {
        let [r, g, b, a] = ramp.sample(mapping, x, 0);
        let drawn = [r / a, g / a, b / a, a];
        let place = (x as f32 + 0.5) / 101.;
        assert!(near(color(place), drawn), "{x}: {drawn:?}");
    }
    assert_eq!(color_at(&[], 0.5).unwrap(), None);
}

#[test]
fn stops_next_to_each_other_can_be_sampled() {
    let (low, high) = (Color::from_srgb8(0, 0, 0, 255), Color::WHITE);
    let close = 0.5 + f32::EPSILON;
    let stops = [(0., low), (0.5, low), (close, high), (1., high)];
    for (place, expected) in [(0.25, 0.), (0.5, 0.), (close, 1.), (0.75, 1.)] {
        let color = color_at(&stops, place).unwrap().unwrap();
        assert!((color.channels()[0] - expected).abs() < 0.01, "{place}");
    }
}
