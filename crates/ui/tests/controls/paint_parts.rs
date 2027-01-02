//! The parts that the built-in controls mark in an attributed scene.
use crate::support::sized_runtime;
use pert_ui::*;
use std::time::Duration;

type Outcome = Result<(), Box<dyn std::error::Error>>;
/// What a component drew: each command's part, with the area of its silhouette
/// before any clip.
type Drawn = Vec<(Option<PaintPart>, Option<Rect>)>;

const FRAME: Option<PaintPart> = Some(PaintPart::Frame);
const TRACK: Option<PaintPart> = Some(PaintPart::Track);
const FILL: Option<PaintPart> = Some(PaintPart::Fill);
const HANDLE: Option<PaintPart> = Some(PaintPart::Handle);

/// Flushes and paints, and checks that the scene is the ordinary one.
fn painted(ui: &mut Runtime) -> Result<(DisplayList, PaintOrigins), DrawError> {
    ui.flush(ui.now())?;
    let (scene, origins) = ui.paint_attributed()?;
    assert_eq!(scene, ui.paint()?);
    Ok((scene, origins))
}

fn drawn(ui: &mut Runtime, key: &str) -> Result<Drawn, DrawError> {
    let (scene, origins) = painted(ui)?;
    let snapshot = ui.inspect();
    let component = snapshot.components.iter().find(|c| c.key == key).unwrap();
    let commands = scene.commands().iter().filter(|command| {
        !matches!(
            command,
            DrawCommand::PushLayer { .. } | DrawCommand::PopLayer
        )
    });
    let runs = origins.runs().iter();
    let runs = runs.flat_map(|run| std::iter::repeat_n(run, run.count as usize));
    let area = |index, command: &DrawCommand| match *command {
        DrawCommand::FillRect { rect, .. } => origins.unclipped_rect(index).or(Some(rect)),
        DrawCommand::DrawShape {
            geometry: ShapeGeometry::Rect { rect, .. } | ShapeGeometry::InsetRect { rect, .. },
            ..
        } => Some(rect),
        _ => None,
    };
    Ok(commands
        .zip(runs)
        .enumerate()
        .filter(|(_, (_, run))| run.component_id == component.id)
        .map(|(index, (command, run))| (run.part, area(index, command)))
        .collect())
}

fn marked(drawn: &Drawn) -> Vec<Option<PaintPart>> {
    let parts = drawn.iter().map(|(part, _)| *part);
    parts.filter(Option::is_some).collect()
}

fn area(drawn: &Drawn, part: Option<PaintPart>) -> Rect {
    let found = drawn.iter().find(|(found, _)| *found == part);
    found.and_then(|(_, area)| *area).unwrap()
}

#[test]
fn a_slider_marks_its_track_fill_and_handle_both_ways_and_at_both_ends() -> Outcome {
    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        let mut ui = sized_runtime(200.0, 200.0);
        let (level, host) = ui.parameter(
            ParameterId::new(1, 1, "level")?,
            ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
        )?;
        let slider = Slider::new(level).orientation(orientation);
        let slider = ui.mount_tree(Element::new("slider", slider))?;
        let along = |rect: Rect| match orientation {
            Orientation::Horizontal => (rect.x(), rect.width()),
            _ => (rect.y(), rect.height()),
        };
        let middle = drawn(&mut ui, "slider")?;
        assert_eq!(marked(&middle), [TRACK, FILL, HANDLE], "{orientation:?}");
        let track = area(&middle, TRACK);
        let mut handles = Vec::new();
        for value in [0.0, 100.0] {
            host.write_base(value)?;
            let end = drawn(&mut ui, "slider")?;
            // An empty fill draws nothing, and the others keep their parts.
            let fill: &[_] = if value == 0.0 { &[] } else { &[FILL] };
            let expected = [&[TRACK], fill, &[HANDLE]].concat();
            assert_eq!(marked(&end), expected, "{orientation:?} {value}");
            assert_eq!(area(&end, TRACK), track);
            handles.push(along(area(&end, HANDLE)));
        }
        assert_eq!(handles[0].1, handles[1].1);
        let moved = handles[1].0 - handles[0].0;
        assert_eq!(moved > 0.0, orientation == Orientation::Horizontal);
        // Focus adds its ring, which is no part.
        ui.focus(&slider)?;
        let focused = drawn(&mut ui, "slider")?;
        assert_eq!(marked(&focused), [TRACK, FILL, HANDLE]);
        assert!(focused.last().is_some_and(|(part, _)| part.is_none()));
    }
    Ok(())
}

