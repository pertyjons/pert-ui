//! Public theme management, role dependencies and retained widget behavior.
use super::readable::{assert_highlight_differs, assert_readable, contrast};
use crate::support;
use pert_ui::testing::{Driver, HostIntegration};
use pert_ui::*;
use std::{cell::Cell, rc::Rc};
type Result = std::result::Result<(), Box<dyn std::error::Error>>;

struct Swatch {
    role: ColorRole,
    source: ReadSignal<ColorRole>,
    paints: Rc<Cell<usize>>,
    foreground: bool,
    fail: Rc<Cell<bool>>,
}
impl Component for Swatch {
    fn update(&mut self, cx: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
        self.role = cx.read_paint(&self.source)?;
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> std::result::Result<(), DrawError> {
        self.paints.set(self.paints.get() + 1);
        if !self.foreground {
            painter.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0)?, painter.color(self.role));
        }
        if self.fail.get() {
            return Err(DrawError::Scene(SceneError::InvalidColor));
        }
        Ok(())
    }
    fn paint_foreground(&self, painter: &mut Painter) -> std::result::Result<(), DrawError> {
        if self.foreground {
            painter.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0)?, painter.color(self.role));
        }
        Ok(())
    }
}
type MountedSwatch = (WidgetId, Signal<ColorRole>, Rc<Cell<usize>>, Rc<Cell<bool>>);

fn mount(ui: &mut Runtime, key: &str, role: ColorRole, foreground: bool) -> MountedSwatch {
    let signal = ui.signal(role);
    let paints = Rc::new(Cell::new(0));
    let fail = Rc::new(Cell::new(false));
    let id = ui
        .mount_tree(Element::new(
            key,
            Swatch {
                role,
                source: signal.read_only(),
                paints: paints.clone(),
                foreground,
                fail: fail.clone(),
            },
        ))
        .unwrap();
    (id, signal, paints, fail)
}
fn draw(ui: &mut Runtime) -> DisplayList {
    ui.flush(ui.now()).unwrap();
    ui.paint().unwrap()
}

#[test]
fn overrides_survive_mode_switches_and_inactive_edits_do_no_work() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let theme = ui.theme();
    let (_, _, paints, _) = mount(&mut ui, "primary", ColorRole::Primary, false);
    draw(&mut ui);
    let custom = Color::from_linear(0.5, 0.1, 0.4, 1.0)?;
    assert_eq!(theme.mode()?, ThemeMode::Dark);
    assert!(theme.set_color(ThemeMode::Light, ColorRole::Primary, custom)?);
    assert!(!ui.needs_paint());
    assert_eq!(ui.next_deadline(), None);
    assert_eq!(ui.flush(ui.now())?.components_updated, 0);
    assert!(theme.set_mode(ThemeMode::Light)?);
    let light = draw(&mut ui);
    assert!(matches!(light.commands()[0], DrawCommand::FillRect { color, .. } if color == custom));
    assert_eq!(paints.get(), 2);
    assert!(!theme.set_mode(ThemeMode::Light)?);
    assert!(!theme.set_color(ThemeMode::Light, ColorRole::Primary, custom)?);
    assert!(!ui.needs_paint());
    theme.set_mode(ThemeMode::Dark)?;
    draw(&mut ui);
    assert_eq!(theme.palette(ThemeMode::Dark)?, Palette::dark());
    theme.set_mode(ThemeMode::Light)?;
    assert_eq!(draw(&mut ui), light);
    theme.set_palette(ThemeMode::Light, Palette::light())?;
    assert_eq!(theme.palette(ThemeMode::Light)?, Palette::light());
    Ok(())
}

#[test]
fn only_read_roles_invalidate_and_dependencies_are_recollected() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let theme = ui.theme();
    let (_, role, first, _) = mount(&mut ui, "first", ColorRole::Primary, false);
    let (_, _, second, _) = mount(&mut ui, "second", ColorRole::Secondary, true);
    draw(&mut ui);
    theme.set_color(ThemeMode::Dark, ColorRole::Primary, Color::MUTED)?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 1);
    ui.paint()?;
    assert_eq!((first.get(), second.get()), (2, 1));
    role.set(ColorRole::Success)?;
    draw(&mut ui);
    theme.set_color(ThemeMode::Dark, ColorRole::Primary, Color::TEXT)?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 0);
    assert!(!ui.needs_paint());
    theme.set_color(ThemeMode::Dark, ColorRole::Secondary, Color::MUTED)?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 1);
    ui.paint()?;
    assert_eq!((first.get(), second.get()), (3, 2));
    Ok(())
}

#[test]
fn hidden_and_removed_painters_do_not_schedule_theme_work() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let (id, _, paints, _) = mount(&mut ui, "swatch", ColorRole::Primary, false);
    let theme = ui.theme();
    draw(&mut ui);
    ui.set_visible(&id, false)?;
    draw(&mut ui);
    theme.set_color(ThemeMode::Dark, ColorRole::Primary, Color::MUTED)?;
    assert!(!ui.needs_paint());
    assert_eq!(ui.flush(ui.now())?.components_updated, 0);
    assert_eq!(ui.next_deadline(), None);
    ui.set_visible(&id, true)?;
    let scene = draw(&mut ui);
    assert_eq!(paints.get(), 2);
    assert!(matches!(
        scene.commands()[0],
        DrawCommand::FillRect {
            color: Color::MUTED,
            ..
        }
    ));
    ui.unmount(&id)?;
    draw(&mut ui);
    theme.set_color(ThemeMode::Dark, ColorRole::Primary, Color::TEXT)?;
    assert!(!ui.needs_paint());
    assert_eq!(ui.next_deadline(), None);
    // Retaining a stale identity cannot keep the subscription active.
    assert_eq!(
        ui.invalidate(&id, Invalidation::Paint),
        Err(RuntimeError::Unmounted)
    );
    Ok(())
}

#[test]
fn failed_paint_keeps_damage_and_retries_with_the_latest_palette() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let (_, role, _, fail) = mount(&mut ui, "swatch", ColorRole::Primary, false);
    draw(&mut ui);
    role.set(ColorRole::Secondary)?;
    fail.set(true);
    ui.flush(ui.now())?;
    assert_eq!(ui.paint(), Err(DrawError::Scene(SceneError::InvalidColor)));
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::Secondary, Color::TEXT)?;
    assert!(ui.needs_paint());
    fail.set(false);
    assert!(matches!(
        draw(&mut ui).commands()[0],
        DrawCommand::FillRect {
            color: Color::TEXT,
            ..
        }
    ));
    assert!(!ui.needs_paint());
    Ok(())
}

#[test]
fn background_is_owned_scene_data_and_changes_without_components() -> Result {
    let mut ui = crate::support::noto_runtime();
    let old = ui.paint()?;
    assert_eq!(old.background(), Color::BACKGROUND);
    ui.theme().set_mode(ThemeMode::Light)?;
    assert!(ui.needs_paint());
    assert_eq!(ui.flush(ui.now())?.components_updated, 0);
    let light = ui.paint()?;
    assert_eq!(
        light.background(),
        Palette::light().color(ColorRole::Background)
    );
    assert!(light.is_empty());
    assert!(!ui.needs_paint());
    assert_ne!(old, light);
    ui.set_viewport(Viewport::new(320.0, 200.0, 1.0)?)?;
    assert!(ui.needs_paint());
    assert_eq!(ui.paint()?.viewport().width(), 320.0);
    assert!(!ui.needs_paint());
    drop(ui);
    assert_eq!(old.background(), Color::BACKGROUND);
    Ok(())
}

#[test]
fn runtime_isolation_shutdown_and_validation() -> Result {
    let mut first = crate::support::noto_runtime();
    let mut second = crate::support::noto_runtime();
    let theme = first.theme();
    theme.set_mode(ThemeMode::Light)?;
    assert_ne!(first.paint()?.background(), second.paint()?.background());
    assert_eq!(
        Color::from_linear(f32::NAN, 0.0, 0.0, 1.0),
        Err(SceneError::InvalidColor)
    );
    assert_eq!(
        Color::from_linear(2.0, 0.0, 0.0, 1.0),
        Err(SceneError::InvalidColor)
    );
    drop(first);
    assert_eq!(theme.mode(), Err(RuntimeError::Closed));
    assert_eq!(theme.set_mode(ThemeMode::Dark), Err(RuntimeError::Closed));
    assert_eq!(
        theme.set_palette(ThemeMode::Dark, Palette::dark()),
        Err(RuntimeError::Closed)
    );
    Ok(())
}

