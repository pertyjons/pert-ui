use super::{
    ViewState, Workspace, WorkspacePath, WorkspaceSettings, WorkspaceValue,
    error::{RestoreRejection, WorkspaceError},
    format::malformed,
};

fn path(segments: &[&str]) -> WorkspacePath {
    WorkspacePath::new(segments.iter().copied()).expect("valid path")
}

fn document() -> Workspace {
    let settings = WorkspaceSettings::default()
        .with_zoom(Some(crate::UiZoom::new(1.25).expect("valid zoom")))
        .with_theme_mode(Some(crate::ThemeMode::Light))
        .with_density(Some(crate::Density::Compact));
    let tabs = ViewState::new("tabs")
        .and_then(|state| state.with("selected", WorkspaceValue::text("scope").unwrap()))
        .expect("valid state");
    let split = ViewState::new("split")
        .and_then(|state| state.with("ratio", WorkspaceValue::number(0.25).unwrap()))
        .expect("valid state");
    let table = ViewState::new("table")
        .and_then(|state| {
            state.with(
                "widths",
                WorkspaceValue::map([
                    ("name".to_owned(), WorkspaceValue::number(240.0).unwrap()),
                    ("value".to_owned(), WorkspaceValue::number(96.5).unwrap()),
                ])
                .unwrap(),
            )
        })
        .and_then(|state| state.with("visible", WorkspaceValue::flag(true)))
        .and_then(|state| state.with("revision", WorkspaceValue::integer(-3)))
        .expect("valid state");
    Workspace::new(
        settings,
        [
            (path(&["main", "tabs"]), tabs),
            (path(&["main", "split"]), split),
            (path(&["main", "table"]), table),
        ],
    )
    .expect("valid document")
}

#[test]
fn round_trips_every_value_kind() {
    let workspace = document();
    let text = workspace.encode();
    assert_eq!(Workspace::decode(&text), Ok(workspace.clone()));
    assert_eq!(Workspace::decode(&text).unwrap().encode(), text);
}

#[test]
fn encodes_deterministically_in_path_order() {
    let text = document().encode();
    let paths: Vec<_> = text
        .lines()
        .filter_map(|line| line.strip_prefix("entry \""))
        .filter_map(|line| line.split('"').next())
        .collect();
    assert_eq!(paths, ["main/split", "main/table", "main/tabs"]);
    assert_eq!(document().encode(), text);
}

#[test]
fn keeps_integers_and_numbers_distinct() {
    let state = ViewState::new("k")
        .and_then(|state| state.with("whole", WorkspaceValue::integer(3)))
        .and_then(|state| state.with("real", WorkspaceValue::number(3.0).unwrap()))
        .unwrap();
    let text = Workspace::new(WorkspaceSettings::default(), [(path(&["a"]), state)])
        .unwrap()
        .encode();
    assert!(text.contains("real=3.0 whole=3"), "{text}");
    let decoded = Workspace::decode(&text).unwrap();
    let (_, state) = decoded.entries().next().unwrap();
    assert_eq!(state.integer("whole"), Ok(3));
    assert_eq!(state.number("real"), Ok(3.0));
    assert!(state.integer("real").is_err());
}

#[test]
fn escapes_separators_and_quotes_in_paths_and_text() {
    let state = ViewState::new("k")
        .and_then(|state| state.with("name", WorkspaceValue::text("a\"b\\c").unwrap()))
        .unwrap();
    let workspace = Workspace::new(
        WorkspaceSettings::default(),
        [(path(&["with/slash", "with\\backslash"]), state)],
    )
    .unwrap();
    let decoded = Workspace::decode(&workspace.encode()).unwrap();
    let (path, state) = decoded.entries().next().unwrap();
    assert_eq!(
        path.segments().collect::<Vec<_>>(),
        ["with/slash", "with\\backslash"],
    );
    assert_eq!(state.text("name"), Ok("a\"b\\c"));
}

#[test]
fn rejects_an_unsupported_version_without_reading_entries() {
    let text = "pert-ui-workspace 3\nentry \"a\" tabs selected=\"x\"\n";
    assert_eq!(
        Workspace::decode(text),
        Err(WorkspaceError::UnsupportedVersion {
            found: 3,
            supported: Workspace::SCHEMA_VERSION,
        }),
    );
}