/// `content` 300 wide in a window 200 wide.
fn scrolled(content: Element) -> Result<Element, GeometryError> {
    let wide = Container::new(content).size_limits(SizeLimits::at_least(Size::new(300.0, 40.0)?));
    let area = ScrollArea::new(Element::new("wide", wide)).axes(ScrollAxes::Both);
    Ok(Element::new("scrolled", area))
}

#[test]
fn a_handle_that_scrolling_cuts_keeps_its_part_and_its_shape() -> Outcome {
    let mut ui = sized_runtime(200.0, 60.0);
    let (level, _host) = ui.parameter(
        ParameterId::new(1, 1, "level")?,
        ParameterSpec::new("Level", 0.0, 100.0, 67.0)?,
    )?;
    ui.mount_tree(scrolled(Element::new("slider", Slider::new(level)))?)?;
    let drawn = drawn(&mut ui, "slider")?;
    assert_eq!(marked(&drawn), [TRACK, FILL, HANDLE]);
    let handle = area(&drawn, HANDLE);
    assert!(handle.x() < 200.0 && handle.x() + handle.width() > 200.0);
    Ok(())
}

#[test]
fn a_progress_bar_that_scrolling_cuts_keeps_its_whole_fill() -> Outcome {
    let mut ui = sized_runtime(200.0, 60.0);
    let bar = ProgressBar::new(ProgressStatus::of(9, 10));
    ui.mount_tree(scrolled(Element::new("bar", bar))?)?;
    let drawn = drawn(&mut ui, "bar")?;
    // The rest of the track is out of sight.
    assert_eq!(marked(&drawn), [FILL]);
    assert_eq!(area(&drawn, FILL).width(), 270.0);
    Ok(())
}

#[test]
fn a_toggle_marks_track_and_handle_and_checkbox_and_radio_mark_their_parts() -> Outcome {
    let mut ui = sized_runtime(240.0, 180.0);
    let on = ui.signal(false);
    let choice = ui.signal(1);
    ui.mount_tree(
        Column::new([
            Toggle::new(on.clone(), "Power").key("toggle"),
            Checkbox::new(on.clone(), "Check").key("check"),
            RadioGroup::new(choice, [Choice::new(1, "One"), Choice::new(2, "Two")])?.key("radio"),
        ])
        .key("root"),
    )?;
    for value in [false, true] {
        on.set(value)?;
        let toggle = drawn(&mut ui, "toggle")?;
        assert_eq!(marked(&toggle), [TRACK, HANDLE]);
        assert!(toggle.len() > 2, "the label is no part");
        assert!(area(&toggle, TRACK).contains_rect(area(&toggle, HANDLE)));
        let check = drawn(&mut ui, "check")?;
        assert_eq!(marked(&check), [FRAME]);
        assert!(check.len() > 1, "the label and check icon are not parts");
    }
    let radio = drawn(&mut ui, "radio")?;
    assert_eq!(marked(&radio), [FRAME, FRAME]);
    assert!(
        radio.len() > 2,
        "the selection dot and labels are not parts"
    );
    Ok(())
}

#[test]
fn a_progress_bar_marks_its_track_and_fill() -> Outcome {
    let mut ui = sized_runtime(200.0, 40.0);
    let status = ui.signal(ProgressStatus::Idle);
    ui.mount_tree(Element::new("bar", ProgressBar::bound(status.read_only())))?;
    for (value, parts) in [
        (ProgressStatus::Idle, &[TRACK][..]),
        (ProgressStatus::of(1, 2), &[TRACK, FILL]),
        (ProgressStatus::of(2, 2), &[FILL]),
    ] {
        status.set(value)?;
        let drawn = drawn(&mut ui, "bar")?;
        assert_eq!(marked(&drawn), parts);
        assert_eq!(drawn.len(), parts.len());
    }
    Ok(())
}