struct Lifecycle(ThemeManager);
impl Component for Lifecycle {
    fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
        assert_eq!(
            self.0.set_mode(ThemeMode::Light),
            Err(RuntimeError::WriteDuringUpdate)
        );
        assert_eq!(
            self.0.set_theme(Theme::default()),
            Err(RuntimeError::WriteDuringUpdate)
        );
        let refused = self
            .0
            .update_theme(|_| unreachable!("a refused update runs nothing"));
        assert_eq!(refused, Err(RuntimeError::WriteDuringUpdate));
        Ok(())
    }
    fn measure(
        &self,
        _: &MeasureContext<'_>,
        _: Constraints,
    ) -> std::result::Result<Size, RuntimeError> {
        assert_eq!(
            self.0.set_mode(ThemeMode::Light),
            Err(RuntimeError::WriteDuringLayout)
        );
        assert_eq!(
            self.0.set_theme(Theme::default()),
            Err(RuntimeError::WriteDuringLayout)
        );
        let refused = self
            .0
            .update_theme(|_| unreachable!("a refused update runs nothing"));
        assert_eq!(refused, Err(RuntimeError::WriteDuringLayout));
        Ok(Size::from([20, 20]))
    }
    fn paint(&self, _: &mut Painter) -> std::result::Result<(), DrawError> {
        assert_eq!(
            self.0.set_mode(ThemeMode::Light),
            Err(RuntimeError::WriteDuringPaint)
        );
        assert_eq!(
            self.0.set_theme(Theme::default()),
            Err(RuntimeError::WriteDuringPaint)
        );
        let refused = self
            .0
            .update_theme(|_| unreachable!("a refused update runs nothing"));
        assert_eq!(refused, Err(RuntimeError::WriteDuringPaint));
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        assert_eq!(
            self.0.set_mode(ThemeMode::Light),
            Err(RuntimeError::WriteDuringInspection)
        );
        assert_eq!(
            self.0.set_theme(Theme::default()),
            Err(RuntimeError::WriteDuringInspection)
        );
        let refused = self
            .0
            .update_theme(|_| unreachable!("a refused update runs nothing"));
        assert_eq!(refused, Err(RuntimeError::WriteDuringInspection));
        ComponentDetails::default()
    }
}
#[test]
fn theme_mutations_respect_lifecycle_phases() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    ui.mount_tree(Element::new("lifecycle", Lifecycle(ui.theme())))?;
    draw(&mut ui);
    let _ = ui.inspect();
    assert_eq!(ui.theme().mode()?, ThemeMode::Dark);
    Ok(())
}

#[test]
fn standard_widgets_recolor_without_new_layout_or_text_masks() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_profiling(true)?;
    ui.set_viewport(Viewport::new(640.0, 400.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "group",
        Group::new(Element::new(
            "row",
            Row::new([
                Element::new("label", Label::new("Themed")),
                Element::new("button", Button::new("Action", |_| Ok(()))),
                Element::new("literal", Label::new("Fixed").color(Color::ACCENT)),
            ]),
        )),
    ))?;
    let dark = draw(&mut ui);
    ui.clear_profile()?;
    ui.theme().set_mode(ThemeMode::Light)?;
    let light = draw(&mut ui);
    assert_ne!(dark.commands(), light.commands());
    assert_eq!(dark.masks().len(), light.masks().len());
    for (a, b) in dark.masks().iter().zip(light.masks()) {
        assert_eq!(a.pixels().as_ptr(), b.pixels().as_ptr());
    }
    assert!(light.commands().iter().any(|cmd| matches!(
        cmd,
        DrawCommand::DrawMask {
            paint: pert_ui::Paint::Solid(Color::ACCENT),
            ..
        }
    )));
    assert!(light.commands().iter().any(|cmd| {
        matches!(cmd, DrawCommand::DrawShape { .. })
            && support::paints_with(cmd, Palette::light().color(ColorRole::Surface))
    }));
    for stat in ui.profile().stats {
        assert!(!matches!(
            stat.operation,
            ProfileOperation::Measure | ProfileOperation::Arrange | ProfileOperation::Text
        ));
    }
    assert_eq!(ui.next_deadline(), None);
    assert!(!ui.needs_paint());
    Ok(())
}

