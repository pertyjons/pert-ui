//! Application navigation, line numbers and the caret line in documents.
use super::font;
use pert_ui::testing::Driver;
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use pert_ui_extras::document::*;
use std::{cell::RefCell, rc::Rc};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn frame(ui: &mut Runtime) {
    ui.flush(ui.now()).unwrap();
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
    let ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(width, 140., 1.)?)?;
    Ok(ui)
}

#[test]
fn wrapped_rtl_spaces_keep_the_drawn_caret_at_the_ime_anchor() -> Result {
    for numbered in [false, true] {
        let mut ui = window(300.)?;
        let text = ui.signal(TextDocument::new(&format!("שלום{}שלום", " ".repeat(80)))?);
        let controller = DocumentController::new(&ui);
        let id = ui.mount_tree(Element::new(
            "editor",
            Document::edit(text.clone())
                .line_numbers(numbered)
                .controller(&controller),
        ))?;
        frame(&mut ui);
        ui.focus(&id)?;
        assert!(controller.select(&text.get()?.revision(), 60, 60)?);
        ui.flush(ui.now())?;
        let scene = ui.paint()?;
        let anchor = ui.text_input_state().unwrap().1.caret;
        assert!(
            scene.commands().iter().any(|command| matches!(command,
                DrawCommand::FillRect { rect, .. } if *rect == anchor
            )),
            "expected a caret at {anchor:?}"
        );
    }
    Ok(())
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
    Driver::new(&mut ui).pointer(
        Point::new(50., 100.)?,
        PointerKind::Scroll(Point::new(0., -3000.)?),
    )?;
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
    Driver::new(&mut ui).pointer(Point::new(90., 90.)?, PointerKind::Move)?;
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
        ui.flush(ui.now())?;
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
        let marks = ui.signal(Some(DocumentDecorations::new(
            &text.get()?,
            [
                DocumentDecoration::LineBackground(0, ColorRole::PrimaryContainer),
                DocumentDecoration::LineBackground(1, ColorRole::PrimaryContainer),
            ],
        )?));
        let controller = DocumentController::new(&ui);
        let id = ui.mount_tree(Element::new(
            "editor",
            Document::edit(text.clone())
                .highlight_caret_line(true)
                .decorations(marks.read_only())
                .controller(&controller),
        ))?;
        ui.focus(&id)?;
        frame(&mut ui);
        let height = ui.text_input_state().unwrap().1.caret.height();
        let line = |n: f32| (height * (n + 0.5)) as usize;
        let shot = Shot::new(&mut ui)?;
        assert!(close(shot.at(200, line(0.)), ColorRole::SurfaceHover));
        assert!(close(shot.at(200, line(1.)), ColorRole::PrimaryContainer));
        // The two selected spaces show the selection fill, not the line's.
        assert!(controller.select(&text.get()?.revision(), 5, 7)?);
        frame(&mut ui);
        let end = ui.text_input_state().unwrap().1.caret.x() as usize;
        let shot = Shot::new(&mut ui)?;
        assert!(close(shot.at(end - 4, line(1.)), ColorRole::TextSelection));
        assert!(close(shot.at(200, line(1.)), ColorRole::SurfaceHover));
        assert!(close(shot.at(200, line(0.)), ColorRole::PrimaryContainer));
        // The underline of a composition stays visible on the fill.
        ui.text_preedit(&TextPreedit::new("   ", Some(0..0))?)?;
        let shot = Shot::new(&mut ui)?;
        assert!((line(1.)..line(2.)).any(|y| close(shot.at(end, y), ColorRole::OnSurface)));
        assert!(close(shot.at(200, line(1.)), ColorRole::SurfaceHover));
    }
    Ok(())
}

/// Two fonts with the same space; `m` is twice as wide in the second.
fn font_pair(ui: &Runtime) -> Result<[FontId; 2]> {
    let font = |m| {
        let data = font::boxes(move |c| if c == 'm' { m } else { 500 }, |_| 0);
        ui.fonts().register(data)
    };
    Ok([font(500)?, font(1000)?])
}
fn wheel(ui: &mut Runtime, y: f32) -> Result {
    let kind = PointerKind::Scroll(Point::new(0., y)?);
    Driver::new(ui).pointer(Point::new(100., 70.)?, kind)?;
    frame(ui);
    Ok(())
}
fn thumb(ui: &mut Runtime) -> Result<Rect> {
    let color = Palette::dark().color(ColorRole::ScrollbarThumb);
    let scene = ui.paint()?;
    let mut found = scene.commands().iter().filter_map(|c| match c {
        DrawCommand::FillRect { rect, color: c } if *c == color => Some(*rect),
        _ => None,
    });
    Ok(found.next().ok_or("no thumb")?)
}

