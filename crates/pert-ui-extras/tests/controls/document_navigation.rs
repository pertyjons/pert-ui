//! Application navigation, line numbers and the caret line in documents.
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use pert_ui_extras::document::*;
use std::{cell::RefCell, rc::Rc, time::Duration};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn frame(ui: &mut Runtime) {
    ui.flush(Duration::ZERO).unwrap();
    ui.paint().unwrap();
}
fn prop(ui: &Runtime, name: &str) -> InspectValue {
    ui.inspect()
        .components
        .into_iter()
        .find(|c| c.key == "editor")
        .unwrap()
        .details
        .properties[name]
        .clone()
}
fn scroll(ui: &Runtime) -> f64 {
    let InspectValue::Number(n) = prop(ui, "scroll") else {
        panic!("scroll is a number")
    };
    n
}
fn selected(ui: &Runtime) -> String {
    let InspectValue::Text(s) = prop(ui, "selection") else {
        panic!("selection is text")
    };
    s
}
fn visible(ui: &Runtime) -> std::ops::Range<usize> {
    let InspectValue::Text(s) = prop(ui, "visible_paragraphs") else {
        panic!("visible_paragraphs is text")
    };
    let (a, b) = s.split_once("..").unwrap();
    a.parse().unwrap()..b.parse().unwrap()
}
fn window(width: f32) -> Result<Runtime> {
    let ui = Runtime::new();
    ui.set_viewport(Viewport::new(width, 140., 1.)?)?;
    Ok(ui)
}

#[test]
fn offscreen_range_is_revealed_without_focus_or_history() -> Result {
    let mut ui = window(300.)?;
    let text = ui.signal(TextDocument::new(
        &("a long row that wraps over several visual lines here\n".repeat(400) + "needle"),
    )?);
    let query = ui.signal(String::new());
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = events.clone();
    let controller = DocumentController::new(&ui);
    let root = ui.mount_tree(Element::new(
        "page",
        Column::new([
            Element::new("query", TextField::new(query)),
            Element::new(
                "editor",
                Document::edit(text.clone())
                    .controller(&controller)
                    .on_selection_change(move |s, _, origin| {
                        log.borrow_mut().push((origin, s.range()));
                        Ok(())
                    }),
            )
            .with_grow(1),
        ]),
    ))?;
    frame(&mut ui);
    let (field, editor) = (
        ui.children(&root)?[0].clone(),
        ui.children(&root)?[1].clone(),
    );
    ui.focus(&editor)?;
    ui.text_input("x")?;
    ui.focus(&field)?;
    frame(&mut ui);
    events.borrow_mut().clear();

    let doc = text.get()?;
    let at = doc.len() - "needle".len();
    assert!(controller.select(&doc.revision(), at, doc.len())?);
    frame(&mut ui);
    assert_eq!(selected(&ui), format!("{at}..{}", doc.len()));
    assert!(visible(&ui).contains(&400));
    assert_eq!(ui.focused(), Some(field));
    assert_eq!(
        *events.borrow(),
        [(ChangeOrigin::Application, at..doc.len())]
    );

    // The same range scrolls back without a report, and leaves the next
    // movement to the user.
    let top = scroll(&ui);
    ui.pointer_input(PointerEvent::new(
        Point::new(50., 100.)?,
        PointerKind::Scroll(Point::new(0., -3000.)?),
    ))?;
    frame(&mut ui);
    assert!(scroll(&ui) < top);
    assert!(controller.select(&doc.revision(), at, doc.len())?);
    frame(&mut ui);
    assert!(visible(&ui).contains(&400));
    assert_eq!(events.borrow().len(), 1);
    ui.focus(&editor)?;
    ui.key_input(KeyCode::ArrowLeft, KeyAction::Press)?;
    ui.key_input(KeyCode::ArrowLeft, KeyAction::Release)?;
    frame(&mut ui);
    assert_eq!(events.borrow()[1], (ChangeOrigin::User, at..at));

    // The earlier edit can still be undone.
    ui.key_input(KeyCode::primary(), KeyAction::Press)?;
    ui.key_input(KeyCode::KeyZ, KeyAction::Press)?;
    ui.key_input(KeyCode::KeyZ, KeyAction::Release)?;
    ui.key_input(KeyCode::primary(), KeyAction::Release)?;
    assert_eq!(text.get()?.len(), doc.len() - 1);
    Ok(())
}