#[test]
fn scrollbars_follow_role_overrides_without_remeasuring_content() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_profiling(true)?;
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.mount_tree(Element::new(
        "scroll",
        ScrollArea::new(Element::new(
            "content",
            Container::default().size_limits(SizeLimits::at_least(Size::from([800, 600]))),
        ))
        .axes(ScrollAxes::Both),
    ))?;
    let before = draw(&mut ui);
    let resting = Palette::dark().color(ColorRole::ScrollbarThumb);
    assert_eq!(
        before
            .commands()
            .iter()
            .filter(|cmd| matches!(
                cmd,
                DrawCommand::FillRect { color, .. } if *color == resting
            ))
            .count(),
        2
    );
    ui.clear_profile()?;
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::ScrollbarThumb, Color::ACCENT)?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 1);
    let after = ui.paint()?;
    assert_eq!(
        after
            .commands()
            .iter()
            .filter(|cmd| matches!(
                cmd,
                DrawCommand::FillRect {
                    color: Color::ACCENT,
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(ui.profile().stats.iter().all(|stat| !matches!(
        stat.operation,
        ProfileOperation::Measure | ProfileOperation::Arrange
    )));
    Ok(())
}

#[test]
fn built_in_palettes_keep_readable_foregrounds_and_visible_outlines() -> Result {
    for (mode, palette) in [("dark", Palette::dark()), ("light", Palette::light())] {
        assert_readable(mode, &palette)?;
        assert_highlight_differs(mode, &palette);
    }
    Ok(())
}

#[test]
fn components_paint_paired_readable_foregrounds_in_both_modes() -> Result {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
        ui.theme().set_mode(mode)?;
        let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
        let root = ui.mount_tree(
            Row::new([
                Column::new([
                    Button::new("Save", |_| Ok(())).key("btn"),
                    Select::new(&ui, ui.signal(0_u8), choices())?.key("select"),
                    MultiSelect::new(&ui, ui.signal(Vec::new()), choices())?
                        .placeholder("Pick tags")
                        .key("multi"),
                    TextField::new(ui.signal(String::from("clear me")))
                        .clearable(true)
                        .key("clear-field"),
                    TextField::new(ui.signal(String::from("secret")))
                        .concealed(true)
                        .revealable(true)
                        .key("reveal-field"),
                    SearchField::new(ui.signal(String::from("query"))).key("search-field"),
                    InlineInteger::new(ui.signal(5_i64))
                        .label("Count")
                        .stepper(true)
                        .key("step-field"),
                ])
                .key("body"),
                Container::new(
                    WindowLayer::new([FloatingWindow::new(
                        &ui,
                        "win",
                        "Inspector",
                        Label::new("Inside").key("win-body"),
                    )
                    .position(Point::new(10.0, 10.0)?)?
                    .initial_size(Size::new(240.0, 140.0)?)?])
                    .key("layer"),
                )
                .preferred_size(Size::new(300.0, 200.0)?)
                .key("layer-box"),
            ])
            .key("root"),
        )?;
        ui.flush(ui.now())?;
        let scene = ui.paint()?;

        // MultiSelect placeholder contrast against its actually painted frame.
        let multi = ui.find(&root, &["body", "multi"])?.ok_or("multi")?;
        let anchor = ui.find_exposed_part(&multi, "control")?.ok_or("anchor")?;
        let anchor_bounds = ui.bounds(&anchor)?.ok_or("anchor bounds")?;
        let anchor_id = ui.inspection_id(&anchor)?;
        let anchor_box = ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.id == anchor_id)
            .ok_or("anchor inspect")?
            .details
            .box_model;
        let multi_bg = match anchor_box.background {
            Some(PaintInspection::Solid { color: channels }) => {
                Color::from_linear(channels[0], channels[1], channels[2], channels[3])?
            }
            other => return Err(format!("expected solid MultiSelect frame, got {other:?}").into()),
        };
        let placeholder_color = scene
            .commands()
            .iter()
            .find_map(|cmd| match cmd {
                DrawCommand::DrawMask {
                    rect,
                    paint: pert_ui::Paint::Solid(color),
                    ..
                } if rect.x() >= anchor_bounds.x()
                    && rect.x() < anchor_bounds.x() + anchor_bounds.width() / 2.0
                    && rect.y() >= anchor_bounds.y()
                    && rect.y() < anchor_bounds.y() + anchor_bounds.height() =>
                {
                    Some(*color)
                }
                _ => None,
            })
            .ok_or("placeholder mask")?;
        let ratio = contrast(multi_bg, placeholder_color)?;
        assert!(
            ratio >= 4.5,
            "{mode:?} MultiSelect placeholder on painted frame: {ratio:.2}"
        );

        // Overriding OnButton changes Button, Select, MultiSelect and every
        // hovered ButtonHover action icon, while FloatingWindow's title keeps
        // following OnSurfaceContainer.
        let distinct_button_fg = Color::from_linear(0.9, 0.2, 0.8, 1.0)?;
        let distinct_container_fg = Color::from_linear(0.2, 0.85, 0.3, 1.0)?;
        ui.theme()
            .set_color(mode, ColorRole::OnButton, distinct_button_fg)?;
        ui.theme()
            .set_color(mode, ColorRole::OnSurfaceContainer, distinct_container_fg)?;
        ui.flush(ui.now())?;
        let scene = ui.paint()?;
        let has_color = |scene: &DisplayList, bounds: Rect, target: Color| {
            scene.commands().iter().any(|cmd| match cmd {
                DrawCommand::DrawMask {
                    rect,
                    paint: pert_ui::Paint::Solid(color),
                    ..
                } => {
                    *color == target
                        && rect.x() + rect.width() > bounds.x()
                        && rect.x() < bounds.x() + bounds.width()
                        && rect.y() + rect.height() > bounds.y()
                        && rect.y() < bounds.y() + bounds.height()
                }
                _ => false,
            })
        };
        for key in ["btn", "select", "multi"] {
            let id = ui.find(&root, &["body", key])?.ok_or(key)?;
            let b = ui.bounds(&id)?.ok_or(key)?;
            assert!(
                has_color(&scene, b, distinct_button_fg),
                "{mode:?}: {key} foreground must follow OnButton"
            );
        }
        let layer = ui.find(&root, &["layer-box", "layer"])?.ok_or("layer")?;
        let lb = ui.bounds(&layer)?.ok_or("layer bounds")?;
        // Left half of the floating title bar holds the title text (away from
        // the trailing close button, which legitimately uses OnButton).
        let title_bounds = Rect::new(lb.x(), lb.y(), 120.0, 50.0)?;
        assert!(
            has_color(&scene, title_bounds, distinct_container_fg),
            "{mode:?}: floating title must follow OnSurfaceContainer"
        );
        assert!(
            !has_color(&scene, title_bounds, distinct_button_fg),
            "{mode:?}: floating title must not follow OnButton"
        );

        // Hovering each trailing ButtonHover icon (clear, password reveal,
        // search clear, and inline stepper) paints that icon in OnButton.
        let metrics = ui.theme().metrics(ui.theme().density()?)?;
        let pad = metrics.metric(MetricRole::ControlPaddingX);
        let icon = metrics.metric(MetricRole::IconSize);
        for (key, trailing_pad) in [
            ("clear-field", pad),
            ("reveal-field", pad),
            ("search-field", pad),
            ("step-field", pad * 0.5),
        ] {
            let field = ui.find(&root, &["body", key])?.ok_or(key)?;
            let fb = ui.bounds(&field)?.ok_or(key)?;
            let button_center = Point::new(
                fb.x() + fb.width() - trailing_pad - icon / 2.0,
                fb.y() + fb.height() / 2.0,
            )?;
            Driver::new(&mut ui).pointer(button_center, PointerKind::Move)?;
            let hovered_scene = ui.paint()?;
            assert!(
                has_color(&hovered_scene, fb, distinct_button_fg),
                "{mode:?}: hovered action icon in {key} must follow OnButton"
            );
        }
    }
    Ok(())
}

/// The documented default sources: each follower and the role it follows.
const FOLLOWERS: [(ColorRole, ColorRole); 13] = {
    use ColorRole::*;
    [
        (OnButton, OnSurface),
        (OnTab, OnSurface),
        (OnTextSelection, OnSurface),
        (OnSurfaceContainer, OnSurface),
        (OnPrimaryContainer, OnSurface),
        (OnSecondaryContainer, OnSurface),
        (OnErrorContainer, OnSurface),
        (OnWarningContainer, OnSurface),
        (OnInfoContainer, OnSurface),
        (OnSuccessContainer, OnSurface),
        (PanelBorder, Divider),
        (ButtonPressed, Primary),
        (OnButtonPressed, OnPrimary),
    ]
};

#[test]
fn followers_name_their_sources_and_match_them_in_built_in_palettes() {
    use ColorRole::*;
    for (follower, source) in FOLLOWERS {
        assert_eq!(follower.follows(), Some(source), "{follower:?}");
        assert_eq!(source.follows(), None, "{source:?} has its own value");
        for palette in [Palette::dark(), Palette::light()] {
            assert_eq!(palette.color(follower), palette.color(source));
        }
    }
    // Roles whose fills vary independently of the accent keep their own values.
    for role in [
        FocusRing,
        FocusRingContrast,
        OnSecondary,
        OnError,
        OnWarning,
        OnInfo,
        OnSuccess,
    ] {
        assert_eq!(role.follows(), None, "{role:?}");
    }
}

#[test]
fn followers_track_source_overrides_until_overridden_themselves() -> Result {
    use ColorRole::*;
    let custom = Color::from_linear(0.5, 0.1, 0.4, 1.0)?;
    for defaults in [Palette::dark(), Palette::light()] {
        for (follower, source) in FOLLOWERS {
            let palette = defaults.with_color(source, custom);
            assert_eq!(palette.color(follower), custom, "{follower:?}");
        }
        // Overriding OnPrimary leaves foregrounds on independent fills alone.
        let palette = defaults.with_color(OnPrimary, custom);
        for role in [FocusRingContrast, OnSecondary, OnError, OnInfo, OnSuccess] {
            assert_eq!(palette.color(role), defaults.color(role), "{role:?}");
        }
        // A follower override equal to its source's value at the time is kept.
        let pressed = defaults.color(Primary);
        let palette = defaults
            .with_color(ButtonPressed, pressed)
            .with_color(Primary, custom);
        assert_eq!(palette.color(ButtonPressed), pressed);
        assert_ne!(defaults.with_color(ButtonPressed, pressed), defaults);
        // Removing it resumes following.
        assert_eq!(
            palette
                .with_default_color(ButtonPressed)
                .color(ButtonPressed),
            custom
        );
        // Removing an own-value override restores the palette mode's value.
        let palette = defaults.with_color(Primary, custom);
        assert_eq!(palette.with_default_color(Primary), defaults);
        assert_eq!(defaults.with_default_color(Primary), defaults);
    }
    // A light-based palette keeps light defaults in the dark slot.
    let ui = crate::support::noto_runtime();
    let theme = ui.theme();
    theme.set_palette(
        ThemeMode::Dark,
        Palette::light()
            .with_color(Primary, custom)
            .with_default_color(Primary),
    )?;
    assert_eq!(
        theme.palette(ThemeMode::Dark)?.color(Primary),
        Palette::light().color(Primary)
    );
    Ok(())
}

#[test]
fn a_source_override_repaints_only_the_readers_of_changed_followers() -> Result {
    use ColorRole::*;
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let theme = ui.theme();
    let (_, _, pressed, _) = mount(&mut ui, "pressed", ButtonPressed, false);
    let (_, _, focus, _) = mount(&mut ui, "focus", FocusRing, false);
    let (_, _, secondary, _) = mount(&mut ui, "secondary", Secondary, true);
    draw(&mut ui);
    let accent = Color::from_linear(0.5, 0.1, 0.4, 1.0)?;
    theme.set_color(ThemeMode::Dark, Primary, accent)?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 1);
    ui.paint()?;
    assert_eq!((pressed.get(), focus.get(), secondary.get()), (2, 1, 1));
    // An override equal to the resolved color changes stored state only.
    assert!(theme.set_color(ThemeMode::Dark, ButtonPressed, accent)?);
    assert_eq!(ui.flush(ui.now())?.components_updated, 0);
    assert!(!ui.needs_paint());
    // The explicit follower no longer tracks Primary.
    theme.set_color(ThemeMode::Dark, Primary, Color::MUTED)?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 0);
    assert!(!ui.needs_paint());
    // Resuming following repaints its reader with the current source.
    let palette = theme
        .palette(ThemeMode::Dark)?
        .with_default_color(ButtonPressed);
    theme.set_palette(ThemeMode::Dark, palette)?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 1);
    let scene = ui.paint()?;
    assert!(
        matches!(scene.commands()[0], DrawCommand::FillRect { color, .. } if color == Color::MUTED)
    );
    assert_eq!((pressed.get(), focus.get(), secondary.get()), (3, 1, 1));
    Ok(())
}

#[test]
fn ordinary_text_follows_an_on_surface_override() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(640.0, 400.0, 1.0)?)?;
    ui.mount_tree(Element::new("button", Button::new("Action", |_| Ok(()))))?;
    draw(&mut ui);
    let text = Color::from_linear(0.9, 0.6, 0.2, 1.0)?;
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::OnSurface, text)?;
    let scene = draw(&mut ui);
    assert!(scene.commands().iter().any(|command| matches!(
        command,
        DrawCommand::DrawMask { paint: pert_ui::Paint::Solid(color), .. } if *color == text
    )));
    Ok(())
}

