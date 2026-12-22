use super::*;
#[test]
fn small_deltas_reverse_and_bursts_stop_at_the_limit() {
    let one = Comparison::START.scroll(-40., false);
    let many = (0..8).fold(Comparison::START, |s, _| s.scroll(-5., false));
    assert_eq!(many.distance, one.distance);
    assert_eq!((many.events, one.events), (580, 510));
    let reversed = Comparison::START.scroll(-30., false).scroll(20., false);
    assert_eq!(reversed.remainder, 10.);
    let fine = reversed.scroll(-30., true);
    assert_eq!(fine.distance, 500);
    assert_eq!(fine.scroll(-10., true).distance, 501);
    let edge = one.scroll(-f32::MAX, false);
    assert_eq!((edge.distance, edge.remainder), (1000, 0.));
    assert_eq!(edge.scroll(40., false).distance, 990);
}
