//! Analytic box shadows: public API, inherited clipping, theme role and
//! built-in elevated surfaces.
use pert_ui::Palette;
use pert_ui::component::*;
use pert_ui::prelude::*;
use pert_ui::windowing::{
    EdgeMode, FloatingWindow, ToolEdge, ToolWindow, ToolWindowController, ToolWindowLayout,
    ToolWindowMode, WindowLayer,
};
use std::time::Duration;

fn shadow_count(scene: &DisplayList) -> usize {
    scene
        .commands()
        .iter()
        .filter(|c| matches!(c, DrawCommand::DrawShadow { .. }))
        .count()
}

#[test]
fn shadow_extends_past_own_bounds_but_respects_ancestor_and_local_clips()
-> Result<(), Box<dyn std::error::Error>> {
    struct Card;
    impl Component for Card {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(60.0, 40.0)?)
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            let bounds = Rect::from_size(p.size());
            let shadow = Shadow::new(Length::new(12.0)?).with_offset(Point::new(0.0, 4.0)?);
            p.shadow_shape(
                bounds,
                Shape::rounded(Length::new(6.0)?),
                shadow,
                Color::from_linear(0.0, 0.0, 0.0, 0.5)?,
            );
            p.fill_shape(
                bounds,
                Shape::rounded(Length::new(6.0)?),
                p.color(ColorRole::Surface),
            )
        }
    }

    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(240.0, 160.0, 1.0)?)?;
    // Placed inside a padded Container (clips children to the outer container,
    // which leaves 24 px of room around the card for its outer shadow).
    ui.mount_tree(Element::new(
        "frame",
        Container::new(Element::new(
            "col",
            Column::new([Element::new("card", Card)]),
        ))
        .padding(24),
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    let shadow_cmd = scene
        .commands()
        .iter()
        .find_map(|c| match *c {
            DrawCommand::DrawShadow {
                caster: ShadowCaster::Shape { rect, .. },
                clip,
                ..
            } => Some((rect, clip)),
            _ => None,
        })
        .ok_or("expected a DrawShadow command")?;
    // Card bounds sit at (24, 24, 60, 40), while its shadow clip is the
    // enclosing frame (0, 0, 240, 160), strictly wider than the card itself.
    assert_eq!(shadow_cmd.0, Rect::new(24.0, 24.0, 60.0, 40.0)?);
    assert_eq!(shadow_cmd.1, Some(Rect::new(0.0, 0.0, 240.0, 160.0)?));

    // A local Painter::with_clip intersects with the inherited clip.
    struct LocallyClipped;
    impl Component for LocallyClipped {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(60.0, 40.0)?)
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            let bounds = Rect::from_size(p.size());
            let shadow = Shadow::new(Length::new(12.0)?);
            let local = Rect::new(-10.0, -5.0, 50.0, 60.0)?;
            p.with_clip(local, |p| {
                p.shadow_shape(
                    bounds,
                    Shape::RECTANGLE,
                    shadow,
                    Color::from_srgb8(0, 0, 0, 128),
                );
            });
            Ok(())
        }
    }
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(240.0, 160.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "frame",
        Container::new(Element::new(
            "col",
            Column::new([Element::new("card", LocallyClipped)]),
        ))
        .padding(24),
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    let clipped = scene
        .commands()
        .iter()
        .find_map(|c| match *c {
            DrawCommand::DrawShadow { clip, .. } => clip,
            _ => None,
        })
        .ok_or("expected locally clipped DrawShadow")?;
    // Card sits at (24, 24); local (-10, -5, 50, 60) maps to (14, 19, 50, 60),
    // inside the (0, 0, 240, 160) inherited clip.
    assert_eq!(clipped, Rect::new(14.0, 19.0, 50.0, 60.0)?);
    Ok(())
}

