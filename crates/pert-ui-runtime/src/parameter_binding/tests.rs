use super::*;

#[test]
fn refused_commit_phase_and_sequence_reservation_attempts_are_recorded_once()
-> Result<(), Box<dyn std::error::Error>> {
    for remote in [false, true] {
        let mut runtime = crate::text::fonts::test_runtime();
        runtime.set_debug_mode(crate::DebugMode::Inspect);
        let spec = ParameterSpec::new("Commit", 0.0, 1.0, 0.25)?;
        let id = ParameterId::new(1, 1, "commit")?;
        let (parameter, local, authority) = if remote {
            let (parameter, host) = runtime.remote_parameter(id, spec)?;
            (parameter, None, Some(host))
        } else {
            let (parameter, host) = runtime.parameter(id, spec)?;
            (parameter, Some(host), None)
        };
        struct Owner;
        impl crate::Component for Owner {
            fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
        }
        let owner = runtime.mount_tree(crate::Element::new("owner", Owner))?;
        let edit = runtime.event(&owner, |cx| {
            parameter.begin_edit(cx, parameter.snapshot().get()?.revision)
        })??;
        runtime.clear_event_history();
        let delivery = parameter.inner.shared.enter_delivery();
        assert_eq!(edit.commit(0.6), Err(RuntimeError::WriteDuringDelivery));
        drop(delivery);
        let events = runtime.inspect().events;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, crate::EventKind::EditCommit);
        assert!(matches!(events[0].status, crate::EventStatus::Failed(_)));
        for sequence in [u64::MAX, if remote { u64::MAX - 1 } else { u64::MAX }] {
            runtime.clear_event_history();
            edit.gesture.sequence.set(sequence);
            assert_eq!(
                edit.commit(0.6),
                Err(RuntimeError::from(EditError::Exhausted))
            );
            let events = runtime.inspect().events;
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].kind, crate::EventKind::EditCommit);
            assert!(matches!(events[0].status, crate::EventStatus::Failed(_)));
            assert_eq!(parameter.snapshot().get()?.base, 0.25);
            assert_eq!(parameter.snapshot().get()?.preview, None);
            assert!(
                authority
                    .as_ref()
                    .is_none_or(|host| host.request().is_none())
            );
        }
        edit.gesture.sequence.set(0);
        edit.cancel()?;
        drop((local, authority));
    }
    Ok(())
}

#[test]
fn begin_refusals_during_delivery_and_after_shutdown_are_recorded_once()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = crate::text::fonts::test_runtime();
    runtime.set_debug_mode(crate::DebugMode::Inspect);
    let (parameter, _host) = runtime.parameter(
        ParameterId::new(1, 1, "phase")?,
        ParameterSpec::new("Phase", 0.0, 1.0, 0.25)?,
    )?;
    struct Owner;
    impl crate::Component for Owner {
        fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
    }
    let owner = runtime.mount_tree(crate::Element::new("owner", Owner))?;
    let mut context = EventContext {
        node: owner.0.clone(),
    };
    let revision = parameter.snapshot().get()?.revision;
    runtime.clear_event_history();
    let delivery = parameter.inner.shared.enter_delivery();
    assert_eq!(
        parameter.begin_edit(&mut context, revision).err(),
        Some(RuntimeError::WriteDuringDelivery)
    );
    drop(delivery);
    let events = runtime.inspect().events;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, crate::EventKind::EditBegin);
    assert_eq!(events[0].parameter.as_ref(), Some(parameter.id()));
    assert!(matches!(events[0].status, crate::EventStatus::Failed(_)));
    runtime.shutdown();
    runtime.clear_event_history();
    assert_eq!(
        parameter.begin_edit(&mut context, revision).err(),
        Some(RuntimeError::Closed)
    );
    let events = runtime.inspect().events;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, crate::EventKind::EditBegin);
    assert!(matches!(events[0].status, crate::EventStatus::Failed(_)));
    Ok(())
}

#[test]
fn inspection_registry_reclaims_dead_entries_without_releasing_identities()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = crate::text::fonts::test_runtime();
    let spec = ParameterSpec::new("Value", 0.0, 1.0, 0.0)?;
    let original = ParameterId::new(1, 1, "value")?;
    let (retained, owner) = runtime.parameter(original.clone(), spec.clone())?;
    drop(owner);
    for object in 2..1002 {
        let (parameter, host) =
            runtime.parameter(ParameterId::new(1, object, "value")?, spec.clone())?;
        assert_eq!(runtime.parameters.borrow().len(), 2);
        drop((parameter, host));
    }
    // Inspect without another registration: prune the final dead entry too.
    let snapshot = runtime.inspect();
    assert_eq!(runtime.parameters.borrow().len(), 1);
    assert_eq!(snapshot.parameters.len(), 1);
    assert_eq!(snapshot.parameters[0].id, original);
    assert!(!snapshot.parameters[0].parameter.available());
    drop(retained);
    assert!(runtime.inspect().parameters.is_empty());
    assert!(runtime.parameters.borrow().is_empty());
    assert!(matches!(
        runtime.parameter(original.clone(), spec.clone()),
        Err(RuntimeError::Binding(BindingError::DuplicateParameter))
    ));
    let (_parameter, _host) = runtime.parameter(original.next_incarnation()?, spec)?;
    assert_eq!(runtime.inspect().parameters.len(), 1);
    assert_eq!(runtime.next_deadline(), None);
    Ok(())
}
