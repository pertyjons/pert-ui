//! The keyboard focus ring and pressed colors, through the public facade:
//! rendered pixels on a pressed button in both built-in palettes, the
//! independence of the focus color from the `Primary` accent, and pressed
//! colors that follow it by default.
use crate::support;
use pert_ui::testing::Driver;
use pert_ui::*;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn runtime(scale: f64) -> std::result::Result<Runtime, Box<dyn std::error::Error>> {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(240.0, 120.0, scale)?)?;
    Ok(ui)
}

/// Mounts a button, focuses it and holds the primary pointer button on it.
fn pressed_focused_button(
    ui: &mut Runtime,
) -> std::result::Result<Rect, Box<dyn std::error::Error>> {
    let id = ui.mount_tree(Element::new("button", Button::new("Apply", |_| Ok(()))))?;
    ui.flush(ui.now())?;
    ui.focus(&id)?;
    let bounds = ui.bounds(&id)?.ok_or("button has no bounds")?;
    let center = bounds.center();
    for kind in [
        PointerKind::Move,
        PointerKind::Press(PointerButton::Primary),
    ] {
        Driver::new(ui).pointer(center, kind)?;
    }
    Ok(bounds)
}

/// Whether any fill or mask in the scene is drawn in `color`.
use support::uses;