#[test]
fn hidden_and_culled_shadows_are_omitted_and_zoom_view_scales_geometry()
-> Result<(), Box<dyn std::error::Error>> {
    let shadow = Shadow::new(Length::new(8.0)?)
        .with_offset(Point::new(2.0, 4.0)?)
        .with_spread(1.5)?;
    let color = Color::from_srgb8(0, 0, 0, 128);

    // Hidden View emits no shadow.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(240.0, 160.0, 1.0)?)?;
    let visible = ui.signal(false);
    ui.mount_tree(Element::new(
        "hidden",
        View::new(Element::new(
            "card",
            Container::new(Element::new("lbl", Label::new("Hidden")))
                .shadow(shadow, color)
                .padding(8),
        ))
        .visible_signal(visible.read_only()),
    ))?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(shadow_count(&ui.paint()?), 0);

    // ZoomView scales rect, blur_radius, offset and spread, and culls when
    // scrolled far outside the viewport.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let zoom = ZoomController::new(&ui);
    ui.mount_tree(Element::new(
        "zoom",
        ZoomView::new([(
            Point::new(20.0, 15.0)?,
            Element::new(
                "card",
                Container::new(Element::new("lbl", Label::new("Zoomed")))
                    .background_role(ColorRole::Surface)
                    .border_role(ColorRole::PanelBorder)
                    .shadow(shadow, color)
                    .preferred_size(Size::new(60.0, 40.0)?),
            ),
        )])
        .controller(&zoom),
    ))?;
    zoom.set(ViewTransform::new(ViewScale::new(2.0)?, Point::ZERO))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    let (rect, scaled_shadow) = scene
        .commands()
        .iter()
        .find_map(|c| match *c {
            DrawCommand::DrawShadow {
                caster: ShadowCaster::Shape { rect, .. },
                shadow,
                ..
            } => Some((rect, shadow)),
            _ => None,
        })
        .ok_or("expected scaled DrawShadow")?;
    assert_eq!(rect, Rect::new(40.0, 30.0, 120.0, 80.0)?);
    assert!((scaled_shadow.blur_radius().get() - 16.0).abs() < 1e-4);
    assert!((scaled_shadow.offset().x() - 4.0).abs() < 1e-4);
    assert!((scaled_shadow.offset().y() - 8.0).abs() < 1e-4);
    assert!((scaled_shadow.spread() - 3.0).abs() < 1e-4);

    // Panning far off-screen culls the shadow completely via misses().
    zoom.set(ViewTransform::new(
        ViewScale::new(1.0)?,
        Point::new(-5000.0, -5000.0)?,
    ))?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(shadow_count(&ui.paint()?), 0);
    Ok(())
}

#[test]
fn container_reconcile_repaints_on_shadow_change_without_layout()
-> Result<(), Box<dyn std::error::Error>> {
    use std::cell::Cell;
    use std::rc::Rc;

    struct CountMeasures(Rc<Cell<usize>>);
    impl Component for CountMeasures {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            self.0.set(self.0.get() + 1);
            Ok(Size::new(40.0, 20.0)?)
        }
    }

    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(200.0, 140.0, 1.0)?)?;
    let measures = Rc::new(Cell::new(0));
    let mode = ui.signal(0u8);
    let m_child = measures.clone();
    let mode_read = mode.read_only();
    let s1 = Shadow::new(Length::new(8.0)?);
    let s2 = Shadow::new(Length::new(16.0)?).with_offset(Point::new(0.0, 6.0)?);

    ui.mount_tree(Element::new(
        "dyn",
        Dynamic::new(mode_read, move |_, state| {
            let base = Container::new(Element::new("child", CountMeasures(m_child.clone())))
                .background_role(ColorRole::Surface);
            let card = match *state {
                0 => base.shadow(s1, Color::from_srgb8(0, 0, 0, 128)),
                1 => base.shadow_role(s2, ColorRole::Shadow),
                _ => base,
            };
            Element::new("card", card)
        }),
    ))?;
    ui.flush(Duration::ZERO)?;
    let _ = ui.paint()?;
    let after_mount = measures.get();

    // Switching shadow -> shadow_role updates painted command without relayout.
    mode.set(1)?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(measures.get(), after_mount);
    let scene = ui.paint()?;
    let drawn = scene
        .commands()
        .iter()
        .find_map(|c| match *c {
            DrawCommand::DrawShadow { shadow, .. } => Some(shadow),
            _ => None,
        })
        .ok_or("expected updated shadow")?;
    assert_eq!(drawn, s2);

    // Removing the shadow repaints without relayout and emits 0 shadows.
    mode.set(2)?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(measures.get(), after_mount);
    assert_eq!(shadow_count(&ui.paint()?), 0);
    Ok(())
}