#[test]
fn a_font_with_the_same_space_measures_offscreen_rows_again() -> Result {
    let text = TextDocument::new(&vec!["mmmm mmmm ".repeat(8); 12].join("\n"))?;
    // Measures every row with the first font, returns to `stop` and changes
    // to the second.
    let run = |text: &TextDocument, stop: f32| -> Result<Runtime> {
        let mut ui = window(300.)?;
        let [narrow, wide] = font_pair(&ui)?;
        ui.fonts().set_default(FontRole::Body, narrow)?;
        let view = Document::view(text.clone()).style(TextStyle::Body);
        ui.mount_tree(Element::new("editor", view))?;
        frame(&mut ui);
        for _ in 0..200 {
            wheel(&mut ui, 60.)?;
        }
        for _ in 0..200 {
            wheel(&mut ui, -60.)?;
        }
        wheel(&mut ui, stop)?;
        ui.fonts().set_default(FontRole::Body, wide)?;
        frame(&mut ui);
        Ok(ui)
    };
    // At the top, no measured height of the first font is left: the rows
    // outside the view are estimates again, as after any other reflow.
    let mut fresh = window(300.)?;
    let [_, wide] = font_pair(&fresh)?;
    fresh.fonts().set_default(FontRole::Body, wide)?;
    let view = Document::view(text.clone()).style(TextStyle::Body);
    fresh.mount_tree(Element::new("editor", view))?;
    frame(&mut fresh);
    let mut changed = run(&text, 0.)?;
    assert_eq!(thumb(&mut changed)?, thumb(&mut fresh)?);

    // Lower down, the row at the top of the view stays there.
    let long = TextDocument::new(&vec!["mmmm mmmm ".repeat(8); 60].join("\n"))?;
    let mut middle = run(&long, 400.)?;
    let row = visible(&middle).start;
    assert!(row > 0, "{row}");
    let [narrow, wide] = font_pair(&middle)?;
    for font in [narrow, wide] {
        middle.fonts().set_default(FontRole::Body, font)?;
        frame(&mut middle);
        assert_eq!(visible(&middle).start, row);
    }

    // A change during a composition reaches the rows kept for its end.
    let mut ui = window(300.)?;
    let [narrow, wide] = font_pair(&ui)?;
    ui.fonts().set_default(FontRole::Body, narrow)?;
    let doc = ui.signal(text);
    let editor = Document::edit(doc).style(TextStyle::Body);
    let id = ui.mount_tree(Element::new("editor", editor))?;
    frame(&mut ui);
    for y in [60.; 200].into_iter().chain([-60.; 200]) {
        wheel(&mut ui, y)?;
    }
    ui.focus(&id)?;
    frame(&mut ui);
    ui.text_preedit(&TextPreedit::new("x", Some(1..1))?)?;
    frame(&mut ui);
    ui.fonts().set_default(FontRole::Body, wide)?;
    frame(&mut ui);
    ui.text_preedit(&TextPreedit::new("", None)?)?;
    frame(&mut ui);
    assert_eq!(thumb(&mut ui)?, thumb(&mut fresh)?);
    Ok(())
}

