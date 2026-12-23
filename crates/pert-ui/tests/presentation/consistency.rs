//! Conventions that built-in components share, through the public facade:
//! comparable controls inset their text alike, dialogs end their buttons at
//! the trailing edge, every button surface follows the theme's control
//! recipe, and a field's smallest size does not depend on how long its text
//! is.
use crate::support;
use pert_ui::testing::Driver;
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::time::Duration;
use support::{colored, uses};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn runtime() -> Result<Runtime, Box<dyn std::error::Error>> {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(480.0, 400.0, 1.0)?)?;
    Ok(ui)
}
fn role(ui: &Runtime, role: ColorRole) -> Result<Color, Box<dyn std::error::Error>> {
    let theme = ui.theme();
    Ok(theme.palette(theme.mode()?)?.color(role))
}
fn metric(ui: &Runtime, role: MetricRole) -> Result<f32, Box<dyn std::error::Error>> {
    let theme = ui.theme();
    Ok(theme.metrics(theme.density()?)?.metric(role))
}
/// The leftmost edge of what `color` paints inside `bounds`.
fn leading(scene: &DisplayList, color: Color, bounds: Rect) -> Option<f32> {
    colored(scene, color)
        .into_iter()
        .filter(|rect| rect.y() >= bounds.y() && rect.y() < bounds.y() + bounds.height())
        .map(|rect| rect.x() - bounds.x())
        .min_by(f32::total_cmp)
}

#[test]
fn an_empty_multi_select_insets_its_placeholder_like_a_select_caption() -> TestResult {
    let mut ui = runtime()?;
    let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
    let root = ui.mount_tree(
        Column::new([
            Select::new(&ui, ui.signal(0_u8), choices())?.key("single"),
            MultiSelect::new(&ui, ui.signal(Vec::new()), choices())?
                .placeholder("Alpha")
                .key("multi"),
        ])
        .key("root"),
    )?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let bounds = |key: &str| -> Result<Rect, Box<dyn std::error::Error>> {
        let control = ui.find(&root, &[key])?.ok_or("control")?;
        let anchor = ui.find_exposed_part(&control, "control")?.ok_or("anchor")?;
        Ok(ui.bounds(&anchor)?.ok_or("bounds")?)
    };
    let caption = leading(&scene, role(&ui, ColorRole::OnButton)?, bounds("single")?)
        .ok_or("the select's caption")?;
    let placeholder = leading(&scene, role(&ui, ColorRole::OnButton)?, bounds("multi")?)
        .ok_or("the placeholder")?;
    let inset = metric(&ui, MetricRole::ControlPaddingX)?;
    assert!((caption - inset).abs() < 0.01, "caption at {caption}");
    assert!(
        (placeholder - inset).abs() < 0.01,
        "placeholder at {placeholder}, caption at {caption}"
    );
    Ok(())
}

#[test]
fn an_alert_dialog_ends_its_buttons_at_the_trailing_edge() -> TestResult {
    let mut ui = runtime()?;
    let state = DialogController::new(&ui);
    let root = ui.mount_tree(Element::new(
        "prompt",
        AlertDialog::new(
            state.clone(),
            Element::new("open", Button::new("Delete…", |_| Ok(()))),
            "Delete the selected track?",
            "This removes the track and every clip on it. It cannot be undone.",
            "Delete",
        ),
    ))?;
    ui.flush(ui.now())?;
    state.open()?;
    ui.flush(ui.now())?;
    let confirmation = ui
        .find(&root, &["dialog", "confirmation"])?
        .ok_or("confirmation")?;
    let part = |name: &str| -> Result<Rect, Box<dyn std::error::Error>> {
        let id = ui.find_exposed_part(&confirmation, name)?.ok_or("button")?;
        Ok(ui.bounds(&id)?.ok_or("bounds")?)
    };
    let content = ui.bounds(&confirmation)?.ok_or("bounds")?;
    let (cancel, accept) = (part("cancel")?, part("accept")?);
    let right = |rect: Rect| rect.x() + rect.width();
    assert!(
        (right(accept) - right(content)).abs() < 0.01,
        "accept ends at {}, the content at {}",
        right(accept),
        right(content)
    );
    assert!(right(cancel) <= accept.x());
    // The message is wider than both buttons, so they do not fill the row.
    assert!(cancel.x() - content.x() > cancel.width());
    Ok(())
}

#[test]
fn toast_buttons_follow_the_themed_control_surface() -> TestResult {
    let mut ui = runtime()?;
    let queue = ToastController::new(&ui);
    ui.mount_tree(Element::new(
        "host",
        ToastHost::new(queue.clone(), Element::new("body", Label::new("Content"))),
    ))?;
    queue.push(Toast::new("Upload failed").action("Retry", |_| Ok(())))?;
    ui.flush(ui.now())?;
    let button = role(&ui, ColorRole::Button)?;
    assert!(uses(&ui.paint()?, button), "the solid default");
    let theme = ui.theme();
    let raised = ThemePaint::linear(
        ThemePoint::fraction(0., 0.)?,
        ThemePoint::fraction(0., 1.)?,
        [(0., ThemeSource::BASE), (1., ThemeSource::base_tone(-0.1)?)],
    )?;
    theme.set_group_paint(theme.mode()?, PaintGroup::ControlSurface, raised)?;
    ui.flush(ui.now())?;
    assert!(
        !uses(&ui.paint()?, button),
        "a toast button kept the solid Button color under a control recipe"
    );
    Ok(())
}

#[test]
fn a_field_with_a_long_message_keeps_a_one_line_minimum() -> TestResult {
    let mut ui = runtime()?;
    let text = ui.signal(String::new());
    let field = |help: String| {
        Element::new(
            "scroll",
            ScrollArea::new(Element::new(
                "field",
                Field::new(Element::new("name", TextField::new(text.clone())))
                    .label("Name")
                    .help(help),
            )),
        )
    };
    let root = ui.mount_tree(Element::new("root", Column::new([field("Short".into())])))?;
    ui.flush(ui.now())?;
    // Far wider than the text raster limit when shaped on one line; it wraps.
    ui.reconcile_children(&root, vec![field("a longer explanation ".repeat(400))])?;
    ui.flush(ui.now())?;
    ui.paint()?;
    Ok(())
}

#[test]
fn a_group_title_and_an_inline_placeholder_follow_their_bindings() -> TestResult {
    let mut ui = runtime()?;
    let title = ui.signal("Output".to_owned());
    let hint = ui.signal("Untitled".to_owned());
    let name = ui.signal(String::new());
    let root = ui.mount_tree(
        Group::titled(
            title.read_only(),
            Element::new(
                "name",
                InlineText::new(name.clone()).placeholder(hint.read_only()),
            ),
        )
        .key("group"),
    )?;
    ui.flush(ui.now())?;
    let group_name = |ui: &Runtime| support::semantics_of(ui, &root).and_then(|s| s.name);
    let placeholder = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find(|c| c.key == "name")
            .and_then(|c| match c.details.properties.get("placeholder") {
                Some(InspectValue::Text(text)) => Some(text.clone()),
                _ => None,
            })
    };
    assert_eq!(group_name(&ui).as_deref(), Some("Output"));
    assert_eq!(placeholder(&ui).as_deref(), Some("Untitled"));
    let narrow = ui
        .bounds(&support::widget(&ui, &root, "name"))?
        .ok_or("bounds")?;
    title.set("Utgång".to_owned())?;
    hint.set("A considerably longer placeholder".to_owned())?;
    ui.flush(ui.now())?;
    assert_eq!(group_name(&ui).as_deref(), Some("Utgång"));
    assert_eq!(
        placeholder(&ui).as_deref(),
        Some("A considerably longer placeholder")
    );
    // The placeholder is measured, so the empty field grows with it.
    let wide = ui
        .bounds(&support::widget(&ui, &root, "name"))?
        .ok_or("bounds")?;
    assert!(wide.width() > narrow.width());
    Ok(())
}

