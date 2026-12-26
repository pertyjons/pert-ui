use super::place;

#[test]
fn ends_move_inward_and_come_before_those_between() {
    // The third label would touch the last, which is placed first.
    let labels = [(0., 20.), (50., 20.), (80., 20.), (100., 20.)];
    assert_eq!(place(&labels, 100.), [Some(0.), Some(40.), None, Some(80.)]);
}

#[test]
fn a_falling_axis_places_the_lowest_tick_at_the_far_end() {
    let labels = [(100., 10.), (50., 10.), (0., 10.)];
    assert_eq!(place(&labels, 100.), [Some(90.), Some(45.), Some(0.)]);
}

#[test]
fn neighbors_keep_six_pixels_and_the_lowest_wins() {
    let fits = [(0., 47.), (100., 47.)];
    assert_eq!(place(&fits, 100.), [Some(0.), Some(53.)]);
    let close = [(0., 48.), (100., 48.)];
    assert_eq!(place(&close, 100.), [Some(0.), None]);
}

#[test]
fn a_long_label_is_left_out_without_blocking_others() {
    assert_eq!(place(&[(5., 30.)], 20.), [None]);
    assert_eq!(place(&[(0., 30.), (20., 8.)], 20.), [None, Some(12.)]);
    assert_eq!(place(&[], 20.), []);
}

#[test]
fn a_single_label_is_placed_once_and_may_fill_the_span() {
    assert_eq!(place(&[(10., 8.)], 20.), [Some(6.)]);
    let span = 1. + f32::EPSILON;
    assert_eq!(place(&[(0., span)], span), [Some(0.)]);
}
