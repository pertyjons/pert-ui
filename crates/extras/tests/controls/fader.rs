use pert_ui::parameter::NormalizedValue;
use pert_ui::testing::Driver;
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use pert_ui_extras::*;

const PRESS: PointerKind = PointerKind::Press(PointerButton::Primary);
const RELEASE: PointerKind = PointerKind::Release(PointerButton::Primary);

fn pointer(ui: &mut Runtime, x: f32, y: f32, kind: PointerKind) {
    Driver::new(ui)
        .pointer(Point::new(x, y).unwrap(), kind)
        .unwrap();
}
fn settle(ui: &mut Runtime) {
    ui.flush(ui.now()).unwrap();
}
#[test]
fn effective_mark_is_optional_and_clears_with_the_overlay() {
    for visible in [true, false] {
        let (mut ui, param, host) = setup();
        ui.mount_tree(Element::new("f", Fader::new(param).show_effective(visible)))
            .unwrap();
        settle(&mut ui);
        let count = ui.paint().unwrap().commands().len();
        host.set_effective(Some(0.75)).unwrap();
        settle(&mut ui);
        assert_eq!(
            ui.paint().unwrap().commands().len(),
            count + usize::from(visible)
        );
        host.set_effective(None).unwrap();
        settle(&mut ui);
        assert_eq!(ui.paint().unwrap().commands().len(), count);
    }
}

fn setup() -> (Runtime, Parameter<f32>, ParameterHost<f32>) {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(240., 200., 1.).unwrap())
        .unwrap();
    let (param, host) = ui
        .parameter(
            ParameterId::new(1, 1, "p").unwrap(),
            ParameterSpec::new("Amount", 0., 1., 0.25).unwrap(),
        )
        .unwrap();
    (ui, param, host)
}

#[test]
fn density_dimensions_and_nominal_travel() {
    for (density, w, h) in [
        (Density::Compact, 30., 104.),
        (Density::Standard, 36., 128.),
        (Density::Comfortable, 44., 152.),
    ] {
        let (mut ui, p, _host) = setup();
        ui.theme().set_density(density).unwrap();
        let root = ui
            .mount_tree(Element::new(
                "row",
                Row::new([Element::new("f", Fader::new(p.clone()))]),
            ))
            .unwrap();
        settle(&mut ui);
        let id = ui.children(&root).unwrap()[0].clone();
        let b = ui.bounds(&id).unwrap().unwrap();
        assert_eq!((b.width(), b.height()), (w, h));
        let x = b.x() + w / 2.;
        let y = b.y() + h / 2.;
        pointer(&mut ui, x, y, PRESS);
        assert!(p.snapshot().get().unwrap().preview.is_none());
        pointer(&mut ui, x, y - (h - 8.) / 4., RELEASE);
        assert_eq!(p.snapshot().get().unwrap().base, 0.5);
    }
}

#[test]
fn readout_gap_and_collapsed_face_exclude_pointer_edits() {
    for height in [0.0_f32, 12., 160.] {
        let (mut ui, p, _host) = setup();
        ui.set_viewport(Viewport::new(60., height.max(1.0_f32), 1.).unwrap())
            .unwrap();
        ui.mount_tree(Element::new(
            "f",
            Fader::new(p.clone()).show_value(true).height(108.into()),
        ))
        .unwrap();
        settle(&mut ui);
        ui.paint().unwrap();
        for y in [0., 5., 11.] {
            pointer(&mut ui, 25., y, PointerKind::Move);
            assert_ne!(ui.cursor_icon(), CursorIcon::ResizeVertical);
            pointer(&mut ui, 25., y, PRESS);
            pointer(&mut ui, 25., y + 10., RELEASE);
            assert_eq!(p.snapshot().get().unwrap().base, 0.25);
        }
        if height > 12. {
            pointer(&mut ui, 55., 100., PointerKind::Move);
            assert_eq!(ui.cursor_icon(), CursorIcon::ResizeVertical);
            pointer(&mut ui, 55., 100., PRESS);
            pointer(&mut ui, 55., 75., RELEASE);
            assert_eq!(p.snapshot().get().unwrap().base, 0.5);
        }
    }
}