#[test]
fn framed_controls_mark_one_frame_and_leave_text_and_focus_rings() -> Outcome {
    let mut ui = sized_runtime(300.0, 400.0);
    let (text, number, choice) = (
        ui.signal(String::from("Text")),
        ui.signal(1_i64),
        ui.signal(1),
    );
    let choices = || [Choice::new(1, "One"), Choice::new(2, "Two")];
    let select = Select::new(&ui, choice.clone(), choices())?;
    ui.mount_tree(
        Column::new([
            Button::new("Save", |_| Ok(())).key("button"),
            Button::new("Off", |_| Ok(()))
                .enabled(false)
                .key("disabled"),
            TextField::new(text.clone()).key("field"),
            TextArea::new(text).key("area"),
            IntegerInput::new(number).key("number"),
            SegmentedControl::new(choice, choices())?.key("segments"),
            select.key("select"),
        ])
        .key("root"),
    )?;
    for key in ["button", "disabled", "field", "area", "number"] {
        let drawn = drawn(&mut ui, key)?;
        assert_eq!(marked(&drawn), [FRAME], "{key}");
        assert_eq!(drawn[0].0, FRAME, "{key}: the frame is below its content");
        assert!(drawn.len() > 1, "{key}: the text is no part");
    }
    // Both segments, and the line between them.
    assert_eq!(marked(&drawn(&mut ui, "segments")?), [FRAME; 3]);
    // A select is a few components, of which the one a person uses is framed.
    let (_, origins) = painted(&mut ui)?;
    let components = origins.components().iter();
    let mut anchors = components.filter(|c| c.role == Some(SemanticRole::ComboBox));
    let anchor = anchors.next().unwrap().id;
    let own = origins
        .runs()
        .iter()
        .filter(|run| run.component_id == anchor);
    let parts: Vec<_> = own.map(|run| (run.part, run.count)).collect();
    assert_eq!(parts, [(FRAME, 1), (None, 2)]);
    Ok(())
}

#[test]
fn panels_mark_their_fill_below_and_their_outline_above_the_children() -> Outcome {
    let mut ui = sized_runtime(200.0, 200.0);
    ui.mount_tree(
        Column::new([
            Container::new(Label::new("In a box").key("text"))
                .background_role(ColorRole::Surface)
                .border_role(ColorRole::Outline)
                .key("box"),
            Container::new(Label::new("In nothing").key("bare")).key("plain"),
            Group::titled("Title", Label::new("In a group").key("inside")).key("group"),
        ])
        .key("root"),
    )?;
    for key in ["box", "group"] {
        let drawn = drawn(&mut ui, key)?;
        assert_eq!(marked(&drawn), [FRAME, FRAME], "{key}");
    }
    assert_eq!(drawn(&mut ui, "plain")?, []);
    let (_, origins) = painted(&mut ui)?;
    let snapshot = ui.inspect();
    let component = snapshot.components.iter().find(|c| c.key == "box").unwrap();
    let runs = origins.runs().iter();
    let own = runs.filter(|run| run.component_id == component.id);
    let passes: Vec<_> = own.map(|run| run.foreground).collect();
    assert_eq!(passes, [false, true]);
    Ok(())
}

#[test]
fn an_inline_slider_has_a_frame_too() -> Outcome {
    let mut ui = sized_runtime(300.0, 40.0);
    let (level, _host) = ui.parameter(
        ParameterId::new(1, 1, "level")?,
        ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
    )?;
    ui.mount_tree(Element::new(
        "slider",
        InlineSlider::new(level).label("Level"),
    ))?;
    let drawn = drawn(&mut ui, "slider")?;
    assert_eq!(marked(&drawn), [FRAME, TRACK, FILL, HANDLE]);
    Ok(())
}

#[test]
fn an_open_popup_is_a_surface_and_every_drawing_has_an_owner_in_it() -> Outcome {
    let mut ui = sized_runtime(300.0, 300.0);
    let choice = ui.signal(1);
    let select = Select::new(&ui, choice, [Choice::new(1, "One"), Choice::new(2, "Two")])?;
    ui.mount_tree(Column::new([select.key("select")]).key("root"))?;
    let (_, closed) = painted(&mut ui)?;
    let surfaces = |origins: &PaintOrigins| {
        let components = origins.components().iter();
        components
            .filter(|component| component.surface.is_some())
            .count()
    };
    assert_eq!(surfaces(&closed), 0);
    let combo = closed.components().iter();
    let mut combo = combo.filter(|component| component.role == Some(SemanticRole::ComboBox));
    let bounds = combo.next().unwrap().bounds;
    let at = Point::new(bounds.x() + 10.0, bounds.y() + 10.0)?;
    for kind in [
        PointerKind::Press(PointerButton::Primary),
        PointerKind::Release(PointerButton::Primary),
    ] {
        ui.pointer_input(PointerEvent::new(at, kind))?;
    }
    let (_, open) = painted(&mut ui)?;
    assert_eq!(surfaces(&open), 1);
    let inside = |id: u64| {
        let parent = |id: &u64| open.component(*id)?.presentation_parent;
        std::iter::successors(Some(id), parent)
            .any(|id| open.component(id).is_some_and(|c| c.surface.is_some()))
    };
    for run in open.runs() {
        assert!(open.component(run.component_id).is_some());
    }
    assert!(open.runs().iter().any(|run| inside(run.component_id)));
    Ok(())
}

