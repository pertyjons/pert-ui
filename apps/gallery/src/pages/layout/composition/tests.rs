use super::*;

#[test]
fn ruler_marks_follow_the_sheet_at_both_fit_limits() {
    for size in [Size::from([481, 300]), Size::from([920, 300])] {
        let v = view(size).unwrap();
        let k = f64::from(v.scale().get());
        let marks = ruler_ticks(v.offset().x(), k, WIDTH, LEFT, size.width())
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(marks.first().unwrap().0, 0.);
        assert_eq!(marks.last().unwrap().0, 600.);
        assert!(marks.last().unwrap().1 < size.width());
        let middle = marks.iter().find(|(value, _)| *value == 300.).unwrap();
        assert!((middle.1 - v.apply(Point::from_i16(300, 0)).unwrap().x()).abs() < 0.001);
        assert_eq!(
            ruler_ticks(v.offset().y(), k, HEIGHT, TOP, size.height())
                .unwrap()
                .next()
                .unwrap()
                .0,
            0.
        );
    }
}