#[test]
fn marker_replacement_and_geometry_invalidation() {
    let (_ui, p, _host) = setup();
    let lo = NormalizedValue::MIN;
    let hi = NormalizedValue::MAX;
    let new = || Fader::new(p.clone());
    let mut f = new().markers([lo, hi]);
    assert_eq!(f.reconcile(new().markers([hi, lo, hi])), None);
    assert_eq!(
        f.reconcile(new().markers([lo, hi]).markers([hi])),
        Some(Invalidation::Paint)
    );
    assert_eq!(
        f.reconcile(new().markers([hi]).fill_origin(FaderOrigin::Default)),
        Some(Invalidation::Paint)
    );
    for next in [
        new().width(70.into()),
        new().height(80.into()),
        new().travel(56.into()),
        new().show_value(true),
    ] {
        assert_eq!(f.reconcile(next), Some(Invalidation::Layout));
    }
    assert!(matches!(
        new().decimals(u8::MAX),
        Err(NumberInputError::InvalidPrecision(_))
    ));
}

#[test]
fn a_keyed_bank_preserves_identity_and_cancels_on_revocation() {
    let (mut ui, p, _host) = setup();
    let (other, _second) = ui
        .parameter(ParameterId::new(1, 2, "q").unwrap(), p.spec().unwrap())
        .unwrap();
    let first = || Element::new("first", Fader::new(p.clone()));
    let second = || Element::new("second", Fader::new(other.clone()));
    let root = ui
        .mount_tree(Element::new("row", Row::new([first(), second()])))
        .unwrap();
    settle(&mut ui);
    let id = ui.children(&root).unwrap()[0].clone();
    ui.reconcile_children(&root, vec![second(), first()])
        .unwrap();
    settle(&mut ui);
    assert_eq!(ui.children(&root).unwrap()[1], id);
    let b = ui.bounds(&id).unwrap().unwrap();
    let x = b.x() + 5.;
    let y = b.y() + 60.;
    pointer(&mut ui, x, y, PRESS);
    pointer(&mut ui, x, y - 10., PointerKind::Move);
    let preview = p.snapshot().get().unwrap().preview;
    assert!(preview.is_some());
    assert_eq!(other.snapshot().get().unwrap().preview, None);
    ui.reconcile_children(
        &root,
        vec![
            second(),
            Element::new(
                "first",
                Fader::new(p.clone())
                    .markers([NormalizedValue::MAX])
                    .travel(200.into()),
            ),
        ],
    )
    .unwrap();
    settle(&mut ui);
    assert_eq!(p.snapshot().get().unwrap().preview, preview);
    assert_eq!(ui.focused(), Some(id));
    ui.reconcile_children(
        &root,
        vec![
            second(),
            Element::new("first", Fader::new(p.clone()).disabled()),
        ],
    )
    .unwrap();
    settle(&mut ui);
    pointer(&mut ui, x, y - 20., RELEASE);
    let snap = p.snapshot().get().unwrap();
    assert_eq!((snap.base, snap.preview), (0.25, None));
}

#[test]
fn nonlinear_drag_and_reset_match_the_dial() {
    let trace = |dial: bool| {
        let (mut ui, p, host) = setup();
        host.replace_spec(
            ParameterSpec::new("Scale", 0.1, 20000., 440.)
                .unwrap()
                .with_mapping(ParameterMapping::Logarithmic)
                .unwrap(),
        )
        .unwrap();
        host.write_base(100.).unwrap();
        let control = if dial {
            Element::new("c", Knob::new(p.clone()).travel(120.into()))
        } else {
            Element::new(
                "c",
                Fader::new(p.clone())
                    .travel(120.into())
                    .fill_origin(FaderOrigin::Position(NormalizedValue::MAX)),
            )
        };
        ui.mount_tree(control).unwrap();
        settle(&mut ui);
        let mut trace = Vec::new();
        for (y, kind) in [
            (100., PRESS),
            (80., PointerKind::Move),
            (100., RELEASE),
            (100., PRESS),
            (100., RELEASE),
            (100., PRESS),
            (100., RELEASE),
            (100., PointerKind::Scroll(Point::new(0., -1.).unwrap())),
        ] {
            pointer(&mut ui, 30., y, kind);
            let snap = p.snapshot().get().unwrap();
            trace.push((snap.base, snap.preview, snap.revision));
        }
        assert_eq!(trace[6].0, 440.);
        trace
    };
    assert_eq!(trace(false), trace(true));
}