#[test]
fn a_reflow_near_the_end_keeps_the_view_in_place() -> Result {
    let text = TextDocument::new(&vec!["mmmm mmmm ".repeat(8); 12].join("\n"))?;
    let mut ui = window(300.)?;
    let [narrow, wide] = font_pair(&ui)?;
    ui.fonts().set_default(FontRole::Body, narrow.clone())?;
    let view = Document::view(text).style(TextStyle::Body);
    ui.mount_tree(Element::new("editor", view))?;
    frame(&mut ui);
    for _ in 0..200 {
        wheel(&mut ui, 60.)?;
    }
    // Two visual lines for each paragraph, then four, then two.
    assert_eq!(visible(&ui), 8..12);
    let top = visible(&ui).start;
    ui.fonts().set_default(FontRole::Body, wide.clone())?;
    frame(&mut ui);
    assert_eq!(visible(&ui).start, top);
    ui.fonts().set_default(FontRole::Body, narrow.clone())?;
    frame(&mut ui);
    assert_eq!(visible(&ui), 8..12);

    // At the end of the taller text, the shorter text also ends with the view.
    ui.fonts().set_default(FontRole::Body, wide)?;
    frame(&mut ui);
    for _ in 0..200 {
        wheel(&mut ui, 60.)?;
    }
    assert_eq!(visible(&ui), 10..12);
    ui.fonts().set_default(FontRole::Body, narrow)?;
    frame(&mut ui);
    assert_eq!(visible(&ui), 8..12);
    let bar = thumb(&mut ui)?;
    assert!((bar.y() + bar.height() - 140.).abs() < 0.01, "{bar:?}");

    // The same holds for a change of width.
    let top = visible(&ui).start;
    for width in [200., 300.] {
        ui.set_viewport(Viewport::new(width, 140., 1.)?)?;
        frame(&mut ui);
        assert_eq!(visible(&ui).start, top, "{width}");
    }
    Ok(())
}

#[test]
fn the_margin_has_room_for_kerned_numbers_without_a_gap() -> Result {
    let layout = DocumentLayout::new(TextDocument::new(&"\n".repeat(700))?)
        .style(TextStyle::Body)
        .line_numbers(true);
    let layout = Rc::new(RefCell::new(layout));
    let mut ui = window(300.)?;
    let metrics = ThemeMetrics::for_density(Density::Standard)
        .with_metric(MetricRole::ItemGap, Length::from(0))?;
    ui.theme().set_metrics(Density::Standard, metrics)?;
    // 121 and 212 are the widest numbers: 1500 units and twice 600 between.
    let pairs = [('1', '2', 600), ('2', '1', 600)];
    let font = font::kerned(|_| 500, |_| 0, &pairs);
    let font = ui.fonts().register(font)?;
    ui.fonts().set_default(FontRole::Body, font)?;
    let size = Size::new(300., 140.)?;
    ui.mount_tree(Element::new("probe", Probe(layout.clone(), size)))?;
    frame(&mut ui);
    let lane = ui.theme().metrics(Density::Standard)?;
    let lane = lane.metric(MetricRole::ScrollbarLane);
    let margin = 300. - lane - layout.borrow().text_width();
    assert!((margin - 2.7 * 14.).abs() < 0.1, "{margin}");
    // A font that tightens pairs may skip every other one, so a number is
    // given the room of its digits alone.
    let pairs: Vec<_> = ('0'..='9')
        .flat_map(|a| ('0'..='9').map(move |b| (a, b, -100)))
        .collect();
    let tight = ui.fonts().register(font::kerned(|_| 500, |_| 0, &pairs))?;
    let loose = ui.fonts().default_font(FontRole::Body)?;
    ui.fonts().set_default(FontRole::Body, tight)?;
    frame(&mut ui);
    let margin = 300. - lane - layout.borrow().text_width();
    assert!((margin - 1.5 * 14.).abs() < 0.1, "{margin}");
    ui.fonts().set_default(FontRole::Body, loose)?;
    // A larger font is measured again.
    let metrics = ui
        .theme()
        .metrics(Density::Standard)?
        .with_metric(MetricRole::BodySize, Length::from(20))?;
    ui.theme().set_metrics(Density::Standard, metrics)?;
    frame(&mut ui);
    let margin = 300. - lane - layout.borrow().text_width();
    assert!((margin - 2.7 * 20.).abs() < 0.1, "{margin}");
    Ok(())
}

#[test]
fn the_margin_has_room_for_the_widest_digit() -> Result {
    let text = TextDocument::new(&"\n".repeat(700))?;
    let margin = |wide: Option<char>| -> Result<f32> {
        let layout = DocumentLayout::new(text.clone())
            .style(TextStyle::Body)
            .line_numbers(true);
        let layout = Rc::new(RefCell::new(layout));
        let mut ui = window(300.)?;
        let data = font::boxes(move |c| if Some(c) == wide { 1000 } else { 500 }, |_| 0);
        let font = ui.fonts().register(data)?;
        ui.fonts().set_default(FontRole::Body, font)?;
        let size = Size::new(300., 140.)?;
        ui.mount_tree(Element::new("probe", Probe(layout.clone(), size)))?;
        frame(&mut ui);
        let width = 300. - layout.borrow().text_width();
        Ok(width)
    };
    let even = margin(None)?;
    for digit in '0'..='9' {
        let wide = margin(Some(digit))?;
        // Three digits at 14 logical pixels per em, each half an em wider.
        assert!((wide - even - 21.).abs() < 0.1, "{digit}: {wide} {even}");
    }
    Ok(())
}