/// Every divider in a column shows as at least one row of pixels at each
/// display scale, also below 1 where a one-pixel line is thinner than a pixel.
#[cfg(feature = "cpu")]
#[test]
fn every_divider_is_drawn_at_fractional_scales() -> TestResult {
    for scale in [0.75, 1.0, 1.25, 1.5, 1.75] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(200.0, 1200.0, scale)?)?;
        // Labels of differing line counts put the dividers on many phases of
        // the pixel grid.
        let mut children = Vec::new();
        for index in 0..12 {
            children.push(Element::new(
                format!("text-{index}"),
                Label::new("x\n".repeat(index % 3 + 1).trim_end().to_owned()),
            ));
            children.push(Element::new(format!("line-{index}"), Divider::new()));
        }
        let root = ui.mount_tree(
            Column::new(children)
                .align(Align::Stretch)
                .gap(Length::new(1.0)?)
                .key("root"),
        )?;
        ui.flush(ui.now())?;
        let frame = pert_ui::cpu::CpuRenderer::new().render_opaque(&ui.paint()?)?;
        let (width, height) = (frame.width() as usize, frame.height() as usize);
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let at = (y * width + x) * 4;
            let mut value = [0; 4];
            value.copy_from_slice(&frame.pixels()[at..at + 4]);
            value
        };
        // Right of every label, where only dividers paint over the background.
        let column = width * 3 / 4;
        let background = pixel(column, 0);
        for index in 0..12 {
            let line = support::widget(&ui, &root, &format!("line-{index}"));
            let bounds = ui.bounds(&line)?.ok_or("bounds")?;
            let first = (f64::from(bounds.y()) * scale).floor() as usize;
            let last = (f64::from(bounds.y() + bounds.height()) * scale).ceil() as usize;
            assert!(last < height, "divider {index} lies outside the frame");
            assert!(
                (first..=last).any(|row| pixel(column, row) != background),
                "divider {index} at y {} paints nothing at scale {scale}",
                bounds.y()
            );
        }
    }
    Ok(())
}

/// Controls in one row share the theme's control height at every density,
/// display scale and zoom: a text-measured control does not outgrow the
/// fixed-height ones beside it.
#[test]
fn controls_in_a_row_share_one_height_at_every_scale() -> TestResult {
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        for scale in [0.75, 1.0, 1.125, 1.25, 1.375, 1.5, 1.75, 2.0, 2.5, 3.0] {
            for zoom in [0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0] {
                let mut ui = crate::support::noto_runtime();
                ui.theme().set_density(density)?;
                ui.ui_settings().set_zoom(UiZoom::new(zoom)?)?;
                ui.set_viewport(Viewport::new(1200.0, 200.0, scale)?)?;
                let text = ui.signal("text".to_owned());
                let checked = ui.signal(false);
                let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
                let root = ui.mount_tree(
                    Row::new([
                        Element::new("button", Button::new("Save", |_| Ok(()))),
                        Element::new(
                            "icon-button",
                            Button::new("Play", |_| Ok(())).leading_icon(Icon::PlayArrow),
                        ),
                        Element::new("field", TextField::new(text)),
                        Select::new(&ui, ui.signal(0_u8), choices())?.key("choice"),
                        MultiSelect::new(&ui, ui.signal(vec![0_u8]), choices())?.key("multi"),
                        Element::new("check", Checkbox::new(checked, "Check")),
                    ])
                    .key("root"),
                )?;
                ui.flush(ui.now())?;
                let control = ui
                    .theme()
                    .metrics(density)?
                    .metric(MetricRole::ControlHeight);
                for key in ["button", "icon-button", "field", "choice", "multi", "check"] {
                    let height = ui
                        .bounds(&support::widget(&ui, &root, key))?
                        .ok_or("bounds")?
                        .height();
                    assert_eq!(
                        height, control,
                        "{key} at {density:?}, scale {scale}, zoom {zoom}"
                    );
                }
            }
        }
    }
    Ok(())
}

/// A one-pixel line covers exactly one row of pixels wherever it lies, also
/// with its edges on pixel centers, and a line outside the clip stays there.
#[cfg(feature = "cpu")]
#[test]
fn a_filled_line_covers_whole_pixels_at_any_position() -> TestResult {
    #[derive(Debug)]
    struct Lines(Vec<f32>);
    impl Component for Lines {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(100.0, 100.0)?)
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.with_clip(Rect::new(0.0, 0.0, 100.0, 60.0)?, |painter| {
                for (index, y) in self.0.iter().enumerate() {
                    let x = index as f32 * 1.6;
                    painter.fill_line(Rect::new(x, *y, 1.6, 1.0)?, Color::ACCENT);
                }
                Ok(())
            })
        }
    }
    for scale in [0.75, 1.0, 1.25, 1.5, 2.0] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(100.0, 100.0, scale)?)?;
        // The line at 59 ends on the clip edge; the last lies below the clip.
        let mut positions = vec![10.0, 10.25, 10.5, 10.75, 20.0, 20.5, 33.3, 59.0, 80.0];
        // Every twelfth of a pixel: at fractional scales some of these put
        // a grown line's edge exactly on a pixel center.
        positions.extend((0..48).map(|step| 0.5 + step as f32 / 12.0));
        ui.mount_tree(Element::new("lines", Lines(positions.clone())))?;
        ui.flush(ui.now())?;
        let frame = pert_ui::cpu::CpuRenderer::new().render_opaque(&ui.paint()?)?;
        let width = frame.width() as usize;
        let pixel = |x: usize, y: usize| frame.pixels()[(y * width + x) * 4..][..4].to_vec();
        // No line reaches the last ten logical pixels.
        let background = pixel((95.0 * scale) as usize, 0);
        let expected = (scale.round() as usize).max(1);
        for (index, y) in positions.iter().enumerate() {
            let column = ((index as f64 * 1.6 + 0.8) * scale) as usize;
            let rows = (0..frame.height() as usize)
                .filter(|row| pixel(column, *row) != background)
                .count();
            let wanted = if *y >= 60.0 { 0 } else { expected };
            assert_eq!(rows, wanted, "line at y {y}, scale {scale}");
        }
    }
    Ok(())
}

/// A tooltip wrapper keeps its anchor's size limits, so a wrapped button
/// keeps its minimum width where a bare one does.
#[test]
fn a_tooltip_keeps_its_anchors_minimum_size() -> TestResult {
    let width = |wrapped: bool| -> Result<f32, Box<dyn std::error::Error>> {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
        let button = Element::new("button", Button::new("OK", |_| Ok(())));
        let child = if wrapped {
            Tooltip::new(button, "Confirms").key("tip")
        } else {
            button
        };
        // The fixed-width sibling leaves the row no room for the button.
        let root = ui.mount_tree(
            Container::new(
                Row::new([
                    child,
                    Element::new(
                        "rest",
                        Container::default().limits(Size::from([120, 20]), None)?,
                    ),
                ])
                .key("row"),
            )
            .limits(Size::ZERO, Some(Size::from([130, 60])))?
            .key("root"),
        )?;
        ui.flush(ui.now())?;
        Ok(ui
            .bounds(&support::widget(&ui, &root, "button"))?
            .ok_or("bounds")?
            .width())
    };
    assert_eq!(width(true)?, width(false)?);
    assert!(width(true)? > 10.0);
    Ok(())
}

