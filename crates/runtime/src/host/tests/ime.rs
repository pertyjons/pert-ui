//! Text input and input methods.

use super::*;

#[test]
fn text_admission_and_ime_sanitizers_enforce_limits_and_characters() {
    use crate::{
        TextEditError, TextPreedit,
        host::{sanitize_commit, sanitize_preedit},
    };
    let at_limit = "a".repeat(TextEditError::MAX_TEXT_BYTES);
    let over_limit = "a".repeat(TextEditError::MAX_TEXT_BYTES + 1);

    assert_eq!(TextEditError::check_single_line("hello"), Ok(()));
    assert_eq!(TextEditError::check_single_line(&at_limit), Ok(()));
    assert_eq!(
        TextEditError::check_single_line(&over_limit),
        Err(TextEditError::TooLarge)
    );
    for invalid in [
        "a\nb",
        "a\tb",
        "a\rb",
        "a\u{0}b",
        "a\u{2028}b",
        "a\u{2029}b",
    ] {
        assert_eq!(
            TextEditError::check_single_line(invalid),
            Err(TextEditError::InvalidText)
        );
    }

    assert_eq!(TextEditError::check_multiline("a\nb\tc"), Ok(()));
    assert_eq!(TextEditError::check_multiline(&at_limit), Ok(()));
    assert_eq!(
        TextEditError::check_multiline(&over_limit),
        Err(TextEditError::TooLarge)
    );
    for invalid in ["a\rb", "a\u{0}b", "a\u{2028}b", "a\u{2029}b"] {
        assert_eq!(
            TextEditError::check_multiline(invalid),
            Err(TextEditError::InvalidText)
        );
    }

    assert_eq!(
        sanitize_preedit("åä", Some(2..4)),
        TextPreedit::new("åä", Some(2..4)).unwrap()
    );
    assert_eq!(sanitize_preedit("a\u{0}b", None), TextPreedit::empty());
    assert_eq!(sanitize_preedit("a\nb", None), TextPreedit::empty());
    assert_eq!(sanitize_preedit("a\u{2028}b", None), TextPreedit::empty());
    assert_eq!(sanitize_preedit("a\u{2029}b", None), TextPreedit::empty());
    assert_eq!(sanitize_preedit(&over_limit, None), TextPreedit::empty());
    assert_eq!(sanitize_preedit("å", Some(1..2)), TextPreedit::empty());
    let reversed = std::ops::Range { start: 2, end: 1 };
    assert_eq!(sanitize_preedit("ab", Some(reversed)), TextPreedit::empty());

    assert_eq!(sanitize_commit("a\u{85}b\u{0}"), Some("ab".to_owned()));
    assert_eq!(sanitize_commit("\u{0}\u{85}\n"), None);
    assert_eq!(sanitize_commit(&at_limit), Some(at_limit));
    assert_eq!(sanitize_commit(&over_limit), None);
}

struct MiniEditor {
    focused: bool,
    session: Signal<u64>,
    current_session: u64,
    preedit: Rc<RefCell<String>>,
    committed: Rc<RefCell<String>>,
}

impl Component for MiniEditor {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.current_session = cx.read(&self.session)?;
        Ok(())
    }

    fn focusable(&self) -> bool {
        true
    }

    fn focus_gained(&mut self, _cx: &mut EventContext) {
        self.focused = true;
    }

    fn focus_lost(&mut self, _cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.focused = false;
        Ok(())
    }

    fn text_input_state(&self) -> Option<crate::TextInputState> {
        self.focused.then(|| crate::TextInputState {
            caret: Rect::new(0.0, 0.0, 1.0, 16.0).unwrap(),
            session: self.current_session,
        })
    }

    fn text_preedit(
        &mut self,
        _cx: &mut EventContext,
        preedit: &crate::TextPreedit,
    ) -> Result<(), RuntimeError> {
        *self.preedit.borrow_mut() = preedit.text().to_owned();
        Ok(())
    }

    fn text_input(&mut self, _cx: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        self.committed.borrow_mut().push_str(text);
        Ok(())
    }
}

