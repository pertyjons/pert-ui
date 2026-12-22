use super::*;

#[test]
fn a_handle_moves_a_fixed_ramp_no_further_than_its_exact_length_goes() {
    let size = [300., 120.];
    for shape in [
        Shape::from_fixed(Place::at(0.5, 0.5), [2048., 0.]),
        Shape::from_fixed(Place::at(0.5, 0.5), [40., 30.]),
    ] {
        for handle in [0, 1] {
            for to in [[9000., 60.], [-9000., -9000.], [200., 70.]] {
                let moved = PaintCanvas::move_handle(shape, handle, to, size);
                let (_, [x, y]) = moved.fixed().unwrap();
                assert!(2. * x.hypot(y) <= Shape::LONGEST + 0.01, "{moved:?}");
            }
        }
    }
    let near = PaintCanvas::move_handle(
        Shape::from_fixed(Place::at(0.5, 0.5), [40., 0.]),
        1,
        [200., 60.],
        size,
    );
    assert_eq!(near.fixed().unwrap().1, [50., 0.]);
}