#[test]
fn dragging_the_thumb_to_the_end_reaches_the_last_row() -> Result {
    let mut ui = window(300.)?;
    let row = "a long row that wraps over several visual lines here ".repeat(3);
    let text = TextDocument::new(&vec![row; 400].join("\n"))?;
    ui.mount_tree(Element::new("editor", Document::view(text)))?;
    frame(&mut ui);
    let bar = thumb(&mut ui)?;
    let pointer = |ui: &mut Runtime, y, kind| -> Result {
        Driver::new(ui).pointer(Point::new(bar.x() + 1., y)?, kind)?;
        frame(ui);
        Ok(())
    };
    let grab = bar.y() + 2.;
    let button = PointerButton::Primary;
    pointer(&mut ui, grab, PointerKind::Press(button))?;
    // A position inside the track still maps to a share of the document.
    pointer(&mut ui, 70., PointerKind::Move)?;
    let middle = visible(&ui);
    assert!(middle.start > 100 && middle.end < 300, "{middle:?}");
    // Straight to the end, past rows that were never measured. Until the next
    // frame, inspection reports an offset inside the document as arranged.
    let past = PointerEvent::new(Point::new(bar.x() + 1., 200.)?, PointerKind::Move);
    ui.pointer_input(past)?;
    assert!(scroll(&ui) < 400. * 400., "{}", scroll(&ui));
    frame(&mut ui);
    assert_eq!(visible(&ui).end, 400);
    // The wheel also works while the thumb is held there.
    pointer(&mut ui, 139., PointerKind::Scroll(Point::new(0., -120.)?))?;
    assert!(visible(&ui).end < 400, "{:?}", visible(&ui));
    pointer(&mut ui, 200., PointerKind::Move)?;
    assert_eq!(visible(&ui).end, 400);
    let end = scroll(&ui);
    pointer(&mut ui, 200., PointerKind::Release(button))?;
    assert_eq!(scroll(&ui), end);
    let bar = thumb(&mut ui)?;
    assert!((bar.y() + bar.height() - 140.).abs() < 0.01, "{bar:?}");
    // A click on the track beside the thumb scrolls there without movement.
    pointer(&mut ui, 1., PointerKind::Press(button))?;
    pointer(&mut ui, 1., PointerKind::Release(button))?;
    assert!(visible(&ui).start < 20, "{:?}", visible(&ui));
    pointer(&mut ui, 139.9, PointerKind::Press(button))?;
    pointer(&mut ui, 200., PointerKind::Move)?;
    pointer(&mut ui, 200., PointerKind::Release(button))?;
    assert_eq!(visible(&ui).end, 400);
    let end = scroll(&ui);
    // Nothing is left below.
    wheel(&mut ui, 60.)?;
    assert_eq!(scroll(&ui), end);
    Ok(())
}

#[test]
fn a_narrow_view_never_cuts_a_line_number() -> Result {
    // Three digits take 21 pixels.
    let (mut shown, mut hidden) = (0, 0);
    for width in 20..140 {
        let width = width as f32;
        let layout = DocumentLayout::new(TextDocument::new(&"\n".repeat(700))?)
            .style(TextStyle::Body)
            .line_numbers(true);
        let layout = Rc::new(RefCell::new(layout));
        let mut ui = window(width)?;
        let font = ui.fonts().register(font::boxes(|_| 500, |_| 0))?;
        ui.fonts().set_default(FontRole::Body, font)?;
        let probe = Probe(layout.clone(), Size::new(width, 140.)?);
        ui.mount_tree(Element::new("probe", probe))?;
        // Into the rows with three digits.
        layout.borrow_mut().scroll_by(4000.)?;
        frame(&mut ui);
        let lane = ui.theme().metrics(Density::Standard)?;
        let lane = lane.metric(MetricRole::ScrollbarLane);
        let room = width - lane;
        let gutter = room - layout.borrow().text_width();
        let color = Palette::dark().color(ColorRole::Muted);
        let scene = ui.paint()?;
        let numbers: Vec<_> = scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::DrawMask {
                    rect,
                    clip: Some(clip),
                    paint: Paint::Solid(tint),
                    ..
                } if *tint == color => Some((*rect, *clip)),
                _ => None,
            })
            .collect();
        if room / 2. < 21. {
            assert!(
                gutter.abs() < 0.01 && numbers.is_empty(),
                "{width} {gutter} {numbers:?}"
            );
            hidden += 1;
            continue;
        }
        shown += 1;
        assert!(gutter >= 20.99 && gutter <= room / 2. + 0.01, "{width}");
        assert!(!numbers.is_empty(), "{width}");
        for (mask, clip) in numbers {
            // Masks cover whole pixels around the ink.
            assert!(
                mask.x() > clip.x() - 1. && mask.x() + mask.width() < clip.x() + clip.width() + 1.,
                "{width}: {mask:?} in {clip:?}"
            );
        }
    }
    assert!(shown > 0 && hidden > 0);
    Ok(())
}

