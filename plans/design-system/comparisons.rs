//! Compare public compositions with identical content and isolate the focus outline.
use super::{Error, runtime, save};
use pert_ui::{cpu::CpuRenderer, *};

pub(super) fn spacing(mode: ThemeMode, density: Density) -> Result<(), Error> {
    for case in [
        "column", "wrapped", "region", "zero", "group", "scroll", "page", "tabs", "tab-page",
    ] {
        let mut ui = runtime(mode, density, 1., 240., 180.)?;
        let action = |key, name: &'static str| {
            ToolGroup::new(key, [Button::new(name, |_| Ok(())).key("action")])
        };
        let bar = if case == "wrapped" {
            Toolbar::new(
                &ui,
                [
                    action("open", "Open document"),
                    action("save", "Save document"),
                ],
            )?
            .overflow(ToolbarOverflow::Wrap)
        } else {
            Toolbar::new(&ui, [action("save", "Save")])?
        }
        .key("bar");
        let body = Row::new([
            Label::new("Name").key("sample"),
            Button::new("Edit", |_| Ok(())).key("edit"),
        ])
        .key("body");
        let page = |child| Container::page(child).key("page");
        let root = match case {
            "region" => RegionLayout::new().top(bar).center(body).key("root"),
            "zero" => Column::new([bar, body]).gap(Length::new(0.)?).key("root"),
            "group" => Group::new(Column::new([bar, body]).key("pair")).key("root"),
            "scroll" => ScrollArea::new(Column::new([bar, body]).key("pair")).key("root"),
            "page" => page(Column::new([bar, body]).key("pair")),
            "tabs" | "tab-page" => Tabs::new([Tab::new(
                "general",
                "General",
                if case == "tabs" { body } else { page(body) },
            )])
            .key("root"),
            _ => Column::new([bar, body]).key("root"),
        };
        ui.mount_tree(root)?;
        ui.flush(ui.now())?;
        let base = ui.theme().metrics(density)?;
        for (variant, metrics) in [
            ("default", base),
            (
                "distinct",
                base.with_metric(MetricRole::ItemGap, Length::new(11.)?)?
                    .with_metric(MetricRole::GroupPadding, Length::new(17.)?)?
                    .with_metric(MetricRole::ContentMargin, Length::new(23.)?)?
                    .with_metric(MetricRole::ResizeWidth, Length::new(13.)?)?,
            ),
            ("restored", base),
        ] {
            ui.theme().set_metrics(density, metrics)?;
            ui.flush(ui.now())?;
            let snapshot = ui.inspect();
            let rect = |key| {
                snapshot
                    .components
                    .iter()
                    .find(|c| c.key == key && c.visible)
                    .and_then(|c| c.details.box_model.border_box)
            };
            let [x, y, _, _] = rect("body").ok_or("missing body")?;
            let edge = if case.starts_with("tab") {
                metrics.metric(MetricRole::TabHeight)
            } else {
                let [_, top, _, height] = rect("bar").ok_or("missing toolbar")?;
                top + height
            };
            let name = format!("{mode:?}-{density:?}-{case}-{variant}");
            println!(
                "spacing {name} x={x} y={y} gap={} label={:?} button={:?}",
                y - edge,
                rect("sample"),
                rect("edit")
            );
            if variant == "default" {
                let frame = CpuRenderer::new().render(&ui.paint()?)?;
                save(&name, frame.width(), frame.height(), frame.pixels())?;
            }
        }
    }
    Ok(())
}