#[test]
fn stale_revisions_and_invalid_offsets_are_refused() -> Result {
    let mut ui = window(300.)?;
    let text = ui.signal(TextDocument::new("e\u{301}x\ntwo")?);
    let controller = DocumentController::new(&ui);
    let first = text.get()?.revision();
    assert!(!controller.select(&first, 0, 0)?, "not mounted yet");
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(text.clone()).controller(&controller),
    ))?;
    frame(&mut ui);
    assert!(controller.select(&first, 4, 8)?);
    for (a, b) in [(1, 4), (0, 3 - 2), (0, 9)] {
        assert!(controller.select(&first, a, b).is_err(), "{a}..{b}");
    }
    frame(&mut ui);
    assert_eq!(selected(&ui), "4..8", "errors keep the accepted request");

    // Accepted, then overtaken by a replacement before the update.
    assert!(controller.select(&first, 5, 5)?);
    text.set(TextDocument::new("replaced")?)?;
    assert!(!controller.select(&first, 0, 0)?);
    frame(&mut ui);
    assert_eq!(selected(&ui), "0..0");

    // A request for the replacement may precede its first update.
    let next = TextDocument::new("third text")?;
    text.set(next.clone())?;
    assert!(controller.select(&next.revision(), 6, 10)?);
    frame(&mut ui);
    assert_eq!(selected(&ui), "6..10");

    // A hidden document applies the newest request once shown.
    ui.set_visible(&id, false)?;
    frame(&mut ui);
    assert!(controller.select(&next.revision(), 1, 1)?);
    assert!(controller.select(&next.revision(), 2, 3)?);
    ui.set_visible(&id, true)?;
    frame(&mut ui);
    assert_eq!(selected(&ui), "2..3");

    assert!(controller.select(&next.revision(), 4, 4)?);
    ui.unmount(&id)?;
    assert!(!controller.select(&next.revision(), 0, 0)?);
    ui.mount_tree(Element::new(
        "editor",
        Document::edit(text).controller(&controller),
    ))?;
    frame(&mut ui);
    assert_eq!(selected(&ui), "0..0", "a request ends with its document");
    Ok(())
}

#[test]
fn a_redescribed_controller_follows_the_source_and_the_old_one_disconnects() -> Result {
    let mut ui = window(300.)?;
    let (a, b) = (
        ui.signal(TextDocument::new("first")?),
        ui.signal(TextDocument::new("second")?),
    );
    let (old, new) = (DocumentController::new(&ui), DocumentController::new(&ui));
    let element = |text: &Signal<TextDocument>, c: &DocumentController| {
        vec![Element::new(
            "editor",
            Document::edit(text.clone()).controller(c),
        )]
    };
    let root = ui.mount_tree(Element::new("row", Row::new(element(&a, &old))))?;
    frame(&mut ui);
    ui.reconcile_children(&root, element(&b, &old))?;
    assert!(!old.select(&a.get()?.revision(), 1, 1)?);
    assert!(old.select(&b.get()?.revision(), 1, 4)?);
    frame(&mut ui);
    assert_eq!(selected(&ui), "1..4");
    // Both sources hold the same revision, but the request was for `b`.
    let clone = ui.signal(b.get()?);
    assert!(old.select(&b.get()?.revision(), 2, 5)?);
    ui.reconcile_children(&root, element(&clone, &old))?;
    frame(&mut ui);
    assert_eq!(selected(&ui), "0..0");
    ui.reconcile_children(&root, element(&b, &new))?;
    frame(&mut ui);
    assert!(!old.select(&b.get()?.revision(), 0, 0)?);
    assert!(new.select(&b.get()?.revision(), 2, 2)?);
    frame(&mut ui);
    assert_eq!(selected(&ui), "2..2");
    Ok(())
}