#[test]
fn toast_shadows_draw_before_toast_cards() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    let queue = ToastController::new(&ui);
    ui.mount_tree(Element::new(
        "host",
        ToastHost::new(queue.clone(), Element::new("body", Label::new("Content"))),
    ))?;
    queue.push(Toast::new("First notice"))?;
    queue.push(Toast::new("Second notice"))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;

    let mut shadow_indices = Vec::new();
    let mut first_shape_after_first_shadow = None;
    for (i, cmd) in scene.commands().iter().enumerate() {
        match cmd {
            DrawCommand::DrawShadow { .. } => shadow_indices.push(i),
            DrawCommand::DrawShape { .. } if !shadow_indices.is_empty() => {
                first_shape_after_first_shadow.get_or_insert(i);
            }
            _ => {}
        }
    }
    assert_eq!(shadow_indices.len(), 2);
    let first_card = first_shape_after_first_shadow.ok_or("expected toast card DrawShape")?;
    assert!(
        shadow_indices.iter().all(|&i| i < first_card),
        "all toast shadows ({shadow_indices:?}) must precede toast card shapes ({first_card})"
    );
    Ok(())
}

#[test]
fn floating_window_tool_window_and_toolbar_overflow_cast_shadows()
-> Result<(), Box<dyn std::error::Error>> {
    // Decorated FloatingWindow casts one shadow.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    let win = FloatingWindow::new(&ui, "win", "Inspector", Element::new("b", Label::new("Hi")))
        .position(Point::new(40.0, 40.0)?)?
        .initial_size(Size::new(200.0, 140.0)?)?;
    ui.mount_tree(Element::new("layer", WindowLayer::new([win])))?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(shadow_count(&ui.paint()?), 1);

    // Floating ToolWindow casts one shadow even when float permission is
    // revoked; docked ToolWindow casts none.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    ui.mount_tree(Element::new(
        "tools",
        ToolWindowLayout::new(Element::new("main", Label::new("Main")))
            .controller(&controller)
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(
                ToolWindow::new("docked", "Docked", Element::new("d", Label::new("Docked")))
                    .mode(ToolWindowMode::Docked)
                    .expanded(true),
            )
            .window(
                ToolWindow::new(
                    "floating",
                    "Floating",
                    Element::new("f", Label::new("Floating")),
                )
                .mode(ToolWindowMode::Floating)
                .floatable(Permission::denied())
                .expanded(true),
            ),
    ))?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(shadow_count(&ui.paint()?), 1);

    // Toolbar overflow panel casts one shadow when opened.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(140.0, 240.0, 1.0)?)?;
    let bar = Toolbar::new(
        &ui,
        [
            ToolGroup::new(
                "g1",
                [
                    Element::new("a", Button::new("Alpha", |_| Ok(()))),
                    Element::new("b", Button::new("Beta", |_| Ok(()))),
                ],
            ),
            ToolGroup::new(
                "g2",
                [
                    Element::new("c", Button::new("Gamma", |_| Ok(()))),
                    Element::new("d", Button::new("Delta", |_| Ok(()))),
                ],
            ),
        ],
    )?
    .overflow(ToolbarOverflow::Collapse);
    let root = ui.mount_tree(Element::new("col", Column::new([Element::new("bar", bar)])))?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(shadow_count(&ui.paint()?), 0);
    let more = ui
        .find_descendant(&root, "more")?
        .ok_or("expected toolbar overflow button")?;
    let button = ui
        .find_descendant(&more, "button")?
        .ok_or("expected overflow trigger button")?;
    let bounds = ui
        .bounds(&button)?
        .ok_or("expected overflow button bounds")?;
    let click = Point::new(
        bounds.x() + bounds.width() * 0.5,
        bounds.y() + bounds.height() * 0.5,
    )?;
    ui.pointer_input(PointerEvent::new(
        click,
        PointerKind::Press(PointerButton::Primary),
    ))?;
    ui.pointer_input(PointerEvent::new(
        click,
        PointerKind::Release(PointerButton::Primary),
    ))?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(shadow_count(&ui.paint()?), 1);
    Ok(())
}