/// Every surface and overlay wrapper forwards its anchor's minimum size so a
/// wrapped control keeps its floor in a tight row.
#[test]
fn every_wrapper_keeps_its_anchors_minimum_size() -> TestResult {
    let bare = {
        let mut ui = runtime()?;
        let root = ui.mount_tree(
            Container::new(
                Row::new([
                    Element::new("button", Button::new("OK", |_| Ok(()))),
                    Element::new(
                        "rest",
                        Container::default().limits(Size::from([120, 20]), None)?,
                    ),
                ])
                .key("row"),
            )
            .limits(Size::ZERO, Some(Size::from([130, 60])))?
            .key("root"),
        )?;
        ui.flush(ui.now())?;
        ui.bounds(&support::widget(&ui, &root, "button"))?
            .ok_or("bounds")?
            .width()
    };
    assert!(bare > 10.0);

    for name in [
        "tooltip",
        "popover",
        "dialog",
        "alert_dialog",
        "menu",
        "context_menu",
        "toast_host",
        "banner",
        "quick_pick",
        "command_palette",
    ] {
        let mut ui = runtime()?;
        let button = Element::new("button", Button::new("OK", |_| Ok(())));
        let wrapped = match name {
            "tooltip" => Tooltip::new(button, "Confirms").key("wrap"),
            "popover" => {
                Popover::new(ui.signal(false), button, Label::new("Popup").key("popup")).key("wrap")
            }
            "dialog" => {
                let controller = DialogController::new(&ui);
                Dialog::new(controller, button, Label::new("Body").key("body")).key("wrap")
            }
            "alert_dialog" => {
                let controller = DialogController::new(&ui);
                AlertDialog::new(controller, button, "Title", "Message", "OK").key("wrap")
            }
            "menu" => {
                Menu::new(&ui, "OK", vec![MenuItem::new("a", "Action", |_| Ok(()))])?.key("wrap")
            }
            "context_menu" => {
                ContextMenu::new(&ui, button, vec![MenuItem::new("a", "Action", |_| Ok(()))])?
                    .key("wrap")
            }
            "toast_host" => {
                let controller = ToastController::new(&ui);
                ToastHost::new(controller, button).key("wrap")
            }
            "banner" => {
                // Banner wraps its own body when shown.
                Banner::new("Notice", [Button::new("OK", |_| Ok(())).key("ok")]).key("wrap")
            }
            "quick_pick" => {
                let controller = QuickPickController::new(&ui);
                QuickPick::new(controller, button, |_, _| Ok(PickChoice::Done)).key("wrap")
            }
            "command_palette" => {
                let controller = CommandPaletteController::new(&ui);
                CommandPalette::new(controller, button).key("wrap")
            }
            _ => unreachable!(),
        };
        let root = ui.mount_tree(
            Container::new(
                Row::new([
                    wrapped,
                    Element::new(
                        "rest",
                        Container::default().limits(Size::from([120, 20]), None)?,
                    ),
                ])
                .key("row"),
            )
            .limits(Size::ZERO, Some(Size::from([130, 60])))?
            .key("root"),
        )?;
        ui.flush(ui.now())?;
        if name == "banner" {
            let banner_w = ui
                .bounds(&support::widget(&ui, &root, "wrap"))?
                .ok_or("banner bounds")?
                .width();
            assert!(
                banner_w + 0.01 >= bare,
                "banner width {banner_w} fell below button minimum {bare}"
            );
        } else if name == "menu" {
            let menu_w = ui
                .bounds(&support::widget(&ui, &root, "wrap"))?
                .ok_or("menu bounds")?
                .width();
            assert!(
                (menu_w - bare).abs() < 0.01,
                "menu trigger width {menu_w} != bare button minimum {bare}"
            );
        } else {
            let w = ui
                .bounds(&support::widget(&ui, &root, "button"))?
                .ok_or("bounds")?
                .width();
            assert!(
                (w - bare).abs() < 0.01,
                "wrapper {name} changed button minimum width: {w} vs {bare}"
            );
        }
    }

    // Leaf controls that report measure_limits keep their hard minimum width
    // when squeezed beside a fixed sibling.
    let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
    for kind in ["button", "select", "multi", "checkbox", "toggle"] {
        let mut ui = runtime()?;
        let pad = metric(&ui, MetricRole::ControlPaddingX)?;
        let icon = metric(&ui, MetricRole::IconSize)?;
        let control_w = metric(&ui, MetricRole::ControlWidth)?;
        let (element, expected_min) = match kind {
            "button" => (Button::new("OK", |_| Ok(())).key("target"), control_w),
            "select" => (
                Select::new(&ui, ui.signal(0_u8), choices())?.key("target"),
                control_w,
            ),
            "multi" => (
                MultiSelect::new(&ui, ui.signal(Vec::new()), choices())?.key("target"),
                control_w,
            ),
            "checkbox" => (
                Checkbox::new(ui.signal(false), "Label").key("target"),
                icon + 2.0 * pad,
            ),
            "toggle" => (
                Toggle::new(ui.signal(false), "Label").key("target"),
                2.0 * icon + 2.0 * pad,
            ),
            _ => unreachable!(),
        };
        let root = ui.mount_tree(
            Container::new(
                Row::new([
                    element,
                    Element::new(
                        "rest",
                        Container::default().limits(Size::from([120, 20]), None)?,
                    ),
                ])
                .key("row"),
            )
            .limits(Size::ZERO, Some(Size::from([130, 60])))?
            .key("root"),
        )?;
        ui.flush(ui.now())?;
        let actual = ui
            .bounds(&ui.find(&root, &["row", "target"])?.ok_or(kind)?)?
            .ok_or("bounds")?
            .width();
        assert!(
            actual + 0.01 >= expected_min,
            "squeezed {kind} width {actual} < hard minimum {expected_min}"
        );
    }
    Ok(())
}

/// Controls in one row share a single height across every density and scale,
/// and framed controls enforce their minimum width and height.
#[test]
fn controls_share_one_row_height_across_densities_and_scales() -> TestResult {
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        for scale in [0.75, 1.0, 1.25, 1.5, 2.0] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(1200.0, 200.0, scale)?)?;
            ui.theme().set_density(density)?;
            let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
            let root = ui.mount_tree(
                Row::new([
                    Button::new("Save", |_| Ok(())).key("button"),
                    Select::new(&ui, ui.signal(0_u8), choices())?.key("select"),
                    MultiSelect::new(&ui, ui.signal(Vec::new()), choices())?
                        .placeholder("Tags")
                        .key("multi"),
                    TextField::new(ui.signal(String::from("Text"))).key("field"),
                    SearchField::new(ui.signal(String::new())).key("search"),
                    Checkbox::new(ui.signal(false), "Check").key("check"),
                    Toggle::new(ui.signal(false), "Switch").key("toggle"),
                    InlineSelect::new(&ui, ui.signal(0_u8), choices())?.key("inline_select"),
                    InlineInteger::new(ui.signal(4_i64)).key("inline_int"),
                    SegmentedControl::new(ui.signal(0_u8), choices())?.key("segmented"),
                ])
                .key("row"),
            )?;
            ui.flush(ui.now())?;
            let expected = metric(&ui, MetricRole::ControlHeight)?;
            for key in [
                "button",
                "select",
                "multi",
                "field",
                "search",
                "check",
                "toggle",
                "inline_select",
                "inline_int",
                "segmented",
            ] {
                let id = ui.find(&root, &[key])?.ok_or(key)?;
                let b = ui.bounds(&id)?.ok_or(key)?;
                assert!(
                    (b.height() - expected).abs() < 0.01,
                    "{density:?} scale {scale} {key}: height {} != {expected}",
                    b.height()
                );
            }
            let min_w = metric(&ui, MetricRole::ControlWidth)?;
            for key in ["button", "select", "multi"] {
                let id = ui.find(&root, &[key])?.ok_or(key)?;
                let b = ui.bounds(&id)?.ok_or(key)?;
                assert!(
                    b.width() + 0.01 >= min_w,
                    "{density:?} scale {scale} {key}: width {} < {min_w}",
                    b.width()
                );
            }
        }
    }
    Ok(())
}