fn opaque(
    red: f32,
    green: f32,
    blue: f32,
) -> std::result::Result<OpaqueColor, Box<dyn std::error::Error>> {
    Ok(OpaqueColor::try_from(Color::from_linear(
        red, green, blue, 1.0,
    )?)?)
}
/// Seeds across the linear RGB cube, from black and white through grays to
/// every saturated corner, with and without a secondary seed, keep every
/// readability check of the built-in palettes in both modes.
#[test]
fn every_seeded_palette_keeps_the_built_in_readability() -> Result {
    const LEVELS: [f32; 6] = [0.0, 0.02, 0.1, 0.3, 0.6, 1.0];
    for red in LEVELS {
        for green in LEVELS {
            for blue in LEVELS {
                let primary = opaque(red, green, blue)?;
                let secondary = opaque(blue, red, green)?;
                for mode in [ThemeMode::Dark, ThemeMode::Light] {
                    for secondary in [None, Some(secondary)] {
                        let palette = Palette::from_seeds(mode, primary, secondary);
                        let name = format!("{mode:?} seed ({red}, {green}, {blue}) {secondary:?}");
                        assert_readable(&name, &palette)?;
                        // Fixed roles stay built in, and translucent roles keep their alpha.
                        let built_in = match mode {
                            ThemeMode::Dark => Palette::dark(),
                            ThemeMode::Light => Palette::light(),
                        };
                        for role in [
                            ColorRole::Error,
                            ColorRole::OnPrimary,
                            ColorRole::Highlight,
                            ColorRole::Scrim,
                            ColorRole::Shadow,
                        ] {
                            assert_eq!(
                                palette.color(role),
                                built_in.color(role),
                                "{name} {role:?}"
                            );
                        }
                        assert_eq!(
                            palette.color(ColorRole::ScrollbarThumb).alpha(),
                            built_in.color(ColorRole::ScrollbarThumb).alpha()
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

/// Themes whose colors a first, stricter design could not place, and a sweep of
/// backgrounds, texts and accents down to the smallest accepted contrast.
#[test]
fn every_palette_from_a_base_keeps_the_built_in_readability() -> Result {
    use ColorRole::*;
    let hex = |text: &str| -> std::result::Result<_, Box<dyn std::error::Error>> {
        Ok(OpaqueColor::try_from(Color::from_hex(text)?)?)
    };
    let check = |name: &str, palette: &Palette| -> Result {
        assert_readable(name, palette)?;
        let ratio = |a, b| contrast(palette.color(a), palette.color(b));
        for ink in [Error, Warning, Info, Success, Highlight, Muted] {
            for fill in [
                SurfaceHover,
                SurfaceContainer,
                Tab,
                Selection,
                SelectionFocused,
            ] {
                let ratio = ratio(ink, fill)?;
                assert!(ratio >= 4.5, "{name} {ink:?} on {fill:?}: {ratio:.2}");
            }
        }
        for (over, under) in [
            (Selection, Surface),
            (SelectionFocused, Surface),
            (ButtonHover, Button),
            (TabSelected, Tab),
            (Button, Surface),
        ] {
            let ratio = ratio(over, under)?;
            assert!(ratio > 1.07, "{name} {over:?} on {under:?}: {ratio:.3}");
        }
        let marked = ratio(TextSelection, SurfaceHover)?;
        assert!(
            marked > 1.2,
            "{name} selected text in a hovered field: {marked:.2}"
        );
        assert!(
            ratio(FocusRing, Primary)? >= 1.5,
            "{name} ring on the accent"
        );
        Ok(())
    };
    for (name, background, text, accent) in [
        ("Dracula", "#282a36", "#f8f8f2", "#bd93f9"),
        ("Nord", "#2e3440", "#eceff4", "#88c0d0"),
        ("Gruvbox dark", "#282828", "#ebdbb2", "#fe8019"),
        ("Gruvbox light", "#fbf1c7", "#3c3836", "#af3a03"),
        ("Solarized dark", "#002b36", "#fdf6e3", "#268bd2"),
        ("Tailwind blue", "#282a36", "#f8f8f2", "#2563eb"),
        ("Amber on white", "#ffffff", "#000000", "#f59e0b"),
        ("VS Code Light", "#ffffff", "#3b3b3b", "#005fb8"),
        ("Gray", "#404040", "#ffffff", "#808080"),
        ("Black", "#000000", "#ffffff", "#ffffff"),
        ("White", "#ffffff", "#000000", "#ffffff"),
    ] {
        let [ground, ink, brand] = [hex(background)?, hex(text)?, hex(accent)?];
        let palette = Palette::from_base(ground, ink, brand)?;
        assert_eq!(palette.color(Background), ground.into(), "{name}");
        assert_eq!(palette.color(OnSurface), ink.into(), "{name}");
        check(name, &palette)?;
    }
    let gray = |level: u8| OpaqueColor::try_from(Color::from_srgb8(level, level, level, 255));
    let base = |ground: OpaqueColor, ink, accent: OpaqueColor| -> Result {
        let palette = Palette::from_base(ground, ink, accent)?;
        let name = format!("{ground:?} {ink:?} {accent:?}");
        check(&name, &palette)?;
        // The accent is kept wherever it stands out from the surface.
        let surface = OpaqueColor::try_from(palette.color(Surface))?;
        let lighter = accent.relative_luminance() > surface.relative_luminance();
        let clear =
            lighter == (palette.mode() == ThemeMode::Dark) && accent.contrast_ratio(surface) >= 3.0;
        assert_eq!(palette.color(Primary) == accent.into(), clear, "{name}");
        Ok(())
    };
    // Accents on either side of 3:1 by the last bit of an `f32`.
    let linear = |r, g, b| -> std::result::Result<_, Box<dyn std::error::Error>> {
        Ok(OpaqueColor::try_from(Color::from_linear(r, g, b, 1.0)?)?)
    };
    let edge = 0.133_333_37;
    for (ground, accent) in [
        (0.5, linear(0.677_985_97, 0.001, 0.0)?),
        (1.0, linear(0.3, 0.3, 0.3)?),
        (0.467_478_9, linear(edge, 0.133_333_39, edge)?),
    ] {
        base(linear(ground, ground, ground)?, gray(0)?, accent)?;
    }
    let vivid = ["#ff0000", "#00ff00", "#0000ff"].map(hex);
    let vivid = vivid
        .into_iter()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut limits = 0;
    let tints = [[0, 0, 0], [60, 0, 0], [0, 0, 233], [0, 80, 90]];
    for (level, tint) in (0..=255_u8)
        .step_by(5)
        .flat_map(|level| tints.map(|tint| (level, tint)))
    {
        let [r, g, b] = tint.map(|add: u8| add.max(level));
        let ground = OpaqueColor::try_from(Color::from_srgb8(r, g, b, 255))?;
        // The accepted text closest to the limit, on each side, and the first
        // one refused.
        let enough = |ink: &u8| -> bool {
            gray(*ink).is_ok_and(|ink| ground.contrast_ratio(ink) >= Palette::MINIMUM_BASE_CONTRAST)
        };
        let refused = |ink: Option<u8>| -> Result {
            if let Some(ink) = ink {
                let palette = Palette::from_base(ground, gray(ink)?, vivid[0]);
                assert_eq!(palette, Err(PaletteError::LowContrast));
            }
            Ok(())
        };
        let light = (0..=255).find(|ink| *ink > level && enough(ink));
        let dark = (0..=255).rev().find(|ink| *ink < level && enough(ink));
        refused(light.and_then(|ink| ink.checked_sub(1)))?;
        refused(dark.and_then(|ink| ink.checked_add(1)))?;
        for ink in [light, dark].into_iter().flatten() {
            limits += 1;
            for accent in (0..=255).step_by(15) {
                base(ground, gray(ink)?, gray(accent)?)?;
            }
            for accent in &vivid {
                base(ground, gray(ink)?, *accent)?;
            }
        }
        // And the most contrast there is.
        for ink in [0, 255].into_iter().filter(enough) {
            base(ground, gray(ink)?, vivid[2])?;
        }
    }
    assert!(limits > 50, "{limits}");
    Ok(())
}

#[test]
fn a_palette_from_a_base_returns_to_its_generated_colors() -> Result {
    let hex = |text: &str| -> std::result::Result<_, Box<dyn std::error::Error>> {
        Ok(OpaqueColor::try_from(Color::from_hex(text)?)?)
    };
    let palette = |accent| -> std::result::Result<_, Box<dyn std::error::Error>> {
        Ok(Palette::from_base(
            hex("#2e3440")?,
            hex("#eceff4")?,
            hex(accent)?,
        )?)
    };
    let nord = palette("#88c0d0")?;
    let own = nord.with_color(ColorRole::Surface, Color::BACKGROUND);
    assert_ne!(own, nord);
    assert_eq!(own.with_default_color(ColorRole::Surface), nord);
    assert_ne!(
        nord.color(ColorRole::Surface),
        Palette::dark().color(ColorRole::Surface)
    );
    assert_ne!(nord, palette("#a3be8c")?);
    assert_eq!(nord.mode(), ThemeMode::Dark);
    Ok(())
}

#[test]
fn a_seed_sets_the_accent_hue_and_a_secondary_seed_its_own() -> Result {
    use ColorRole::*;
    let red = opaque(0.8, 0.05, 0.05)?;
    let green = opaque(0.05, 0.6, 0.1)?;
    let palette = Palette::from_seeds(ThemeMode::Dark, red, Some(green));
    let [r, g, b, _] = palette.color(Primary).channels();
    assert!(r > g && r > b, "a red seed gives a red accent: {r} {g} {b}");
    let [r, g, b, _] = palette.color(Secondary).channels();
    assert!(
        g > r && g > b,
        "a green secondary seed gives a green secondary: {r} {g} {b}"
    );
    // Neutrals take the seed hue, and a gray seed leaves them gray.
    let [r, _, b, _] = palette.color(Background).channels();
    assert!(r > b, "the background leans toward the seed");
    let gray = Palette::from_seeds(ThemeMode::Dark, opaque(0.3, 0.3, 0.3)?, None);
    let [r, g, b, _] = gray.color(Surface).channels();
    assert!((r - g).abs() < 1e-3 && (g - b).abs() < 1e-3);
    Ok(())
}

#[test]
fn overrides_and_followers_work_on_a_seeded_palette() -> Result {
    use ColorRole::*;
    let seeded = Palette::from_seeds(ThemeMode::Light, opaque(0.05, 0.5, 0.2)?, None);
    assert_eq!(seeded.color(ButtonPressed), seeded.color(Primary));
    assert_eq!(seeded.color(OnSurfaceContainer), seeded.color(OnSurface));
    let accent = Color::from_linear(0.4, 0.1, 0.5, 1.0)?;
    let overridden = seeded.with_color(Primary, accent);
    assert_eq!(overridden.color(ButtonPressed), accent);
    assert_ne!(overridden, seeded);
    assert_eq!(overridden.with_default_color(Primary), seeded);
    assert_eq!(
        overridden.with_default_color(Primary).color(Primary),
        seeded.color(Primary)
    );
    // A different seed is a different palette even before any override.
    let other = Palette::from_seeds(ThemeMode::Light, opaque(0.5, 0.05, 0.2)?, None);
    assert_ne!(other, seeded);
    Ok(())
}

#[test]
fn seeded_palettes_in_both_modes_survive_switches_and_reset_repaints() -> Result {
    use ColorRole::*;
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let theme = ui.theme();
    let (_, _, paints, _) = mount(&mut ui, "primary", Primary, false);
    draw(&mut ui);
    let seed = opaque(0.6, 0.1, 0.5)?;
    let dark = Palette::from_seeds(ThemeMode::Dark, seed, None);
    let light = Palette::from_seeds(ThemeMode::Light, seed, None);
    assert!(theme.set_palette(ThemeMode::Dark, dark)?);
    assert!(theme.set_palette(ThemeMode::Light, light)?);
    draw(&mut ui);
    assert_eq!(paints.get(), 2, "only the active mode repaints");
    theme.set_mode(ThemeMode::Light)?;
    let scene = draw(&mut ui);
    assert!(
        matches!(scene.commands()[0], DrawCommand::FillRect { color, .. } if color == light.color(Primary))
    );
    theme.set_mode(ThemeMode::Dark)?;
    assert_eq!(theme.palette(ThemeMode::Dark)?, dark);
    assert_eq!(theme.palette(ThemeMode::Light)?, light);
    draw(&mut ui);
    // An override and its removal each repaint the reader; removal restores
    // the seeded color, not the built-in one.
    theme.set_color(ThemeMode::Dark, Primary, Color::MUTED)?;
    draw(&mut ui);
    let before = paints.get();
    theme.set_palette(
        ThemeMode::Dark,
        theme.palette(ThemeMode::Dark)?.with_default_color(Primary),
    )?;
    let scene = draw(&mut ui);
    assert_eq!(paints.get(), before + 1);
    assert!(
        matches!(scene.commands()[0], DrawCommand::FillRect { color, .. } if color == dark.color(Primary))
    );
    Ok(())
}

/// The veils of the scene that fill the 400 by 300 window: a window-modal
/// surface's scrim.
fn veils(scene: &DisplayList, color: Color) -> usize {
    scene
        .commands()
        .iter()
        .filter(|cmd| {
            matches!(cmd, DrawCommand::FillRect { color: c, rect }
                if *c == color && rect.values() == [0.0, 0.0, 400.0, 300.0])
        })
        .count()
}

#[test]
fn modal_surfaces_draw_the_scrim_role_and_follow_its_override() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    let dialog = DialogController::new(&ui);
    let picker = QuickPickController::new(&ui);
    ui.mount_tree(Element::new(
        "app",
        Column::new([
            Element::new(
                "dialog",
                Dialog::new(
                    dialog.clone(),
                    Element::new("opener", Label::new("Opener")),
                    Element::new("message", Label::new("Message")),
                ),
            ),
            Element::new(
                "picker",
                QuickPick::new(
                    picker.clone(),
                    Element::new("doc", Label::new("Document")),
                    |_, _| Ok(PickChoice::Done),
                ),
            ),
        ]),
    ))?;
    let scrim = Palette::dark().color(ColorRole::Scrim);
    assert!(scrim.alpha() > 0.0 && scrim.alpha() < 1.0);
    assert_eq!(scrim, Palette::light().color(ColorRole::Scrim));
    assert_eq!(veils(&draw(&mut ui), scrim), 0);

    let veil = Color::from_linear(0.2, 0.0, 0.1, 0.5)?;
    dialog.open()?;
    assert_eq!(veils(&draw(&mut ui), scrim), 1);
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::Scrim, veil)?;
    let scene = draw(&mut ui);
    assert_eq!((veils(&scene, scrim), veils(&scene, veil)), (0, 1));
    dialog.cancel()?;
    assert_eq!(veils(&draw(&mut ui), veil), 0);

    picker.open(vec![PickItem::new("one", "One")])?;
    assert_eq!(veils(&draw(&mut ui), veil), 1);
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::Scrim, scrim)?;
    let scene = draw(&mut ui);
    assert_eq!((veils(&scene, scrim), veils(&scene, veil)), (1, 0));
    Ok(())
}

#[cfg(feature = "cpu")]
fn interior_samples(frame: &FrameImage, [x, y, w, h]: [f32; 4]) -> [[u8; 4]; 2] {
    [y + 4., y + h - 5.].map(|row| {
        let column = (x + w * 0.25) as usize;
        let i = 4 * (row as usize * frame.width() as usize + column);
        frame.pixels()[i..i + 4].try_into().unwrap()
    })
}

#[test]
fn one_control_recipe_and_one_flat_pressed_exception() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 240., 1.)?)?;
    let choices = || [Choice::new(0, "Low"), Choice::new(1, "High")];
    let root = ui.mount_tree(
        Column::new([
            Button::new("Apply", |_| Ok(())).key("button"),
            Select::new(&ui, ui.signal(0), choices())?.key("single"),
            MultiSelect::new(&ui, ui.signal(Vec::new()), choices())?.key("multi"),
        ])
        .key("controls"),
    )?;
    let button = ui.find_descendant(&root, "button")?.unwrap();
    let theme = ui.theme();
    let mode = ThemeMode::Dark;
    let original = draw(&mut ui);
    let raised = ThemePaint::linear(
        ThemePoint::fraction(0., 0.)?,
        ThemePoint::fraction(0., 1.)?,
        [(0., ThemeSource::BASE), (1., ThemeSource::base_tone(-0.1)?)],
    )?;
    theme.set_group_paint(ThemeMode::Light, PaintGroup::ControlSurface, raised.clone())?;
    assert!(!ui.needs_paint());
    theme.set_group_paint(mode, PaintGroup::ControlSurface, raised.clone())?;
    draw(&mut ui);
    let backgrounds = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .filter_map(|c| c.details.box_model.background)
            .collect::<Vec<_>>()
    };
    let button_color = Palette::dark().color(ColorRole::Button).channels();
    let shared=backgrounds(&ui).into_iter().filter(|paint|{
        matches!(paint,PaintInspection::Linear{ramp,..} if ramp.stops[0].1==button_color)
    }).count();
    assert_eq!(shared, 3);
    #[cfg(feature = "cpu")]
    {
        let frame = pert_ui::cpu::CpuRenderer::new().render(&ui.paint()?)?;
        for component in ui.inspect().components {
            let model = component.details.box_model;
            if matches!(model.background, Some(PaintInspection::Linear { .. })) {
                let bounds = model.border_box.unwrap();
                let [top, bottom] = interior_samples(&frame, bounds);
                assert!(
                    top[0] > bottom[0],
                    "{}: {top:?} vs {bottom:?}",
                    component.key
                );
            }
        }
    }
    let bounds = ui.bounds(&button)?.unwrap();
    let point = bounds.center();
    ui.pointer_input(PointerEvent::new(point, PointerKind::Move))?;
    assert!(
        draw(&mut ui)
            .gradients()
            .iter()
            .any(|g| g.stops()[0].1 == Palette::dark().color(ColorRole::ButtonHover))
    );
    ui.pointer_input(PointerEvent::new(
        point,
        PointerKind::Press(PointerButton::Primary),
    ))?;
    assert!(
        draw(&mut ui)
            .gradients()
            .iter()
            .any(|g| g.stops()[0].1 == Palette::dark().color(ColorRole::ButtonPressed))
    );
    let role = PaintRole::ButtonFramePressed;
    theme.set_paint(mode, role, ThemePaint::solid(ThemeSource::BASE))?;
    draw(&mut ui);
    #[cfg(feature = "cpu")]
    {
        let frame = pert_ui::cpu::CpuRenderer::new().render(&ui.paint()?)?;
        let [top, bottom] = interior_samples(&frame, bounds.values());
        assert_eq!(top, bottom);
    }
    let updated = raised.with_extend(GradientExtend::Reflect);
    theme.set_group_paint(mode, PaintGroup::ControlSurface, updated.clone())?;
    assert_eq!(ui.flush(ui.now())?.components_updated, 2);
    ui.paint()?;
    assert!(backgrounds(&ui).contains(&Palette::dark().color(ColorRole::ButtonPressed).into()));
    theme.reset_paint(mode, role)?;
    let scene = draw(&mut ui);
    assert!(
        scene
            .gradients()
            .iter()
            .any(|g| g.extend() == GradientExtend::Reflect
                && g.stops()[0].1 == Palette::dark().color(ColorRole::ButtonPressed))
    );
    assert_eq!(theme.paint_override(mode, role)?, None);
    assert_eq!(
        theme.group_paint_override(mode, PaintGroup::ControlSurface)?,
        Some(updated)
    );
    theme.reset_group_paint(mode, PaintGroup::ControlSurface)?;
    ui.pointer_input(PointerEvent::new(
        point,
        PointerKind::Release(PointerButton::Primary),
    ))?;
    ui.pointer_input(PointerEvent::new(Point::new(400., 300.)?, PointerKind::Move).outside())?;
    pert_ui::testing::Driver::new(&mut ui).clear_focus()?;
    assert_eq!(draw(&mut ui), original);
    Ok(())
}

