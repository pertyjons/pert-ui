//! The interaction steps, in order, and the lookups only they need.
use super::drive::*;
use super::{Outcome, Scene, Step};
use pert_ui::component::*;
use pert_ui::host::HostIntegration;
use pert_ui::prelude::*;
use pert_ui::testing::Driver;
use pert_ui::{AnyParameterSnapshot, ParameterId};

fn ok(_: &mut Runtime, _: &mut Scene) -> Outcome {
    Ok(())
}

/// Every step in order. The list is the check's coverage.
pub(crate) fn steps() -> Vec<Step> {
    vec![
        Step {
            name: "brand mark: a pointer click opens About",
            act: |ui, scene| {
                scene.start = Some(place(ui)?);
                let mark = find(ui, &scene.root, "brand-mark")?;
                click(ui, &mark)
            },
            check: |ui, _| ensure(visible(ui, "about"), || "About did not open".into()),
        },
        Step {
            name: "About: Escape closes it",
            act: |ui, _| key(ui, KeyCode::Escape),
            check: |ui, _| ensure(!visible(ui, "about"), || "About stayed open".into()),
        },
        Step {
            name: "command palette: its shortcut opens it",
            act: |ui, _| {
                chord(
                    ui,
                    &[KeyCode::primary(), KeyCode::ShiftLeft],
                    KeyCode::KeyP,
                    CommandKey::Character('p'),
                )
            },
            check: |ui, _| {
                let open = property(ui, "command-palette", "open")?;
                ensure(open == Some(InspectValue::Bool(true)), || {
                    format!("the palette reports open = {open:?}")
                })
            },
        },
        Step {
            name: "command palette: typing filters to the intended page",
            act: |ui, _| type_text(ui, "go to chips"),
            check: |ui, _| {
                let picker = ui
                    .inspect()
                    .components
                    .into_iter()
                    .find(|component| {
                        component.visible
                            && component.key == "content"
                            && component.details.properties.contains_key("query")
                    })
                    .ok_or("the palette's filtered content is missing")?;
                let query = picker.details.properties.get("query");
                let results = picker.details.properties.get("results");
                ensure(
                    query == Some(&InspectValue::Text("go to chips".into()))
                        && results == Some(&InspectValue::Number(1.0)),
                    || format!("the palette has query {query:?} and {results:?} results"),
                )
            },
        },
        Step {
            name: "command palette: Enter goes to the filtered page",
            act: |ui, _| key(ui, KeyCode::Enter),
            check: |ui, scene| {
                ensure(shown_page(ui, scene, "chips")?, || {
                    "the chips page is not shown".into()
                })?;
                expect_texts(ui, "status", "Opened Chips & multiple choice.")
            },
        },
        Step {
            name: "chip: Delete removes the focused tag and focus moves on",
            act: |ui, scene| {
                let editor = find(ui, &scene.root, "tag-editor")?;
                let chip = find(ui, &editor, "C64")?;
                ui.focus(&chip).map_err(failed)?;
                key(ui, KeyCode::Delete)
            },
            check: |ui, scene| {
                expect_texts(ui, "status", "Removed tag C64")?;
                expect_focus(ui, "SID")?;
                let editor = find(ui, &scene.root, "tag-editor")?;
                ensure(
                    ui.find_descendant(&editor, "C64")
                        .map_err(failed)?
                        .is_none(),
                    || "the removed tag is still mounted".into(),
                )
            },
        },
        Step {
            name: "menu-bar history: Back returns to the first page",
            act: |ui, scene| {
                let back = history_part(ui, scene, "back")?;
                click(ui, &back)
            },
            check: |ui, scene| {
                let shown = place(ui)?;
                ensure(Some(&shown) == scene.start.as_ref(), || {
                    format!("back showed {shown:?}, expected {:?}", scene.start)
                })
            },
        },
        Step {
            name: "menu-bar history: Forward returns to the chips page",
            act: |ui, scene| {
                let forward = history_part(ui, scene, "forward")?;
                click(ui, &forward)
            },
            check: |ui, _| {
                let shown = place(ui)?;
                ensure(shown == ("controls-forms".into(), "chips".into()), || {
                    format!("forward showed {shown:?}")
                })
            },
        },
        Step {
            name: "document: preedit across paragraphs keeps the original text",
            act: |ui, scene| {
                show(ui, scene, "documents")?;
                let id = find(ui, &scene.root, "document-edit")?;
                revealed(ui, &id)?;
                ui.focus(&id).map_err(failed)?;
                settle(ui)?;
                ui.text_command(&id, pert_ui::TextCommand::SelectAll)
                    .map_err(failed)?;
                ui.text_preedit(&pert_ui::TextPreedit::new("漢", Some(3..3)).map_err(failed)?)
                    .map_err(failed)
            },
            check: |ui, _| {
                let bytes = property(ui, "document-edit", "bytes")?;
                ensure(
                    matches!(bytes,Some(InspectValue::Number(n)) if n>1048576.)
                        && ui.text_input_state().is_some(),
                    || format!("preedit changed the binding or lost IME ownership: {bytes:?}"),
                )
            },
        },
        Step {
            name: "document: commit replaces the selection",
            act: |ui, _| type_text(ui, "漢"),
            check: |ui, _| {
                let bytes = property(ui, "document-edit", "bytes")?;
                ensure(bytes == Some(InspectValue::Number(3.)), || {
                    format!("expected three UTF-8 bytes after commit, got {bytes:?}")
                })
            },
        },
        Step {
            name: "document: undo restores the large value and Page Down scrolls it",
            act: |ui, _| {
                chord(
                    ui,
                    &[KeyCode::primary()],
                    KeyCode::KeyZ,
                    CommandKey::Character('z'),
                )?;
                chord(
                    ui,
                    &[KeyCode::primary()],
                    KeyCode::Home,
                    CommandKey::Named(KeyCode::Home),
                )?;
                key(ui, KeyCode::PageDown)
            },
            check: |ui, _| {
                let y = property(ui, "document-edit", "scroll")?;
                ensure(matches!(y,Some(InspectValue::Number(n)) if n>0.), || {
                    format!("expected a scrolled document, got {y:?}")
                })
            },
        },
        Step {
            name: "document: dragging past the viewport extends selection and autoscrolls",
            act: |ui, scene| {
                let id = find(ui, &scene.root, "document-edit")?;
                let [x, y, w, h] = ui
                    .bounds(&id)
                    .map_err(failed)?
                    .ok_or("missing editor")?
                    .values();
                let start = Point::new(x + w * 0.25, y + 24.).map_err(failed)?;
                let Some(InspectValue::Number(offset)) = property(ui, "document-edit", "scroll")?
                else {
                    return Err("missing document offset".into());
                };
                scene.document_scroll = offset;
                pointer(ui, start, PointerKind::Press(PointerButton::Primary))?;
                pointer(
                    ui,
                    Point::new(x + w * 0.5, y + h + 24.).map_err(failed)?,
                    PointerKind::Move,
                )
            },
            check: |ui, scene| {
                let id = find(ui, &scene.root, "document-edit")?;
                let at = center(ui, &id)?;
                pointer(ui, at, PointerKind::Release(PointerButton::Primary))?;
                let offset = property(ui, "document-edit", "scroll")?;
                ensure(
                    matches!(offset,Some(InspectValue::Number(y)) if y>scene.document_scroll),
                    || format!("document drag did not scroll: {offset:?}"),
                )?;
                let selection = property(ui, "document-edit", "selection")?;
                ensure(
                    matches!(&selection,Some(InspectValue::Text(s)) if s.split_once("..").is_some_and(|(a,b)|a!=b)),
                    || format!("expected a drag selection, got {selection:?}"),
                )
            },
        },
        Step {
            name: "search field: a typed query filters after its debounce",
            act: |ui, scene| {
                show(ui, scene, "editing")?;
                let field = find(ui, &scene.root, "search-field")?;
                ui.focus(&field).map_err(failed)?;
                settle(ui)?;
                let before = texts(ui, "search-results");
                type_text(ui, "at")?;
                // Before the debounce elapses the list still shows every match.
                settle(ui)?;
                let early = texts(ui, "search-results");
                ensure(early == before, || {
                    format!("the query applied before its debounce: {early:?}")
                })
            },
            check: |ui, _| expect_texts(ui, "search-results", "Matches: Gate, Saturation"),
        },
        Step {
            name: "search field: Down and Enter choose without moving focus",
            act: |ui, _| {
                key(ui, KeyCode::ArrowDown)?;
                key(ui, KeyCode::Enter)
            },
            check: |ui, _| {
                expect_texts(ui, "search-chosen", "Chosen: Saturation")?;
                expect_focus(ui, "search-field")
            },
        },
        Step {
            name: "search field: Escape clears the query",
            act: |ui, _| {
                // Shown help takes the first Escape, so dismiss any first.
                dismiss_help(ui)?;
                key(ui, KeyCode::Escape)
            },
            check: |ui, _| {
                let found = texts(ui, "search-results");
                ensure(
                    found.len() == 1 && found[0].starts_with("Matches: Compressor"),
                    || format!("search-results shows {found:?}"),
                )
            },
        },
        Step {
            name: "password: typed text stays concealed and IME is withheld",
            act: |ui, scene| {
                show(ui, scene, "sign-in")?;
                let password = find(ui, &scene.root, "password-input")?;
                ui.focus(&password).map_err(failed)?;
                type_text(ui, "correct horse")
            },
            check: |ui, _| {
                let details = details(ui, "password-input")?;
                ensure(!details.properties.contains_key("text"), || {
                    "inspection exposes the password text".into()
                })?;
                // The safe length shows that the typed text arrived.
                let length = details.properties.get("length");
                ensure(length == Some(&InspectValue::Number(13.0)), || {
                    format!("the concealed field holds length {length:?}, expected 13")
                })?;
                let semantics = details.semantics.ok_or("the field reports no semantics")?;
                ensure(semantics.protected && semantics.value.is_none(), || {
                    format!("the field's semantics expose {:?}", semantics.value)
                })?;
                ensure(ui.text_input_state().is_none(), || {
                    "a concealed field asks for IME".into()
                })
            },
        },
        Step {
            name: "password: Alt+F8 reveals it",
            act: |ui, _| {
                chord(
                    ui,
                    &[KeyCode::AltLeft],
                    KeyCode::F8,
                    CommandKey::Named(KeyCode::F8),
                )
            },
            check: |ui, _| {
                let revealed = property(ui, "password-input", "revealed")?;
                ensure(revealed == Some(InspectValue::Bool(true)), || {
                    format!("revealed = {revealed:?}")
                })
            },
        },
        Step {
            name: "password: focus loss conceals it again; an ordinary field asks for IME",
            act: |ui, scene| {
                let user = find(ui, &scene.root, "user-input")?;
                ui.focus(&user).map_err(failed)
            },
            check: |ui, _| {
                let revealed = property(ui, "password-input", "revealed")?;
                ensure(revealed == Some(InspectValue::Bool(false)), || {
                    format!("revealed = {revealed:?} after focus loss")
                })?;
                ensure(ui.text_input_state().is_some(), || {
                    "an ordinary text field does not ask for IME".into()
                })
            },
        },
        Step {
            name: "content search: its shortcut opens the picker",
            act: |ui, _| {
                ui.clear_focus();
                chord(
                    ui,
                    &[KeyCode::primary(), KeyCode::ShiftLeft],
                    KeyCode::KeyF,
                    CommandKey::Character('f'),
                )
            },
            check: |ui, _| {
                let status = property(ui, "gallery-search", "status")?;
                ensure(status == Some(InspectValue::Text("Open".into())), || {
                    format!("the search reports {status:?}")
                })
            },
        },
        Step {
            name: "content search: Enter jumps to a hidden button and focuses it",
            act: |ui, _| {
                type_text(ui, "output level")?;
                search_trace(ui, "before");
                key(ui, KeyCode::Enter)
            },
            check: |ui, scene| {
                search_trace(ui, "after");
                expect_focus(ui, "output-level")?;
                ensure(shown_page(ui, scene, "navigation")?, || {
                    "the navigation page is not shown".into()
                })
            },
        },
        Step {
            name: "knob: an upward pointer drag raises its parameter",
            act: |ui, scene| {
                show(ui, scene, "input")?;
                let knob = find(ui, &scene.root, "knob")?;
                let outcome = ui.reveal(&knob).map_err(failed)?;
                ensure(outcome.is_revealed(), || format!("knob: {outcome:?}"))?;
                settle(ui)?;
                scene.knob_before = knob_parameter_base(ui)?;
                let start = center(ui, &knob)?;
                let rise = |by: f32| start.offset(0.0, -by).map_err(failed);
                drag(ui, start, &[rise(10.0)?, rise(25.0)?, rise(40.0)?])
            },
            check: |ui, scene| {
                let after = knob_parameter_base(ui)?;
                ensure(after > scene.knob_before, || {
                    format!(
                        "the drag left the parameter at {after} (was {})",
                        scene.knob_before
                    )
                })
            },
        },
        Step {
            name: "collapsible section: Enter on its header collapses it",
            act: |ui, scene| {
                show(ui, scene, "sections")?;
                let demo = page(ui, &scene.root, "sections")?;
                let header = find(ui, &demo, "remembered")?;
                ui.focus(&header).map_err(failed)?;
                key(ui, KeyCode::Enter)
            },
            check: |ui, _| {
                ensure(!visible(ui, "section-note"), || {
                    "the section stayed open".into()
                })
            },
        },
        Step {
            name: "collapsible section: Space expands it again",
            act: |ui, _| key(ui, KeyCode::Space),
            check: |ui, _| {
                ensure(visible(ui, "section-note"), || {
                    "the section stayed closed".into()
                })
            },
        },
        Step {
            name: "tool windows: a stripe button expands Search and focuses it",
            act: |ui, scene| {
                show(ui, scene, "tool-windows")?;
                let demo = page(ui, &scene.root, "tool-windows")?;
                let stage = find(ui, &demo, "tool-stage")?;
                let stripe = find(ui, &stage, "stripe-left")?;
                ui.focus(&stripe).map_err(failed)?;
                key(ui, KeyCode::ArrowDown)?;
                key(ui, KeyCode::Enter)
            },
            check: |ui, _| {
                ensure(visible(ui, "search-body"), || {
                    "Search did not expand".into()
                })?;
                expect_focus(ui, "result-0")
            },
        },
        Step {
            name: "tool windows: Escape returns focus to the main content",
            act: |ui, _| key(ui, KeyCode::Escape),
            check: |ui, _| expect_focus(ui, "source-document"),
        },
        Step {
            name: "tool windows: the options menu floats Search over the layout",
            act: |ui, scene| {
                open_options(ui, scene)?;
                // By pointer, as a user reaches it: every row of the menu's
                // top level must be shown without scrolling.
                let panel = search_panel(ui, scene)?;
                let options = find(ui, &panel, "options")?;
                let menu = ui
                    .children(&options)
                    .map_err(failed)?
                    .into_iter()
                    .next()
                    .ok_or("the options part holds no menu")?;
                let items = Driver::new(ui)
                    .exposed_part(&menu, "items")
                    .map_err(failed)?;
                let float =
                    item_named(ui, &items, "Float")?.ok_or("the options menu has no Float row")?;
                click_item(ui, &items, float)
            },
            check: |ui, _| last_change(ui, "Search was floated"),
        },
        Step {
            name: "tool windows: dragging the floating frame's header moves it",
            act: |ui, scene| {
                let [x, y, _, _] = floating_bounds(ui, scene)?.values();
                scene.frame_before = Some((x, y));
                // The header is the panel's top strip; its title is a drag area.
                let from = Point::new(x + 24.0, y + 8.0).map_err(failed)?;
                let to = Point::new(x + 64.0, y + 38.0).map_err(failed)?;
                drag(ui, from, &[to])
            },
            check: |ui, scene| {
                let [x, y, _, _] = floating_bounds(ui, scene)?.values();
                let (before_x, before_y) = scene.frame_before.ok_or("no origin recorded")?;
                ensure(x > before_x && y > before_y, || {
                    format!("the frame stayed at {x},{y} from {before_x},{before_y}")
                })
            },
        },
        Step {
            name: "tool windows: dragging the floating frame's corner grip resizes it",
            act: |ui, scene| {
                let [x, y, w, h] = floating_bounds(ui, scene)?.values();
                scene.frame_before = Some((w, h));
                let from = Point::new(x + w - 3.0, y + h - 3.0).map_err(failed)?;
                let to = Point::new(x + w + 37.0, y + h + 27.0).map_err(failed)?;
                drag(ui, from, &[to])
            },
            check: |ui, scene| {
                let [_, _, w, h] = floating_bounds(ui, scene)?.values();
                let (before_w, before_h) = scene.frame_before.ok_or("no size recorded")?;
                ensure(w > before_w && h > before_h, || {
                    format!("the frame is {w}×{h}, was {before_w}×{before_h}")
                })
            },
        },
        Step {
            name: "tool windows: Open in window moves Search to its own native window",
            act: |ui, scene| {
                open_options(ui, scene)?;
                key(ui, KeyCode::End)?;
                key(ui, KeyCode::Enter)
            },
            check: |ui, _| {
                last_change(ui, "Search was set to open in its own window")?;
                let windows = ui.native_windows().len();
                ensure(windows == 2, || {
                    format!("{windows} native windows are open")
                })
            },
        },
        Step {
            name: "tool windows: closing that window returns Search to its stripe",
            act: |ui, _| {
                let primary = ui.primary_window();
                let window = ui
                    .native_windows()
                    .into_iter()
                    .find(|window| *window != primary)
                    .ok_or("Search has no window of its own")?;
                ui.request_close(&window).map(|_| ()).map_err(failed)
            },
            check: |ui, _| {
                let windows = ui.native_windows().len();
                ensure(windows == 1, || {
                    format!("{windows} native windows are open")
                })?;
                // The window returns to its stripe, collapsed.
                last_change(ui, "Search was collapsed")
            },
        },
        Step {
            name: "collection filter: a typed query hides non-matching items",
            act: |ui, scene| {
                show(ui, scene, "collections")?;
                let filter = find(ui, &scene.root, "grid-filter")?;
                let field = find(ui, &filter, "filter")?;
                ui.focus(&field).map_err(failed)?;
                ensure(grid_item(ui, scene, "swatch-0")?, || {
                    "the first item is not shown before filtering".into()
                })?;
                type_text(ui, "item 999")
            },
            check: |ui, scene| {
                let shown = property(ui, "grid-filter", "shown")?;
                let total = property(ui, "grid-filter", "total")?;
                ensure(shown == Some(InspectValue::Number(11.0)), || {
                    format!("the filter shows {shown:?} of {total:?}")
                })?;
                // "Item 1" does not match, so it is gone from the grid.
                ensure(!grid_item(ui, scene, "swatch-0")?, || {
                    "a non-matching item is still shown".into()
                })
            },
        },
        Step {
            name: "collection filter: Escape clears it and every item returns",
            act: |ui, _| key(ui, KeyCode::Escape),
            check: |ui, _| {
                let shown = property(ui, "grid-filter", "shown")?;
                let total = property(ui, "grid-filter", "total")?;
                ensure(shown.is_some() && shown == total, || {
                    format!("the filter shows {shown:?} of {total:?}")
                })?;
                // Items the filter hid, around "Item 999" that stays in view,
                // are shown again.
                ensure(nonmatching_grid_items(ui) > 0, || {
                    "no non-matching item returned".into()
                })
            },
        },
        Step {
            name: "page list: a pointer click on a row opens its page",
            act: |ui, scene| {
                show(ui, scene, "tool-windows")?;
                settle(ui)?;
                let list = find(ui, &scene.root, "page-tree")?;
                let row = crate::shell::list_row(ui, &list, "progress")
                    .map_err(failed)?
                    .ok_or("the shown category's pages are not listed")?;
                click_settled(ui, &row)
            },
            check: |ui, scene| {
                ensure(shown_page(ui, scene, "progress")?, || {
                    "the progress page is not shown".into()
                })
            },
        },
        Step {
            name: "Select: named control and option bounds choose the second value",
            act: |ui, scene| {
                show(ui, scene, "controls")?;
                let page = page(ui, &scene.root, "controls")?;
                let select = find(ui, &page, "dropdown")?;
                let driver = Driver::new(ui);
                let control = driver.exposed_part(&select, "control").map_err(failed)?;
                let options = driver.exposed_part(&select, "options").map_err(failed)?;
                click_settled(ui, &control)?;
                click_item(ui, &options, 2)
            },
            check: |ui, scene| {
                let page = page(ui, &scene.root, "controls")?;
                let select = find(ui, &page, "dropdown")?;
                let driver = Driver::new(ui);
                let control = driver.exposed_part(&select, "control").map_err(failed)?;
                let semantics = driver.semantics(&control).map_err(failed)?;
                ensure(
                    matches!(
                        semantics.value,
                        Some(SemanticValue::Choice {
                            selected: Some(2),
                            ..
                        })
                    ),
                    || format!("the dropdown has value {:?}", semantics.value),
                )
            },
        },
        Step {
            name: "menu: named Help title and item bounds open About",
            act: |ui, scene| {
                let driver = Driver::new(ui);
                let title = driver
                    .exposed_part(&scene.root, "title/help")
                    .map_err(failed)?;
                let items = driver.exposed_part(&title, "items").map_err(failed)?;
                click_settled(ui, &title)?;
                let about =
                    item_named(ui, &items, "About")?.ok_or("the Help menu has no About item")?;
                click_item(ui, &items, about)
            },
            check: |ui, _| {
                ensure(visible(ui, "about"), || {
                    "About did not open from the menu row".into()
                })
            },
        },
        Step {
            name: "menu About: Escape closes the dialog",
            act: |ui, _| key(ui, KeyCode::Escape),
            check: |ui, _| ensure(!visible(ui, "about"), || "About stayed open".into()),
        },
        Step {
            name: "menu keyboard: parked title and duplicate motion keep File selected",
            act: |ui, scene| {
                show(ui, scene, "menus")?;
                let page = page(ui, &scene.root, "menus")?;
                let bar = find(ui, &page, "menu-bar")?;
                let document = find(ui, &page, "document-focus")?;
                ui.focus(&document).map_err(failed)?;
                settle(ui)?;
                let (file, view) = {
                    let driver = Driver::new(ui);
                    (
                        driver.exposed_part(&bar, "title/file").map_err(failed)?,
                        driver.exposed_part(&bar, "title/view").map_err(failed)?,
                    )
                };
                let at = center(ui, &view)?;
                let before = texts(ui, "menu-bar-status");
                pointer(ui, at, PointerKind::Move)?;
                key(ui, KeyCode::F10)?;
                key(ui, KeyCode::ArrowDown)?;
                settle(ui)?;
                // Native adapters may report an unchanged position again.
                pointer(ui, at, PointerKind::Move)?;
                let driver = Driver::new(ui);
                ensure(
                    driver.semantics(&file).map_err(failed)?.expanded == Some(true)
                        && driver.semantics(&view).map_err(failed)?.expanded == Some(false),
                    || "a stationary View pointer switched the keyboard-opened File menu".into(),
                )?;
                key(ui, KeyCode::Enter)?;
                settle(ui)?;
                ensure(texts(ui, "menu-bar-status") != before, || {
                    "the keyboard command changed no status".into()
                })
            },
            check: |ui, _| created_sketch(ui, "parked title"),
        },
        Step {
            name: "menu keyboard: parked row keeps the first command through reveal refresh",
            act: |ui, scene| {
                let page = page(ui, &scene.root, "menus")?;
                let bar = find(ui, &page, "menu-bar")?;
                let document = find(ui, &page, "document-focus")?;
                ui.focus(&document).map_err(failed)?;
                // Calibrate from the real open row geometry, then close it.
                key(ui, KeyCode::F10)?;
                key(ui, KeyCode::ArrowDown)?;
                settle(ui)?;
                let (items, at) = {
                    let driver = Driver::new(ui);
                    let file = driver.exposed_part(&bar, "title/file").map_err(failed)?;
                    let items = driver.exposed_part(&file, "items").map_err(failed)?;
                    let semantics = driver.semantics(&items).map_err(failed)?;
                    let [x, y, width, height] = semantics
                        .items
                        .get(1)
                        .and_then(|item| item.bounds)
                        .ok_or("the second menu row has no visible window bounds")?;
                    let row = Rect::new(x, y, width, height).map_err(failed)?;
                    (items, row.center())
                };
                key(ui, KeyCode::Escape)?;
                ui.focus(&document).map_err(failed)?;
                settle(ui)?;
                let before = texts(ui, "menu-bar-status");
                pointer(ui, at, PointerKind::Move)?;
                key(ui, KeyCode::F10)?;
                key(ui, KeyCode::ArrowDown)?;
                settle(ui)?;
                ensure(
                    Driver::new(ui)
                        .semantics(&items)
                        .map_err(failed)?
                        .items
                        .first()
                        .is_some_and(|item| item.selected),
                    || "the parked row replaced the keyboard's first command".into(),
                )?;
                key(ui, KeyCode::Enter)?;
                settle(ui)?;
                ensure(texts(ui, "menu-bar-status") != before, || {
                    "the parked-row command changed no status".into()
                })
            },
            check: |ui, _| created_sketch(ui, "parked row"),
        },
        Step {
            name: "MultiSelect: a completed long-list click keeps search navigation",
            act: |ui, scene| {
                show(ui, scene, "chips")?;
                let chooser = instrument_chooser(ui, scene)?;
                expect_texts(ui, "instruments-value", "Bound value: [piano, violin]")?;
                ui.event(&chooser, |cx| cx.request_focus_within(&chooser))
                    .map_err(failed)?
                    .map_err(failed)?;
                settle(ui)?;
                key(ui, KeyCode::ArrowDown)?;
                settle(ui)?;
                let row = multi_select_row(ui, &chooser, "Bass")?;
                click_settled(ui, &row)?;
                let search = chooser_search(ui, &chooser)?;
                ensure(ui.focused().as_ref() == Some(&search), || {
                    "long-list click left focus away from search".into()
                })?;
                key(ui, KeyCode::ArrowDown)?;
                key(ui, KeyCode::Enter)?;
                settle(ui)
            },
            check: |ui, _| {
                expect_texts(
                    ui,
                    "instruments-value",
                    "Bound value: [piano, violin, bass, cello]",
                )
            },
        },
        Step {
            name: "MultiSelect: a filtered short-popup click survives its scrollable page",
            act: |ui, scene| {
                let chooser = instrument_chooser(ui, scene)?;
                type_text(ui, "flu")?;
                settle(ui)?;
                let row = multi_select_row(ui, &chooser, "Flute")?;
                click_settled(ui, &row)?;
                let search = chooser_search(ui, &chooser)?;
                ensure(ui.focused().as_ref() == Some(&search), || {
                    "short-popup click lost search focus".into()
                })
            },
            check: |ui, _| {
                expect_texts(
                    ui,
                    "instruments-value",
                    "Bound value: [piano, violin, bass, cello, flute]",
                )
            },
        },
        Step {
            name: "MultiSelect: Escape clears search then closes",
            act: |ui, scene| {
                key(ui, KeyCode::Escape)?;
                settle(ui)?;
                ensure(
                    property(ui, "instruments", "open")? == Some(InspectValue::Bool(true)),
                    || "the first Escape closed the chooser instead of clearing search".into(),
                )?;
                let chooser = instrument_chooser(ui, scene)?;
                let search = chooser_search(ui, &chooser)?;
                let search_id = ui.inspection_id(&search).map_err(failed)?;
                let query = ui
                    .inspect()
                    .components
                    .into_iter()
                    .find(|component| component.id == search_id)
                    .and_then(|component| component.details.semantics)
                    .and_then(|semantics| semantics.value);
                ensure(query == Some(SemanticValue::Text(String::new())), || {
                    format!("the first Escape left search at {query:?}")
                })?;
                key(ui, KeyCode::Escape)
            },
            check: |ui, _| {
                ensure(
                    property(ui, "instruments", "open")? == Some(InspectValue::Bool(false)),
                    || "the instrument chooser stayed open".into(),
                )?;
                expect_texts(
                    ui,
                    "instruments-value",
                    "Bound value: [piano, violin, bass, cello, flute]",
                )
            },
        },
        Step {
            name: "settle: with focus and pointer gone nothing stays scheduled",
            act: |ui, _| {
                ui.clear_focus();
                let corner = Point::new(1.0, 1.0).map_err(failed)?;
                pointer(ui, corner, PointerKind::Leave)
            },
            check: |ui, _| {
                // Compose what is pending once, then nothing may ask for more:
                // no deadline and no further composition.
                ui.paint().map_err(failed)?;
                settle(ui)?;
                let deadline = ui.next_deadline();
                ensure(deadline.is_none(), || {
                    format!("still scheduled: {deadline:?}")
                })?;
                ensure(!ui.needs_paint(), || {
                    "the gallery keeps asking for another frame".into()
                })
            },
        },
        Step {
            name: "end",
            act: ok,
            check: ok,
        },
    ]
}

