use super::*;

fn read(steps: Value) -> Result<Vec<Action>, ToolError> {
    read_steps(Arguments::new(json!({ "steps": steps }))?)
}

#[test]
fn steps_are_read_with_their_defaults() -> Result<(), ToolError> {
    let aim = |place| Aim { id: 7, place };
    let steps = read(json!([
        { "do": "click", "id": 7 },
        { "do": "drag", "id": 7, "at": [0, 0.5], "to": [1, 0.5] },
        { "do": "drag", "id": 7, "item_name": "Row", "to_id": 8, "modifiers": "Shift" },
    ]))?;
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let expected = [
        Action::Click {
            aim: aim(Place::Middle),
            button: PointerButton::Primary,
            count: 1,
            modifiers: Modifiers::default(),
        },
        Action::Drag {
            aim: aim(Place::At([0.0, 0.5])),
            to: Destination::Place(aim(Place::At([1.0, 0.5]))),
            modifiers: Modifiers::default(),
        },
        Action::Drag {
            aim: aim(Place::Item {
                index: None,
                name: Some("Row".into()),
            }),
            to: Destination::Place(Aim {
                id: 8,
                place: Place::Middle,
            }),
            modifiers: shift,
        },
    ];
    assert_eq!(steps, expected);
    Ok(())
}

/// One wrong step refuses the whole call, and its value is not repeated.
#[test]
fn wrong_steps_are_refused_by_number() {
    let secret = "correct horse";
    for step in [
        json!({ "id": 1 }),
        json!({ "do": secret }),
        json!({ "do": "click" }),
        json!({ "do": "click", "id": 1, "count": 4 }),
        json!({ "do": "click", "id": 1, "button": secret }),
        json!({ "do": "click", "id": 1, "at": [0.5, 0.5], "item": 0 }),
        json!({ "do": "click", "id": 1, "at": [1e300, 0] }),
        json!({ "do": "click", "id": 1, "modifiers": "S" }),
        json!({ "do": "drag", "id": 1 }),
        json!({ "do": "drag", "id": 1, "by": [1, 1], "to_id": 2 }),
        json!({ "do": "scroll", "id": 1 }),
        json!({ "do": "key", "key": secret }),
        json!({ "do": "key", "key": "A", "count": 51 }),
        json!({ "do": "text", "text": secret }),
        json!({ "do": "text", "id": 1, "text": "x".repeat(TEXT + 1) }),
        json!({ "do": "reveal", "id": 1, "at": [0, 0] }),
        json!("click"),
    ] {
        let steps = json!([{ "do": "reveal", "id": 1 }, step]);
        match read(steps) {
            Err(ToolError::InvalidArguments(message)) => {
                assert!(message.starts_with("step 1: "), "{message}");
                assert!(!message.contains(secret), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }
    let reveal = json!({ "do": "reveal", "id": 1 });
    assert!(read(json!([])).is_err());
    assert!(read(vec![reveal; STEPS + 1].into()).is_err());
}
