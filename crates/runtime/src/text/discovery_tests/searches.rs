//! Searches that take more than one turn, driven by a runtime.

use super::*;

/// Shows "A★", prepared while it is measured or only while it is painted, and
/// counts how often and whether ★ has a glyph.
struct Star {
    paints: bool,
    prepared: Rc<Cell<usize>>,
    drawable: Rc<Cell<bool>>,
}
impl crate::Component for Star {
    fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &crate::MeasureContext<'_>,
        _: crate::Constraints,
    ) -> Result<crate::Size, RuntimeError> {
        if !self.paints {
            self.note(&cx.text("A★", None, TextStyle::Body)?);
        }
        Ok(crate::Size::new(50.0, 20.0).unwrap())
    }
    fn paint(&self, painter: &mut crate::Painter) -> Result<(), crate::DrawError> {
        if self.paints {
            self.note(&painter.text("A★", None, TextStyle::Body)?);
        }
        Ok(())
    }
}
impl Star {
    fn note(&self, layout: &TextLayout) {
        self.prepared.set(self.prepared.get() + 1);
        let missing = layout.shaped.lines().any(|line| {
            line.runs().any(|run| {
                run.clusters()
                    .any(|c| c.glyphs().any(|glyph| glyph.id == 0))
            })
        });
        self.drawable.set(!missing);
    }
}

/// Finds its font only after `needs` whole budgets, or never without one.
#[derive(Debug)]
struct SlowDiscovery {
    body: DiscoveredFamily,
    star: DiscoveredFamily,
    needs: Option<usize>,
    calls: Arc<AtomicUsize>,
}
impl FontDiscovery for SlowDiscovery {
    fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
        Ok(Some(self.body.clone()))
    }
    fn fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(match self.needs {
            Some(needs) if call >= needs => FallbackDiscovery::found(self.star.clone(), 1),
            _ => FallbackDiscovery::budget_exhausted(request.candidate_budget()),
        })
    }
}

/// Runs one star until the runtime can sleep: the flushes it took, the
/// preparations, the provider calls and whether the star has a glyph.
fn run_star(needs: Option<usize>, paints: bool) -> (usize, usize, usize, bool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let star =
        DiscoveredFamily::new(2, [build_synthetic_font(Some(('★', false)), None, 500)]).unwrap();
    let mut ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(SlowDiscovery {
            body: body.clone(),
            star: star.clone(),
            needs,
            calls: Arc::clone(&seen),
        }))
    }));
    let (prepared, drawable) = (Rc::default(), Rc::default());
    let probe = Star {
        paints,
        prepared: Rc::clone(&prepared),
        drawable: Rc::clone(&drawable),
    };
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(crate::Element::new("star", probe)).unwrap();
    let (mut flushes, mut next) = (0, Some(std::time::Duration::ZERO));
    while let Some(due) = next {
        flushes += 1;
        assert!(flushes < 1000, "the search ends");
        let _ = ui.flush(due).unwrap();
        let _ = ui.paint().unwrap();
        next = ui.next_deadline();
        assert_ne!(next, Some(due), "the search leaves time between its turns");
    }
    let calls = calls.load(Ordering::SeqCst);
    (flushes, prepared.get(), calls, drawable.get())
}

#[test]
fn an_unfinished_font_search_goes_on_until_the_character_is_shown() {
    for paints in [false, true] {
        let (flushes, _, calls, drawable) = run_star(Some(3), paints);
        assert!(drawable, "paints: {paints}");
        assert_eq!((flushes, calls), (4, 4), "paints: {paints}");
    }
}

#[test]
fn a_provider_that_never_gets_further_is_given_up() {
    let (_, prepared, calls, drawable) = run_star(None, false);
    assert!(!drawable);
    let turns = usize::from(fallback::MAX_SEARCH_TURNS);
    assert_eq!((prepared, calls), (turns, turns));
}