#[test]
fn rejects_malformed_documents() {
    let entry = |line: &str| format!("pert-ui-workspace 2\n{line}\n");
    let number = |token: &str| malformed(&format!("unreadable number `{token}`"));
    for (text, expected) in [
        (String::new(), malformed("missing header")),
        (
            "something else 1\n".into(),
            malformed("unknown document format"),
        ),
        (
            "pert-ui-workspace\n".into(),
            malformed("unknown document format"),
        ),
        (
            "pert-ui-workspace x\n".into(),
            malformed("unreadable schema version"),
        ),
        (
            entry("unknown \"a\" tabs"),
            malformed("unknown line `unknown`"),
        ),
        (
            entry("entry \"a\" tabs selected=\"x"),
            malformed("unterminated text"),
        ),
        (
            entry("entry \"a\" tabs selected=\"\\q\""),
            malformed("unknown escape"),
        ),
        (
            entry("entry \"a\" tabs selected"),
            malformed("expected `=`"),
        ),
        (entry("entry \"a\" tabs selected=zzz"), number("zzz")),
        (entry("entry \"\" tabs"), WorkspaceError::EmptyPath),
        (
            entry("settings unknown=1"),
            malformed("unknown setting `unknown`"),
        ),
        (
            entry("settings mode=sepia"),
            malformed("unknown theme mode `sepia`"),
        ),
        (
            entry("settings zoom=9.0"),
            malformed("zoom outside 0.75..=2.0"),
        ),
        (entry("entry \"a\" tabs n=nan"), number("nan")),
        (entry("entry \"a\" tabs n=inf"), number("inf")),
        (
            entry("entry \"a\" tabs w={\"k\"={\"j\"=1}}"),
            WorkspaceError::NestedMap,
        ),
        (
            entry("entry \"a\" tabs sel!ected=1"),
            malformed("expected `=`"),
        ),
        (
            "pert-ui-workspace 2\nentry \"a\" tabs x=1\nsettings zoom=1.0\n".into(),
            malformed("misplaced settings line"),
        ),
    ] {
        assert_eq!(Workspace::decode(&text), Err(expected), "{text:?}");
    }
}

#[test]
fn every_token_has_one_spelling_and_the_layout_is_tolerated() {
    let entry = |line: &str| format!("pert-ui-workspace 2\n{line}\n");
    let number = |token: &str| malformed(&format!("unreadable number `{token}`"));
    let version = malformed("unreadable schema version");
    for (text, expected) in [
        ("pert-ui-workspace +1\n".into(), version.clone()),
        ("pert-ui-workspace 01\n".into(), version),
        (entry("entry \"a\" tabs x=+1"), number("+1")),
        (entry("entry \"a\" tabs x=01"), number("01")),
        (entry("entry \"a\" tabs x=0.50"), number("0.50")),
        (entry("entry \"a\" tabs x=.5"), number(".5")),
        (entry("entry \"a\" tabs x=1e0"), number("1e0")),
        (entry("settings zoom=1.00"), number("1.00")),
        (entry("settings zoom=+1.0"), number("+1.0")),
        // The writer escapes only quotes and backslashes; a slash inside
        // a path segment is `\/` at the path level, so `\\/` when quoted.
        (
            entry("entry \"a\" tabs t=\"\\/\""),
            malformed("unknown escape"),
        ),
        (entry("entry \"a\\/b\" tabs"), malformed("unknown escape")),
    ] {
        assert_eq!(Workspace::decode(&text), Err(expected), "{text:?}");
    }
    let canonical = "pert-ui-workspace 2\nentry \"a\\\\/b\" tabs t=\"/\" x=0.5 y=-3\n";
    let decoded = Workspace::decode(canonical).expect("canonical text decodes");
    assert_eq!(
        decoded
            .entries()
            .next()
            .map(|(path, _)| path.segments().collect::<Vec<_>>()),
        Some(vec!["a/b"])
    );
    assert_eq!(decoded.encode(), canonical);
    // CRLF line endings, blank lines, extra spaces and a missing final
    // newline are a transport's changes, not other spellings.
    let transported = "pert-ui-workspace  2 \r\n\r\nentry  \"a\\\\/b\"  tabs t=\"/\"   x=0.5 y=-3 ";
    assert_eq!(Workspace::decode(transported), Ok(decoded));
}