#[test]
fn a_controller_moves_between_siblings_in_either_order() -> Result {
    let mut ui = window(300.)?;
    let text = ui.signal(TextDocument::new("text")?);
    let controller = DocumentController::new(&ui);
    let pair = |holder: usize| {
        ["first", "second"]
            .into_iter()
            .enumerate()
            .map(move |(i, key)| (i == holder, key))
    };
    let describe = |holder: usize| -> Vec<Element> {
        pair(holder)
            .map(|(holds, key)| {
                let document = Document::edit(text.clone());
                Element::new(
                    key,
                    if holds {
                        document.controller(&controller)
                    } else {
                        document
                    },
                )
            })
            .collect()
    };
    let root = ui.mount_tree(Element::new("row", Row::new(describe(1))))?;
    frame(&mut ui);
    for holder in [0, 1, 0] {
        ui.reconcile_children(&root, describe(holder))?;
        assert!(
            controller.select(&text.get()?.revision(), 1, 1)?,
            "{holder}"
        );
        frame(&mut ui);
    }
    Ok(())
}

#[test]
fn a_selection_in_a_new_source_is_reported_as_the_applications() -> Result {
    let mut ui = window(300.)?;
    let controller = DocumentController::new(&ui);
    let events = Rc::new(RefCell::new(Vec::new()));
    let describe = |text: &Signal<TextDocument>| {
        let log = events.clone();
        vec![Element::new(
            "editor",
            Document::edit(text.clone())
                .controller(&controller)
                .on_selection_change(move |s, _, origin| {
                    log.borrow_mut().push((origin, s.range()));
                    Ok(())
                }),
        )]
    };
    let (a, b) = (
        ui.signal(TextDocument::new("first")?),
        ui.signal(TextDocument::new("second")?),
    );
    let root = ui.mount_tree(Element::new("row", Row::new(describe(&a))))?;
    frame(&mut ui);
    ui.reconcile_children(&root, describe(&b))?;
    assert!(controller.select(&b.get()?.revision(), 1, 3)?);
    frame(&mut ui);
    assert_eq!(
        *events.borrow(),
        [
            (ChangeOrigin::Redescription, 0..0),
            (ChangeOrigin::Application, 1..3)
        ]
    );
    Ok(())
}

#[test]
fn the_focus_is_in_view_after_unmeasured_wrapped_paragraphs() -> Result {
    let mut ui = window(300.)?;
    let long = "many words that wrap ".repeat(40);
    let text = ui.signal(TextDocument::new(&format!(
        "{long}\n{long}\nfocus\n{}",
        "tail\n".repeat(300)
    ))?);
    let controller = DocumentController::new(&ui);
    ui.mount_tree(Element::new(
        "editor",
        Document::edit(text.clone()).controller(&controller),
    ))?;
    frame(&mut ui);
    let doc = text.get()?;
    let end = doc.len();
    assert!(controller.select(&doc.revision(), end, end)?);
    frame(&mut ui);
    // Another width forgets the measured heights.
    ui.set_viewport(Viewport::new(280., 140., 1.)?)?;
    frame(&mut ui);
    let focus = doc.paragraph_start(2).unwrap();
    assert!(controller.select(&doc.revision(), long.len() - 1, focus)?);
    frame(&mut ui);
    assert!(visible(&ui).contains(&2), "{:?}", visible(&ui));
    Ok(())
}

#[test]
fn a_request_ends_composition_and_pointer_selection() -> Result {
    let mut ui = window(300.)?;
    let text = ui.signal(TextDocument::new(&"some row\n".repeat(100))?);
    let controller = DocumentController::new(&ui);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(text.clone()).controller(&controller),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    let doc = text.get()?;
    ui.text_preedit(&TextPreedit::new("x", Some(1..1))?)?;
    frame(&mut ui);
    let session = ui.text_input_state().unwrap().1.session;
    let at = doc.paragraph_start(60).unwrap();
    assert!(controller.select(&doc.revision(), at, at + 4)?);
    frame(&mut ui);
    assert_ne!(ui.text_input_state().unwrap().1.session, session);
    assert_eq!(text.get()?.revision(), doc.revision());
    assert_eq!(selected(&ui), format!("{at}..{}", at + 4));
    assert!(visible(&ui).contains(&60));

    ui.pointer_input(PointerEvent::new(
        Point::new(20., 20.)?,
        PointerKind::Press(PointerButton::Primary),
    ))?;
    assert!(controller.select(&doc.revision(), 0, 4)?);
    frame(&mut ui);
    ui.pointer_input(PointerEvent::new(Point::new(90., 90.)?, PointerKind::Move))?;
    frame(&mut ui);
    assert_eq!(selected(&ui), "0..4");
    Ok(())
}

