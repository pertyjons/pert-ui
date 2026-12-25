use super::*;

#[test]
fn padded_keys_are_refused() {
    assert_eq!(
        ParameterId::new(1, 2, " cutoff"),
        Err(ParameterIdError::PaddedKey)
    );
    assert_eq!(
        ParameterId::new(1, 2, "cutoff\n"),
        Err(ParameterIdError::PaddedKey)
    );
    assert_eq!(
        ParameterId::new(1, 2, "  "),
        Err(ParameterIdError::EmptyKey)
    );
    assert!(ParameterId::new(1, 2, "filter cutoff").is_ok());
}

#[test]
fn exhaustion_never_wraps_to_an_old_target() {
    let id = ParameterId {
        session: 1,
        object: 2,
        key: "cutoff".into(),
        incarnation: u64::MAX,
    };
    assert_eq!(
        id.next_incarnation(),
        Err(ParameterIdError::IncarnationExhausted)
    );
    assert_eq!(id.incarnation(), u64::MAX);
}