#[test]
fn foreground_paint_role_reads_commit_on_success_and_follow_visibility() -> Result {
    struct Reader {
        role: Rc<Cell<PaintRole>>,
        fail: Rc<Cell<bool>>,
        calls: Rc<Cell<usize>>,
    }
    impl Component for Reader {
        fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
            Ok(())
        }
        fn paint_foreground(&self, p: &mut Painter) -> std::result::Result<(), DrawError> {
            self.calls.set(self.calls.get() + 1);
            assert!(
                p.resolve_paint(self.role.get(), Rect::from_size(Size::ZERO))
                    .is_none()
            );
            if self.fail.get() {
                Err(DrawError::Scene(SceneError::InvalidColor))
            } else {
                Ok(())
            }
        }
    }
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(80., 40., 1.)?)?;
    let role = Rc::new(Cell::new(PaintRole::FloatingTitle));
    let fail = Rc::new(Cell::new(false));
    let calls = Rc::new(Cell::new(0));
    let id = ui.mount_tree(
        Reader {
            role: role.clone(),
            fail: fail.clone(),
            calls: calls.clone(),
        }
        .key("reader"),
    )?;
    draw(&mut ui);
    let theme = ui.theme();
    let mode = ThemeMode::Dark;
    let literal = ThemePaint::solid(Color::ACCENT);
    theme.set_group_paint(mode, PaintGroup::ControlSurface, literal.clone())?;
    assert!(!ui.needs_paint());
    theme.set_group_paint(mode, PaintGroup::HeaderSurface, literal.clone())?;
    role.set(PaintRole::ButtonFramePressed);
    fail.set(true);
    ui.flush(ui.now())?;
    assert_eq!(ui.paint(), Err(DrawError::Scene(SceneError::InvalidColor)));
    fail.set(false);
    draw(&mut ui);
    theme.reset_group_paint(mode, PaintGroup::HeaderSurface)?;
    assert!(!ui.needs_paint());
    theme.set_color(mode, ColorRole::Primary, Color::MUTED)?;
    assert!(!ui.needs_paint(), "literal stops mask the palette");
    theme.reset_group_paint(mode, PaintGroup::ControlSurface)?;
    draw(&mut ui);
    theme.set_color(mode, ColorRole::Primary, Color::WHITE)?;
    draw(&mut ui);
    assert_eq!(calls.get(), 5);
    ui.set_visible(&id, false)?;
    draw(&mut ui);
    theme.set_paint(mode, role.get(), literal)?;
    assert!(!ui.needs_paint());
    ui.set_visible(&id, true)?;
    draw(&mut ui);
    assert_eq!(calls.get(), 6);
    ui.unmount(&id)?;
    draw(&mut ui);
    theme.reset_paint(mode, role.get())?;
    assert!(!ui.needs_paint());
    Ok(())
}