/// The rendered pixels across each edge of a focused, pressed button: the
/// single border and the pressed fill, sampled across the former inner band and its
/// logical extent on the button's center line, at whole and fractional
/// scales.
#[cfg(feature = "cpu")]
#[test]
fn the_pressed_fill_meets_the_single_focus_outline_on_every_side() -> Result {
    use pert_ui::cpu::CpuRenderer;
    // Distinct opaque values for the identity check, then both built-in
    // palettes for the visibility check.
    let tagged = Palette::dark()
        .with_color(ColorRole::FocusRing, Color::from_srgb8(230, 20, 20, 255))
        .with_color(
            ColorRole::FocusRingContrast,
            Color::from_srgb8(20, 230, 20, 255),
        )
        .with_color(
            ColorRole::ButtonPressed,
            Color::from_srgb8(20, 20, 230, 255),
        );
    let cases = [
        (ThemeMode::Dark, Some(tagged), 2.0),
        (ThemeMode::Dark, None, 2.0),
        (ThemeMode::Light, None, 2.0),
        (ThemeMode::Dark, Some(tagged), 1.0),
        (ThemeMode::Dark, Some(tagged), 1.5),
        (ThemeMode::Dark, Some(tagged), 3.0),
    ];
    for (mode, palette, scale) in cases {
        let mut ui = runtime(scale)?;
        ui.theme().set_mode(mode)?;
        let tagged_case = palette.is_some();
        if let Some(palette) = palette {
            ui.theme().set_palette(mode, palette)?;
        }
        let bounds = pressed_focused_button(&mut ui)?;
        let palette = ui.theme().palette(mode)?;
        let metrics = ui.theme().metrics(Density::Standard)?;
        let ring = metrics.metric(MetricRole::FocusWidth);
        let scene = ui.paint()?;
        if tagged_case {
            assert!(!uses(&scene, Color::from_srgb8(20, 230, 20, 255)));
        }
        let image = CpuRenderer::new().render(&scene)?;
        let pixel = |logical_x: f32, logical_y: f32| {
            let x = (f64::from(logical_x) * scale) as u32;
            let y = (f64::from(logical_y) * scale) as u32;
            let start = ((y * image.width() + x) * 4) as usize;
            let mut rgba = [0; 4];
            rgba.copy_from_slice(&image.pixels()[start..start + 4]);
            rgba
        };
        let [x, y, w, h] = bounds.values();
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let inner = Painter::FOCUS_CONTRAST_WIDTH;
        for (offset, role) in [
            (ring / 2.0, ColorRole::FocusRing),
            (ring + inner / 2.0, ColorRole::ButtonPressed),
            (ring + inner + 2.0, ColorRole::ButtonPressed),
        ] {
            let expected = palette.color(role).to_srgb8();
            for (side, found) in [
                ("left", pixel(x + offset, cy)),
                ("right", pixel(x + w - offset, cy)),
                ("top", pixel(cx, y + offset)),
                ("bottom", pixel(cx, y + h - offset)),
            ] {
                assert!(
                    found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                    "{mode:?} scale {scale} {role:?} {side} at {offset}: {found:?} vs {expected:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_focused_pressed_button_shows_its_ring_in_both_built_in_palettes() -> Result {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut ui = runtime(1.0)?;
        ui.theme().set_mode(mode)?;
        pressed_focused_button(&mut ui)?;
        let scene = ui.paint()?;
        let palette = ui.theme().palette(mode)?;
        let color = |role| palette.color(role);
        let opaque = |role| OpaqueColor::try_from(color(role));
        for role in [
            ColorRole::FocusRing,
            ColorRole::ButtonPressed,
            ColorRole::OnButtonPressed,
        ] {
            assert!(uses(&scene, color(role)), "{mode:?} {role:?} is drawn");
        }
        let ring = opaque(ColorRole::FocusRing)?;
        assert_ne!(
            ring,
            opaque(ColorRole::ButtonPressed)?,
            "{mode:?} pressed focus"
        );
        let around = opaque(ColorRole::Background)?;
        let ratio = ring.contrast_ratio(around);
        assert!(ratio >= 3.0, "{mode:?} ring on background: {ratio:.2}");
    }
    Ok(())
}

fn accent_palette() -> std::result::Result<(Palette, Color), Box<dyn std::error::Error>> {
    let accent = Color::from_linear(0.7, 0.0, 0.7, 1.0)?;
    let palette = Palette::dark()
        .with_color(ColorRole::Primary, accent)
        .with_color(ColorRole::OnPrimary, Color::WHITE);
    Ok((palette, accent))
}

#[test]
fn overriding_primary_moves_pressed_colors_and_leaves_focus_alone() -> Result {
    let mut ui = runtime(1.0)?;
    let (palette, accent) = accent_palette()?;
    ui.theme().set_palette(ThemeMode::Dark, palette)?;
    pressed_focused_button(&mut ui)?;
    let scene = ui.paint()?;
    assert!(uses(&scene, accent), "the pressed fill follows Primary");
    let defaults = Palette::dark();
    assert!(uses(&scene, defaults.color(ColorRole::FocusRing)));
    // An explicit pressed color is kept although Primary is overridden.
    let mut ui = runtime(1.0)?;
    let pressed = Color::from_linear(0.1, 0.5, 0.1, 1.0)?;
    ui.theme().set_palette(
        ThemeMode::Dark,
        palette.with_color(ColorRole::ButtonPressed, pressed),
    )?;
    pressed_focused_button(&mut ui)?;
    let scene = ui.paint()?;
    assert!(uses(&scene, pressed));
    assert!(!uses(&scene, accent));
    Ok(())
}

#[test]
fn an_accent_matching_the_background_keeps_focus_visible() -> Result {
    for (mode, defaults) in [
        (ThemeMode::Dark, Palette::dark()),
        (ThemeMode::Light, Palette::light()),
    ] {
        let background = defaults.color(ColorRole::Background);
        let palette = defaults.with_color(ColorRole::Primary, background);
        let focus = defaults.color(ColorRole::FocusRing);
        assert_ne!(focus, background);

        let mut ui = runtime(1.0)?;
        ui.theme().set_palette(mode, palette)?;
        ui.theme().set_mode(mode)?;
        pressed_focused_button(&mut ui)?;
        let scene = ui.paint()?;
        assert!(uses(&scene, focus), "{mode:?} button keeps its ring");

        let mut ui = runtime(1.0)?;
        ui.theme().set_palette(mode, palette)?;
        ui.theme().set_mode(mode)?;
        let split = ui.mount_tree(Element::new(
            "split",
            SplitPane::new(
                SplitAxis::LeftRight,
                Element::new("start", Label::new("Start")),
                Element::new("end", Label::new("End")),
            ),
        ))?;
        ui.flush(ui.now())?;
        ui.focus(&split)?;
        ui.flush(ui.now())?;
        assert!(
            uses(&ui.paint()?, focus),
            "{mode:?} focused divider keeps FocusRing"
        );
    }
    Ok(())
}

#[test]
fn a_focused_divider_keeps_the_focus_color_while_dragged() -> Result {
    let mut ui = runtime(1.0)?;
    let (palette, accent) = accent_palette()?;
    ui.theme().set_palette(ThemeMode::Dark, palette)?;
    let split = ui.mount_tree(Element::new(
        "split",
        SplitPane::new(
            SplitAxis::LeftRight,
            Element::new("start", Label::new("Start")),
            Element::new("end", Label::new("End")),
        ),
    ))?;
    ui.flush(ui.now())?;
    let start = ui
        .find_descendant(&split, "start")?
        .ok_or("no start pane")?;
    let before = ui.bounds(&start)?.ok_or("start has no bounds")?;
    ui.focus(&split)?;
    ui.flush(ui.now())?;
    let focus = Palette::dark().color(ColorRole::FocusRing);
    let scene = ui.paint()?;
    assert!(!uses(&scene, accent));
    assert!(uses(&scene, focus));

    // Drag the divider from just right of the start pane.
    let y = before.y() + before.height() / 2.0;
    let grab = Point::new(before.x() + before.width() + 2.0, y)?;
    let to = Point::new(grab.x() - 30.0, y)?;
    for (point, kind) in [
        (grab, PointerKind::Move),
        (grab, PointerKind::Press(PointerButton::Primary)),
        (to, PointerKind::Move),
    ] {
        ui.pointer_input(PointerEvent::new(point, kind))?;
    }
    ui.flush(ui.now())?;
    let after = ui.bounds(&start)?.ok_or("start has no bounds")?;
    assert!(after.width() < before.width(), "the drag resized the panes");
    let scene = ui.paint()?;
    assert!(
        !uses(&scene, accent),
        "a dragged focused divider stays FocusRing"
    );
    assert!(uses(&scene, focus));
    Ok(())
}

#[test]
fn fields_and_buttons_keep_one_focus_outline_even_when_the_fill_matches() -> Result {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut ui = runtime(1.)?;
        let theme = ui.theme();
        theme.set_mode(mode)?;
        let palette = theme.palette(mode)?;
        let focus = palette.color(ColorRole::FocusRing);
        let contrast = palette.color(ColorRole::FocusRingContrast);
        let root = ui.mount_tree(
            Column::new([
                TextField::new(ui.signal("Name".to_owned())).key("field"),
                Button::new("Apply", |_| Ok(())).key("button"),
            ])
            .key("form"),
        )?;
        ui.flush(ui.now())?;
        for (key, role) in [("field", ColorRole::Surface), ("button", ColorRole::Button)] {
            let id = ui.find(&root, &[key])?.unwrap();
            ui.focus(&id)?;
            let bounds = ui.bounds(&id)?;
            for fill in [palette.color(role), focus, palette.color(role)] {
                theme.set_color(mode, role, fill)?;
                ui.flush(ui.now())?;
                let scene = ui.paint()?;
                let has_border = |color| {
                    scene.commands().iter().any(|cmd| {
                        matches!(cmd, DrawCommand::DrawShape { border: Some(border), .. }
                        if border.paint() == Paint::Solid(color))
                    })
                };
                assert!(has_border(focus));
                assert!(!has_border(contrast), "{key} {mode:?}");
                assert_eq!(ui.bounds(&id)?, bounds);
            }
        }
    }
    Ok(())
}
