//! Conventions that built-in components share, through the public facade:
//! comparable controls inset their text alike, dialogs end their buttons at
//! the trailing edge, every button surface follows the theme's control
//! recipe, and a field's smallest size does not depend on how long its text
//! is.
use crate::support;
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
    let placeholder =
        leading(&scene, role(&ui, ColorRole::Muted)?, bounds("multi")?).ok_or("the placeholder")?;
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