#[test]
fn stepped_remote_edit_waits_for_authority() {
    for dial in [false, true] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(100., 140., 1.).unwrap())
            .unwrap();
        let (p, host) = ui
            .remote_parameter(
                ParameterId::new(1, 1, "count").unwrap(),
                ParameterSpec::stepped("Count", 0, 10, 5).unwrap(),
            )
            .unwrap();
        let control = if dial {
            Element::new("c", Knob::new(p.clone()).travel(100.into()))
        } else {
            Element::new("c", Fader::new(p.clone()).travel(100.into()))
        };
        ui.mount_tree(control).unwrap();
        settle(&mut ui);
        pointer(&mut ui, 20., 60., PRESS);
        for y in [58., 56., 54., 52.] {
            pointer(&mut ui, 20., y, PointerKind::Move);
        }
        pointer(&mut ui, 20., 50., RELEASE);
        let request = host.request().unwrap();
        assert_eq!(*request.value(), 6);
        let snap = p.snapshot().get().unwrap();
        assert_eq!((snap.base, snap.preview), (5, Some(6)));
        host.respond(&request, AuthorityResponse::Rejected).unwrap();
        settle(&mut ui);
        assert_eq!(p.snapshot().get().unwrap().preview, None);
        ui.paint().unwrap();
    }
}

/// An arrow key works again after the answer, without another press or Tab, and
/// changes nothing before it.
#[test]
fn the_focus_stays_while_a_remote_edit_waits_for_authority() {
    for dial in [false, true] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(100., 140., 1.).unwrap())
            .unwrap();
        let (p, host) = ui
            .remote_parameter(
                ParameterId::new(1, 1, "count").unwrap(),
                ParameterSpec::stepped("Count", 0, 10, 5).unwrap(),
            )
            .unwrap();
        let control = if dial {
            Element::new("c", Knob::new(p.clone()))
        } else {
            Element::new("c", Fader::new(p.clone()))
        };
        let row = ui
            .mount_tree(Element::new("row", Row::new([control])))
            .unwrap();
        settle(&mut ui);
        let control = ui.children(&row).unwrap()[0].clone();
        ui.focus(&control).unwrap();
        for expected in [6, 7] {
            Driver::new(&mut ui).key(KeyCode::ArrowUp).unwrap();
            settle(&mut ui);
            assert_eq!(ui.focused().as_ref(), Some(&control));
            let request = host.request().unwrap();
            assert_eq!(*request.value(), expected);
            Driver::new(&mut ui).key(KeyCode::ArrowUp).unwrap();
            assert_eq!(host.request().as_ref(), Some(&request));
            host.respond(&request, AuthorityResponse::Accepted(expected))
                .unwrap();
            settle(&mut ui);
            assert_eq!(ui.focused().as_ref(), Some(&control));
            assert_eq!(p.snapshot().get().unwrap().base, expected);
        }
        // An authority that is gone is another matter.
        host.disconnect().unwrap();
        settle(&mut ui);
        assert!(!ui.can_focus(&control).unwrap());
    }
}