#[test]
fn a_short_track_still_maps_its_end_to_the_end() -> Result {
    // The minimum thumb leaves half a pixel of travel.
    let least = ThemeMetrics::for_density(Density::Standard);
    let least = least.metric(MetricRole::ScrollbarMinimumThumb);
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., least + 0.5, 1.)?)?;
    let text = TextDocument::new(&"row\n".repeat(400))?;
    ui.mount_tree(Element::new("editor", Document::view(text)))?;
    frame(&mut ui);
    let bar = thumb(&mut ui)?;
    for (y, kind) in [
        (2., PointerKind::Press(PointerButton::Primary)),
        (2.5, PointerKind::Move),
    ] {
        let point = Point::new(bar.x() + 1., y)?;
        Driver::new(&mut ui).pointer(point, kind)?;
        frame(&mut ui);
    }
    assert_eq!(visible(&ui).end, 401);

    // A thumb that fills its track does not move the view when pressed.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., least, 1.)?)?;
    let text = TextDocument::new(&"row\n".repeat(400))?;
    ui.mount_tree(Element::new("editor", Document::view(text)))?;
    frame(&mut ui);
    let at = Point::new(bar.x() + 1., 2.)?;
    let wheel = PointerKind::Scroll(Point::new(0., 600.)?);
    Driver::new(&mut ui).pointer(at, wheel)?;
    frame(&mut ui);
    let before = scroll(&ui);
    assert!(before > 0.);
    let press = PointerKind::Press(PointerButton::Primary);
    Driver::new(&mut ui).pointer(at, press)?;
    frame(&mut ui);
    assert_eq!(scroll(&ui), before);
    Ok(())
}

#[test]
fn line_numbers_keep_room_for_ink_outside_the_advance() -> Result {
    // Three digits of 7 pixels, each with 2.8 pixels of ink on both sides.
    for width in 40..120 {
        let width = width as f32;
        let layout = DocumentLayout::new(TextDocument::new(&"\n".repeat(700))?)
            .style(TextStyle::Body)
            .line_numbers(true);
        let layout = Rc::new(RefCell::new(layout));
        let mut ui = window(width)?;
        let font = ui.fonts().register(font::boxes(|_| 500, |_| 200))?;
        ui.fonts().set_default(FontRole::Body, font)?;
        let metrics = ui
            .theme()
            .metrics(Density::Standard)?
            .with_metric(MetricRole::ItemGap, Length::from(0))?;
        let lane = metrics.metric(MetricRole::ScrollbarLane);
        ui.theme().set_metrics(Density::Standard, metrics)?;
        let probe = Probe(layout.clone(), Size::new(width, 140.)?);
        ui.mount_tree(Element::new("probe", probe))?;
        layout.borrow_mut().scroll_by(4000.)?;
        frame(&mut ui);
        let gutter = width - lane - layout.borrow().text_width();
        let color = Palette::dark().color(ColorRole::Muted);
        let scene = ui.paint()?;
        let (mut left, mut right) = (f32::MAX, 0_f32);
        for command in scene.commands() {
            if let DrawCommand::DrawMask { rect, paint, .. } = command
                && *paint == Paint::Solid(color)
            {
                left = left.min(rect.x());
                right = right.max(rect.x() + rect.width());
            }
        }
        if gutter > 0.01 {
            assert!(right - left >= 26.6, "{width}: {left}..{right}");
        } else {
            assert_eq!(right, 0., "{width}");
            assert!(width < 100., "{width}");
        }
    }
    Ok(())
}