/// The Search panel of the workspace.
fn search_panel(ui: &Runtime, scene: &Scene) -> Result<WidgetId, String> {
    let demo = page(ui, &scene.root, "tool-windows")?;
    let stage = find(ui, &demo, "tool-stage")?;
    find(ui, &stage, "search")
}

/// Where the floating Search panel is.
fn floating_bounds(ui: &Runtime, scene: &Scene) -> Result<Rect, String> {
    let panel = search_panel(ui, scene)?;
    let bounds = ui.bounds(&panel).map_err(failed)?;
    bounds.ok_or_else(|| "the floating panel has no bounds".into())
}

/// Focuses the Search panel's options button in the workspace and opens
/// its menu.
fn open_options(ui: &mut Runtime, scene: &Scene) -> Outcome {
    let panel = search_panel(ui, scene)?;
    let options = find(ui, &panel, "options")?;
    // The trigger is the help tooltip around the options button.
    let trigger = find(ui, &options, "trigger")?;
    let button = find(ui, &trigger, "button")?;
    ui.focus(&button).map_err(failed)?;
    key(ui, KeyCode::Enter)?;
    // The menu surface is admitted by the next flush; its keys follow then.
    settle(ui)
}

/// Requires the page's last-change readout to start with `prefix`.
fn last_change(ui: &Runtime, prefix: &str) -> Outcome {
    let shown = texts(ui, "last-change");
    ensure(shown.iter().any(|text| text.starts_with(prefix)), || {
        format!("the last change reads {shown:?}")
    })
}