#[test]
fn container_paint_sources_replace_one_another_and_panel_group_is_opt_in() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(320., 180., 1.)?)?;
    let theme = ui.theme();
    let role = PaintRole::PanelBackground;
    let recipe = ThemePaint::linear(
        ThemePoint::fraction(0., 0.)?,
        ThemePoint::fraction(1., 0.)?,
        [(0., ThemeSource::BASE), (1., Color::WHITE.into())],
    )?;
    let local = Gradient::linear(
        Point::default(),
        Point::new(10., 0.)?,
        [(0., Color::WHITE), (1., Color::ACCENT)],
    )?;
    let base = || Container::default().preferred_size(Size::from([80, 20]));
    ui.mount_tree(
        Column::new([
            base()
                .background_paint(local.clone())
                .background_paint_role(role)
                .key("theme"),
            base()
                .background_paint_role(role)
                .background_paint(local.clone())
                .key("local"),
            base()
                .background_paint_role(role)
                .background_role(ColorRole::Error)
                .key("color"),
            base().key("transparent"),
            Group::new(Label::new("Group").key("label")).key("group"),
        ])
        .key("column"),
    )?;
    theme.set_group_paint(theme.mode()?, PaintGroup::PanelSurface, recipe)?;
    draw(&mut ui);
    let background = |ui: &Runtime, key: &str| {
        ui.inspect()
            .components
            .into_iter()
            .find(|item| item.key == key)
            .unwrap()
            .details
            .box_model
            .background
    };
    assert!(matches!(
        background(&ui, "theme"),
        Some(PaintInspection::Linear { .. })
    ));
    assert!(matches!(
        background(&ui, "group"),
        Some(PaintInspection::Linear { .. })
    ));
    assert_eq!(
        background(&ui, "local"),
        Some(PaintInspection::from(&Paint::from(local)))
    );
    assert_eq!(
        background(&ui, "color"),
        Some(theme.palette(theme.mode()?)?.color(ColorRole::Error).into())
    );
    assert_eq!(background(&ui, "transparent"), None);
    theme.reset_group_paint(theme.mode()?, PaintGroup::PanelSurface)?;
    draw(&mut ui);
    assert_eq!(
        background(&ui, "theme"),
        Some(
            theme
                .palette(theme.mode()?)?
                .color(ColorRole::Surface)
                .into()
        )
    );
    Ok(())
}

#[test]
fn metrics_observer_tracks_active_profile_only() -> Result {
    let ui = crate::support::noto_runtime();
    let theme = ui.theme();
    let snapshot = theme.metrics_binding()?;
    let before = snapshot.get()?;
    let edited = theme
        .metrics(Density::Compact)?
        .with_metric(MetricRole::BorderWidth, 3.into())?;
    theme.set_metrics(Density::Compact, edited)?;
    assert_eq!(snapshot.get()?, before);
    theme.set_density(Density::Compact)?;
    assert_eq!(snapshot.get()?, edited);
    theme.set_metrics(Density::Compact, before)?;
    assert_eq!(snapshot.get()?, before);
    Ok(())
}

fn sized(role: MetricRole, pixels: u16) -> std::result::Result<ThemeMetrics, GeometryError> {
    ThemeMetrics::for_density(Density::Standard).with_metric(role, pixels.into())
}

