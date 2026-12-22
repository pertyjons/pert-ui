use super::*;
use crate::Rect;

#[test]
fn small_extents_survive_large_origins() {
    let item = Rect::new(f32::MAX, 0., 1., 1.).unwrap();
    for x in [-1., 0., 1.] {
        let outer = Rect::new(x, 0., f32::MAX, 1.).unwrap();
        assert_eq!(outer.contains_rect(item), x == 1.);
        assert_eq!(outer.intersects(item), x == 1.);
        assert_eq!(item.intersection(outer).width(), x.max(0.));
    }
}

#[test]
fn overlap_requires_area_and_containment_includes_edges() {
    let r = Rect::new(-1.0, -1.0, 3.0, 4.0).unwrap();
    assert!(r.contains_rect(r));
    assert!(r.intersects(r));
    for other in [
        r.offset(3.0, 0.0).unwrap(),
        r.offset(3.0, 4.0).unwrap(),
        Rect::new(0.0, 0.0, 0.0, 1.0).unwrap(),
    ] {
        assert!(!r.intersects(other));
        assert!(!other.intersects(r));
    }
    assert!(r.contains_rect(Rect::new(2.0, 3.0, 0.0, 0.0).unwrap()));
    assert!(!r.contains_rect(Rect::new(2.0, 3.0, 0.1, 0.0).unwrap()));
    let huge = Rect::new(f32::MAX, 0.0, 2.0, 1.0).unwrap();
    assert!(huge.intersects(huge));
    assert_eq!(huge.intersection(huge), huge);
    assert!(!huge.contains_rect(Rect::new(f32::MAX, 0.0, 3.0, 1.0).unwrap()));
}

#[test]
fn projection_clamps_and_preserves_the_first_tie() {
    let p = Point::from_i16;
    let (a, b) = (p(0, 0), p(4, 4));
    assert_eq!(p(-1, 0).project_onto_segment(a, b).point, a);
    assert_eq!(p(8, 7).project_onto_segment(a, b).point, b);
    let hit = p(3, 1).project_onto_segment(a, b);
    assert_eq!((hit.point, hit.fraction), (p(2, 2), 0.5));
    let first = p(5, 1).project_onto_polyline(&[a, p(4, 0), b]).unwrap();
    assert_eq!((first.segment, first.along, first.fraction), (1, 5.0, 0.25));
    assert!(a.project_onto_polyline(&[b]).is_none());
    let hit = b.project_onto_polyline(&[a, b, b, a]).unwrap();
    assert_eq!((hit.segment, hit.fraction), (0, 1.0));
    assert_eq!(b.project_onto_segment(a, a).fraction, 0.0);
    let hit = p(3, 4).project_onto_segment(
        Point::new(-f32::MAX, 0.0).unwrap(),
        Point::new(f32::MAX, 0.0).unwrap(),
    );
    assert_eq!((hit.point, hit.distance), (p(3, 0), 4.0));
}