#[test]
fn a_family_refused_at_admission_leaves_the_search_going() {
    let log = Arc::new(MockLog::default());
    let seen = Arc::clone(&log);
    let star = Some(('★', false));
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let bitmap = build_synthetic_font(star, Some((b"sbix", vec![0; 8])), 500);
    let refused = DiscoveredFamily::new(2, [bitmap]).unwrap();
    let good = DiscoveredFamily::new(3, [build_synthetic_font(star, None, 500)]).unwrap();
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&seen),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: vec![('★', refused.clone()), ('★', good.clone())],
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    let _ = service.prepare("A★", None, 1.0, TextStyle::Body).unwrap();
    assert_eq!(log.fallback_calls.lock().unwrap().len(), 2);
    // The two source roles and the one admitted fallback.
    assert_eq!(service.registry.fallback_generation(), 3);
    assert_eq!(service.cache.len(), 1, "the search ended, so it is cached");
}

#[test]
fn a_skipped_unreadable_fallback_font_is_listed_once() {
    #[derive(Debug)]
    struct Broken(DiscoveredFamily);
    impl FontDiscovery for Broken {
        fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
            Ok(Some(self.0.clone()))
        }
        fn fallback(
            &mut self,
            _: &FontDiscoveryRequest<'_>,
        ) -> Result<FallbackDiscovery, FontDiscoveryError> {
            Ok(FallbackDiscovery::not_found(1).with_unreadable([failure()]))
        }
    }
    fn failure() -> FontDiscoveryError {
        FontDiscoveryError::io(
            "/fonts/broken.ttf",
            &std::io::ErrorKind::PermissionDenied.into(),
        )
    }
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let source = FontSource::with_discovery(move || Ok(Box::new(Broken(body.clone()))));
    let mut service = TextService::with_test_source(&source).unwrap();
    for text in ["★", "☆"] {
        let _ = service.prepare(text, None, 1.0, TextStyle::Body).unwrap();
    }
    assert_eq!(service.registry.unreadable_fonts(), [failure()]);
}

/// Never gets further with ①, and finds ② in its second query.
#[derive(Debug)]
struct TwoDiscovery {
    body: DiscoveredFamily,
    second: DiscoveredFamily,
    calls: Arc<Mutex<Vec<String>>>,
}
impl FontDiscovery for TwoDiscovery {
    fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
        Ok(Some(self.body.clone()))
    }
    fn fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(request.text().to_owned());
        let asked = calls.iter().filter(|text| *text == "②").count();
        Ok(if request.text() == "②" && asked > 1 {
            FallbackDiscovery::found(self.second.clone(), 1)
        } else {
            FallbackDiscovery::budget_exhausted(request.candidate_budget())
        })
    }
}
fn two_searches() -> (TextService, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let second =
        DiscoveredFamily::new(2, [build_synthetic_font(Some(('②', false)), None, 500)]).unwrap();
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(TwoDiscovery {
            body: body.clone(),
            second: second.clone(),
            calls: Arc::clone(&seen),
        }))
    });
    (TextService::with_test_source(&source).unwrap(), calls)
}
/// Prepares `text`, and whether its search is unfinished.
fn unfinished(service: &mut TextService, text: &str) -> bool {
    service.search.unfinished = false;
    let _ = service.prepare(text, None, 1.0, TextStyle::Body).unwrap();
    service.search.unfinished
}