pub(super) fn focus(mode: ThemeMode, density: Density, scale: f64) -> Result<(), Error> {
    let title = "Ångström gjy";
    for case in [
        "selectable",
        "link",
        "button",
        "inline",
        "chip",
        "toggle",
        "checkbox",
        "checked",
        "segments",
        "middle",
        "minimum",
        "maximum",
        "range",
        "knob",
        "pressed",
        "horizontal",
        "vertical",
        "fader",
        "text-field",
        "crumb",
    ] {
        let height = if matches!(case, "vertical" | "fader" | "maximum" | "knob") {
            260.
        } else {
            64.
        };
        let mut ui = runtime(mode, density, scale, 240., height)?;
        // Keep the parameter host alive until the focused frame has been rendered.
        let _level_host;
        let child = match case {
            "selectable" => SelectableText::new(title).key("target"),
            "link" => Link::new(title, |_| Ok(())).key("target"),
            "button" => Button::new(title, |_| Ok(())).key("target"),
            "inline" => InlineText::new(ui.signal(title.to_owned())).key("target"),
            "chip" => Chip::removable(title, |_| Ok(())).key("target"),
            "toggle" => Toggle::new(ui.signal(false), title).key("target"),
            "checked" => Checkbox::new(ui.signal(true), "Step buttons").key("target"),
            "segments" => SegmentedControl::new(
                ui.signal(0_u8),
                [Choice::new(0, "Checkbox"), Choice::new(1, "Toggle")],
            )?
            .key("target"),
            "middle" => SegmentedControl::new(
                ui.signal(1_u8),
                [
                    Choice::new(0, "A"),
                    Choice::new(1, "B"),
                    Choice::new(2, "C"),
                ],
            )?
            .key("target"),
            "range" => pert_ui_extras::RangeSlider::new(
                &ui,
                ui.signal(pert_ui_extras::SliderRange::continuous(0., 1., 0., 1.)?),
                "Range",
            )?
            .key("target"),
            "pressed" => Button::new("Replace numeric values", |_| Ok(())).key("target"),
            "horizontal" | "vertical" | "fader" | "minimum" | "maximum" | "knob" => {
                let value = match case {
                    "minimum" => 0.,
                    "maximum" => 100.,
                    _ => 40.,
                };
                let (level, host) = ui.parameter(
                    ParameterId::new(1, 1, "level")?,
                    ParameterSpec::new("Level", 0., 100., value)?,
                )?;
                _level_host = host;
                if matches!(case, "horizontal" | "minimum") {
                    Slider::new(level).show_value(true).key("target")
                } else if matches!(case, "vertical" | "maximum") {
                    Slider::new(level)
                        .orientation(Orientation::Vertical)
                        .show_value(true)
                        .key("target")
                } else if case == "knob" {
                    pert_ui_extras::Knob::new(level)
                        .show_value(true)
                        .key("target")
                } else {
                    pert_ui_extras::Fader::new(level)
                        .show_value(true)
                        .key("target")
                }
            }
            "checkbox" => Checkbox::new(ui.signal(false), title).key("target"),
            "text-field" => TextField::new(ui.signal(title.to_owned())).key("target"),
            "crumb" => Breadcrumb::new(
                [
                    BreadcrumbSegment::new("parent", title),
                    BreadcrumbSegment::new("child", "More"),
                ],
                |_, _| Ok(()),
            )?
            .key("target"),
            _ => unreachable!(),
        };
        let root = ui.mount_tree(Column::new([child]).key("root"))?;
        ui.flush(ui.now())?;
        let target = ui.find(&root, &["target"])?.ok_or("missing target")?;
        let target = if case == "crumb" {
            ui.find(&target, &["parent"])?.ok_or("missing crumb")?
        } else {
            target
        };
        let before = ui.bounds(&target)?;
        ui.focus(&target)?;
        ui.flush(ui.now())?;
        if case == "pressed" {
            let at = before.ok_or("missing button bounds")?.center();
            ui.pointer_input(PointerEvent::new(
                at,
                PointerKind::Press(PointerButton::Primary),
            ))?;
            ui.flush(ui.now())?;
        }
        if ui.focused().as_ref() != Some(&target) {
            return Err(format!("focus refused for {case}").into());
        }
        let scene = ui.paint()?;
        let name = format!("{mode:?}-{density:?}-{scale}-{case}");
        let mut renderer = CpuRenderer::new();
        let image = renderer.render(&scene)?;
        save(&name, image.width(), image.height(), image.pixels())?;
        // Replay masks and the focus outline separately. Exclude
        // the fill of any shape combining its focus stroke with a surface.
        let mut masks = scene.clone();
        let endpoints = matches!(case, "minimum" | "maximum" | "range");
        masks.commands_mut().retain(|c| {
            matches!(c, DrawCommand::DrawMask { .. })
                || (endpoints
                    && matches!(
                        c,
                        DrawCommand::DrawShape {
                            fill: Some(_),
                            border: None,
                            ..
                        }
                    ))
        });
        let mut rings = scene.clone();
        // Reject the optional inner stroke before recoloring the outline.
        // Leave mask paint and coverage intact.
        let tag = Paint::Solid(Color::from_srgb8(255, 0, 0, 255));
        let palette = ui.theme().palette(mode)?;
        let [outline, contrast] = [ColorRole::FocusRing, ColorRole::FocusRingContrast]
            .map(|r| Paint::Solid(palette.color(r)));
        if rings.commands().iter().any(|cmd| {
            matches!(cmd,
            DrawCommand::DrawShape {border:Some(b), ..} if b.paint() == contrast)
        }) {
            return Err(format!("inner focus stroke in {name}").into());
        }
        rings.commands_mut().retain_mut(|c| match c {
            DrawCommand::DrawShape {
                fill,
                border: Some(b),
                ..
            } if outline == b.paint() => {
                *fill = None;
                *b = Border::new(b.width(), tag);
                true
            }
            _ => false,
        });
        let mut blank = scene;
        blank.commands_mut().clear();
        let background = renderer.render(&blank)?;
        if rings.commands().len() != 1 || masks.commands().is_empty() {
            return Err(format!("unexpected focus or text commands for {name}").into());
        }
        let mut contacts = Vec::new();
        for mask in masks.commands() {
            let mut isolated = blank.clone();
            isolated.commands_mut().push(*mask);
            let ink = renderer.render(&isolated)?;
            let mut bands = Vec::new();
            for border in rings.commands() {
                let mut isolated = blank.clone();
                isolated.commands_mut().push(*border);
                let frame = renderer.render(&isolated)?;
                let pixels = ink
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(frame.pixels().as_chunks::<4>().0.iter())
                    .zip(background.pixels().as_chunks::<4>().0.iter())
                    .filter(|((m, f), b)| m != b && f != b)
                    .count();
                bands.push(pixels);
            }
            contacts.push(bands);
        }
        let moved = before != ui.bounds(&target)?;
        println!("focus {name} contacts={contacts:?} moved={moved}");
        if moved || contacts.iter().flatten().any(|count| *count > 0) {
            return Err(format!("focus moved or touched ink in {name}").into());
        }
    }
    Ok(())
}