#[test]
fn interrupted_drags_discard_the_preview() {
    for action in ["focus", "hide", "unmount", "escape", "rebind"] {
        let (mut ui, p, _host) = setup();
        let (other, _second) = ui
            .parameter(ParameterId::new(1, 2, "q").unwrap(), p.spec().unwrap())
            .unwrap();
        let root = ui
            .mount_tree(Element::new(
                "row",
                Row::new([Element::new("f", Fader::new(p.clone()))]),
            ))
            .unwrap();
        settle(&mut ui);
        let id = ui.children(&root).unwrap()[0].clone();
        pointer(&mut ui, 10., 50., PRESS);
        pointer(&mut ui, 10., 30., PointerKind::Move);
        assert!(p.snapshot().get().unwrap().preview.is_some());
        match action {
            "focus" => ui.clear_focus(),
            "hide" => ui.set_visible(&id, false).unwrap(),
            "unmount" => ui.unmount(&id).unwrap(),
            "escape" => {
                ui.key_input(KeyCode::Escape, KeyAction::Press).unwrap();
            }
            _ => ui
                .reconcile_children(&root, vec![Element::new("f", Fader::new(other))])
                .unwrap(),
        }
        settle(&mut ui);
        let snap = p.snapshot().get().unwrap();
        assert_eq!((snap.base, snap.preview), (0.25, None), "{action}");
    }
}

fn capture(ui: &mut Runtime) -> Vec<u8> {
    settle(ui);
    let frame = pert_ui::cpu::CpuRenderer::new()
        .render(&ui.paint().unwrap())
        .unwrap();
    frame.pixels().to_vec()
}

#[test]
fn signed_fill_and_reference_marks_survive_fractional_scaling() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for density in [Density::Compact, Density::Standard, Density::Comfortable] {
            let (mut ui, p, host) = setup();
            ui.theme().set_mode(mode).unwrap();
            ui.theme().set_density(density).unwrap();
            ui.set_viewport(Viewport::new(72., 210., 1.25).unwrap())
                .unwrap();
            let palette = ui.theme().palette(mode).unwrap();
            let mark = NormalizedValue::try_from(0.75).unwrap();
            let id = ui
                .mount_tree(Element::new(
                    "f",
                    Fader::new(p)
                        .fill_origin(FaderOrigin::Default)
                        .markers([mark, mark]),
                ))
                .unwrap();
            let count = |pixels: &[u8], role| {
                let color = palette.color(role).to_srgb8();
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 12))
                    .count()
            };
            let rest = capture(&mut ui);
            let scene = ui.paint().unwrap();
            let marks = scene.commands().iter().filter(|cmd| {
                matches!(cmd, DrawCommand::FillRect {color,..} if *color == palette.color(ColorRole::Muted))
            }).count();
            assert_eq!(marks, 1);
            assert_eq!(count(&rest, ColorRole::Primary), 0);
            assert_eq!(count(&rest, ColorRole::Secondary), 0);
            assert!(count(&rest, ColorRole::OnSurface) > 0);
            ui.focus(&id).unwrap();
            for (value, role) in [(0., ColorRole::Secondary), (1., ColorRole::Primary)] {
                host.write_base(value).unwrap();
                let end = capture(&mut ui);
                assert!(count(&end, role) > 0);
                assert!(count(&end, ColorRole::OnSurface) > 0);
                assert!(count(&end, ColorRole::FocusRing) > 0);
            }
        }
    }
}

#[test]
fn captured_handle_stays_active_outside_until_release_or_host_change() {
    for external in [false, true] {
        let (mut ui, p, host) = setup();
        ui.mount_tree(Element::new(
            "f",
            Fader::new(p).fill_origin(FaderOrigin::Default),
        ))
        .unwrap();
        let primary = ui
            .theme()
            .palette(ThemeMode::Dark)
            .unwrap()
            .color(ColorRole::Primary);
        let active = |ui: &mut Runtime| {
            settle(ui);
            ui.paint().unwrap().commands().iter().any(|cmd| {
                matches!(cmd, DrawCommand::DrawShape { fill: Some(Paint::Solid(c)), .. } if *c == primary)
            })
        };
        assert!(!active(&mut ui));
        pointer(&mut ui, 20., 90., PRESS);
        assert!(active(&mut ui));
        pointer(&mut ui, 270., 90., PointerKind::Move);
        assert!(active(&mut ui));
        if external {
            host.write_base(0.75).unwrap();
        } else {
            pointer(&mut ui, 270., 90., RELEASE);
        }
        assert!(!active(&mut ui));
        assert!(!ui.needs_paint());
    }
}