#[test]
fn tabs_scrollbars_split_pane_menu_bar_and_meter_mark_their_parts() -> Outcome {
    let mut ui = sized_runtime(360.0, 260.0);
    let tabs = Tabs::new([
        Tab::new("first", "First", Label::new("One").key("one")),
        Tab::new("second", "Second", Label::new("Two").key("two")),
    ]);
    let scrolled = ScrollArea::new(
        Container::new(Label::new("Tall").key("tall"))
            .size_limits(SizeLimits::at_least(Size::new(80.0, 400.0)?))
            .key("inner"),
    )
    .key("scroll");
    let split = SplitPane::new(
        SplitAxis::LeftRight,
        Label::new("Left").key("left"),
        Label::new("Right").key("right"),
    )
    .key("split");
    let config = SeriesConfig::new(Capacity::new(8)?);
    let (mut producer, input) = series_bridge(config);
    let source = ui.series_source(input, Delivery::Polled);
    let scale = ParameterSpec::new("Level", 0.0, 1.0, 0.0)?;
    let meter = LevelMeter::new(source, scale).key("meter");
    let menu_bar =
        MenuBar::new(&ui, vec![MenuItem::new("file", "File", |_| Ok(()))])?.key("menu_bar");
    ui.mount_tree(
        Column::new([
            menu_bar,
            tabs.key("tabs"),
            Container::new(scrolled)
                .size_limits(SizeLimits::exact(Size::new(160.0, 60.0)?))
                .key("scroll_box"),
            Container::new(split)
                .size_limits(SizeLimits::at_least(Size::new(200.0, 40.0)?))
                .key("split_box"),
            meter,
        ])
        .key("root"),
    )?;
    ui.flush(Duration::ZERO)?;
    while ui.next_deadline() == Some(Duration::ZERO) {
        ui.flush(Duration::ZERO)?;
    }
    let _ = producer.publish(0.5_f32, Timestamp::new(1));
    ui.flush(Duration::from_millis(20))?;
    assert_eq!(marked(&drawn(&mut ui, "menu_bar")?), [FRAME]);
    assert_eq!(marked(&drawn(&mut ui, "tabs")?), [FRAME]);
    assert_eq!(marked(&drawn(&mut ui, "scroll")?), [HANDLE]);
    assert_eq!(marked(&drawn(&mut ui, "split")?), [HANDLE]);
    assert_eq!(marked(&drawn(&mut ui, "meter")?), [TRACK, FILL]);
    Ok(())
}

#[test]
fn floating_window_marks_frame_handle_and_title_hover() -> Outcome {
    let mut ui = sized_runtime(300.0, 200.0);
    let window = FloatingWindow::new(&ui, "float", "Float", Label::new("Inside").key("inside"))
        .position(Point::new(20.0, 20.0)?)?
        .initial_size(Size::new(180.0, 120.0)?)?;
    ui.mount_tree(WindowLayer::new([window]).key("layer"))?;

    let float_before = marked(&drawn(&mut ui, "float")?);
    let frames_before = float_before.iter().filter(|p| **p == FRAME).count();
    assert!(
        frames_before >= 3,
        "expected frame parts, got {float_before:?}"
    );
    assert!(float_before.contains(&HANDLE));

    // Hovering the floating window title adds its hover overlay as Frame.
    let (_, origins) = painted(&mut ui)?;
    let float_id = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "float")
        .unwrap()
        .id;
    let float_bounds = origins.component(float_id).unwrap().bounds;
    ui.pointer_input(PointerEvent::new(
        Point::new(float_bounds.x() + 40.0, float_bounds.y() + 10.0)?,
        PointerKind::Move,
    ))?;
    let float_hovered = marked(&drawn(&mut ui, "float")?);
    let frames_hovered = float_hovered.iter().filter(|p| **p == FRAME).count();
    assert_eq!(frames_hovered, frames_before + 1);
    Ok(())
}