/// Identical text keeps font metrics constant across the two columns.
/// Measure the actual mask positions, since equal boxes can hide a mismatch.
pub(super) fn alignment(mode: ThemeMode, density: Density, scale: f64) -> Result<(), Error> {
    for case in [
        "row",
        "wrap",
        "stretch",
        "grid",
        "equal",
        "form",
        "wrapped-label",
        "multiline",
    ] {
        let mut ui = runtime(mode, density, scale, 720., 80.)?;
        let title = "Ångström gjy";
        let label = Label::new(if case == "multiline" {
            "Ångström gjy\nSecond line"
        } else {
            title
        })
        .key("label");
        let left = if case == "wrapped-label" {
            Container::new(label).key("wrapper")
        } else {
            label
        };
        let pair = [left, Button::new(title, |_| Ok(())).key("action")];
        let tracks = [Track::fixed(Length::from(160)); 2];
        let element = match case {
            "row" => Row::new(pair).key("root"),
            "wrap" => Wrap::new(pair).key("root"),
            "stretch" => Row::new(pair).align(Align::Stretch).key("root"),
            "equal" => Grid::equal(
                std::num::NonZeroU16::new(2).ok_or("column count")?,
                160,
                pair,
            )?
            .key("root"),
            "form" => Form::new(pair).key("root"),
            _ => Grid::new(tracks, pair)?.key("root"),
        };
        ui.mount_tree(element)?;
        ui.flush(ui.now())?;
        let scene = ui.paint()?;
        let masks: Vec<_> = scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::DrawMask { rect, .. } => Some(rect.values()),
                _ => None,
            })
            .collect();
        let name = format!("{mode:?}-{density:?}-{scale}-{case}");
        if case != "multiline" {
            let [left, right] = masks.as_slice() else {
                return Err(format!("{name}: expected two text masks, got {masks:?}").into());
            };
            if !matches!(case, "stretch" | "form")
                && f64::from((right[1] - left[1]).abs()) * scale > 1.
            {
                return Err(format!("captions differ by more than one pixel in {name}").into());
            }
            println!(
                "alignment {name} delta={} left={left:?} right={right:?}",
                right[1] - left[1]
            );
        }
        let image = CpuRenderer::new().render(&scene)?;
        save(&name, image.width(), image.height(), image.pixels())?;
    }
    Ok(())
}

