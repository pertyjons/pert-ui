//! `ui_capture` with marks: which controls are framed, and that the numbers are
//! those that other tools take.
use pert_ui::{Viewport, cpu::CpuRenderer, prelude::*};
use pert_ui_mcp::{HostKind, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession};
use serde_json::{Value, json};
use std::time::Duration;

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Fixture {
    ui: Runtime,
    renderer: CpuRenderer,
    session: ToolSession,
    dialog: DialogController,
    _tools: ToolHost,
}

impl Fixture {
    fn new() -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(300.0, 200.0, 2.0)?)?;
        ui.set_capture_support(true);
        let mode = ui.signal(0);
        let dialog = DialogController::new(&ui);
        let choices = [Choice::new(0, "Slow"), Choice::new(1, "Fast")];
        let page = Column::new([
            Element::new("title", Label::new("Title")),
            Element::new("save", Button::new("Save", |_| Ok(()))),
            Element::new("mode", Select::new(&ui, mode, choices)?),
            Element::new(
                "space",
                Container::new(Element::new("note", Label::new("Note")))
                    .preferred_size(Size::new(100.0, 400.0)?),
            ),
            Element::new("below", Button::new("Below", |_| Ok(()))),
        ]);
        let page = ScrollArea::new(Element::new("page", page));
        let close = Button::new("Close", |_| Ok(()));
        let root = Dialog::new(
            dialog.clone(),
            Element::new("scroll", page),
            Element::new("close", close),
        );
        let root = ui.mount_tree(Element::new("main", root))?;
        ui.flush(Duration::ZERO)?;
        let options = ToolOptions::new("Test", HostKind::Headless)
            .grants(ToolGrants::new().images(true))
            .call_timeout(Duration::from_secs(5));
        let tools = ToolHost::attach(&ui, &root, options)?;
        let session = tools.client().open_session(tools.client().grants())?;
        Ok(Self {
            ui,
            renderer: CpuRenderer::new(),
            session,
            dialog,
            _tools: tools,
        })
    }

    fn ask(&mut self, tool: &str, arguments: Value) -> Checked<(Value, Vec<Vec<u8>>)> {
        let mut call = self.session.call(tool, arguments);
        loop {
            self.ui.flush(self.ui.now())?;
            self.renderer.serve_captures(&mut self.ui);
            if let Some(result) = call.try_result() {
                let output = result?;
                return Ok((output.structured, output.images));
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn capture(&mut self, arguments: Value) -> Checked<(Value, Vec<u8>)> {
        let (answer, mut images) = self.ask("ui_capture", arguments)?;
        Ok((answer, images.pop().ok_or("no image")?))
    }
}

fn names(answer: &Value) -> Vec<&str> {
    let marks = answer["marks"].as_array().map(Vec::as_slice);
    let marks = marks.unwrap_or_default().iter();
    marks.filter_map(|mark| mark["name"].as_str()).collect()
}

#[test]
fn the_controls_in_view_are_marked() -> Checked {
    let mut f = Fixture::new()?;
    let (plain, unmarked) = f.capture(json!({}))?;
    assert!(plain.get("marks").is_none());
    let (answer, image) = f.capture(json!({ "marks": true }))?;
    assert_ne!(image, unmarked);
    assert_eq!(answer["image"]["width"], plain["image"]["width"]);
    assert!(answer.get("marks_can_be_off").is_none());
    // Not the label, nor what is scrolled away. A `Select` is one control.
    assert_eq!(
        answer["marks"].as_array().map(Vec::len),
        Some(2),
        "{answer}"
    );
    assert!(names(&answer).contains(&"Save"), "{answer}");

    let save = &answer["marks"][0];
    let arguments = json!({ "id": save["id"], "geometry": true });
    let (found, _) = f.ask("ui_inspect", arguments)?;
    let found = &found["components"][0];
    assert_eq!(found["name"], "Save");
    for side in 0..4 {
        let pixels = save["box"][side].as_f64().ok_or("no box")?;
        let logical = found["bounds"][side].as_f64().ok_or("no bounds")?;
        assert!((pixels - logical * 2.0).abs() <= 1.0, "{answer} {found}");
    }

    // In an image of a part, the box is where the part shows it.
    let (part, _) = f.capture(json!({ "id": save["id"], "marks": true }))?;
    assert_eq!(names(&part), ["Save"]);
    assert_eq!(
        (&part["marks"][0]["box"][0], &part["marks"][0]["box"][1]),
        (&json!(0), &json!(0))
    );
    Ok(())
}

#[test]
fn a_dialog_leaves_its_own_controls() -> Checked {
    let mut f = Fixture::new()?;
    let (before, _) = f.capture(json!({ "marks": true }))?;
    f.dialog.open()?;
    let (answer, _) = f.capture(json!({ "marks": true }))?;
    assert_eq!(names(&answer), ["Close"], "{answer}");
    // Someone who names a component gets it, whatever is in front.
    let save = &before["marks"][0]["id"];
    let (answer, _) = f.capture(json!({ "marks": [save, 999_999] }))?;
    assert_eq!(names(&answer), ["Save"]);
    let wrong = f.ask("ui_capture", json!({ "marks": "all" }));
    let wrong = wrong.err().ok_or("it was taken")?;
    let wrong = wrong.downcast_ref::<ToolError>();
    assert_eq!(wrong.map(ToolError::code), Some("invalid_arguments"));
    Ok(())
}