#[test]
fn a_search_gets_one_budget_a_turn_however_often_its_text_is_prepared() {
    let (mut service, calls) = two_searches();
    for _ in 0..5 {
        assert!(unfinished(&mut service, "①"));
    }
    assert_eq!(*calls.lock().unwrap(), ["①"]);
    service.search.next_turn();
    assert!(unfinished(&mut service, "①"));
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[test]
fn searches_that_share_a_text_do_not_starve_each_other_and_all_end() {
    let (mut service, calls) = two_searches();
    let mut turns = 0;
    while unfinished(&mut service, "①②") {
        turns += 1;
        assert!(turns <= usize::from(fallback::MAX_SEARCH_TURNS) + 1);
        service.search.next_turn();
    }
    assert!(calls.lock().unwrap().iter().any(|text| text == "②"));
    assert_eq!(service.registry.fallback_generation(), 3, "② was found");
}

#[test]
fn a_search_that_was_given_up_leaves_later_ones_their_turns() {
    let (mut service, _) = two_searches();
    while unfinished(&mut service, "①") {
        service.search.next_turn();
    }
    assert!(unfinished(&mut service, "②"));
    service.search.next_turn();
    assert!(!unfinished(&mut service, "②"));
    assert_eq!(service.registry.fallback_generation(), 3, "② was found");
}

#[test]
fn absence_is_remembered_after_admitted_families_stayed_blank() {
    let log = Arc::new(MockLog::default());
    let seen = Arc::clone(&log);
    // Every font maps the character to a blank glyph.
    let blank = |id| {
        DiscoveredFamily::new(id, [build_synthetic_font(Some(('★', true)), None, 500)]).unwrap()
    };
    let (body, other) = (blank(1), blank(2));
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::clone(&seen),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: vec![('★', other.clone())],
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    for text in ["★", "A★", "B★"] {
        let _ = service.prepare(text, None, 1.0, TextStyle::Body).unwrap();
    }
    assert_eq!(
        log.fallback_calls.lock().unwrap().len(),
        2,
        "found, then none"
    );
}

#[test]
fn a_removed_text_leaves_no_wake_for_its_search() {
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let mut ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(SlowDiscovery {
            body: body.clone(),
            star: body.clone(),
            needs: None,
            calls: Arc::default(),
        }))
    }));
    let star = Star {
        paints: false,
        prepared: Rc::default(),
        drawable: Rc::default(),
    };
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let id = ui.mount_tree(crate::Element::new("star", star)).unwrap();
    let _ = ui.flush(std::time::Duration::ZERO).unwrap();
    assert!(ui.next_deadline().is_some());
    ui.unmount(&id).unwrap();
    let _ = ui.flush(ui.now()).unwrap();
    assert_eq!(ui.next_deadline(), None);
}

/// Shows every text of `texts`, each measured by itself.
struct Many(Vec<String>);
impl crate::Component for Many {
    fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &crate::MeasureContext<'_>,
        _: crate::Constraints,
    ) -> Result<crate::Size, RuntimeError> {
        for text in &self.0 {
            let _ = cx.paragraph(text, None, TextStyle::Body, crate::ParagraphDirection::Auto)?;
        }
        Ok(crate::Size::new(50.0, 20.0).unwrap())
    }
}

/// How many turns `texts` took until the runtime could sleep, over a provider
/// that ends every search at once or never.
fn turns_of(texts: Vec<String>, ends: bool) -> usize {
    #[derive(Debug)]
    struct Nothing(DiscoveredFamily, bool);
    impl FontDiscovery for Nothing {
        fn role(&mut self, _: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
            Ok(Some(self.0.clone()))
        }
        fn fallback(
            &mut self,
            request: &FontDiscoveryRequest<'_>,
        ) -> Result<FallbackDiscovery, FontDiscoveryError> {
            Ok(if self.1 {
                FallbackDiscovery::not_found(1)
            } else {
                FallbackDiscovery::budget_exhausted(request.candidate_budget())
            })
        }
    }
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let mut ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(Nothing(body.clone(), ends)))
    }));
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(crate::Element::new("many", Many(texts)))
        .unwrap();
    let (mut turns, mut next) = (0, Some(std::time::Duration::ZERO));
    while let Some(due) = next {
        turns += 1;
        assert!(turns < 600, "the search ends");
        let _ = ui.flush(due).unwrap();
        next = ui.next_deadline();
    }
    turns
}
/// `count` distinct characters without a glyph.
fn missing(count: u32) -> impl Iterator<Item = char> {
    (0x4e00..0x4e00 + count).filter_map(char::from_u32)
}

#[test]
fn more_missing_characters_than_the_runtime_remembers_still_end() {
    let turns = turns_of(vec![missing(4_129).collect()], true);
    assert!(turns > 100, "most of them were searched for: {turns}");
}

/// The limits themselves, without preparing thousands of texts each turn.
#[test]
fn a_run_with_too_many_searches_refuses_new_ones_but_ends_the_old() {
    let key = |c: char| registry::NegativeKey {
        text: c.to_string(),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
        primary_family: 0,
    };
    let mut run = fallback::SearchRun::default();
    let mut turns = 0;
    loop {
        let mut left = 0;
        for c in missing(4_097) {
            let key = key(c);
            if !run.refuses(&key) {
                if run.wait(&key, true) {
                    left += 1;
                } else {
                    run.end_absent(&key);
                }
            }
        }
        if left == 0 {
            break;
        }
        turns += 1;
        assert!(turns < fallback::MAX_SEARCH_TURNS);
        run.next_turn();
    }
    assert_eq!(turns, fallback::MAX_SEARCH_TURNS - 1);
    run.end();
    assert!(!run.active() && !run.refuses(&key('a')));
}

