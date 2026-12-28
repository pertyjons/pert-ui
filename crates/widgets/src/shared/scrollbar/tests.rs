use super::*;

fn bar(vertical: bool) -> ScrollbarGeometry {
    // A 100-pixel view over 400 pixels of content, scrolled to 150, inside
    // an area whose origin is not zero.
    let area = Rect::new(20.0, 10.0, 50.0, 100.0).unwrap();
    let area = if vertical {
        area
    } else {
        Rect::new(10.0, 20.0, 100.0, 50.0).unwrap()
    };
    geometry(
        ScrollbarMetrics::STANDARD,
        area,
        if vertical {
            Axis::Vertical
        } else {
            Axis::Horizontal
        },
        400.0,
        150.0,
        0.0,
    )
    .unwrap()
}

#[test]
fn a_press_on_the_thumb_keeps_its_position_and_a_track_press_centers_it() {
    for vertical in [true, false] {
        let bar = bar(vertical);
        let [x, y, w, h] = bar.thumb.values();
        let (start, length) = if vertical { (y, h) } else { (x, w) };
        let at = |along: f32| {
            if vertical {
                Point::new(x, along).unwrap()
            } else {
                Point::new(along, y).unwrap()
            }
        };
        assert_eq!(bar.grab(at(start + 3.0)).inset, 3.0);
        assert_eq!(bar.grab(at(start + length)).inset, length / 2.0);
        assert_eq!(bar.grab(at(start - 1.0)).inset, length / 2.0);
    }
}

#[test]
fn dragging_keeps_the_grabbed_point_under_the_pointer_and_clamps() {
    for vertical in [true, false] {
        let bar = bar(vertical);
        let [x, y, w, h] = bar.thumb.values();
        let (start, travel_start) = if vertical {
            (y, bar.track.y())
        } else {
            (x, bar.track.x())
        };
        let at = |along: f32| {
            if vertical {
                Point::new(x + w / 2.0, along).unwrap()
            } else {
                Point::new(along, y + h / 2.0).unwrap()
            }
        };
        // Holding the pointer where it grabbed reproduces the current offset,
        // whatever the area's origin.
        let grab = bar.grab(at(start + 2.));
        let offset = bar.offset_for_pointer(at(start + 2.0), grab).unwrap();
        assert!((offset - 150.0).abs() < 1e-3, "{offset}");
        assert_eq!(
            bar.offset_for_pointer(at(travel_start - 50.0), grab),
            Some(0.0)
        );
        assert_eq!(
            bar.offset_for_pointer(at(travel_start + 1000.0), grab),
            Some(bar.maximum)
        );
    }
}

#[test]
fn a_thumb_that_fills_its_track_does_not_travel() {
    let area = Rect::new(0.0, 0.0, 50.0, 100.0).unwrap();
    let bar = geometry(
        ScrollbarMetrics::STANDARD,
        area,
        Axis::Vertical,
        100.0,
        0.0,
        0.0,
    )
    .unwrap();
    assert_eq!(
        bar.offset_for_pointer(Point::new(0.0, 50.0).unwrap(), bar.grab(Point::default())),
        None
    );
}

#[test]
fn crossing_and_tiny_tracks() -> Result<(), crate::GeometryError> {
    let metrics = ScrollbarMetrics::STANDARD;
    let make = |height, reserved| {
        ScrollbarGeometry::new(
            metrics,
            Rect::new(0., 0., 40., height)?,
            crate::Orientation::Vertical,
            400.,
            0.,
            reserved,
        )
    };
    assert_eq!(
        make(100., metrics.lane())?.unwrap().track().height(),
        100. - metrics.lane()
    );
    assert!(make(8., 8.)?.is_none());
    assert_eq!(make(8., -1.), Err(crate::GeometryError::Negative));
    assert_eq!(make(8., f32::NAN), Err(crate::GeometryError::NonFinite));
    let tiny = make(8., 0.)?.unwrap();
    let press = Point::new(39., 4.)?;
    assert_eq!(tiny.offset_for_pointer(press, tiny.grab(press)), None);
    Ok(())
}

#[test]
fn exact_grab_on_long_content_and_validation() -> Result<(), crate::GeometryError> {
    use crate::Orientation;
    let area = Rect::new(1., 2., 300., 200.)?;
    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        let make = |total, offset| {
            ScrollbarGeometry::new(
                ScrollbarMetrics::STANDARD,
                area,
                orientation,
                total,
                offset,
                0.,
            )
        };
        let start = 42_000_000.123456;
        let bar = make(1e9, start)?.unwrap();
        let at = Point::new(bar.thumb().x() + 1., bar.thumb().y() + 1.)?;
        assert_eq!(bar.offset_for_pointer(at, bar.grab(at)), Some(start));
        assert_eq!(make(f64::NAN, 0.), Err(crate::GeometryError::NonFinite));
        assert_eq!(make(2., -1.), Err(crate::GeometryError::Negative));
        assert!(make(20., 0.)?.is_none());
    }
    Ok(())
}

#[test]
fn reveal_moves_only_as_far_as_needed() {
    // Already visible: no change.
    assert_eq!(reveal_delta(0.0, 100.0, 20.0, 30.0), 0.0);
    // Before the view: align its start.
    assert_eq!(reveal_delta(50.0, 100.0, 20.0, 10.0), -30.0);
    // After the view: align its end.
    assert_eq!(reveal_delta(0.0, 100.0, 120.0, 10.0), 30.0);
    // Longer than the view: align its start, not its end.
    assert_eq!(reveal_delta(0.0, 100.0, 120.0, 300.0), 120.0);
}