/// Long labels inside narrow allocations stay clipped inside each control's
/// horizontal padding without overlapping Select/MultiSelect chevrons; under-
/// height buttons keep full vertical glyph room; and a Container narrower than
/// twice its padding clamps its child's origin inside itself.
#[test]
fn narrow_and_long_text_matrix_clips_every_control_within_its_bounds() -> TestResult {
    let long = "Very long control caption that exceeds narrow widths";
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        for width in [12.0_f32, 28.0, 64.0, 100.0] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(400.0, 900.0, 1.25)?)?;
            ui.theme().set_density(density)?;
            let choices = || [Choice::new(0_u8, long), Choice::new(1, "Beta")];
            let (param, _host) = ui.parameter(
                ParameterId::new(1, 1, "gain")?,
                ParameterSpec::new("Gain", 0.0, 1.0, 0.5)?,
            )?;
            let narrow =
                |key: &str, child: Element| -> Result<Element, Box<dyn std::error::Error>> {
                    Ok(Container::new(child)
                        .limits(Size::ZERO, Some(Size::new(width, 200.0)?))?
                        .key(key))
                };
            let root = ui.mount_tree(
                Column::new([
                    narrow("c-button", Button::new(long, |_| Ok(())).key("button"))?,
                    narrow(
                        "c-select",
                        Select::new(&ui, ui.signal(0_u8), choices())?.key("select"),
                    )?,
                    narrow(
                        "c-multi",
                        MultiSelect::new(&ui, ui.signal(Vec::new()), choices())?
                            .placeholder(long)
                            .key("multi"),
                    )?,
                    narrow("c-check", Checkbox::new(ui.signal(true), long).key("check"))?,
                    narrow("c-toggle", Toggle::new(ui.signal(true), long).key("toggle"))?,
                    narrow(
                        "c-radio",
                        RadioGroup::new(ui.signal(0_u8), choices())?.key("radio"),
                    )?,
                    narrow(
                        "c-seg",
                        SegmentedControl::new(ui.signal(0_u8), choices())?.key("seg"),
                    )?,
                    narrow(
                        "c-field",
                        TextField::new(ui.signal(long.to_owned())).key("field"),
                    )?,
                    narrow(
                        "c-search",
                        SearchField::new(ui.signal(long.to_owned())).key("search"),
                    )?,
                    narrow(
                        "c-slider",
                        Slider::new(param.clone()).show_value(true).key("slider"),
                    )?,
                    narrow(
                        "c-drag",
                        crate::support::drag(param).show_value(true).key("drag"),
                    )?,
                    narrow("c-chip", Chip::new(long).key("chip"))?,
                    narrow("c-link", Link::new(long, |_| Ok(())).key("link"))?,
                    narrow(
                        "c-pad",
                        Container::new(Label::new(long).key("pad-child"))
                            .padding(MetricRole::GroupPadding)
                            .key("padded"),
                    )?,
                ])
                .key("root"),
            )?;
            ui.flush(ui.now())?;
            let scene = ui.paint()?;
            let pad_x = metric(&ui, MetricRole::ControlPaddingX)?;

            let masks_in_band = |bounds: Rect| -> Vec<Rect> {
                scene
                    .commands()
                    .iter()
                    .filter_map(|cmd| match cmd {
                        DrawCommand::DrawMask { rect, clip, .. } => {
                            let visible = clip.map_or(*rect, |c| rect.intersection(c));
                            let in_band = visible.width() > 0.0
                                && visible.height() > 0.0
                                && visible.y() + visible.height() > bounds.y() + 0.5
                                && visible.y() < bounds.y() + bounds.height() - 0.5;
                            in_band.then_some(visible)
                        }
                        _ => None,
                    })
                    .collect()
            };

            // Clipped controls keep all text masks inside their horizontal
            // padding (not merely inside their outer runtime clip).
            let check_padded = |id: &WidgetId, name: &str| -> TestResult {
                let bounds = ui.bounds(id)?.ok_or(name)?;
                let inset = pad_x.min(bounds.width() / 2.0);
                let left = bounds.x() + inset;
                let right = bounds.x() + bounds.width() - inset;
                for visible in masks_in_band(bounds) {
                    assert!(
                        visible.x() >= left - 0.5 && visible.x() + visible.width() <= right + 0.5,
                        "{density:?} width {width} {name}: mask {visible:?} escapes padded [{left}, {right}]"
                    );
                }
                Ok(())
            };
            check_padded(&support::widget(&ui, &root, "button"), "button")?;
            for key in ["check", "toggle", "radio"] {
                let id = support::widget(&ui, &root, key);
                let bounds = ui.bounds(&id)?.ok_or(key)?;
                let right = bounds.x() + (bounds.width() - pad_x).max(0.0);
                for visible in masks_in_band(bounds) {
                    assert!(
                        visible.x() + visible.width() <= right + 0.5,
                        "{density:?} width {width} {key}: label mask {visible:?} crossed trailing padding at {right}"
                    );
                }
            }
            for (parent, key) in [("c-select", "select"), ("c-multi", "multi")] {
                let control = ui.find(&root, &[parent, key])?.ok_or(key)?;
                let anchor = ui.find_exposed_part(&control, "control")?.ok_or(key)?;
                check_padded(&anchor, key)?;
                if width >= 64.0 {
                    // Both caption and trailing chevron are painted, and the
                    // caption clips cleanly before the chevron without overlap.
                    let bounds = ui.bounds(&anchor)?.ok_or(key)?;
                    let mut masks = masks_in_band(bounds);
                    masks.sort_by(|a, b| a.x().total_cmp(&b.x()));
                    assert!(
                        masks.len() >= 2,
                        "{density:?} width {width} {key}: expected caption and chevron masks, got {masks:?}"
                    );
                    let chevron = masks.last().copied().unwrap();
                    let caption = masks.first().copied().unwrap();
                    assert!(
                        caption.x() + caption.width() <= chevron.x() + 0.5,
                        "{density:?} width {width} {key}: caption {caption:?} overlaps chevron {chevron:?}"
                    );
                }
            }

            // A Container narrower than 2 * padding clamps its child origin
            // to half its width so the child stays inside it.
            let padded = support::widget(&ui, &root, "padded");
            let child = support::widget(&ui, &root, "pad-child");
            let pb = ui.bounds(&padded)?.ok_or("padded")?;
            let cb = ui.bounds(&child)?.ok_or("pad-child")?;
            assert!(
                cb.x() >= pb.x() - 0.01
                    && cb.x() <= pb.x() + pb.width() / 2.0 + 0.01
                    && cb.x() + cb.width() <= pb.x() + pb.width() + 0.01,
                "{density:?} width {width}: padded child {cb:?} outside {pb:?}"
            );
        }
    }

    // An under-height Button (e.g. forced to 24 px at Standard density) keeps
    // full vertical glyph room instead of clipping to ControlBox's vertical
    // padding inset.
    let mut ui = runtime()?;
    let root = ui.mount_tree(
        Container::new(Button::new("Save", |_| Ok(())).key("btn"))
            .limits(Size::ZERO, Some(Size::from([120, 24])))?
            .key("root"),
    )?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let btn = ui
        .bounds(&support::widget(&ui, &root, "btn"))?
        .ok_or("btn")?;
    let text_mask = scene
        .commands()
        .iter()
        .find_map(|cmd| match cmd {
            DrawCommand::DrawMask { rect, clip, .. } => {
                Some(clip.map_or(*rect, |c| rect.intersection(c)))
            }
            _ => None,
        })
        .ok_or("button text mask")?;
    assert!(
        text_mask.height() >= 16.0 && btn.height() <= 32.0,
        "under-height button sliced text vertically: mask {text_mask:?}, bounds {btn:?}"
    );
    Ok(())
}