#[test]
fn a_search_put_off_by_another_also_waits_for_the_next_turn() {
    let (mut service, calls) = two_searches();
    for _ in 0..3 {
        assert!(unfinished(&mut service, "①②"));
        assert!(unfinished(&mut service, "②"));
    }
    assert_eq!(*calls.lock().unwrap(), ["①"]);
}

/// A runtime whose provider never gets further, showing one star that is
/// painted or measured, and the count of the provider's calls.
fn endless_star(paints: bool) -> (crate::Runtime, crate::WidgetId, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let body = DiscoveredFamily::new(1, [build_synthetic_font(None, None, 500)]).unwrap();
    let mut ui = crate::Runtime::with_fonts(FontSource::with_discovery(move || {
        Ok(Box::new(SlowDiscovery {
            body: body.clone(),
            star: body.clone(),
            needs: None,
            calls: Arc::clone(&seen),
        }))
    }));
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let star = Star {
        paints,
        prepared: Rc::default(),
        drawable: Rc::default(),
    };
    let id = ui.mount_tree(crate::Element::new("star", star)).unwrap();
    (ui, id, calls)
}

/// Another window's flush comes between the turn and the measurement.
#[test]
fn a_search_in_a_second_window_keeps_count_of_its_turns() {
    let (mut ui, star, calls) = endless_star(false);
    let options = crate::NativeWindowOptions::new("Other").unwrap();
    let prepared = ui.prepare_detach(&star, options).unwrap();
    let _ = ui.commit_detach(prepared).unwrap();
    let mut next = Some(ui.now());
    let mut flushes = 0;
    while let Some(due) = next {
        flushes += 1;
        assert!(flushes < 1000, "the search ends");
        let _ = ui.flush_windows(due).unwrap();
        next = ui.application_deadline();
    }
    let calls = calls.load(Ordering::SeqCst);
    assert_eq!(calls, usize::from(fallback::MAX_SEARCH_TURNS));
}

#[test]
fn laying_out_again_before_the_next_turn_does_not_ask_again() {
    let (mut ui, _, calls) = endless_star(false);
    let _ = ui.flush(std::time::Duration::ZERO).unwrap();
    for width in 0..4_u8 {
        ui.set_viewport(crate::Viewport::new(150.0 + f32::from(width), 90.0, 1.0).unwrap())
            .unwrap();
        let _ = ui.flush(ui.now()).unwrap();
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let due = ui.next_deadline().unwrap();
    let _ = ui.flush(due).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_hidden_text_ends_the_run_and_goes_on_when_it_is_shown() {
    for paints in [false, true] {
        let (mut ui, star, calls) = endless_star(paints);
        let _ = ui.flush(std::time::Duration::ZERO).unwrap();
        let _ = ui.paint().unwrap();
        ui.set_visible(&star, false).unwrap();
        for seconds in 1..4 {
            let _ = ui.flush(std::time::Duration::from_secs(seconds)).unwrap();
            let _ = ui.paint().unwrap();
            assert_eq!(ui.next_deadline(), None);
        }
        let before = calls.load(Ordering::SeqCst);
        ui.set_visible(&star, true).unwrap();
        let _ = ui.flush(ui.now()).unwrap();
        let _ = ui.paint().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), before + 1);
        assert!(ui.next_deadline().is_some());
    }
}

