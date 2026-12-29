//! `ui_capture` with marks: which controls are framed, and that the numbers are
//! those that other tools take.
use pert_ui::{
    UiZoom, Viewport, cpu::CpuRenderer, host::HostIntegration, inspection::CaptureError, prelude::*,
};
use pert_ui_mcp::{HostKind, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession};
use serde_json::{Value, json};
use std::time::Duration;

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Fixture {
    ui: Runtime,
    renderer: CpuRenderer,
    session: ToolSession,
    dialog: DialogController,
    broken: Signal<bool>,
    trips: std::rc::Rc<std::cell::Cell<bool>>,
    _tools: ToolHost,
}

/// A component whose update fails while its signal is set, or only the next
/// time.
struct Fragile(ReadSignal<bool>, std::rc::Rc<std::cell::Cell<bool>>);
impl pert_ui::Component for Fragile {
    fn update(&mut self, cx: &mut pert_ui::component::UpdateContext) -> Result<(), RuntimeError> {
        let once = self.1.take();
        match cx.read(&self.0)? || once {
            true => Err(pert_ui::ApplicationError::from("the disk is full").into()),
            false => Ok(()),
        }
    }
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
        let broken = ui.signal(false);
        let trips = std::rc::Rc::new(std::cell::Cell::new(false));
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
            Element::new("fragile", Fragile(broken.read_only(), trips.clone())),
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
        let tools = ToolHost::attach(&mut ui, &root, options)?;
        let session = tools.client().open_session(tools.client().grants())?;
        Ok(Self {
            ui,
            renderer: CpuRenderer::new(),
            session,
            dialog,
            broken,
            trips,
            _tools: tools,
        })
    }

    fn ask(&mut self, tool: &str, arguments: Value) -> Checked<(Value, Vec<Vec<u8>>)> {
        let mut call = self.session.call(tool, arguments);
        loop {
            // The answer has the error as well.
            let _ = self.ui.flush(self.ui.now());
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

/// A capture that fails says why, with marks as without them.
#[test]
fn marks_do_not_hide_why_a_capture_fails() -> Checked {
    let mut f = Fixture::new()?;
    f.broken.set(true)?;
    for arguments in [json!({}), json!({ "marks": true })] {
        let failed = f.ask("ui_capture", arguments).err().ok_or("no error")?;
        let failed = failed.downcast_ref::<ToolError>();
        assert_eq!(
            failed.map(ToolError::code),
            Some("capture_failed"),
            "{failed:?}"
        );
    }
    f.broken.set(false)?;
    let wrong = json!({ "region": [0, 0, -5, 5], "marks": true });
    let failed = f.ask("ui_capture", wrong).err().ok_or("no error")?;
    let failed = failed.downcast_ref::<ToolError>();
    let expected = ToolError::Capture(CaptureError::InvalidRegion);
    assert_eq!(failed, Some(&expected));
    Ok(())
}

/// An image that begins between two pixels, at an odd scale and zoom, has its
/// marks where the control is drawn.
#[test]
fn marks_fit_a_part_at_any_scale() -> Checked {
    let mut f = Fixture::new()?;
    f.ui.set_viewport(Viewport::new(300.0, 200.0, 1.35)?)?;
    f.ui.ui_settings().set_zoom(UiZoom::new(1.1)?)?;
    let (whole, _) = f.capture(json!({ "marks": true }))?;
    let save = &whole["marks"][0];
    let geometry = json!({ "id": save["id"], "geometry": true });
    let bounds = f.ask("ui_inspect", geometry)?.0["components"][0]["bounds"].take();
    let side = |index: usize| bounds[index].as_f64().unwrap_or_default();
    let region = json!([side(0) + 0.3, side(1) + 0.7, 30.0, 10.0]);
    let (part, _) = f.capture(json!({ "region": region, "marks": [save["id"]] }))?;
    let mark = &part["marks"][0]["box"];
    // The control begins at or before the first pixel, and goes on past the last.
    assert_eq!((&mark[0], &mark[1]), (&json!(0), &json!(0)), "{part}");
    assert_eq!(mark[2], part["image"]["width"]);

    // Nothing to mark is no mistake.
    let (none, _) = f.capture(json!({ "marks": [] }))?;
    assert_eq!(none["marks"], json!([]));
    assert!(none.get("marks_can_be_off").is_none());
    let (none, _) = f.capture(json!({ "marks": false }))?;
    assert!(none.get("marks").is_none());
    Ok(())
}

/// An error that shows once is told, though the image comes after it.
#[test]
fn an_error_before_the_image_is_told() -> Checked {
    let mut f = Fixture::new()?;
    let (found, _) = f.ask("ui_inspect", json!({ "name": "Save" }))?;
    let id = &found["components"][0]["id"];
    let arguments = json!({ "id": id, "marks": true });
    let mut call = f.session.call("ui_capture", arguments);
    // When the first question is there, the flush that answers it fails.
    while f.ui.application_deadline().is_none() {
        std::thread::yield_now();
    }
    f.trips.set(true);
    f.broken.set(true)?;
    f.broken.set(false)?;
    let answer = loop {
        // The answer has the error as well.
        let _ = f.ui.flush(f.ui.now());
        f.renderer.serve_captures(&mut f.ui);
        if let Some(answer) = call.try_result() {
            break answer?.structured;
        }
    };
    let error = answer["flush_error"].as_str().ok_or("no error")?;
    assert!(error.contains("the disk is full"));
    assert_eq!(names(&answer), ["Save"]);
    Ok(())
}
