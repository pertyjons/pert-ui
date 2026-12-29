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

#[test]
fn editor_borrows_preview_or_base_through_edits_and_removal()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = ParameterState::new(
        ParameterId::new(1, 1, "amount")?,
        ParameterSpec::new("Amount", 0.0, 1.0, 0.25)?,
    );
    state.set_effective(Some(1.5))?;
    let idle = state.snapshot();
    assert!(std::ptr::eq(idle.preview_or_base(), &idle.base));
    assert_eq!(*idle.preview_or_base(), 0.25);
    let source = EditSource::new(1);
    let edit = state.begin(idle.revision, source)?;
    assert_eq!(*state.snapshot().preview_or_base(), 0.25);
    state.update(&edit, EditSequence::new(1), 0.5)?;
    let preview = state.snapshot();
    assert!(std::ptr::eq(
        preview.preview_or_base(),
        preview.preview.as_ref().unwrap()
    ));
    assert_eq!(*preview.preview_or_base(), 0.5);
    assert_eq!(preview.effective, 1.5);
    assert_eq!(preview.revision, idle.revision);
    assert!(matches!(
        state.commit(&edit, EditSequence::new(2), 0.75)?,
        EditOutcome::Committed { .. }
    ));
    state.acknowledge(&edit)?;
    let committed = state.snapshot();
    assert_eq!(*committed.preview_or_base(), 0.75);
    assert_ne!(committed.revision, idle.revision);

    let edit = state.begin(committed.revision, source)?;
    state.update(&edit, EditSequence::new(1), 0.1)?;
    assert_eq!(state.cancel(&edit)?, EditOutcome::Cancelled);
    state.acknowledge(&edit)?;
    assert_eq!(state.snapshot(), committed);

    let edit = state.begin(committed.revision, source)?;
    state.update(&edit, EditSequence::new(1), 0.2)?;
    state.remove();
    let removed = state.snapshot();
    assert_eq!(*removed.preview_or_base(), 0.75);
    assert_eq!(removed.effective, 1.5);
    assert_eq!(removed.revision, committed.revision);
    assert!(!removed.available);
    assert_eq!(*preview.preview_or_base(), 0.5);
    Ok(())
}
