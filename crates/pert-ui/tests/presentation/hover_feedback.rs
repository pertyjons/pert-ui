//! Hover feedback on editable surfaces through the public facade.
use crate::support;
use pert_ui::*;

fn runtime() -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 160.0, 1.0).unwrap())
        .unwrap();
    ui
}

fn move_to(ui: &mut Runtime, x: f32, y: f32) {
    support::pointer_at(ui, Point::new(x, y).unwrap(), PointerKind::Move);
}

fn count(ui: &mut Runtime, role: ColorRole) -> usize {
    let color = ui.theme().palette(ThemeMode::Dark).unwrap().color(role);
    ui.paint()
        .unwrap()
        .commands()
        .iter()
        .filter(|command| support::paints_with(command, color))
        .count()
}

#[test]
fn slider_track_hover_appears_and_clears_without_moving_the_control() {
    let mut ui = runtime();
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(1, 1, "value").unwrap(),
            ParameterSpec::new("Value", 0.0, 1.0, 0.5).unwrap(),
        )
        .unwrap();
    let id = ui
        .mount_tree(Element::new("slider", Slider::new(parameter)))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let bounds = ui.bounds(&id).unwrap().unwrap();
    let rest = count(&mut ui, ColorRole::SurfaceHover);
    let (x, y) = support::xy(bounds.center());
    move_to(&mut ui, x, y);
    assert!(count(&mut ui, ColorRole::SurfaceHover) > rest);
    assert_eq!(ui.bounds(&id).unwrap().unwrap(), bounds);
    move_to(&mut ui, 500.0, 200.0);
    assert_eq!(count(&mut ui, ColorRole::SurfaceHover), rest);
}

#[test]
fn disabled_slider_keeps_its_resting_presentation_on_hover() {
    let mut ui = runtime();
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(1, 2, "disabled").unwrap(),
            ParameterSpec::new("Disabled", 0.0, 1.0, 0.5).unwrap(),
        )
        .unwrap();
    ui.mount_tree(Element::new("slider", Slider::new(parameter).disabled()))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let resting = ui.paint().unwrap().commands().to_vec();
    move_to(&mut ui, 200.0, 20.0);
    assert_eq!(ui.paint().unwrap().commands(), resting);
}

#[test]
fn text_and_inline_number_fields_share_neutral_hover_feedback() {
    for control in [
        Box::new(|ui: &Runtime| Element::new("field", TextField::new(ui.signal("Name".to_owned()))))
            as Box<dyn Fn(&Runtime) -> Element>,
        Box::new(|ui: &Runtime| {
            Element::new("field", InlineInteger::new(ui.signal(8_i64)).label("Value"))
        }),
    ] {
        let mut ui = runtime();
        let id = ui.mount_tree(control(&ui)).unwrap();
        ui.flush(ui.now()).unwrap();
        let bounds = ui.bounds(&id).unwrap().unwrap();
        let rest = count(&mut ui, ColorRole::SurfaceHover);
        move_to(
            &mut ui,
            bounds.x() + 8.0,
            bounds.y() + bounds.height() / 2.0,
        );
        assert!(count(&mut ui, ColorRole::SurfaceHover) > rest);
        move_to(&mut ui, 500.0, 200.0);
        assert_eq!(count(&mut ui, ColorRole::SurfaceHover), rest);
    }
}

#[test]
fn toast_buttons_use_action_hover_color() {
    let mut ui = runtime();
    let queue = ToastController::new(&ui);
    ui.mount_tree(Element::new(
        "host",
        ToastHost::new(
            queue.clone(),
            Element::new("content", Label::new("Content")),
        ),
    ))
    .unwrap();
    queue
        .push(Toast::new("Saved").action("Undo", |_| Ok(())))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let button = ui
        .theme()
        .palette(ThemeMode::Dark)
        .unwrap()
        .color(ColorRole::Button);
    let rect = ui
        .paint()
        .unwrap()
        .commands()
        .iter()
        .filter(|command| support::paints_with(command, button))
        .find_map(support::extent)
        .expect("toast action is painted");
    let (x, y) = support::xy(rect.center());
    move_to(&mut ui, x, y);
    assert!(count(&mut ui, ColorRole::ButtonHover) > 0);
    move_to(&mut ui, 500.0, 200.0);
    assert_eq!(count(&mut ui, ColorRole::ButtonHover), 0);
}