#[test]
fn container_shadow_role_follows_theme_mode_and_transparent_disables_it()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(200.0, 140.0, 1.0)?)?;
    let shadow = Shadow::new(Length::new(10.0)?).with_offset(Point::new(0.0, 3.0)?);
    ui.mount_tree(Element::new(
        "outer",
        Container::new(Element::new(
            "card",
            Container::new(Element::new("label", Label::new("Card")))
                .background_role(ColorRole::Surface)
                .border_role(ColorRole::PanelBorder)
                .shadow_role(shadow, ColorRole::Shadow)
                .padding(8),
        ))
        .padding(20),
    ))?;
    ui.flush(Duration::ZERO)?;
    let dark_scene = ui.paint()?;
    let dark_color = dark_scene
        .commands()
        .iter()
        .find_map(|c| match *c {
            DrawCommand::DrawShadow { color, .. } => Some(color),
            _ => None,
        })
        .ok_or("expected dark shadow")?;
    assert_eq!(dark_color, Palette::dark().color(ColorRole::Shadow));

    ui.theme().set_mode(ThemeMode::Light)?;
    ui.flush(Duration::ZERO)?;
    let light_scene = ui.paint()?;
    let light_color = light_scene
        .commands()
        .iter()
        .find_map(|c| match *c {
            DrawCommand::DrawShadow { color, .. } => Some(color),
            _ => None,
        })
        .ok_or("expected light shadow")?;
    assert_eq!(light_color, Palette::light().color(ColorRole::Shadow));
    assert!(light_color.alpha() < dark_color.alpha());

    ui.theme().set_color(
        ThemeMode::Light,
        ColorRole::Shadow,
        Color::from_srgb8(0, 0, 0, 0),
    )?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(shadow_count(&ui.paint()?), 0);
    Ok(())
}

#[test]
fn built_in_elevated_surfaces_cast_shadows_while_tooltips_do_not()
-> Result<(), Box<dyn std::error::Error>> {
    // Popover emits a shadow whose clip is the window (wider than the popup).
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    let open = ui.signal(true);
    ui.mount_tree(Element::new(
        "root",
        Container::new(Element::new(
            "pop",
            Popover::new(
                open.clone(),
                Element::new("btn", Button::new("Open", |_| Ok(()))),
                Element::new("body", Label::new("Menu body")),
            ),
        ))
        .padding(20),
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    assert_eq!(shadow_count(&scene), 1);

    // Non-modal QuickPick emits a shadow whose clip is the window (not clipped
    // to its own frame!).
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(500.0, 400.0, 1.0)?)?;
    let pick = QuickPickController::new(&ui);
    ui.mount_tree(Element::new(
        "root",
        Container::new(Element::new(
            "qp",
            QuickPick::new(
                pick.clone(),
                Element::new("btn", Button::new("Pick", |_| Ok(()))),
                |_, _| Ok(PickChoice::Done),
            ),
        ))
        .padding(20),
    ))?;
    ui.flush(Duration::ZERO)?;
    pick.open(vec![PickItem::new("a", "Alpha")])?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    let (rect, clip) = scene
        .commands()
        .iter()
        .find_map(|c| match *c {
            DrawCommand::DrawShadow {
                caster: ShadowCaster::Shape { rect, .. },
                clip,
                ..
            } => Some((rect, clip)),
            _ => None,
        })
        .ok_or("expected non-modal QuickPick shadow")?;
    let clip = clip.ok_or("expected clip")?;
    assert!(
        clip.width() > rect.width() || clip.height() > rect.height(),
        "non-modal QuickPick shadow clip {clip:?} must exceed frame {rect:?}"
    );

    // Dialog emits a shadow.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(500.0, 400.0, 1.0)?)?;
    let dialog = DialogController::new(&ui);
    ui.mount_tree(Element::new(
        "dlg",
        Dialog::new(
            dialog.clone(),
            Element::new("base", Label::new("Base")),
            Element::new("msg", Label::new("Modal content")),
        ),
    ))?;
    ui.flush(Duration::ZERO)?;
    dialog.open()?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(shadow_count(&ui.paint()?), 1);

    // Tooltip does not emit a shadow in phase 3.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "root",
        Container::new(Element::new(
            "tip",
            Tooltip::new(
                Element::new("btn", Button::new("Hover", |_| Ok(()))),
                "Helpful text",
            ),
        ))
        .padding(40),
    ))?;
    ui.flush(Duration::ZERO)?;
    ui.pointer_input(PointerEvent::new(
        Point::new(50.0, 50.0)?,
        PointerKind::Move,
    ))?;
    ui.flush(Duration::from_secs(2))?;
    assert_eq!(shadow_count(&ui.paint()?), 0);
    Ok(())
}

