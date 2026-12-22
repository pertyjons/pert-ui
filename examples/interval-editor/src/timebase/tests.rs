use super::*;

#[test]
fn ruler_spacing_and_page_boundaries() {
    for step in [SIXTEENTH, BEAT, BAR, 2 * BAR] {
        let origin = LENGTH - 4 * step;
        let axis = AxisMapping::new(origin as f64, 10.0 / step as f64).unwrap();
        let ticks: Vec<_> = marks(axis, 40.).into_iter().map(|mark| mark.tick).collect();
        assert_eq!(
            ticks,
            [origin, origin + step, origin + 2 * step, origin + 3 * step]
        );
    }
}

#[test]
fn snapping_rounds_to_the_nearest_position() {
    assert_eq!(Snap::Sixteenth.apply(119), 0);
    assert_eq!(Snap::Sixteenth.apply(120), 240);
    assert_eq!(Snap::Bar.apply(BAR + 1), BAR);
    assert_eq!(Snap::Off.apply(7), 7);
}

#[test]
fn steps_go_to_the_neighbouring_positions() {
    assert_eq!(Snap::Beat.beside(0.0, true), BEAT);
    assert_eq!(Snap::Beat.beside(BEAT as f64, true), 2 * BEAT);
    assert_eq!(Snap::Beat.beside(BEAT as f64, false), 0);
    assert_eq!(Snap::Beat.beside(BEAT as f64 + 0.5, false), BEAT);
    assert_eq!(Snap::Bar.beside(0.0, false), 0);
    assert_eq!(Snap::Off.beside(LENGTH as f64, true), LENGTH);
    assert_eq!(clock(BAR + 241), "002.1.2.001");
    assert_eq!(rate(120), 1920.0);
}

#[test]
fn lengths_are_named_like_notes() {
    let names = [2 * BAR, BAR, BEAT, BEAT / 2, 3 * SIXTEENTH, BAR + BEAT, 7].map(length);
    let expected = ["2 bars", "1 bar", "1/4", "1/8", "3/16", "5/4", "7 ticks"];
    assert_eq!(names, expected);
}

#[test]
fn marks_keep_their_distance_at_every_zoom() {
    for scale in [0.0005, 0.004, 0.03, 0.4] {
        let axis = AxisMapping::new(1234.5, scale).unwrap();
        let marks = marks(axis, 900.0);
        assert!(marks.len() <= 91, "{scale}: {}", marks.len());
        for pair in marks.windows(2) {
            assert!((pair[1].tick - pair[0].tick) as f64 * scale >= 10.0);
        }
        assert!(marks.iter().any(|mark| mark.label.is_some()));
    }
    assert_eq!(position(BAR + BEAT + SIXTEENTH), "2.2.2");
    assert_eq!(position(BAR + 1), "2.1.1+1");
}