#[test]
fn a_theme_holds_what_the_narrow_setters_store() -> Result {
    let ui = crate::support::noto_runtime();
    let theme = ui.theme();
    assert_eq!(theme.theme()?, Theme::default());
    let (dark, light) = (ThemeMode::Dark, ThemeMode::Light);
    let gloss = ThemePaint::solid(ColorRole::Secondary);
    let metrics = sized(MetricRole::CornerRadius, 9)?;
    theme.set_color(light, ColorRole::Primary, Color::ACCENT)?;
    theme.set_group_paint(dark, PaintGroup::PanelSurface, gloss.clone())?;
    theme.set_paint(light, PaintRole::ButtonFrame, gloss.clone())?;
    theme.set_metrics(Density::Comfortable, metrics)?;
    let expected = Theme::default()
        .with_color(light, ColorRole::Primary, Color::ACCENT)
        .with_group_paint(dark, PaintGroup::PanelSurface, gloss.clone())
        .with_paint(light, PaintRole::ButtonFrame, gloss.clone())
        .with_metrics(Density::Comfortable, metrics);
    assert_eq!(theme.theme()?, expected);
    assert_eq!(
        expected.group_paint_override(dark, PaintGroup::PanelSurface),
        Some(&gloss)
    );
    assert_eq!(expected.paint_override(dark, PaintRole::ButtonFrame), None);

    // The mode and density a person chose stay when the look is replaced.
    theme.set_mode(light)?;
    theme.set_density(Density::Comfortable)?;
    assert!(theme.set_theme(Theme::default())?);
    assert!(!theme.set_theme(Theme::default())?);
    assert_eq!(theme.mode()?, light);
    assert_eq!(theme.density()?, Density::Comfortable);
    assert_eq!(theme.palette(light)?, Palette::light());
    assert_eq!(
        theme.group_paint_override(dark, PaintGroup::PanelSurface)?,
        None
    );
    assert_eq!(
        theme.metrics(Density::Comfortable)?,
        ThemeMetrics::for_density(Density::Comfortable)
    );
    // Removing recipes leaves the palette, and equals never having set them.
    assert_eq!(
        expected
            .clone()
            .with_default_group_paint(dark, PaintGroup::PanelSurface)
            .with_default_paint(light, PaintRole::ButtonFrame)
            .with_metrics(
                Density::Comfortable,
                ThemeMetrics::for_density(Density::Comfortable)
            ),
        Theme::default().with_color(light, ColorRole::Primary, Color::ACCENT)
    );
    let cleared = expected
        .with_default_paints(light)
        .with_default_color(light, ColorRole::Primary);
    assert_eq!(cleared.paint_override(light, PaintRole::ButtonFrame), None);
    assert_eq!(cleared.palette(light), Palette::light());
    Ok(())
}

#[test]
fn replacing_a_theme_repaints_only_the_readers_of_active_differences() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100., 100., 1.)?)?;
    let error = mount(&mut ui, "error", ColorRole::Error, false);
    let success = mount(&mut ui, "success", ColorRole::Success, false);
    draw(&mut ui);
    let theme = ui.theme();
    let count = |ui: &mut Runtime, next: Theme| {
        let before = (error.2.get(), success.2.get());
        theme.set_theme(next).unwrap();
        let wants = ui.needs_paint();
        draw(ui);
        (error.2.get() - before.0, success.2.get() - before.1, wants)
    };
    let look = Theme::default().with_color(ThemeMode::Dark, ColorRole::Error, Color::ACCENT);
    assert_eq!(count(&mut ui, look.clone()), (1, 0, true));
    // The other mode, and densities that are not selected, schedule nothing.
    let look = look
        .with_color(ThemeMode::Light, ColorRole::Success, Color::ACCENT)
        .with_metrics(Density::Compact, sized(MetricRole::ItemGap, 99)?);
    assert_eq!(count(&mut ui, look.clone()), (0, 0, false));
    // The window's background is in no component's hands.
    let look = look.with_color(ThemeMode::Dark, ColorRole::Background, Color::ACCENT);
    assert_eq!(count(&mut ui, look), (0, 0, true));
    assert_eq!(ui.paint()?.background(), Color::ACCENT);
    Ok(())
}

#[test]
fn a_style_measurement_reaches_every_density_and_can_still_differ() -> Result {
    let densities = [Density::Compact, Density::Standard, Density::Comfortable];
    let look = Theme::default().with_metric_in_all_densities(MetricRole::CornerRadius, 9.into())?;
    for density in densities {
        let expected =
            ThemeMetrics::for_density(density).with_metric(MetricRole::CornerRadius, 9.into())?;
        assert_eq!(look.metrics(density), expected, "{density:?}");
    }
    let compact = ThemeMetrics::for_density(Density::Compact);
    let look = look.with_metrics(Density::Compact, compact);
    assert_eq!(look.metrics(Density::Compact), compact);
    assert_eq!(
        look.metrics(Density::Comfortable)
            .metric(MetricRole::CornerRadius),
        9.
    );
    assert_eq!(
        look.with_metric_in_all_densities(MetricRole::BodySize, 0.into()),
        Err(GeometryError::Empty)
    );
    Ok(())
}

#[test]
fn a_new_theme_ends_a_press_only_when_it_moves_the_layout() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(200., 100., 1.)?)?;
    let clicks = Rc::new(Cell::new(0));
    let counted = clicks.clone();
    let button = ui.mount_tree(Element::new(
        "button",
        Button::new("Save", move |_| {
            counted.set(counted.get() + 1);
            Ok(())
        }),
    ))?;
    draw(&mut ui);
    let center = ui.bounds(&button)?.ok_or("laid out")?.center();
    let click = |ui: &mut Runtime, look: Theme| {
        support::pointer_at(ui, center, PointerKind::Press(PointerButton::Primary));
        ui.theme().set_theme(look).unwrap();
        draw(ui);
        support::pointer_at(ui, center, PointerKind::Release(PointerButton::Primary));
        clicks.replace(0)
    };
    let look = Theme::default()
        .with_color(ThemeMode::Dark, ColorRole::Button, Color::ACCENT)
        .with_metric_in_all_densities(MetricRole::ItemGap, 40.into())?;
    assert_eq!(click(&mut ui, look.clone()), 1, "colors keep the press");
    let taller = look.with_metric_in_all_densities(MetricRole::ControlHeight, 50.into())?;
    assert_eq!(click(&mut ui, taller), 0, "new sizes end it");
    Ok(())
}

#[test]
fn a_theme_update_is_one_change_or_none() -> Result {
    let ui = crate::support::noto_runtime();
    let theme = ui.theme();
    let (whole, palette, metrics) = (
        theme.theme_binding()?,
        theme.palette_binding()?,
        theme.metrics_binding()?,
    );
    let revision = whole.revision();
    // Choosing a mode or density, or changing nothing, is no change of the theme.
    theme.set_mode(ThemeMode::Light)?;
    theme.set_mode(ThemeMode::Dark)?;
    theme.set_density(Density::Compact)?;
    theme.set_density(Density::Standard)?;
    assert!(!theme.update_theme(Ok)?);
    assert_eq!(whole.revision(), revision);
    let changed = theme.update_theme(|theme| {
        Ok(theme
            .with_color(ThemeMode::Dark, ColorRole::Error, Color::ACCENT)
            .with_color(ThemeMode::Light, ColorRole::Error, Color::ACCENT)
            .with_metrics(Density::Standard, sized(MetricRole::ItemGap, 20)?))
    })?;
    assert!(changed);
    assert_eq!(whole.revision(), revision + 1);
    assert_eq!(whole.get()?, theme.theme()?);
    assert_eq!(palette.get()?.color(ColorRole::Error), Color::ACCENT);
    assert_eq!(metrics.get()?.metric(MetricRole::ItemGap), 20.);

    // The binding follows edits that the active-only bindings do not report.
    let active = (palette.revision(), metrics.revision());
    theme.set_metrics(Density::Compact, sized(MetricRole::ItemGap, 1)?)?;
    assert_eq!((palette.revision(), metrics.revision()), active);
    assert_eq!(
        whole
            .get()?
            .metrics(Density::Compact)
            .metric(MetricRole::ItemGap),
        1.
    );
    assert_eq!(metrics.get()?.metric(MetricRole::ItemGap), 20.);
    let before = theme.theme()?;
    let failed = theme.update_theme(|theme| {
        let _ = theme.with_color(ThemeMode::Dark, ColorRole::Error, Color::WHITE);
        Err(GeometryError::Empty.into())
    });
    assert_eq!(failed, Err(GeometryError::Empty.into()));
    assert_eq!(theme.theme()?, before);
    // What the closure writes past its copy is its own change.
    let inner = theme.clone();
    let failed = theme.update_theme(|_| {
        inner.set_color(ThemeMode::Light, ColorRole::Error, Color::WHITE)?;
        Err(GeometryError::Empty.into())
    });
    assert!(failed.is_err());
    let own = before.with_color(ThemeMode::Light, ColorRole::Error, Color::WHITE);
    assert_eq!(theme.theme()?, own);
    drop(ui);
    let mut ran = false;
    let closed = theme.update_theme(|theme| {
        ran = true;
        Ok(theme)
    });
    assert_eq!((closed, ran), (Err(RuntimeError::Closed), false));
    assert_eq!(theme.theme(), Err(RuntimeError::Closed));
    Ok(())
}

#[test]
fn palette_editor_observes_active_values_across_mode_changes() -> Result {
    let ui = crate::support::noto_runtime();
    let theme = ui.theme();
    let observed = theme.palette_binding()?;
    theme.set_color(ThemeMode::Light, ColorRole::Surface, Color::ACCENT)?;
    assert_eq!(observed.get()?, Palette::dark());
    theme.set_mode(ThemeMode::Light)?;
    assert_eq!(observed.get()?.color(ColorRole::Surface), Color::ACCENT);
    theme.set_palette(ThemeMode::Light, Palette::light())?;
    assert_eq!(observed.get()?, Palette::light());
    Ok(())
}