/// Runs `check` on a layout arranged at its own local origin.
struct Probe(Rc<RefCell<DocumentLayout>>, Size);
impl Component for Probe {
    fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        _: &MeasureContext<'_>,
        _: Constraints,
    ) -> std::result::Result<Size, RuntimeError> {
        Ok(self.1)
    }
    fn arrange(
        &self,
        cx: &mut ArrangeContext<'_>,
        size: Size,
    ) -> std::result::Result<(), RuntimeError> {
        self.0.borrow().arrange(cx.measurement(), size)
    }
    fn paint(&self, p: &mut Painter) -> std::result::Result<(), DrawError> {
        self.0.borrow().paint(p)
    }
}
fn arranged(layout: DocumentLayout) -> Result<Rc<RefCell<DocumentLayout>>> {
    let layout = Rc::new(RefCell::new(layout));
    let mut ui = window(300.)?;
    ui.mount_tree(Element::new(
        "probe",
        Probe(layout.clone(), Size::new(300., 140.)?),
    ))?;
    frame(&mut ui);
    Ok(layout)
}

#[test]
fn the_margin_takes_its_width_from_the_text_and_presses_reach_line_starts() -> Result {
    let text = TextDocument::new("first\nsecond\nthird")?;
    let plain = arranged(DocumentLayout::new(text.clone()))?;
    let numbered = arranged(DocumentLayout::new(text).line_numbers(true))?;
    let margin = plain.borrow().text_width() - numbered.borrow().text_width();
    assert!(margin > 10. && margin < 80., "{margin}");
    let caret = numbered.borrow().caret().unwrap();
    let shift = caret.x() - plain.borrow().caret().unwrap().x();
    assert!((shift - margin).abs() < 0.01, "{shift} {margin}");

    let y = caret.height() * 1.5;
    let mut layout = numbered.borrow_mut();
    assert!(layout.place(Point::new(2., y)?, SelectionExtension::Collapse)?);
    assert_eq!(layout.selection().focus_byte(), 6);
    let point = Point::new(margin + 1., y)?;
    layout.place(point, SelectionExtension::Collapse)?;
    assert_eq!(layout.selection().focus_byte(), 6);
    // Four digits need a wider margin than three.
    let long = TextDocument::new(&"\n".repeat(1200))?;
    let long = arranged(DocumentLayout::new(long).line_numbers(true))?;
    assert!(long.borrow().text_width() < layout.text_width());
    Ok(())
}

#[test]
fn both_ends_of_a_range_are_revealed_horizontally() -> Result {
    let mut ui = window(300.)?;
    let row = format!("{}needle{}", "a".repeat(200), "b".repeat(200));
    let text = ui.signal(TextDocument::new(&row)?);
    let controller = DocumentController::new(&ui);
    let id = ui.mount_tree(Element::new(
        "editor",
        Document::edit(text.clone())
            .wrap(false)
            .line_numbers(true)
            .controller(&controller),
    ))?;
    frame(&mut ui);
    ui.focus(&id)?;
    let revision = text.get()?.revision();
    // Arriving from the right, the whole word is in view: its start is not
    // behind the margin.
    assert!(controller.select(&revision, 406, 406)?);
    frame(&mut ui);
    assert!(controller.select(&revision, 200, 206)?);
    frame(&mut ui);
    let end = ui.text_input_state().unwrap().1.caret.x();
    assert!(controller.select(&revision, 200, 200)?);
    frame(&mut ui);
    let start = ui.text_input_state().unwrap().1.caret.x();
    assert!(start > 10. && end > start, "{start} {end}");
    Ok(())
}

