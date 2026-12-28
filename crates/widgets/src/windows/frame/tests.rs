use super::*;

fn size(width: f32, height: f32) -> Size {
    Size::new(width, height).unwrap()
}

#[test]
fn a_frame_stays_in_reach_of_its_parent() {
    let parent = Some(size(200.0, 100.0));
    let frame = size(120.0, 90.0);
    assert_eq!(reachable((30.0, 20.0), frame, parent), (30.0, 20.0));
    assert_eq!(reachable((-5.0, -5.0), frame, parent), (0.0, 0.0));
    assert_eq!(reachable((900.0, 900.0), frame, parent), (152.0, 52.0));
    // A smaller frame stays whole, and a parent too small holds it at its origin.
    assert_eq!(
        reachable((900.0, 900.0), size(10.0, 20.0), parent),
        (190.0, 80.0)
    );
    assert_eq!(
        reachable((9.0, 9.0), frame, Some(size(40.0, 0.0))),
        (0.0, 0.0)
    );
    assert_eq!(reachable((900.0, 900.0), frame, None), (900.0, 900.0));
}

#[test]
fn the_title_moves_a_frame_and_the_grip_resizes_it() {
    let frame = Rect::new(10.0, 20.0, 100.0, 80.0).unwrap();
    let limits = SizeLimits::at_least(size(60.0, 50.0));
    let shifted = |part: FramePart, by| part.shifted(frame, by, limits, None).unwrap().values();
    assert_eq!(
        shifted(FramePart::Title, (5.0, -30.0)),
        [15.0, 0.0, 100.0, 80.0]
    );
    assert_eq!(
        shifted(FramePart::Grip, (5.0, -60.0)),
        [10.0, 20.0, 105.0, 50.0]
    );
}