/// Requires the Menus page to report that a sketch was created; `after` says
/// what the pointer was parked on.
fn created_sketch(ui: &Runtime, after: &str) -> Outcome {
    let shown = texts(ui, "menu-bar-status");
    let created = shown.iter().any(|text| text.starts_with("Created sketch "));
    ensure(created, || {
        format!("wrong command after {after}: {shown:?}")
    })
}

/// The multiple-choice list of instruments on the Chips page.
fn instrument_chooser(ui: &Runtime, scene: &Scene) -> Result<WidgetId, String> {
    let page = page(ui, &scene.root, "chips")?;
    find(ui, &page, "instruments")
}

/// The search field of `chooser`.
fn chooser_search(ui: &mut Runtime, chooser: &WidgetId) -> Result<WidgetId, String> {
    Driver::new(ui)
        .exposed_part(chooser, "search")
        .map_err(failed)
}

/// A part of the menu bar's history control.
fn history_part(ui: &Runtime, scene: &Scene, key: &str) -> Result<WidgetId, String> {
    let control = find(ui, &scene.root, "gallery-history")?;
    find(ui, &control, key)
}

/// The base of the knob's parameter, the gallery's "amount", found by its
/// identity rather than its place in the inspected list.
fn knob_parameter_base(ui: &Runtime) -> Result<f32, String> {
    let id = ParameterId::new(2, 1, "amount").map_err(failed)?;
    let inspection = ui.inspect();
    let parameter = inspection
        .parameters
        .iter()
        .find(|parameter| parameter.id == id)
        .ok_or("the gallery inspects no amount parameter")?;
    match &parameter.parameter {
        AnyParameterSnapshot::Continuous { state, .. } => Ok(state.base),
        other => Err(format!("the amount parameter is {:?}", other.family())),
    }
}