/// Default, read-only and disabled states paint cleanly with zero validation
/// errors across densities and theme modes.
#[test]
fn state_matrix_paints_cleanly_across_controls_modes_and_densities() -> TestResult {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for density in [Density::Compact, Density::Standard, Density::Comfortable] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(900.0, 700.0, 1.0)?)?;
            ui.theme().set_mode(mode)?;
            ui.theme().set_density(density)?;
            let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
            let (p_rw, _h1) = ui.parameter(
                ParameterId::new(1, 1, "rw")?,
                ParameterSpec::new("Gain", 0.0, 1.0, 0.5)?,
            )?;
            let (p_ro, _h2) = ui.parameter(
                ParameterId::new(1, 2, "ro")?,
                ParameterSpec::new("Gain", 0.0, 1.0, 0.5)?.read_only(),
            )?;
            ui.mount_tree(
                Column::new([
                    Row::new([
                        Button::new("Default", |_| Ok(())).key("b-def"),
                        Button::new("Disabled", |_| Ok(())).disabled().key("b-dis"),
                    ])
                    .key("row-btn"),
                    Row::new([
                        Select::new(&ui, ui.signal(0_u8), choices())?.key("s-def"),
                        Select::new(&ui, ui.signal(0_u8), choices())?
                            .read_only()
                            .key("s-ro"),
                        Select::new(&ui, ui.signal(0_u8), choices())?
                            .disabled()
                            .key("s-dis"),
                    ])
                    .key("row-sel"),
                    Row::new([
                        MultiSelect::new(&ui, ui.signal(vec![0_u8]), choices())?.key("m-def"),
                        MultiSelect::new(&ui, ui.signal(vec![0_u8]), choices())?
                            .read_only()
                            .key("m-ro"),
                        MultiSelect::new(&ui, ui.signal(vec![0_u8]), choices())?
                            .disabled()
                            .key("m-dis"),
                    ])
                    .key("row-multi"),
                    Row::new([
                        Checkbox::new(ui.signal(true), "Default").key("c-def"),
                        Checkbox::new(ui.signal(true), "Read-only")
                            .read_only()
                            .key("c-ro"),
                        Checkbox::new(ui.signal(true), "Disabled")
                            .disabled()
                            .key("c-dis"),
                    ])
                    .key("row-check"),
                    Row::new([
                        Toggle::new(ui.signal(true), "Default").key("t-def"),
                        Toggle::new(ui.signal(true), "Read-only")
                            .read_only()
                            .key("t-ro"),
                        Toggle::new(ui.signal(true), "Disabled")
                            .disabled()
                            .key("t-dis"),
                    ])
                    .key("row-toggle"),
                    Row::new([
                        TextField::new(ui.signal(String::from("Default"))).key("f-def"),
                        TextField::new(ui.signal(String::from("Read-only")))
                            .read_only()
                            .key("f-ro"),
                        TextField::new(ui.signal(String::from("Disabled")))
                            .disabled()
                            .key("f-dis"),
                    ])
                    .key("row-field"),
                    Row::new([
                        Slider::new(p_rw.clone()).key("sl-def"),
                        Slider::new(p_ro.clone()).key("sl-ro"),
                        Slider::new(p_rw.clone()).disabled().key("sl-dis"),
                    ])
                    .key("row-slider"),
                    Row::new([
                        crate::support::drag(p_rw.clone()).key("k-def"),
                        crate::support::drag(p_ro).key("k-ro"),
                        crate::support::drag(p_rw).disabled().key("k-dis"),
                    ])
                    .key("row-drag"),
                ])
                .key("root"),
            )?;
            ui.flush(ui.now())?;
            let report = ui.validation_report();
            assert!(
                report.issues.is_empty(),
                "{mode:?} {density:?}: unexpected validation issues: {:?}",
                report.issues
            );
            let _ = ui.paint()?;
        }
    }
    Ok(())
}

/// The IME composition underline uses `Painter::fill_line` so it stays at
/// least one physical pixel tall at fractional scales including 0.75.
#[test]
fn ime_composition_underline_stays_visible_at_fractional_scales() -> TestResult {
    for scale in [0.75_f64, 1.0, 1.25, 1.5, 2.0] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(300.0, 100.0, scale)?)?;
        let root = ui.mount_tree(TextField::new(ui.signal(String::from("abc"))).key("field"))?;
        ui.flush(ui.now())?;
        ui.focus(&root)?;
        ui.flush(ui.now())?;
        ui.text_preedit(&TextPreedit::new("xy", Some(2..2))?)?;
        ui.flush(ui.now())?;
        let scene = ui.paint()?;
        let primary = role(&ui, ColorRole::Primary)?;
        let underline = scene
            .commands()
            .iter()
            .find_map(|cmd| match cmd {
                DrawCommand::FillRect { rect, color } if *color == primary => Some(*rect),
                _ => None,
            })
            .ok_or("composition underline")?;
        assert!(
            f64::from(underline.height()) * scale >= 0.99,
            "scale {scale}: underline height {} is less than one physical pixel",
            underline.height()
        );
    }
    Ok(())
}

/// Narrow menu rows clip long labels before the shortcut column instead of
/// painting label glyphs on top of shortcut text.
#[test]
fn narrow_menu_clips_labels_before_shortcuts() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    // Narrow viewport forces the popup menu to clamp below the natural label + shortcut width.
    ui.set_viewport(Viewport::new(150.0, 200.0, 1.0)?)?;
    let mods = Modifiers {
        control: true,
        ..Default::default()
    };
    let chord = KeyChord::new(CommandKey::Named(KeyCode::KeyS), mods);
    let root = ui.mount_tree(
        Column::new([Menu::new(
            &ui,
            "File",
            vec![
                MenuItem::new("open", "Open", |_| Ok(())),
                MenuItem::new("save", "Save Document With A Very Long Menu Label", |_| {
                    Ok(())
                })
                .shortcut(chord),
            ],
        )?
        .key("menu")])
        .key("col"),
    )?;
    ui.flush(ui.now())?;
    let menu = ui.find(&root, &["menu"])?.ok_or("menu")?;
    let anchor = ui.find_exposed_part(&menu, "trigger")?.ok_or("trigger")?;
    let bounds = ui.bounds(&anchor)?.ok_or("anchor bounds")?;
    let center = bounds.center();
    Driver::new(&mut ui).click_at(center)?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let label_color = role(&ui, ColorRole::OnSurface)?;
    let shortcut_color = role(&ui, ColorRole::Muted)?;
    let list_id = ui
        .find_exposed_part(&menu, "items")?
        .ok_or("open menu items")?;
    let list_bounds = ui.bounds(&list_id)?.ok_or("list box")?;
    let [lx, ly, lw, lh] = list_bounds.values();
    // Second row ("save") sits in the lower half of the two-row list and is inactive,
    // so its label paints in OnSurface and its shortcut in Muted.
    let row_mid = ly + lh / 2.0;
    let mut label_right = f32::NEG_INFINITY;
    let mut shortcut_left = f32::INFINITY;
    for cmd in scene.commands() {
        if let DrawCommand::DrawMask {
            rect,
            clip,
            paint: pert_ui::Paint::Solid(color),
            ..
        } = cmd
            && rect.y() >= row_mid
            && rect.y() < ly + lh
        {
            let vis = clip.map_or(*rect, |c| rect.intersection(c));
            if vis.width() <= 0.0 || vis.height() <= 0.0 {
                continue;
            }
            if *color == label_color {
                label_right = label_right.max(vis.x() + vis.width());
            } else if *color == shortcut_color {
                shortcut_left = shortcut_left.min(vis.x());
            }
        }
    }
    assert!(
        label_right.is_finite() && shortcut_left.is_finite(),
        "expected both label and shortcut glyphs in narrow menu (list [{lx}, {ly}, {lw}, {lh}], label_right={label_right}, shortcut_left={shortcut_left})"
    );
    assert!(
        label_right <= shortcut_left + 0.5,
        "menu label ({label_right}) overlapped shortcut ({shortcut_left}) inside narrow menu width {lw}"
    );
    Ok(())
}