/// The accent of a toggle that is on answers the pointer and the keyboard in
/// both built-in palettes, keeps its glyph readable, and leaves a press color
/// of the palette's own and a toggle that cannot be used alone.
#[test]
fn a_toggle_that_is_on_shows_hover_and_press() -> Result<(), Box<dyn std::error::Error>> {
    let mounted = |mode, palette: Palette, toggle: fn(InlineToggle) -> InlineToggle| {
        let mut ui = runtime();
        ui.theme().set_palette(mode, palette)?;
        ui.theme().set_mode(mode)?;
        let toggle = toggle(InlineToggle::new(ui.signal(true), "Loop"));
        let id = ui.mount_tree(Element::new("toggle", toggle))?;
        ui.flush(ui.now())?;
        let center = ui.bounds(&id)?.ok_or("no bounds")?.center();
        Ok::<_, Box<dyn std::error::Error>>((ui, id, center))
    };
    // The toggle draws its fill, and any band of the resting one, in its first
    // command, and the glyph's mask next.
    let fill = |ui: &mut Runtime| {
        let scene = ui.paint().unwrap();
        let [first, next, ..] = scene.commands() else {
            panic!("the toggle draws a fill and a glyph");
        };
        assert!(matches!(next, DrawCommand::DrawMask { .. }), "{next:?}");
        support::paints(first)[0]
    };
    let ratio = |a: Color, b: Color| -> Result<f32, TranslucentColorError> {
        Ok(OpaqueColor::try_from(a)?.contrast_ratio(OpaqueColor::try_from(b)?))
    };
    for (mode, palette) in [
        (ThemeMode::Dark, Palette::dark()),
        (ThemeMode::Light, Palette::light()),
    ] {
        let primary = palette.color(ColorRole::Primary);
        let (mut ui, id, center) = mounted(mode, palette, |toggle| toggle)?;
        assert_eq!(fill(&mut ui), primary);
        support::pointer_at(&mut ui, center, PointerKind::Move);
        let hovered = fill(&mut ui);
        support::pointer_at(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        let pressed = fill(&mut ui);
        assert!(ratio(hovered, primary)? > 1.1, "{mode:?} hover");
        assert!(ratio(pressed, hovered)? > 1.1, "{mode:?} press");
        for state in [hovered, pressed] {
            assert!(ratio(state, palette.color(ColorRole::OnPrimary))? >= 4.5);
        }
        // A release outside ends the press without switching the toggle off.
        move_to(&mut ui, 500.0, 200.0);
        let outside = Point::new(500.0, 200.0)?;
        support::pointer_at(
            &mut ui,
            outside,
            PointerKind::Release(PointerButton::Primary),
        );
        assert_eq!(fill(&mut ui), primary, "{mode:?} rest");
        ui.focus(&id)?;
        ui.key_input(KeyCode::Space, KeyAction::Press)?;
        ui.flush(ui.now())?;
        let bounds = ui.bounds(&id)?.ok_or("no bounds")?;
        let size = 0.5 * bounds.width().min(bounds.height());
        assert_eq!(fill(&mut ui), pressed, "{mode:?} key press");
        // Beside the focus ring the resting fill stays, so the ring keeps showing.
        let band = |ui: &mut Runtime| match ui.paint().unwrap().commands().first() {
            Some(DrawCommand::DrawShape { border, .. }) => border.map(|b| b.width().get()),
            other => panic!("{other:?}"),
        };
        let scene = ui.paint()?;
        assert_eq!(support::paints(&scene.commands()[0]), [pressed, primary]);
        assert_eq!(band(&mut ui), Some(4.));
        // A thin ring still gets a whole pixel, no ring none, and a huge one fits.
        for (width, expected) in [(0.5, Some(2.)), (0., None), (f32::MAX, Some(size))] {
            let density = ui.theme().density()?;
            let metrics = ui.theme().metrics(density)?;
            let metrics = metrics.with_metric(MetricRole::FocusWidth, Length::new(width)?)?;
            ui.theme().set_metrics(density, metrics)?;
            ui.flush(ui.now())?;
            assert_eq!(band(&mut ui), expected, "{width}");
        }

        let own = Color::from_srgb8(10, 120, 30, 255);
        let custom = palette.with_color(ColorRole::ButtonPressed, own);
        let (mut ui, _, center) = mounted(mode, custom, |toggle| toggle)?;
        support::pointer_at(&mut ui, center, PointerKind::Move);
        support::pointer_at(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        assert_eq!(fill(&mut ui), own, "{mode:?} own press color");

        // Where ordinary text has the glyph's color, the fill moves the other way.
        let (black, white) = (
            Color::from_srgb8(0, 0, 0, 255),
            Color::from_srgb8(255, 255, 255, 255),
        );
        let stark = palette
            .with_color(ColorRole::Primary, black)
            .with_color(ColorRole::OnPrimary, white)
            .with_color(ColorRole::OnSurface, white)
            .with_color(ColorRole::Surface, Color::from_srgb8(30, 30, 30, 255));
        let (mut ui, _, center) = mounted(mode, stark, |toggle| toggle)?;
        support::pointer_at(&mut ui, center, PointerKind::Move);
        assert!(ratio(fill(&mut ui), white)? >= 4.5);
        support::pointer_at(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        assert!(ratio(fill(&mut ui), white)? >= 4.5);

        // The step is judged by the fill it gives, not by where it leads.
        let gray = Color::from_linear(0.18, 0.18, 0.18, 1.0)?;
        let level = palette
            .with_color(ColorRole::Primary, white)
            .with_color(ColorRole::OnPrimary, gray)
            .with_color(ColorRole::OnSurface, white)
            .with_color(ColorRole::Surface, black);
        let (mut ui, _, center) = mounted(mode, level, |toggle| toggle)?;
        support::pointer_at(&mut ui, center, PointerKind::Move);
        assert!(ratio(fill(&mut ui), gray)? >= 4.5);
        // Where either step costs the glyph its contrast, the fill stays.
        let stuck = level.with_color(ColorRole::OnSurface, gray);
        let (mut ui, _, center) = mounted(mode, stuck, |toggle| toggle)?;
        support::pointer_at(&mut ui, center, PointerKind::Move);
        assert_eq!(fill(&mut ui), white);

        // Nor does a translucent accent, whose contrast is unknown.
        let glass = primary.with_alpha(0.5)?;
        let clear = palette.with_color(ColorRole::Primary, glass);
        let (mut ui, id, center) = mounted(mode, clear, |toggle| toggle)?;
        ui.focus(&id)?;
        support::pointer_at(&mut ui, center, PointerKind::Move);
        assert_eq!(support::paints(&ui.paint()?.commands()[0]), [glass]);

        for inert in [
            (|toggle| toggle.disabled()) as fn(InlineToggle) -> InlineToggle,
            |toggle| toggle.read_only(),
        ] {
            let (mut ui, _, center) = mounted(mode, palette, inert)?;
            let rest = fill(&mut ui);
            support::pointer_at(&mut ui, center, PointerKind::Move);
            assert_eq!(fill(&mut ui), rest);
        }
    }
    Ok(())
}