#[test]
fn a_framed_group_reports_the_border_it_paints() -> Result {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(320., 180., 1.)?)?;
    let root = ui.mount_tree(
        Column::new([
            Group::titled("Framed", Button::new("Focus", |_| Ok(())).key("button")).key("framed"),
            Group::new(Label::new("Plain").key("label"))
                .frameless()
                .key("plain"),
        ])
        .key("column"),
    )?;
    draw(&mut ui);
    let border = |ui: &Runtime, key: &str| {
        let item = ui.inspect().components.into_iter().find(|c| c.key == key);
        item.and_then(|item| item.details.box_model.border)
    };
    let palette = Palette::dark();
    let theme = ui.theme();
    let density = theme.density()?;
    let width = theme.metrics(density)?.metric(MetricRole::BorderWidth);
    let expected = |role| {
        Some(BorderInspection {
            width,
            paint: palette.color(role).into(),
        })
    };
    assert_eq!(border(&ui, "framed"), expected(ColorRole::PanelBorder));
    assert_eq!(border(&ui, "plain"), None);
    let button = ui.find_descendant(&root, "button")?.ok_or("button")?;
    ui.focus(&button)?;
    draw(&mut ui);
    assert_eq!(border(&ui, "framed"), expected(ColorRole::Primary));
    let thin = theme
        .metrics(density)?
        .with_metric(MetricRole::BorderWidth, Length::from(0))?;
    theme.set_metrics(density, thin)?;
    draw(&mut ui);
    assert_eq!(border(&ui, "framed"), None, "nothing was painted");
    Ok(())
}

/// What a control paints in a theme with borders of `width`.
fn drawn_with_border(
    width: f32,
    control: impl Fn(&mut Runtime) -> std::result::Result<Element, Box<dyn std::error::Error>>,
) -> std::result::Result<Vec<DrawCommand>, Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    let theme = ui.theme();
    let density = theme.density()?;
    let metrics = theme
        .metrics(density)?
        .with_metric(MetricRole::BorderWidth, Length::new(width)?)?;
    theme.set_metrics(density, metrics)?;
    let control = control(&mut ui)?;
    ui.mount_tree(control)?;
    ui.flush(ui.now())?;
    Ok(ui.paint()?.commands().to_vec())
}

#[test]
fn marks_stay_visible_in_a_theme_without_borders() -> Result {
    // Twice half a pixel is the least thickness of these marks.
    let slider = |ui: &mut Runtime| {
        let spec = ParameterSpec::new("Amount", 0.0, 1.0, 0.5)?;
        let (parameter, _host) = ui.parameter(ParameterId::new(1, 1, "amount")?, spec)?;
        Ok(Slider::new(parameter).key("slider"))
    };
    assert_eq!(
        drawn_with_border(0., slider)?,
        drawn_with_border(0.5, slider)?
    );
    let checkbox = |ui: &mut Runtime| Ok(Checkbox::new(ui.signal(false), "On").key("checkbox"));
    assert_eq!(
        drawn_with_border(0., checkbox)?,
        drawn_with_border(0.5, checkbox)?
    );
    let radio = |ui: &mut Runtime| {
        let choices = [Choice::new(1_u8, "One"), Choice::new(2, "Two")];
        Ok(RadioGroup::new(ui.signal(1_u8), choices)?.key("radio"))
    };
    assert_eq!(
        drawn_with_border(0., radio)?,
        drawn_with_border(0.5, radio)?
    );
    // These are as thick as a border.
    let link = |_: &mut Runtime| {
        let link = Link::new("Go", |_| Ok(())).underline(LinkUnderline::Always);
        Ok(link.key("link"))
    };
    assert_eq!(drawn_with_border(0., link)?, drawn_with_border(1., link)?);
    let picker = |ui: &mut Runtime| {
        let color = ui.signal(Color::from_srgb8(40, 120, 200, 255));
        Ok(ColorPicker::new(color).key("picker"))
    };
    // The frames around its parts do follow the border; the black edges of the
    // thumbs stay.
    let edges = |border| -> std::result::Result<Vec<String>, Box<dyn std::error::Error>> {
        let black = format!("{:?}", Color::from_linear(0., 0., 0., 1.)?);
        let drawn = drawn_with_border(border, picker)?;
        let drawn = drawn.iter().map(|command| format!("{command:?}"));
        Ok(drawn.filter(|command| command.contains(&black)).collect())
    };
    assert!(!edges(1.)?.is_empty());
    assert_eq!(edges(0.)?, edges(1.)?);
    assert_eq!(meter_with_peak(0.)?, meter_with_peak(1.)?);
    Ok(())
}

/// What a level meter that holds a peak draws with this border width.
fn meter_with_peak(
    border: f32,
) -> std::result::Result<Vec<DrawCommand>, Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(200., 200., 1.)?)?;
    let theme = ui.theme();
    let density = theme.density()?;
    let metrics = theme
        .metrics(density)?
        .with_metric(MetricRole::BorderWidth, Length::new(border)?)?;
    theme.set_metrics(density, metrics)?;
    let config = SeriesConfig::new(Capacity::new(8)?);
    let (mut output, input) = series_bridge(config);
    let source = ui.series_source(input, Delivery::Polled);
    let scale = ParameterSpec::new("Level", 0.0, 1.0, 0.0)?;
    let held = std::time::Duration::from_secs(5);
    let meter = LevelMeter::new(source, scale).peak_hold(held);
    ui.mount_tree(meter.key("meter"))?;
    // The first update subscribes; the runtime then activates the source.
    while ui.next_deadline() == Some(ui.now()) {
        ui.flush(ui.now())?;
    }
    let _ = output.publish(0.8, Timestamp::new(1));
    ui.flush(ui.now() + std::time::Duration::from_millis(100))?;
    let mut shown = ui.inspect().components.into_iter();
    let meter = shown.find(|node| node.key == "meter").ok_or("no meter")?;
    assert!(meter.details.properties.contains_key("peak"));
    Ok(ui.paint()?.commands().to_vec())
}

/// A theme gradient too fine or too large for a frame is its last stop there,
/// undithered, instead of an error: the CPU renderer's part of the contract,
/// checked without a GPU. `native_cpu_gpu_parity` compares the two renderers.
#[cfg(feature = "cpu")]
#[test]
fn the_cpu_draws_an_out_of_range_theme_gradient_as_its_last_stop() -> Result {
    const ROLE: PaintRole = PaintRole::ButtonFrame;
    struct Sample;
    impl Component for Sample {
        fn update(&mut self, _: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> std::result::Result<(), DrawError> {
            let bounds = Rect::new(0., 0., 64., 64.)?;
            let Some(paint) = p.resolve_paint(ROLE, bounds) else {
                return Ok(());
            };
            for (left, fill, border) in [
                (2., paint.clone(), Color::WHITE.into()),
                (32., Color::SURFACE.into(), paint),
            ] {
                p.draw_shape(
                    Rect::new(left, 3., 25., 30.)?,
                    Shape::rounded(Length::from(4)),
                    ShapeStyle::fill(fill).with_border(Length::from(3), border),
                )?;
            }
            Ok(())
        }
    }
    let last = Color::from_linear(0.2, 0.4, 0.6, 0.75)?;
    let first = Color::from_linear(0.5, 0.1, 0.2, 0.5)?;
    let at = |x, y| -> std::result::Result<ThemePoint, pert_ui::GradientError> {
        Ok(ThemePoint::new(
            ThemeCoord::new(0., x)?,
            ThemeCoord::new(0., y)?,
        ))
    };
    for (dx, dy, extent, scale) in [(1. / 32768., 0., 64., 0.25), (20., 20., 1024., 1.)] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(extent, extent, scale)?)?;
        let theme = ui.theme();
        let stops = [(0., first), (0.02, first), (1., last)];
        theme.set_paint(
            ThemeMode::Dark,
            ROLE,
            ThemePaint::linear(
                at(0., 0.)?,
                at(dx, dy)?,
                stops.map(|(t, color)| (t, ThemeSource::from(color))),
            )?,
        )?;
        ui.mount_tree(Element::new("sample", Sample))?;
        let mut cpu = pert_ui::cpu::CpuRenderer::new();
        let mut render =
            |ui: &mut Runtime| -> std::result::Result<Vec<u8>, Box<dyn std::error::Error>> {
                ui.flush(ui.now())?;
                Ok(cpu.render(&ui.paint()?)?.pixels().to_vec())
            };
        let fallback = render(&mut ui)?;
        assert_eq!(ui.paint()?.gradients().len(), 1, "it records a gradient");
        theme.set_paint(ThemeMode::Dark, ROLE, ThemePaint::solid(last))?;
        assert!(fallback == render(&mut ui)?, "{dx} {extent}");
    }
    Ok(())
}