#[test]
fn overlays_chrome_and_color_controls_mark_their_parts() -> Outcome {
    use std::num::NonZeroU16;

    let mut ui = sized_runtime(500.0, 400.0);
    let on = ui.signal(true);
    let color = ui.signal(Color::from_srgb8(40, 120, 220, 255));
    let queue = ToastController::new(&ui);
    let config = SeriesConfig::new(Capacity::new(8)?);
    let (mut producer, input) = series_bridge(config);
    let source = ui.series_source(input, Delivery::Polled);
    let scale = ParameterSpec::new("Level", 0.0, 1.0, 0.0)?;
    let toolbar = Toolbar::new(
        &ui,
        [ToolGroup::new(
            "actions",
            [Button::new("Run", |_| Ok(())).key("run")],
        )],
    )?
    .key("toolbar");
    let body = Column::new([
        toolbar,
        Row::new([
            Chip::removable("Tag", |_| Ok(())).key("chip"),
            ColorSwatch::new(Color::WHITE).key("swatch"),
            InlineToggle::new(on, "M").key("inline_toggle"),
        ])
        .key("row"),
        LevelMeter::new(source, scale)
            .segments(NonZeroU16::new(4))
            .key("segments"),
        ColorPicker::new(color).key("picker"),
    ])
    .key("body");
    let root = ToastHost::new(queue.clone(), body).key("host");
    ui.mount_tree(root)?;
    queue.push(Toast::new("Saved"))?;
    ui.flush(Duration::ZERO)?;
    while ui.next_deadline() == Some(Duration::ZERO) {
        ui.flush(Duration::ZERO)?;
    }
    let _ = producer.publish(0.5_f32, Timestamp::new(1));
    ui.flush(Duration::from_millis(20))?;

    assert_eq!(marked(&drawn(&mut ui, "toolbar")?), [FRAME]);
    assert_eq!(marked(&drawn(&mut ui, "chip")?), [FRAME]);
    assert_eq!(marked(&drawn(&mut ui, "swatch")?), [FRAME, FRAME]);
    assert_eq!(marked(&drawn(&mut ui, "inline_toggle")?), [FRAME]);
    let segs = marked(&drawn(&mut ui, "segments")?);
    assert!(segs.contains(&FILL) && segs.contains(&TRACK));

    // Toast stack marks its toast shadow, card and dismiss button frame as Frame.
    let (_, origins) = painted(&mut ui)?;
    let toast_stack_id = origins
        .components()
        .iter()
        .find(|c| c.surface == Some(SurfaceKind::Notification))
        .unwrap()
        .id;
    let toast_parts: Vec<_> = origins
        .runs()
        .iter()
        .filter(|run| run.component_id == toast_stack_id && run.part.is_some())
        .flat_map(|run| std::iter::repeat_n(run.part, run.count as usize))
        .collect();
    assert_eq!(toast_parts, [FRAME, FRAME, FRAME]);

    // ColorPicker parts emit Track, Handle and Frame.
    let picker_has = |part: Option<PaintPart>| origins.runs().iter().any(|run| run.part == part);
    assert!(picker_has(TRACK) && picker_has(HANDLE) && picker_has(FRAME));
    Ok(())
}

/// Prints what attribution costs. Run it with
/// `cargo test --release -p pert-ui --test controls -- --ignored --nocapture attribution_cost`.
#[test]
#[ignore = "timing probe: run in release mode with --ignored --nocapture"]
fn attribution_cost() -> Outcome {
    const ROUNDS: u32 = 300;
    type Step = fn(&mut Runtime) -> Result<(), DrawError>;
    let plain: Step = |ui| ui.paint().map(|scene| drop(std::hint::black_box(scene)));
    let attributed: Step = |ui| {
        let painted = ui.paint_attributed();
        painted.map(|painted| drop(std::hint::black_box(painted)))
    };
    for changing in [false, true] {
        let mut ui = sized_runtime(400.0, 40_000.0);
        let (level, host) = ui.parameter(
            ParameterId::new(1, 1, "level")?,
            ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
        )?;
        let rows = (0..250).map(|index| {
            let button = Button::new(format!("Button {index}"), |_| Ok(())).key("button");
            let slider = Slider::new(level.clone()).key("slider");
            Container::new(Row::new([button, slider]).key("row"))
                .background_role(ColorRole::Surface)
                .key(format!("box {index}"))
        });
        ui.mount_tree(Column::new(rows).key("rows"))?;
        ui.flush(Duration::ZERO)?;
        let mut times = [Vec::new(), Vec::new()];
        for round in 0..ROUNDS {
            // Each in blocks, so that neither records for the other.
            let which = (round / 10 % 2) as usize;
            if changing {
                host.write_base((round % 100) as f32)?;
                ui.flush(Duration::ZERO)?;
            }
            let start = std::time::Instant::now();
            [plain, attributed][which](&mut ui)?;
            let taken = start.elapsed();
            if round % 10 > 0 {
                times[which].push(taken);
            }
        }
        let median = |times: &mut Vec<Duration>| {
            times.sort();
            times[times.len() / 2]
        };
        let [mut off, mut on] = times;
        let (scene, origins) = ui.paint_attributed()?;
        println!(
            "changing sliders: {changing}, {} commands, {} runs, {} components: paint {:?}, paint_attributed {:?}",
            scene.commands().len(),
            origins.runs().len(),
            origins.components().len(),
            median(&mut off),
            median(&mut on),
        );
    }
    Ok(())
}