#[test]
fn a_view_that_grows_shows_the_start_of_lines_that_fit() -> Result {
    let mut ui = window(100.)?;
    let font = ui.fonts().register(font::boxes(|_| 500, |_| 0))?;
    ui.fonts().set_default(FontRole::Body, font)?;
    let text = TextDocument::new(&"x".repeat(20))?;
    let view = Document::view(text).style(TextStyle::Body).wrap(false);
    ui.mount_tree(Element::new("editor", view))?;
    frame(&mut ui);
    let wheel = PointerKind::Scroll(Point::new(500., 0.)?);
    Driver::new(&mut ui).pointer(Point::new(50., 10.)?, wheel)?;
    frame(&mut ui);
    let text_end = |ui: &mut Runtime| -> Result<f32> {
        let scene = ui.paint()?;
        let masks = scene.commands().iter().filter_map(|c| match c {
            DrawCommand::DrawMask { rect, .. } => Some(rect.x() + rect.width()),
            _ => None,
        });
        Ok(masks.fold(0., f32::max))
    };
    // The 140 pixels of text end at the right edge, then fit from the left.
    ui.set_viewport(Viewport::new(300., 140., 1.)?)?;
    frame(&mut ui);
    let end = text_end(&mut ui)?;
    assert!((end - 140.).abs() <= 1., "{end}");
    Ok(())
}

#[test]
fn custom_layout_uses_selection_ink_and_drops_stale_colors_after_an_edit() -> Result {
    let doc = TextDocument::new("one\nabc אבג three")?;
    let marks = DocumentDecorations::new(
        &doc,
        [DocumentDecoration::Foreground(
            0..doc.len(),
            ColorRole::Error,
        )],
    )?;
    let rendered = |mut layout: DocumentLayout| -> Result<Vec<u8>> {
        layout.select(8, 14)?;
        let mut ui = window(300.)?;
        ui.mount_tree(Element::new(
            "probe",
            Probe(Rc::new(RefCell::new(layout)), Size::new(300., 140.)?),
        ))?;
        Ok(Shot::new(&mut ui)?.pixels)
    };
    let mut decorated = DocumentLayout::new(doc.clone());
    decorated.set_decorations(Some(marks.clone()));
    let mut outside = DocumentLayout::new(doc.clone());
    outside.set_decorations(Some(DocumentDecorations::new(
        &doc,
        [
            DocumentDecoration::Foreground(0..8, ColorRole::Error),
            DocumentDecoration::Foreground(14..doc.len(), ColorRole::Error),
        ],
    )?));
    let expected = rendered(outside)?;
    assert_ne!(expected, rendered(DocumentLayout::new(doc.clone()))?);
    let mut all = DocumentLayout::new(doc);
    all.set_decorations(Some(marks));
    assert_eq!(expected, rendered(all)?);
    decorated.select(8, 14)?;
    let (next, _) = decorated.replace_selection("abcdef")?;
    assert_eq!(rendered(decorated)?, rendered(DocumentLayout::new(next))?);
    Ok(())
}

#[test]
fn a_press_after_an_edit_and_before_the_next_frame_stays_inside_the_text() -> Result {
    let long = TextDocument::new("a long first line\nand a second one")?;
    let layout = arranged(DocumentLayout::new(long.clone()))?;
    let mut layout = layout.borrow_mut();
    layout.select(0, "a long first line\nand a second one".len())?;
    let _ = layout.replace_selection("x")?;
    let below = Point::new(200., 100.)?;
    assert!(!layout.place(below, SelectionExtension::Collapse)?);
    assert_eq!(layout.selection().range(), 1..1);

    let mut ui = window(300.)?;
    let text = ui.signal(long.clone());
    let id = ui.mount_tree(Element::new("editor", Document::edit(text)))?;
    frame(&mut ui);
    ui.focus(&id)?;
    frame(&mut ui);
    ui.key_input(KeyCode::primary(), KeyAction::Press)?;
    ui.key_input(KeyCode::KeyA, KeyAction::Press)?;
    ui.key_input(KeyCode::KeyA, KeyAction::Release)?;
    ui.key_input(KeyCode::primary(), KeyAction::Release)?;
    frame(&mut ui);
    ui.text_input("x")?;
    let press = PointerKind::Press(PointerButton::Primary);
    ui.pointer_input(PointerEvent::new(below, press))?;
    frame(&mut ui);
    assert_eq!(selected(&ui), "1..1");
    Ok(())
}