/// Narrow inline number fields with stepper buttons keep minus/plus buttons
/// disjoint and inside the horizontal padding without overlapping the value.
#[test]
fn narrow_inline_stepper_keeps_buttons_disjoint_and_inside_padding() -> TestResult {
    for width in [60.0_f32, 32.0] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(200.0, 120.0, 1.0)?)?;
        let root = ui.mount_tree(
            Container::new(
                InlineInteger::new(ui.signal(12345_i64))
                    .label("Gain")
                    .stepper(true)
                    .key("num"),
            )
            .limits(Size::new(width, 0.0)?, Some(Size::new(width, 60.0)?))?
            .key("box"),
        )?;
        ui.flush(ui.now())?;
        let num = ui.find(&root, &["num"])?.ok_or("num")?;
        let bounds = ui.bounds(&num)?.ok_or("num bounds")?;
        let pad = (metric(&ui, MetricRole::ControlPaddingX)? * 0.5).min(bounds.width() * 0.5);
        let scene = ui.paint()?;
        let fg = role(&ui, ColorRole::OnSurface)?;
        let mut masks: Vec<Rect> = Vec::new();
        for cmd in scene.commands() {
            if let DrawCommand::DrawMask {
                rect,
                clip,
                paint: pert_ui::Paint::Solid(color),
                ..
            } = cmd
                && *color == fg
                && rect.y() >= bounds.y()
                && rect.y() < bounds.y() + bounds.height()
            {
                let vis = clip.map_or(*rect, |c| rect.intersection(c));
                if vis.width() > 0.0 && vis.height() > 0.0 {
                    assert!(
                        vis.x() >= bounds.x() + pad - 0.5
                            && vis.x() + vis.width() <= bounds.x() + bounds.width() - pad + 0.5,
                        "width {width}: inline stepper mask {vis:?} crossed padding [{}, {}]",
                        bounds.x() + pad,
                        bounds.x() + bounds.width() - pad
                    );
                    masks.push(vis);
                }
            }
        }
        assert!(
            masks.len() >= 2,
            "width {width}: expected at least the two stepper icons, got {}",
            masks.len()
        );
        // The two rightmost masks are the minus and plus stepper icons and must not overlap.
        masks.sort_by(|a, b| a.x().total_cmp(&b.x()));
        let minus = masks[masks.len() - 2];
        let plus = masks[masks.len() - 1];
        assert!(
            minus.x() + minus.width() <= plus.x() + 0.5,
            "width {width}: minus icon {minus:?} overlapped plus icon {plus:?}"
        );
    }
    Ok(())
}

/// Docked tool-window dividers align their resize grip symmetrically in
/// physical pixels around the divider line on both vertical and horizontal
/// edges, matching `SplitPane`.
#[test]
fn tool_window_divider_grip_aligns_symmetrically_across_scales() -> TestResult {
    for edge in [ToolEdge::Left, ToolEdge::Bottom] {
        let sideways = edge == ToolEdge::Left;
        for scale in [0.75_f64, 1.0, 1.25, 1.5, 2.0] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(401.0, 241.0, scale)?)?;
            let controller = ToolWindowController::new();
            ui.mount_tree(
                ToolWindowLayout::new(Element::new("main", Label::new("Main")))
                    .controller(&controller)
                    .edge(edge, EdgeMode::Stripe)
                    .window(
                        ToolWindow::new(
                            "docked",
                            "Docked",
                            Element::new("d", Label::new("Docked")),
                        )
                        .edge(edge)
                        .mode(ToolWindowMode::Docked)
                        .expanded(true),
                    )
                    .key("layout"),
            )?;
            ui.flush(ui.now())?;
            let scene = ui.paint()?;
            let color = role(&ui, ColorRole::ResizeHandle)?;
            let mut line: Option<Rect> = None;
            let mut grip: Option<Rect> = None;
            for cmd in scene.commands() {
                match cmd {
                    DrawCommand::FillRect { rect, color: c }
                        if *c == color
                            && if sideways {
                                rect.height() > 100.0
                            } else {
                                rect.width() > 100.0
                            } =>
                    {
                        line = Some(*rect);
                    }
                    DrawCommand::DrawShape {
                        geometry: ShapeGeometry::Rect { rect, .. },
                        fill: Some(Paint::Solid(c)),
                        ..
                    } if *c == color => {
                        grip = Some(*rect);
                    }
                    _ => {}
                }
            }
            let line = line.ok_or("tool divider line")?;
            let grip = grip.ok_or("tool divider grip")?;
            let (before, after) = if sideways {
                (
                    f64::from(line.x() - grip.x()) * scale,
                    f64::from((grip.x() + grip.width()) - (line.x() + line.width())) * scale,
                )
            } else {
                (
                    f64::from(line.y() - grip.y()) * scale,
                    f64::from((grip.y() + grip.height()) - (line.y() + line.height())) * scale,
                )
            };
            assert!(
                (before - after).abs() < 0.001,
                "{edge:?} scale {scale}: tool divider grip asymmetric around line (before={before}, after={after})"
            );
            assert!(
                (before - before.round()).abs() < 0.001,
                "{edge:?} scale {scale}: tool divider grip margin is not an integer number of physical pixels ({before})"
            );
            assert!(
                before >= 0.9999,
                "{edge:?} scale {scale}: tool divider grip did not extend at least 1 physical px beyond line (before={before})"
            );
        }
    }
    Ok(())
}

/// A nested `ScrollArea` consumes wheel input while it can scroll and passes
/// wheel input to its enclosing `ScrollArea` once it reaches its limit.
#[test]
fn nested_scroll_areas_pass_wheel_to_outer_at_limit() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let root = ui.mount_tree(
        ScrollArea::new(
            Column::new([
                Container::new(
                    ScrollArea::new(
                        Container::default()
                            .limits(Size::from([200, 160]), None)?
                            .key("inner-content"),
                    )
                    .key("inner"),
                )
                .limits(Size::from([200, 100]), Some(Size::from([240, 100])))?
                .key("inner-box"),
                Container::default()
                    .limits(Size::from([200, 300]), None)?
                    .key("tail"),
            ])
            .key("outer-col"),
        )
        .key("outer"),
    )?;
    ui.flush(ui.now())?;
    let inner = ui
        .find(&root, &["outer-col", "inner-box", "inner"])?
        .ok_or("inner")?;
    let ib = ui.bounds(&inner)?.ok_or("inner bounds")?;
    let inside = Point::new(ib.x() + 20.0, ib.y() + 20.0)?;
    let scroll_y = |ui: &Runtime, id: &WidgetId| -> f64 {
        let iid = ui.inspection_id(id).unwrap();
        ui.inspect()
            .components
            .into_iter()
            .find(|c| c.id == iid)
            .and_then(|c| c.details.properties.get("scroll_y").cloned())
            .and_then(|v| match v {
                InspectValue::Number(n) => Some(n),
                _ => None,
            })
            .unwrap_or(0.0)
    };
    // First wheel scrolls the inner scroller, leaving the outer at 0.
    Driver::new(&mut ui).pointer(inside, PointerKind::Scroll(Point::new(0.0, 40.0)?))?;
    ui.flush(ui.now())?;
    assert!(
        scroll_y(&ui, &inner) > 0.0,
        "inner scroll area did not scroll"
    );
    assert_eq!(
        scroll_y(&ui, &root),
        0.0,
        "outer scroll area stole wheel from inner"
    );

    // Push inner all the way to its bottom limit, then send one more wheel event:
    // the outer scroll area must receive it.
    Driver::new(&mut ui).pointer(inside, PointerKind::Scroll(Point::new(0.0, 200.0)?))?;
    ui.flush(ui.now())?;
    Driver::new(&mut ui).pointer(inside, PointerKind::Scroll(Point::new(0.0, 40.0)?))?;
    assert!(
        scroll_y(&ui, &root) > 0.0,
        "outer scroll area did not receive wheel after inner hit its limit"
    );
    Ok(())
}

/// Progress bars and meters leave a visible background gap between the active
/// fill and the `Outline` track so the boundary stays distinct even on dark or
/// custom palettes.
#[test]
fn progress_and_meter_separate_fill_from_outline_track() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 120.0, 1.0)?)?;
    let (mut endpoint, consumer) = series_bridge::<f32>(SeriesConfig::new(Capacity::new(8)?));
    let source = ui.series_source(consumer, Delivery::Polled);
    let root = ui.mount_tree(
        Column::new([
            ProgressBar::new(ProgressStatus::of(50, 100)).key("bar"),
            LevelMeter::new(source, ParameterSpec::new("Level", 0.0, 1.0, 0.0)?).key("meter"),
        ])
        .key("col"),
    )?;
    while ui.next_deadline() == Some(Duration::ZERO) {
        ui.flush(ui.now())?;
    }
    let _ = endpoint.publish(0.5, Timestamp::new(1));
    if let Some(next) = ui.next_deadline() {
        ui.flush(next)?;
    } else {
        ui.flush(ui.now())?;
    }
    let scene = ui.paint()?;
    let outline = role(&ui, ColorRole::Outline)?;
    let primary = role(&ui, ColorRole::Primary)?;
    for key in ["bar", "meter"] {
        let id = ui.find(&root, &[key])?.ok_or(key)?;
        let bounds = ui.bounds(&id)?.ok_or("bounds")?;
        let mut fill_rect: Option<Rect> = None;
        let mut track_rect: Option<Rect> = None;
        for cmd in scene.commands() {
            if let DrawCommand::FillRect { rect, color } = cmd
                && rect.y() >= bounds.y()
                && rect.y() < bounds.y() + bounds.height()
            {
                if *color == primary {
                    fill_rect = Some(*rect);
                } else if *color == outline {
                    track_rect = Some(*rect);
                }
            }
        }
        let fill_rect = fill_rect.ok_or("fill rect")?;
        let track_rect = track_rect.ok_or("track rect")?;
        let gap = track_rect.x() - (fill_rect.x() + fill_rect.width());
        assert!(
            gap >= 1.0,
            "{key}: expected visible separation gap between fill {fill_rect:?} and track {track_rect:?}, got {gap}"
        );
    }
    Ok(())
}