#[test]
fn host_ime_session_tracks_recipient_session_clipped_caret_and_withheld_events() {
    use crate::host::{HostImeSession, NativeImeEvent};
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();

    let s1 = ui.signal(1_u64);
    let pre1 = Rc::new(RefCell::new(String::new()));
    let com1 = Rc::new(RefCell::new(String::new()));

    let s2 = ui.signal(1_u64);
    let pre2 = Rc::new(RefCell::new(String::new()));
    let com2 = Rc::new(RefCell::new(String::new()));

    let root = ui
        .mount_tree(Element::new(
            "root",
            FixedPlacementHost::new(
                vec![
                    ("first", Rect::new(0.0, 20.0, 100.0, 24.0).unwrap()),
                    ("second", Rect::new(0.0, 50.0, 100.0, 24.0).unwrap()),
                ],
                vec![
                    Element::new(
                        "first",
                        MiniEditor {
                            focused: false,
                            session: s1.clone(),
                            current_session: 1,
                            preedit: Rc::clone(&pre1),
                            committed: Rc::clone(&com1),
                        },
                    ),
                    Element::new(
                        "second",
                        MiniEditor {
                            focused: false,
                            session: s2.clone(),
                            current_session: 1,
                            preedit: Rc::clone(&pre2),
                            committed: Rc::clone(&com2),
                        },
                    ),
                ],
            ),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let first = ui.find(&root, &["first"]).unwrap().unwrap();
    let second = ui.find(&root, &["second"]).unwrap().unwrap();
    ui.focus(&first).unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let mut ime = HostImeSession::new();
    assert!(ime.reconcile(&ui));
    assert!(ime.wanted());
    assert!(!ime.reconcile(&ui));
    assert!(!ime.is_enabled());

    // Withheld Enabled + Preedit during backoff keep state consistent.
    ime.note(&ui, &NativeImeEvent::Enabled);
    assert!(ime.is_enabled());
    ime.note(
        &ui,
        &NativeImeEvent::Preedit {
            text: "a".into(),
            cursor: None,
        },
    );
    assert!(ime.is_composing());

    // Malformed preedit clears shown preedit while remaining composing.
    ime.receive(
        &mut ui,
        NativeImeEvent::Preedit {
            text: "pending".into(),
            cursor: Some(0..7),
        },
    )
    .unwrap();
    assert_eq!(pre1.borrow().as_str(), "pending");
    ime.receive(
        &mut ui,
        NativeImeEvent::Preedit {
            text: "å".into(),
            cursor: Some(1..2),
        },
    )
    .unwrap();
    assert_eq!(pre1.borrow().as_str(), "");
    assert!(ime.is_composing());

    // Commit strips control characters and ends composing.
    ime.receive(&mut ui, NativeImeEvent::Commit("å\u{0}\u{85}".into()))
        .unwrap();
    assert!(!ime.is_composing());
    assert_eq!(com1.borrow().as_str(), "å");

    // Clipped caret: text_input_state() is None, yet Disabled still clears preedit.
    ime.receive(
        &mut ui,
        NativeImeEvent::Preedit {
            text: "clip".into(),
            cursor: None,
        },
    )
    .unwrap();
    assert_eq!(pre1.borrow().as_str(), "clip");
    ui.set_viewport(Viewport::new(200.0, 4.0, 1.0).unwrap())
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.text_input_state().is_none());
    ime.receive(&mut ui, NativeImeEvent::Disabled).unwrap();
    assert_eq!(pre1.borrow().as_str(), "");
    assert!(!ime.is_enabled() && !ime.is_composing());

    // Unclip and bump session: stale session refuses commit, reconcile starts fresh.
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    s1.set(2).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    ime.note(&ui, &NativeImeEvent::Enabled);
    assert!(
        !ime.is_enabled(),
        "stale session ignores Enabled before reconcile"
    );
    assert!(ime.reconcile(&ui));
    ime.receive(&mut ui, NativeImeEvent::Enabled).unwrap();
    assert!(ime.is_enabled());

    // Focus moves during the leading flush of receive: commit never leaks to second.
    let target = second.clone();
    let _task = ui.defer(move |ui| ui.focus(&target)).unwrap();
    ime.receive(&mut ui, NativeImeEvent::Commit("stale".into()))
        .unwrap();
    assert_eq!(ui.focused(), Some(second));
    assert_eq!(com1.borrow().as_str(), "å");
    assert_eq!(com2.borrow().as_str(), "");
    assert!(!ime.is_composing());
}

#[test]
fn clipped_caret_keeps_text_input_active_and_clears_preedit_after_reconcile_and_discarded_commits()
{
    use crate::TextEditError;
    use crate::host::{HostImeSession, NativeImeEvent};

    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let session = ui.signal(1_u64);
    let preedit = Rc::new(RefCell::new(String::new()));
    let committed = Rc::new(RefCell::new(String::new()));

    let root = ui
        .mount_tree(Element::new(
            "root",
            FixedPlacementHost::new(
                vec![("editor", Rect::new(0.0, 20.0, 100.0, 24.0).unwrap())],
                vec![Element::new(
                    "editor",
                    MiniEditor {
                        focused: false,
                        session,
                        current_session: 1,
                        preedit: Rc::clone(&preedit),
                        committed: Rc::clone(&committed),
                    },
                )],
            ),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let editor = ui.find(&root, &["editor"]).unwrap().unwrap();
    ui.focus(&editor).unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let mut ime = HostImeSession::new();
    assert!(ime.reconcile(&ui));
    ime.receive(&mut ui, NativeImeEvent::Enabled).unwrap();

    // Discarded commits (empty, control-only, oversized) must clear visible preedit.
    let oversized = "x".repeat(TextEditError::MAX_TEXT_BYTES + 1);
    for discarded in ["", "\u{0}\u{85}", oversized.as_str()] {
        ime.receive(
            &mut ui,
            NativeImeEvent::Preedit {
                text: "pending".into(),
                cursor: Some(0..7),
            },
        )
        .unwrap();
        assert_eq!(preedit.borrow().as_str(), "pending");
        ime.receive(&mut ui, NativeImeEvent::Commit(discarded.to_owned()))
            .unwrap();
        assert_eq!(
            preedit.borrow().as_str(),
            "",
            "discarded commit must clear previous preedit"
        );
        assert!(!ime.is_composing());
    }
    assert_eq!(committed.borrow().as_str(), "");

    // Clipped caret: interaction_state().text_input_active stays true, AND
    // reconcile() followed by Disabled still clears the editor's preedit.
    ime.receive(
        &mut ui,
        NativeImeEvent::Preedit {
            text: "clipped".into(),
            cursor: None,
        },
    )
    .unwrap();
    assert_eq!(preedit.borrow().as_str(), "clipped");
    ui.set_viewport(Viewport::new(200.0, 4.0, 1.0).unwrap())
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.text_input_state().is_none());
    assert!(
        ui.interaction_state().text_input_active,
        "text_input_active remains true while caret is clipped"
    );
    assert!(ime.reconcile(&ui));
    assert!(!ime.wanted());
    ime.receive(&mut ui, NativeImeEvent::Disabled).unwrap();
    assert_eq!(
        preedit.borrow().as_str(),
        "",
        "Disabled after clipped-caret reconcile must clear preedit"
    );
}