/// Whether the grid on the Collections page shows the item keyed `key`.
fn grid_item(ui: &Runtime, scene: &Scene, key: &str) -> Result<bool, String> {
    let filter = find(ui, &scene.root, "grid-filter")?;
    let Some(item) = ui.find_descendant(&filter, key).map_err(failed)? else {
        return Ok(false);
    };
    Ok(ui.bounds(&item).map_err(failed)?.is_some()
        && ui
            .inspect()
            .components
            .iter()
            .any(|component| component.key == key && component.visible))
}

/// How many items the Collections grid shows that "item 999" does not match.
fn nonmatching_grid_items(ui: &Runtime) -> usize {
    ui.inspect()
        .components
        .iter()
        .filter(|component| {
            component.visible
                && component
                    .path
                    .as_ref()
                    .is_some_and(|path| path.iter().any(|segment| segment == "grid-filter"))
        })
        .filter_map(|component| component.key.strip_prefix("swatch-")?.parse::<usize>().ok())
        .filter(|index| !(index + 1).to_string().contains("999"))
        .count()
}

/// A visible option discovered by public checkbox semantics, scoped to its chooser.
fn multi_select_row(ui: &Runtime, owner: &WidgetId, name: &str) -> Result<WidgetId, String> {
    let candidates: Vec<_> = ui
        .inspect()
        .components
        .into_iter()
        .filter(|component| {
            component.visible
                && component
                    .details
                    .semantics
                    .as_ref()
                    .is_some_and(|semantics| {
                        semantics.role == SemanticRole::Checkbox
                            && semantics.name.as_deref() == Some(name)
                    })
        })
        .map(|component| component.id)
        .collect();
    let mut pending = ui.children(owner).map_err(failed)?;
    while let Some(row) = pending.pop() {
        if candidates.contains(&ui.inspection_id(&row).map_err(failed)?) {
            return Ok(row);
        }
        pending.extend(ui.children(&row).map_err(failed)?);
    }
    Err(format!("no visible option named {name}"))
}

// Correlate with the compositor's keyboard enter/leave events on Wayland.
// Keep the original assertion even if the desktop took focus away.
fn search_trace(ui: &Runtime, phase: &str) {
    eprintln!(
        "Gallery search {phase} Enter: focus={:?}, status={:?}, target_visible={}",
        focused_key(ui),
        property(ui, "gallery-search", "status"),
        visible(ui, "output-level"),
    );
}