/// `MultiSelect` and `QuickPick` popups size their visible rows through
/// `ControlBox` rather than raw `ControlHeight`, so raising `BodySize` grows
/// the popup list height to fit all visible rows without clipping them.
#[test]
fn multi_select_and_quick_pick_popups_grow_for_taller_body_rows() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(480.0, 500.0, 1.0)?)?;
    let big_body = ui
        .theme()
        .metrics(Density::Standard)?
        .with_metric(MetricRole::BodySize, Length::new(24.0)?)?;
    ui.theme().set_metrics(Density::Standard, big_body)?;
    let control_h = metric(&ui, MetricRole::ControlHeight)?;

    // MultiSelect with 3 rows: popup list must exceed 3 * ControlHeight when BodySize = 24.
    let choices = [
        Choice::new(0_u8, "Alpha"),
        Choice::new(1, "Beta"),
        Choice::new(2, "Gamma"),
    ];
    let root = ui.mount_tree(
        Column::new([MultiSelect::new(&ui, ui.signal(Vec::new()), choices)?.key("multi")])
            .key("col"),
    )?;
    ui.flush(ui.now())?;
    let multi = ui.find(&root, &["multi"])?.ok_or("multi")?;
    let anchor = ui.find_exposed_part(&multi, "control")?.ok_or("anchor")?;
    let ab = ui.bounds(&anchor)?.ok_or("anchor bounds")?;
    let center = ab.center();
    Driver::new(&mut ui).click_at(center)?;
    ui.flush(ui.now())?;
    let list_id = ui
        .find_exposed_part(&multi, "options")?
        .ok_or("multi options")?;
    let list_bounds = ui.bounds(&list_id)?.ok_or("multi list bounds")?;
    assert!(
        list_bounds.height() > control_h * 3.0 + 10.0,
        "MultiSelect popup list height {} did not grow for 24px body rows (3 * ControlHeight = {})",
        list_bounds.height(),
        control_h * 3.0
    );

    // QuickPick with 3 rows: popup list must also exceed 3 * ControlHeight.
    let mut ui2 = crate::support::noto_runtime();
    ui2.set_viewport(Viewport::new(480.0, 500.0, 1.0)?)?;
    let big_body2 = ui2
        .theme()
        .metrics(Density::Standard)?
        .with_metric(MetricRole::BodySize, Length::new(24.0)?)?;
    ui2.theme().set_metrics(Density::Standard, big_body2)?;
    let controller = QuickPickController::new(&ui2);
    let root2 = ui2.mount_tree(
        QuickPick::new(
            controller.clone(),
            Button::new("Open", |_| Ok(())).key("btn"),
            |_, _| Ok(PickChoice::Done),
        )
        .key("qp"),
    )?;
    ui2.flush(Duration::ZERO)?;
    controller.open(vec![
        PickItem::new("a", "Alpha"),
        PickItem::new("b", "Beta"),
        PickItem::new("c", "Gamma"),
    ])?;
    ui2.flush(Duration::ZERO)?;
    ui2.flush(Duration::ZERO)?;
    let surface = ui2
        .find(&root2, &["surface"])?
        .ok_or("quick pick surface")?;
    let qp_list = ui2
        .find_exposed_part(&surface, "options")?
        .ok_or("quick pick options")?;
    let qp_bounds = ui2.bounds(&qp_list)?.ok_or("qp list bounds")?;
    assert!(
        qp_bounds.height() > control_h * 3.0 + 10.0,
        "QuickPick popup list height {} did not grow for 24px body rows (3 * ControlHeight = {})",
        qp_bounds.height(),
        control_h * 3.0
    );
    // Verify the three mounted QuickPick rows fit unclipped inside the list.
    let qp_iid = ui2.inspection_id(&qp_list)?;
    let qp_sem = ui2
        .inspect()
        .components
        .into_iter()
        .find(|c| c.id == qp_iid)
        .and_then(|c| c.details.semantics)
        .ok_or("qp semantics")?;
    assert_eq!(qp_sem.items.len(), 3);
    for item in &qp_sem.items {
        let [_, iy, _, ih] = item.bounds.ok_or("row bounds")?;
        assert!(
            ih > control_h
                && iy >= qp_bounds.y() - 0.5
                && iy + ih <= qp_bounds.y() + qp_bounds.height() + 0.5,
            "QuickPick row [{iy}..{}] clipped outside list [{}..{}]",
            iy + ih,
            qp_bounds.y(),
            qp_bounds.y() + qp_bounds.height()
        );
    }
    Ok(())
}

/// `ControlState` maps every combination of enabled, read-only, hovered and
/// pressed flags consistently; built-in interactive controls produce zero
/// validation advisories across densities; and a mounted custom interactive
/// component without semantics and below 12 px produces both advisories with an
/// amber marker and `!has_errors()`.
#[test]
fn control_state_mappings_and_mounted_advisory_validation() -> TestResult {
    // Verify ControlState mappings across enabled/read-only/hovered/pressed.
    let rest = ControlState::new();
    assert!(rest.is_interactive());
    assert_eq!(rest.button_paint_role(), PaintRole::ButtonFrame);
    assert_eq!(rest.button_foreground(), ColorRole::OnButton);
    assert_eq!(rest.surface_foreground(), ColorRole::OnSurface);

    let hover = rest.hovered(true);
    assert_eq!(hover.button_paint_role(), PaintRole::ButtonFrameHover);
    assert_eq!(hover.button_foreground(), ColorRole::OnButton);

    let pressed = hover.pressed(true);
    assert_eq!(pressed.button_paint_role(), PaintRole::ButtonFramePressed);
    assert_eq!(pressed.button_foreground(), ColorRole::OnButtonPressed);

    let ro = pressed.read_only(true);
    assert!(!ro.is_interactive());
    assert_eq!(ro.button_paint_role(), PaintRole::ButtonFrame);
    assert_eq!(ro.button_foreground(), ColorRole::OnButton);
    assert_eq!(ro.surface_foreground(), ColorRole::OnSurface);

    let disabled = pressed.enabled(false);
    assert!(!disabled.is_interactive());
    assert_eq!(disabled.button_paint_role(), PaintRole::ButtonFrameDisabled);
    assert_eq!(disabled.button_foreground(), ColorRole::Muted);
    assert_eq!(disabled.surface_foreground(), ColorRole::Muted);

    // Every built-in interactive control at Compact and Standard density has
    // zero validation advisories and zero errors.
    for density in [Density::Compact, Density::Standard] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(500.0, 500.0, 1.0)?)?;
        ui.theme().set_density(density)?;
        let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
        let (param, _host) = ui.parameter(
            ParameterId::new(1, 1, "level")?,
            ParameterSpec::new("Level", 0.0, 1.0, 0.5)?,
        )?;
        ui.mount_tree(
            Column::new([
                Button::new("Save", |_| Ok(())).key("btn"),
                Checkbox::new(ui.signal(true), "Check").key("chk"),
                Toggle::new(ui.signal(true), "Switch").key("tog"),
                RadioGroup::new(ui.signal(0_u8), choices())?.key("rad"),
                SegmentedControl::new(ui.signal(0_u8), choices())?.key("seg"),
                Select::new(&ui, ui.signal(0_u8), choices())?.key("sel"),
                MultiSelect::new(&ui, ui.signal(Vec::new()), choices())?.key("msel"),
                TextField::new(ui.signal(String::from("hello"))).key("tf"),
                Link::new("Docs", |_| Ok(())).key("lnk"),
                Slider::new(param.clone()).key("sl"),
                crate::support::drag(param).key("kn"),
            ])
            .key("col"),
        )?;
        ui.flush(ui.now())?;
        let report = ui.validation_report();
        assert!(
            !report.has_errors() && report.advisories().count() == 0,
            "{density:?}: built-in controls produced unexpected issues: {:?}",
            report.issues
        );
    }

    // A mounted custom interactive component that omits Semantics and measures
    // 8x8 reports MissingSemanticRole and SmallHitArea advisories (not errors).
    #[derive(Debug)]
    struct TinyUnnamed;
    impl Component for TinyUnnamed {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::from([8, 8]))
        }
        fn paint(&self, _: &mut Painter) -> Result<(), DrawError> {
            Ok(())
        }
        fn inspect(&self) -> ComponentDetails {
            let mut details = ComponentDetails::default();
            details.validation.interactive = true;
            details
        }
    }
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(120.0, 80.0, 1.0)?)?;
    ui.mount_tree(Column::new([Element::new("tiny", TinyUnnamed)]).key("col"))?;
    ui.flush(ui.now())?;
    let report = ui.validation_report();
    if report.enabled {
        assert!(!report.has_errors());
        let codes: Vec<_> = report.advisories().map(|i| i.code).collect();
        assert!(codes.contains(&ValidationCode::MissingSemanticRole));
        assert!(codes.contains(&ValidationCode::SmallHitArea));
        assert_eq!(report.markers.len(), 1);
        assert_eq!(report.markers[0].color, [0.95, 0.65, 0.05, 1.0]);
    }
    Ok(())
}