#[cfg(feature = "cpu")]
#[test]
fn nonmodal_popover_shadow_darkens_pixels_outside_its_panel_in_cpu_render()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(320.0, 240.0, 1.0)?)?;
    ui.theme().set_mode(ThemeMode::Light)?;
    let open = ui.signal(true);
    ui.mount_tree(Element::new(
        "root",
        Container::new(Element::new(
            "col",
            Column::new([Element::new(
                "pop",
                Popover::new(
                    open,
                    Element::new("btn", Button::new("Open", |_| Ok(()))),
                    Element::new("body", Label::new("Shadowed popover")),
                ),
            )]),
        ))
        .background(Color::WHITE)
        .padding(24),
    ))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    let (rect, _) = scene
        .commands()
        .iter()
        .find_map(|c| match *c {
            DrawCommand::DrawShadow {
                caster: ShadowCaster::Shape { rect, .. },
                clip,
                ..
            } => Some((rect, clip)),
            _ => None,
        })
        .ok_or("expected popover shadow")?;
    let frame = pert_ui::cpu::CpuRenderer::new().render(&scene)?;
    // Sample 4 pixels below the popup's bottom center: outside the panel,
    // inside the downward shadow!
    let sample_x = (rect.x() + rect.width() * 0.5) as u32;
    let sample_y = (rect.y() + rect.height() + 4.0) as u32;
    let idx = ((sample_y * frame.width() + sample_x) * 4) as usize;
    assert!(
        frame.pixels()[idx] < 255,
        "expected shadow below popup at ({sample_x}, {sample_y}), got {}",
        frame.pixels()[idx]
    );
    Ok(())
}

#[test]
fn an_inner_shadow_uses_the_receiving_clip_even_if_the_hole_is_absent()
-> Result<(), Box<dyn std::error::Error>> {
    struct Well;
    impl Component for Well {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::from([60, 40]))
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            p.with_opacity(Opacity::new(0.7)?, |p| {
                p.inner_shadow_shape(
                    Rect::new(-8., -6., 80., 60.)?,
                    Shape::rounded(Length::from(9)),
                    Shadow::new(Length::ZERO).with_offset(Point::new(500., 0.)?),
                    Color::WHITE,
                );
                Ok(())
            })
        }
    }
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(240., 160., 1.)?)?;
    ui.mount_tree(Element::new(
        "frame",
        Container::new(Element::new(
            "col",
            Column::new([Element::new("well", Well)]),
        ))
        .padding(24),
    ))?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let clip = scene.commands().iter().find_map(|cmd| match *cmd {
        DrawCommand::DrawShadow {
            caster: ShadowCaster::InnerShape { .. },
            clip,
            ..
        } => clip,
        _ => None,
    });
    assert_eq!(clip, Some(Rect::new(24., 24., 60., 40.)?));
    Ok(())
}