struct Shot {
    pixels: Vec<u8>,
    width: usize,
}
impl Shot {
    fn new(ui: &mut Runtime) -> Result<Self> {
        ui.flush(Duration::ZERO)?;
        let frame = pert_ui::cpu::CpuRenderer::new().render(&ui.paint()?)?;
        Ok(Self {
            pixels: frame.pixels().to_vec(),
            width: frame.pixels().len() / 4 / 140,
        })
    }
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width + x) * 4;
        self.pixels[i..i + 4].try_into().unwrap()
    }
    /// Rows of `x` columns, for comparing one part of two pictures.
    fn columns(&self, x: std::ops::Range<usize>) -> Vec<[u8; 4]> {
        (0..140)
            .flat_map(|y| x.clone().map(move |x| (x, y)))
            .map(|(x, y)| self.at(x, y))
            .collect()
    }
}

#[test]
fn wrapped_lines_are_numbered_once_and_the_margin_stays_in_place() -> Result {
    let mut ui = window(300.)?;
    let text = TextDocument::new(&format!("{}\nlast", "word ".repeat(15)))?;
    let editor = |wrap, numbers| {
        vec![Element::new(
            "editor",
            Document::view(text.clone())
                .wrap(wrap)
                .line_numbers(numbers),
        )]
    };
    let root = ui.mount_tree(Element::new("page", Column::new(editor(true, true))))?;
    let wrapped = Shot::new(&mut ui)?;
    assert!(wrapped.at(0, 139) != wrapped.at(200, 139), "margin fill");
    // Count the vertical runs of ink in the margin.
    let paper = wrapped.at(0, 139);
    let inked = (0..140)
        .map(|y| (0..35).any(|x| wrapped.at(x, y) != paper))
        .collect::<Vec<_>>();
    let runs = inked.windows(2).filter(|w| !w[0] && w[1]).count();
    assert_eq!(runs, 2);

    ui.reconcile_children(&root, editor(false, true))?;
    let before = Shot::new(&mut ui)?;
    ui.pointer_input(PointerEvent::new(
        Point::new(100., 10.)?,
        PointerKind::Scroll(Point::new(120., 0.)?),
    ))?;
    let after = Shot::new(&mut ui)?;
    assert!(before.columns(0..35) == after.columns(0..35));
    assert!(before.columns(45..280) != after.columns(45..280));
    Ok(())
}

#[test]
fn the_caret_line_is_filled_behind_selection_and_preedit_in_both_modes() -> Result {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut ui = window(300.)?;
        ui.theme().set_mode(mode)?;
        let palette = ui.theme().palette(mode)?;
        let close = |pixel: [u8; 4], role| {
            let color = palette.color(role).to_srgb8();
            pixel.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 4)
        };
        let text = ui.signal(TextDocument::new("one\nt  o\nthree")?);
        let controller = DocumentController::new(&ui);
        let id = ui.mount_tree(Element::new(
            "editor",
            Document::edit(text.clone())
                .highlight_caret_line(true)
                .controller(&controller),
        ))?;
        ui.focus(&id)?;
        frame(&mut ui);
        let height = ui.text_input_state().unwrap().1.caret.height();
        let line = |n: f32| (height * (n + 0.5)) as usize;
        let shot = Shot::new(&mut ui)?;
        assert!(close(shot.at(200, line(0.)), ColorRole::SurfaceHover));
        assert!(!close(shot.at(200, line(1.)), ColorRole::SurfaceHover));
        // The two selected spaces show the selection fill, not the line's.
        assert!(controller.select(&text.get()?.revision(), 5, 7)?);
        frame(&mut ui);
        let end = ui.text_input_state().unwrap().1.caret.x() as usize;
        let shot = Shot::new(&mut ui)?;
        assert!(close(shot.at(end - 4, line(1.)), ColorRole::TextSelection));
        assert!(close(shot.at(200, line(1.)), ColorRole::SurfaceHover));
        assert!(!close(shot.at(200, line(0.)), ColorRole::SurfaceHover));
        // The underline of a composition stays visible on the fill.
        ui.text_preedit(&TextPreedit::new("   ", Some(0..0))?)?;
        let shot = Shot::new(&mut ui)?;
        assert!((line(1.)..line(2.)).any(|y| close(shot.at(end, y), ColorRole::OnSurface)));
        assert!(close(shot.at(200, line(1.)), ColorRole::SurfaceHover));
    }
    Ok(())
}