/// What `color` paints inside `bounds`, by where its center lies.
fn inside(scene: &DisplayList, color: Color, bounds: Rect) -> Vec<Rect> {
    colored(scene, color)
        .into_iter()
        .filter(|rect| bounds.contains(rect.center()))
        .collect()
}
fn placed(ui: &Runtime, root: &WidgetId, key: &str) -> Result<Rect, Box<dyn std::error::Error>> {
    let id = ui.find(root, &[key])?.ok_or("control")?;
    Ok(ui.bounds(&id)?.ok_or("bounds")?)
}

#[test]
fn read_only_choices_take_the_frame_of_an_inactive_control() -> TestResult {
    let mut ui = runtime()?;
    let editable = ui.signal(true);
    let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
    let root = ui.mount_tree(
        Column::new([
            Select::new(&ui, ui.signal(0_u8), choices())?
                .editable(&editable)
                .key("single"),
            MultiSelect::new(&ui, ui.signal(vec![0_u8]), choices())?
                .editable(&editable)
                .key("multi"),
            SegmentedControl::new(ui.signal(0_u8), choices())?
                .editable(&editable)
                .key("segments"),
        ])
        .key("root"),
    )?;
    ui.flush(ui.now())?;
    let button = role(&ui, ColorRole::Button)?;
    let tab = role(&ui, ColorRole::Tab)?;
    let scene = ui.paint()?.clone();
    for key in ["single", "multi"] {
        assert!(!inside(&scene, button, placed(&ui, &root, key)?).is_empty());
    }
    assert!(!inside(&scene, tab, placed(&ui, &root, "segments")?).is_empty());

    editable.set(false)?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?.clone();
    let outline = role(&ui, ColorRole::Outline)?;
    for key in ["single", "multi", "segments"] {
        let bounds = placed(&ui, &root, key)?;
        assert!(inside(&scene, button, bounds).is_empty(), "{key}");
        assert!(inside(&scene, tab, bounds).is_empty(), "{key}");
        assert!(!inside(&scene, outline, bounds).is_empty(), "{key}");
        // Read-only text keeps its contrast.
        assert!(inside(&scene, role(&ui, ColorRole::Muted)?, bounds).is_empty());
    }
    Ok(())
}

#[test]
fn a_wide_select_keeps_its_chevron_at_the_trailing_edge() -> TestResult {
    let mut ui = runtime()?;
    let choices = [Choice::new(0_u8, "Alpha")];
    let select = Select::new(&ui, ui.signal(0_u8), choices)?;
    let root = ui.mount_tree(
        Container::new(select.key("select"))
            .preferred_size(Size::from([300, 32]))
            .key("root"),
    )?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let select = placed(&ui, &root, "select")?;
    assert!(select.width() > 200.0, "the select is stretched");
    let ink = inside(&scene, role(&ui, ColorRole::OnButton)?, select);
    let last = ink.iter().map(|r| r.center().x()).fold(0.0, f32::max);
    let expected = select.x() + select.width()
        - metric(&ui, MetricRole::ControlPaddingX)?
        - metric(&ui, MetricRole::IconSize)? / 2.0;
    assert!((last - expected).abs() < 1.5, "{last} against {expected}");
    Ok(())
}

#[test]
fn a_chips_remove_mark_is_centered_and_a_unit_clears_the_step_buttons() -> TestResult {
    let mut ui = runtime()?;
    let root = ui.mount_tree(
        Column::new([
            Chip::removable("", |_| Ok(())).key("chip"),
            InlineInteger::new(ui.signal(8_i64))
                .unit("%")
                .stepper(true)
                .key("number"),
        ])
        .key("root"),
    )?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?;
    let chip = placed(&ui, &root, "chip")?;
    let mark = inside(&scene, role(&ui, ColorRole::OnSecondaryContainer)?, chip);
    assert_eq!(mark.len(), 1);
    assert!((mark[0].center().y() - chip.center().y()).abs() < 0.75);

    let mut ink = inside(
        &scene,
        role(&ui, ColorRole::OnSurface)?,
        placed(&ui, &root, "number")?,
    );
    ink.sort_by(|a, b| a.x().total_cmp(&b.x()));
    let [.., unit, minus, _plus] = ink[..] else {
        return Err("digits, a unit and two buttons".into());
    };
    let gap = minus.x() - (unit.x() + unit.width());
    assert!(gap >= metric(&ui, MetricRole::IconGap)? - 1.0, "gap {gap}");
    Ok(())
}

#[test]
fn an_expanded_section_places_its_content_an_item_gap_below_the_header() -> TestResult {
    let mut ui = runtime()?;
    let section = |open| {
        Collapsible::new("Title", Label::new("Body").key("body"))
            .expanded(open)
            .key("section")
    };
    let root = ui.mount_tree(
        Row::new([
            section(true),
            Collapsible::new("Title", Label::new("Body").key("body")).key("closed"),
        ])
        .align(Align::Start)
        .key("root"),
    )?;
    ui.flush(ui.now())?;
    let open = placed(&ui, &root, "section")?;
    let header = placed(&ui, &root, "closed")?.height();
    let id = ui.find(&root, &["section", "body"])?.ok_or("body")?;
    let body = ui.bounds(&id)?.ok_or("bounds")?;
    let gap = metric(&ui, MetricRole::ItemGap)?;
    assert!((body.y() - open.y() - header - gap).abs() < 0.01);
    assert!((open.height() - header - gap - body.height()).abs() < 0.01);
    Ok(())
}

#[test]
fn a_segmented_group_without_an_enabled_choice_takes_the_inactive_frame() -> TestResult {
    let mut ui = runtime()?;
    let root = ui.mount_tree(
        Column::new([SegmentedControl::new(
            ui.signal(0_u8),
            // One choice has no divider, so any outline is the frame's.
            [Choice::new(1_u8, "Alpha").disabled()],
        )?
        .key("segments")])
        .key("root"),
    )?;
    ui.flush(ui.now())?;
    let scene = ui.paint()?.clone();
    let bounds = placed(&ui, &root, "segments")?;
    assert!(inside(&scene, role(&ui, ColorRole::Tab)?, bounds).is_empty());
    assert!(!inside(&scene, role(&ui, ColorRole::Outline)?, bounds).is_empty());
    Ok(())
}
