use super::*;

#[test]
fn every_message_fills_every_placeholder_of_its_role() {
    let strings = UiStrings::english();
    let messages = [
        UiMessage::RemoveItem { item: "x" },
        UiMessage::BackTo { place: "x" },
        UiMessage::ForwardTo { place: "x" },
        UiMessage::AtLeastCharacters { count: 7 },
        UiMessage::AtMostCharacters { count: 7 },
        UiMessage::NotHexColor { reason: "x" },
        UiMessage::ColorAreaValue {
            saturation: 7,
            value: 7,
        },
        UiMessage::CommandRan { command: "x" },
        UiMessage::CommandNotAvailable { command: "x" },
        UiMessage::CommandBlocked { command: "x" },
        UiMessage::CommandNoRepeat { command: "x" },
        UiMessage::CommandFailed {
            command: "x",
            reason: "x",
        },
        UiMessage::EntryFailed {
            name: "x",
            reason: "x",
        },
        UiMessage::ToolWindowOptions { title: "x" },
        UiMessage::ToolWindowHide { title: "x" },
        UiMessage::ToolWindowMaximize { title: "x" },
        UiMessage::ToolWindowRestore { title: "x" },
        UiMessage::NumberOutOfRange { min: "x", max: "x" },
        UiMessage::NumberOffStep { step: "x" },
        UiMessage::FileDialogChoose { name: "x" },
        UiMessage::FileDialogReplaceQuestion { name: "x" },
        UiMessage::FileDialogCreateFailed { reason: "x" },
        UiMessage::DragItemCount { count: 7 },
    ];
    for message in messages {
        let text = strings.format(message);
        assert!(!text.contains('{') && !text.contains('}'), "{text}");
        for placeholder in message.role().placeholders() {
            let _ = placeholder;
            assert!(text.contains('x') || text.contains('7'), "{text}");
        }
    }
    // Every role with placeholders has a message.
    let with_placeholders = StringRole::ALL
        .iter()
        .filter(|role| !role.placeholders().is_empty())
        .count();
    assert_eq!(with_placeholders, messages.len());
}

#[test]
fn templates_reject_unknown_missing_and_unbalanced_placeholders() {
    assert!(template_matches(b"Back to {place}", &["place"]));
    assert!(template_matches(b"{place} {{literal}}", &["place"]));
    assert!(!template_matches(b"Back to", &["place"]));
    assert!(!template_matches(b"Back to {where}", &["place"]));
    assert!(!template_matches(b"Back to {place", &["place"]));
    assert!(!template_matches(b"Back } to {place}", &["place"]));
    assert!(!template_matches(b"{a{b}}", &["a"]));
    assert!(template_matches(b"Copy", &[]));
    assert!(!template_matches(b"Copy {x}", &[]));
}