#[test]
fn unavailable_and_read_only_faces_have_distinct_contrast_and_no_drag_cursor() {
    for read_only in [true, false] {
        let (mut ui, p, host) = setup();
        let fader = Fader::new(p.clone()).fill_origin(FaderOrigin::Position(NormalizedValue::MAX));
        let (control, role) = if read_only {
            host.replace_spec(p.spec().unwrap().read_only()).unwrap();
            (fader, ColorRole::OnSurface)
        } else {
            (fader.disabled(), ColorRole::Muted)
        };
        let id = ui.mount_tree(Element::new("f", control)).unwrap();
        settle(&mut ui);
        assert_eq!(ui.can_focus(&id).unwrap(), read_only);
        pointer(&mut ui, 15., 45., PointerKind::Move);
        assert_ne!(ui.cursor_icon(), CursorIcon::ResizeVertical);
        pointer(&mut ui, 15., 45., PRESS);
        pointer(&mut ui, 15., 30., RELEASE);
        assert_eq!(p.snapshot().get().unwrap().base, 0.25);
        let expected = ui.theme().palette(ThemeMode::Dark).unwrap().color(role);
        let scene = ui.paint().unwrap();
        assert!(scene.commands().iter().any(|cmd| {
            matches!(cmd, DrawCommand::DrawShape { fill: Some(Paint::Solid(c)), .. } if *c == expected)
        }));
        assert!(scene.commands().iter().any(|cmd| {
            matches!(cmd, DrawCommand::FillRect { color, .. } if *color == expected)
        }));
    }
}

#[test]
fn tiny_preferred_height_uses_one_pixel_travel_even_in_a_large_allocation() {
    let (mut ui, p, host) = setup();
    // One pixel is the whole range, so only set decimals show half of it.
    let spec = p.spec().unwrap().with_decimals(2).unwrap();
    host.replace_spec(spec).unwrap();
    ui.mount_tree(Element::new(
        "f",
        Fader::new(p.clone()).height(0.into()).width(0.into()),
    ))
    .unwrap();
    settle(&mut ui);
    pointer(&mut ui, 20., 90., PRESS);
    pointer(&mut ui, 20., 89.5, RELEASE);
    assert_eq!(p.snapshot().get().unwrap().base, 0.75);
}

#[test]
fn narrow_effective_mark_stays_visible_and_follows_permission() {
    let (mut ui, param, host) = setup();
    let enabled = ui.signal(true);
    let fader = Fader::new(param)
        .width(22.into())
        .show_effective(true)
        .enabled(&enabled);
    ui.mount_tree(Row::new([fader.key("fader")]).key("row"))
        .unwrap();
    host.set_effective(Some(0.75)).unwrap();
    let palette = ui.theme().palette(ui.theme().mode().unwrap()).unwrap();
    for (allowed, role) in [(true, ColorRole::Secondary), (false, ColorRole::Muted)] {
        enabled.set(allowed).unwrap();
        settle(&mut ui);
        assert!(ui.paint().unwrap().commands().iter().any(|command| {
            matches!(
                command,
                DrawCommand::FillRect { rect, color }
                    if rect.height() == 3. && rect.width() >= 1. && *color == palette.color(role)
            )
        }));
    }
}

#[test]
fn stepped_fader_monitor_refuses_edits_while_focusable() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100., 140., 1.)?)?;
    let (p, _host) = ui.parameter(
        ParameterId::new(1, 1, "count")?,
        ParameterSpec::stepped("Count", 0, 10, 5)?,
    )?;
    let id = ui.mount_tree(Element::new(
        "f",
        Fader::new(p.clone()).editable(true).read_only(),
    ))?;
    settle(&mut ui);
    pointer(&mut ui, 20., 60., PRESS);
    pointer(&mut ui, 20., 20., PointerKind::Move);
    assert_eq!(p.snapshot().get()?.preview, None);
    pointer(&mut ui, 20., 20., RELEASE);
    assert_eq!(ui.focused(), Some(id));
    Driver::new(&mut ui).key(KeyCode::End)?;
    assert_eq!(p.snapshot().get()?.base, 5);
    Ok(())
}
