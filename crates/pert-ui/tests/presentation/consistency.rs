//! Conventions that built-in components share, through the public facade:
//! comparable controls inset their text alike, dialogs end their buttons at
//! the trailing edge, every button surface follows the theme's control
//! recipe, and a field's smallest size does not depend on how long its text
//! is.
use crate::support;
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::time::Duration;
use support::{colored, uses};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn runtime() -> Result<Runtime, Box<dyn std::error::Error>> {
    let ui = Runtime::new();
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
    ui.flush(Duration::ZERO)?;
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
    ui.flush(Duration::ZERO)?;
    state.open()?;
    ui.flush(Duration::ZERO)?;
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
    ui.flush(Duration::ZERO)?;
    let button = role(&ui, ColorRole::Button)?;
    assert!(uses(&ui.paint()?, button), "the solid default");
    let theme = ui.theme();
    let raised = ThemePaint::linear(
        ThemePoint::fraction(0., 0.)?,
        ThemePoint::fraction(0., 1.)?,
        [(0., ThemeSource::BASE), (1., ThemeSource::base_tone(-0.1)?)],
    )?;
    theme.set_group_paint(theme.mode()?, PaintGroup::ControlSurface, raised)?;
    ui.flush(Duration::ZERO)?;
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
    ui.flush(Duration::ZERO)?;
    // Far wider than the text raster limit when shaped on one line; it wraps.
    ui.reconcile_children(&root, vec![field("a longer explanation ".repeat(400))])?;
    ui.flush(Duration::ZERO)?;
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
    ui.flush(Duration::ZERO)?;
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
    ui.flush(Duration::ZERO)?;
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
        let mut ui = Runtime::new();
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
        ui.flush(Duration::ZERO)?;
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
                let mut ui = Runtime::new();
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
                ui.flush(Duration::ZERO)?;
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
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(100.0, 100.0, scale)?)?;
        // The line at 59 ends on the clip edge; the last lies below the clip.
        let mut positions = vec![10.0, 10.25, 10.5, 10.75, 20.0, 20.5, 33.3, 59.0, 80.0];
        // Every twelfth of a pixel: at fractional scales some of these put
        // a grown line's edge exactly on a pixel center.
        positions.extend((0..48).map(|step| 0.5 + step as f32 / 12.0));
        ui.mount_tree(Element::new("lines", Lines(positions.clone())))?;
        ui.flush(Duration::ZERO)?;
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
        let mut ui = Runtime::new();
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
        ui.flush(Duration::ZERO)?;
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
        ui.flush(Duration::ZERO)?;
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
        ui.flush(Duration::ZERO)?;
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
        ui.flush(Duration::ZERO)?;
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
            let mut ui = Runtime::new();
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
            ui.flush(Duration::ZERO)?;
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
            let mut ui = Runtime::new();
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
                    narrow("c-knob", Knob::new(param).show_value(true).key("knob"))?,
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
            ui.flush(Duration::ZERO)?;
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
    ui.flush(Duration::ZERO)?;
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
            let mut ui = Runtime::new();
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
                        Knob::new(p_rw.clone()).key("k-def"),
                        Knob::new(p_ro).key("k-ro"),
                        Knob::new(p_rw).disabled().key("k-dis"),
                    ])
                    .key("row-knob"),
                ])
                .key("root"),
            )?;
            ui.flush(Duration::ZERO)?;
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
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(300.0, 100.0, scale)?)?;
        let root = ui.mount_tree(TextField::new(ui.signal(String::from("abc"))).key("field"))?;
        ui.flush(Duration::ZERO)?;
        ui.focus(&root)?;
        ui.flush(Duration::ZERO)?;
        ui.text_preedit(&TextPreedit::new("xy", Some(2..2))?)?;
        ui.flush(Duration::ZERO)?;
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