/// Exercise natural row growth with the active body and monospace families.
/// Replaying the same masks without clipping detects lost ink, independently
/// of the fonts' advances or the number of shaped runs.
pub(super) fn font_flow(mode: ThemeMode, density: Density) -> Result<(), Error> {
    let mut ui = runtime(mode, density, 1.25, 800., 400.)?;
    let root = ui.mount_tree(
        Column::new([
            Row::new([
                Label::new("Ångström gjy and the long journey home through the forest")
                    .key("label")
                    .with_grow(1),
                Button::new("Edit", |_| Ok(())).key("edit"),
            ])
            .key("line"),
            Label::new("Next row").key("next"),
            #[cfg(feature = "system")]
            Label::new("Fallback: 世界 مرحبا").key("fallback"),
        ])
        .align(Align::Stretch)
        .key("root"),
    )?;
    let fonts = ui.fonts();
    let mut original = None;
    for family in ["body", "mono", "restored"] {
        match family {
            "mono" => {
                fonts.set_default(FontRole::Body, fonts.default_font(FontRole::Monospace)?)?
            }
            "restored" => fonts.reset_default(FontRole::Body)?,
            _ => {}
        }
        let mut wide = None;
        for width in [800., 250.] {
            ui.set_viewport(Viewport::new(width, 400., 1.25)?)?;
            ui.flush(ui.now())?;
            let bounds = |key| -> Result<Rect, Error> {
                let id = ui
                    .find_descendant(&root, key)?
                    .ok_or("missing flow child")?;
                Ok(ui.bounds(&id)?.ok_or("missing flow bounds")?)
            };
            let row = bounds("line")?;
            let label = bounds("label")?;
            let button = bounds("edit")?;
            let next = bounds("next")?;
            let name = format!("{mode:?}-{density:?}-flow-{family}-{width}");
            println!("{name} row={} label={}", row.height(), label.height());
            if row.height() < label.height()
                || next.y() < row.y() + row.height()
                || (label.center().y() - button.center().y()).abs() > 0.01
            {
                return Err(format!("overlap or misalignment in {name}").into());
            }
            if let Some(height) = wide {
                if row.height() <= height {
                    return Err(format!("row failed to grow in {name}").into());
                }
            } else {
                wide = Some(row.height());
            }
            let mut scene = ui.paint()?;
            let mut renderer = CpuRenderer::new();
            let image = renderer.render(&scene)?;
            for command in scene.commands_mut() {
                if let DrawCommand::DrawMask { clip, .. } = command {
                    *clip = None;
                }
            }
            if renderer.render(&scene)?.pixels() != image.pixels() {
                return Err(format!("clipped glyphs in {name}").into());
            }
            if width == 250. {
                save(&name, image.width(), image.height(), image.pixels())?;
                if family == "body" {
                    original = Some(image.pixels().to_vec());
                } else if family == "restored" && original.as_deref() != Some(image.pixels()) {
                    return Err(format!("body font failed to restore in {name}").into());
                }
            }
        }
    }
    Ok(())
}
