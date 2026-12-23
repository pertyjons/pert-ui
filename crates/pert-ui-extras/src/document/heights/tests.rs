use super::Heights;

#[test]
fn sparse_offsets_survive_splices() {
    let mut heights = Heights {
        estimate: 10.,
        ..Default::default()
    };
    heights.set(5, 30.);
    heights.set(9, 20.);
    heights.splice(1, 1, 3);
    assert_eq!(heights.top(8), 100.);
    assert_eq!(heights.at(99., 20), 7);
    heights.splice(6, 3, 1);
    assert_eq!(heights.top(10), 110.);
}
