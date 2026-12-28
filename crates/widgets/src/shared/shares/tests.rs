use super::{Share, distribute};

fn shares(claims: &[(f64, f64)]) -> Vec<Share> {
    claims
        .iter()
        .enumerate()
        .map(|(index, &(weight, room))| Share {
            index,
            weight,
            room,
        })
        .collect()
}

#[test]
fn what_a_full_child_leaves_is_shared_among_the_others() {
    let (given, left) = distribute(
        90.0,
        3,
        shares(&[(1.0, 10.0), (1.0, f64::INFINITY), (3.0, 60.0)]),
    );
    assert_eq!(given, [10.0, 20.0, 60.0]);
    assert_eq!(left, 0.0);
}

#[test]
fn what_nobody_has_room_for_is_left() {
    let (given, left) = distribute(50.0, 3, shares(&[(1.0, 10.0), (2.0, 15.0)]));
    assert_eq!(given, [10.0, 15.0, 0.0]);
    assert_eq!(left, 25.0);
}

#[test]
fn nothing_is_given_without_an_amount_or_a_claim() {
    assert_eq!(distribute(0.0, 1, shares(&[(1.0, 5.0)])), (vec![0.0], 0.0));
    assert_eq!(distribute(-3.0, 1, shares(&[(1.0, 5.0)])), (vec![0.0], 0.0));
    assert_eq!(distribute(4.0, 1, Vec::new()), (vec![0.0], 4.0));
}