#[test]
fn a_search_that_goes_on_leaves_a_drag_alone() {
    struct Drag(Rc<Cell<usize>>);
    impl crate::Component for Drag {
        fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn pointer_input(
            &mut self,
            cx: &mut crate::EventContext,
            _: crate::PointerEvent,
        ) -> Result<crate::InputOutcome, RuntimeError> {
            cx.capture_pointer()?;
            Ok(crate::InputOutcome::Handled)
        }
        fn cancel_input(&mut self, _: &mut crate::EventContext) {
            self.0.set(self.0.get() + 1);
        }
    }
    let (mut ui, _, calls) = endless_star(false);
    let cancelled = Rc::new(Cell::new(0));
    let drag = Drag(Rc::clone(&cancelled));
    ui.mount_tree(crate::Element::new("drag", drag)).unwrap();
    let _ = ui.flush(std::time::Duration::ZERO).unwrap();
    let press = crate::PointerKind::Press(crate::PointerButton::Primary);
    let event = crate::PointerEvent::new(crate::Point::new(5.0, 5.0).unwrap(), press);
    assert_eq!(
        ui.pointer_input(event).unwrap(),
        crate::InputOutcome::Handled
    );
    for _ in 0..3 {
        let due = ui.next_deadline().unwrap();
        let _ = ui.flush(due).unwrap();
    }
    assert!(calls.load(Ordering::SeqCst) > 1);
    assert_eq!(cancelled.get(), 0);
}

#[test]
fn a_search_that_misses_turns_keeps_its_count() {
    let key = |text: &str| registry::NegativeKey {
        text: text.to_owned(),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
        primary_family: 0,
    };
    let mut run = fallback::SearchRun::default();
    let mut turns = 0;
    // Two windows are painted in turn, so each prepares its text in every other.
    while run.wait(&key(["a", "b"][turns % 2]), true) {
        turns += 1;
        assert!(turns <= 2 * usize::from(fallback::MAX_SEARCH_TURNS));
        run.next_turn();
    }
}

/// The first flush after a pause already starts without the finished run.
#[test]
fn a_finished_run_is_forgotten_by_the_first_flush_after_a_pause() {
    let (mut ui, star, _) = endless_star(false);
    let _ = ui.flush(std::time::Duration::ZERO).unwrap();
    while let Some(due) = ui.next_deadline() {
        let _ = ui.flush(due).unwrap();
    }
    ui.unmount(&star).unwrap();
    assert!(ui.shared.font_search_active());
    let later = ui.now() + std::time::Duration::from_secs(2);
    let _ = ui.flush(later).unwrap();
    assert!(!ui.shared.font_search_active());
}

#[test]
fn admitted_families_that_do_not_map_a_blank_character_cost_no_pass() {
    let family = |id, ch, blank| {
        DiscoveredFamily::new(id, [build_synthetic_font(Some((ch, blank)), None, 500)]).unwrap()
    };
    let others: Vec<char> = ('①'..='⑮').collect();
    let mut fallbacks: Vec<_> = (100..)
        .zip(&others)
        .map(|(id, &ch)| (ch, family(id, ch, false)))
        .collect();
    fallbacks.push(('★', family(50, '★', false)));
    // The primary font maps the star to a blank glyph.
    let body = family(1, '★', true);
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::default(),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: fallbacks.clone(),
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    for ch in &others {
        let _ = service
            .prepare(&ch.to_string(), None, 1.0, TextStyle::Body)
            .unwrap();
    }
    let layout = service.prepare("★", None, 1.0, TextStyle::Body).unwrap();
    assert!(layout.ink.is_some(), "the star is drawn");
}

#[test]
fn an_admitted_family_that_has_a_letter_and_its_accent_repairs_the_blank_whole() {
    let family = |id, ch, blank| {
        DiscoveredFamily::new(id, [build_synthetic_font(Some((ch, blank)), None, 500)]).unwrap()
    };
    let (body, accent) = (family(1, 'é', true), family(2, '\u{301}', false));
    let source = FontSource::with_discovery(move || {
        Ok(Box::new(ScriptedDiscovery {
            log: Arc::default(),
            body: Some(body.clone()),
            mono: Some(body.clone()),
            fallbacks: vec![('\u{301}', accent.clone())],
            exhaust_budget: false,
            role_error: None,
        }))
    });
    let mut service = TextService::with_test_source(&source).unwrap();
    let mut ink = |text| {
        let layout = service.prepare(text, None, 1.0, TextStyle::Body).unwrap();
        layout.ink.is_some()
    };
    assert!(!ink("é"), "no family is admitted yet");
    assert!(ink("x\u{301}"));
    assert!(ink("é "), "drawn from its parts");
}
