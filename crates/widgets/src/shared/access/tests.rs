use super::{Access, Mode};

#[test]
fn restrictions_combine_and_unavailable_outranks_read_only() {
    let mut access = Access::default();
    assert_eq!(access.mode(), Mode::Editable);
    access.permit_editing(false);
    access.permit_editing(true);
    assert_eq!(access.mode(), Mode::ReadOnly);
    access.enable(false);
    assert_eq!(access.mode(), Mode::Unavailable);
    assert_eq!(Mode::Unavailable.restricted(false), Mode::Unavailable);
    assert!(Mode::ReadOnly.is_available() && !Mode::ReadOnly.is_editable());
}

#[test]
fn another_description_replaces_the_permissions_at_once() {
    let mut access = Access::default();
    access.enable(false);
    assert!(!access.clone().reconcile(access.clone()));
    let mut read_only = Access::default();
    read_only.enable(true);
    read_only.permit_editing(false);
    assert!(access.reconcile(read_only));
    assert_eq!(access.mode(), Mode::ReadOnly);
}

#[test]
fn another_description_lifts_a_fixed_read_only_at_once() {
    let mut access = Access::default();
    access.permit_editing(false);
    assert!(access.reconcile(Access::default()));
    assert_eq!(access.mode(), Mode::Editable);
}
