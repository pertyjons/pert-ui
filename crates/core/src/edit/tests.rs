use super::*;

#[test]
fn exhausted_revision_rejects_without_partial_commit() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = ParameterState::new(
        ParameterId::new(1, 1, "x")?,
        ParameterSpec::new("X", 0.0, 1.0, 0.0)?,
    );
    state.revision = Revision(u64::MAX);
    let token = state.begin(state.revision, EditSource::new(1))?;
    assert_eq!(
        state.commit(&token, EditSequence::new(1), 1.0)?,
        EditOutcome::Rejected(EditError::Exhausted)
    );
    assert_eq!(state.snapshot().base, 0.0);
    state.next_serial = u64::MAX;
    assert_eq!(
        state.begin(state.revision, EditSource::new(1)),
        Err(EditError::Exhausted)
    );
    Ok(())
}
