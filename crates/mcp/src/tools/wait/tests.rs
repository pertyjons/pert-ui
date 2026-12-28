use super::*;

fn read(arguments: Value) -> Result<Until, ToolError> {
    let mut arguments = Arguments::new(arguments)?;
    let until = Until::read(&mut arguments)?;
    arguments.finish()?;
    Ok(until)
}

#[test]
fn conditions_are_read_and_do_not_mix() -> Result<(), ToolError> {
    let present = |value, enabled| Until::Present { value, enabled };
    assert_eq!(read(json!({}))?, present(None, None));
    let loud = json!({ "value": "Loud", "enabled": true });
    let expected = present(Some(Expected::Text("Loud".into())), Some(true));
    assert_eq!(read(loud)?, expected);
    let settled = read(json!({ "until": "settled" }))?;
    assert_eq!(settled, Until::Settled(Duration::from_millis(QUIET)));
    for wrong in [
        json!({ "until": "changed" }),
        json!({ "until": "absent", "value": 1 }),
        json!({ "until": "settled", "enabled": true }),
        json!({ "quiet_ms": 10 }),
        json!({ "until": "absent", "quiet_ms": 10 }),
        json!({ "until": "settled", "quiet_ms": 0 }),
        json!({ "value": [1] }),
    ] {
        let refused = read(wrong.clone());
        assert!(
            matches!(refused, Err(ToolError::InvalidArguments(_))),
            "{wrong}"
        );
    }
    Ok(())
}

#[test]
fn values_are_compared_as_a_reader_sees_them() {
    let number = |value| SemanticValue::Number {
        value,
        minimum: None,
        maximum: None,
    };
    let choice = SemanticValue::Choice {
        selected: Some(1),
        count: 2,
        label: Some("Fast".into()),
        group: None,
    };
    assert!(Expected::Text("Fast".into()).is(&choice));
    // A control may keep 0.3 in single precision.
    assert!(Expected::Number(0.3).is(&number(f64::from(0.3_f32))));
    assert!(!Expected::Number(0.3).is(&number(0.3001)));
    assert!(!Expected::Text("1".into()).is(&number(1.0)));
    assert!(Expected::Bool(false).is(&SemanticValue::Bool(false)));
}
