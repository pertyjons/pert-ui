use super::SetKey;

const NEXT: SetKey = SetKey::Step { forward: true };
const PREVIOUS: SetKey = SetKey::Step { forward: false };
const FIRST: SetKey = SetKey::End { last: false };
const LAST: SetKey = SetKey::End { last: true };

#[test]
fn a_key_leads_to_the_nearest_allowed_item_and_wraps() {
    let allowed = |index: usize| index == 1 || index == 3;
    assert_eq!(NEXT.lead(1, 5, allowed), Some(3));
    assert_eq!(NEXT.lead(3, 5, allowed), Some(1));
    assert_eq!(PREVIOUS.lead(1, 5, allowed), Some(3));
    assert_eq!(PREVIOUS.lead(3, 5, allowed), Some(1));
    assert_eq!(FIRST.lead(3, 5, allowed), Some(1));
    assert_eq!(LAST.lead(1, 5, allowed), Some(3));
}

#[test]
fn a_key_leads_back_to_the_only_allowed_item_and_nowhere_without_one() {
    for key in [NEXT, PREVIOUS, FIRST, LAST] {
        assert_eq!(key.lead(2, 5, |index| index == 2), Some(2));
        assert_eq!(key.lead(2, 5, |_| false), None);
        assert_eq!(key.lead(0, 0, |_| true), None);
    }
}