#[test]
fn a_map_value_rejects_a_repeated_key_rather_than_dropping_one() {
    assert_eq!(
        WorkspaceValue::map([
            ("a".to_owned(), WorkspaceValue::integer(1)),
            ("a".to_owned(), WorkspaceValue::integer(2)),
        ]),
        Err(WorkspaceError::DuplicateKey("a".to_owned()))
    );
}

#[test]
fn a_map_value_holds_scalars_only() {
    let inner = WorkspaceValue::map([("j".to_owned(), WorkspaceValue::integer(1))])
        .expect("a flat map is valid");
    assert_eq!(
        WorkspaceValue::map([("k".to_owned(), inner)]),
        Err(WorkspaceError::NestedMap)
    );
}

#[test]
fn rejects_duplicate_paths_rather_than_dropping_one() {
    let state = ViewState::new("tabs").unwrap();
    assert_eq!(
        Workspace::new(
            WorkspaceSettings::default(),
            [
                (path(&["a", "b"]), state.clone()),
                (path(&["a", "b"]), state),
            ],
        ),
        Err(WorkspaceError::DuplicatePath("a/b".to_owned())),
    );
}

#[test]
fn enforces_documented_limits() {
    assert_eq!(
        WorkspaceValue::text("x".repeat(Workspace::MAX_STRING_BYTES + 1)),
        Err(WorkspaceError::TextTooLong),
    );
    assert_eq!(
        WorkspacePath::new(["x".repeat(Workspace::MAX_STRING_BYTES + 1)]),
        Err(WorkspaceError::TextTooLong),
    );
    let deep = std::iter::repeat_n("x".repeat(64), 16);
    assert_eq!(WorkspacePath::new(deep), Err(WorkspaceError::PathTooLong));
    assert_eq!(WorkspacePath::new([""; 0]), Err(WorkspaceError::EmptyPath));
    assert_eq!(WorkspacePath::new([""]), Err(WorkspaceError::EmptyPath));
    assert_eq!(
        WorkspaceValue::text("a\nb"),
        Err(WorkspaceError::ControlCharacter),
    );
    assert_eq!(
        WorkspaceValue::number(f64::INFINITY),
        Err(WorkspaceError::NotFinite)
    );
    assert_eq!(
        ViewState::new("bad kind"),
        Err(WorkspaceError::InvalidName("bad kind".to_owned()))
    );
    let many = (0..=Workspace::MAX_ENTRIES).map(|index| {
        (
            path(&[&format!("view-{index}")]),
            ViewState::new("tabs").unwrap(),
        )
    });
    assert_eq!(
        Workspace::new(WorkspaceSettings::default(), many),
        Err(WorkspaceError::TooManyEntries),
    );
    assert_eq!(
        Workspace::decode(&"x".repeat(Workspace::MAX_DOCUMENT_BYTES + 1)),
        Err(WorkspaceError::TooLarge),
    );
}

#[test]
fn expect_only_closes_the_field_set() {
    let state = ViewState::new("tabs")
        .and_then(|state| state.with("selected", WorkspaceValue::text("a").unwrap()))
        .and_then(|state| state.with("future", WorkspaceValue::flag(true)))
        .unwrap();
    assert_eq!(
        state.expect_only(&["selected"]),
        Err(RestoreRejection::UnknownValue("future".to_owned())),
    );
    assert_eq!(state.expect_only(&["selected", "future"]), Ok(()));
}

#[test]
fn settings_survive_a_round_trip_and_stay_optional() {
    let empty = Workspace::new(WorkspaceSettings::default(), []).unwrap();
    assert_eq!(empty.encode(), "pert-ui-workspace 2\n");
    assert_eq!(Workspace::decode(&empty.encode()), Ok(empty));
    let decoded = Workspace::decode(&document().encode()).unwrap();
    assert_eq!(
        decoded.settings().zoom().map(crate::UiZoom::get),
        Some(1.25)
    );
    assert_eq!(
        decoded.settings().theme_mode(),
        Some(crate::ThemeMode::Light)
    );
    assert_eq!(decoded.settings().density(), Some(crate::Density::Compact));
}
