//! Per-role palette, density, typography and icon editors.
use crate::gallery::{label, page, section};
use pert_ui::Dialog;
use pert_ui::DialogController;
use pert_ui::prelude::*;
use pert_ui::{AppError, Density, FontRole, ThemeMetrics, ThemeMode};

fn mode_controls(ui: &Runtime) -> Result<Element, RuntimeError> {
    let theme = ui.theme();
    let mode = theme
        .mode_binding()?
        .map(|mode| format!("Editing the {mode:?} palette"))?;
    let buttons = [
        ("dark-palette", "Dark", ThemeMode::Dark),
        ("light-palette", "Light", ThemeMode::Light),
    ]
    .map(|(key, title, mode)| {
        let theme = theme.clone();
        Button::new(title, move |_| theme.set_mode(mode).map(|_| ())).key(key)
    });
    Ok(Element::new(
        "palette-mode",
        Wrap::new(std::iter::once(label("active-mode", mode)).chain(buttons)),
    ))
}

pub(crate) fn palette(ui: &Runtime) -> Result<Element, AppError> {
    let theme = ui.theme();
    let target = ui.signal((theme.mode()?, ColorRole::Primary));
    let draft = ui.signal(theme.palette(theme.mode()?)?.color(ColorRole::Primary));
    let dialog = DialogController::new(ui);
    let palette = theme.palette_binding()?;
    let tiles = ColorRole::ALL
        .iter()
        .map(|&role| {
            let (theme, dialog, target, draft) =
                (theme.clone(), dialog.clone(), target.clone(), draft.clone());
            let title = format!("{role:?}");
            let color = palette.map(move |palette| palette.color(role))?;
            Ok(Element::new(
                title.clone(),
                Row::new([
                    ColorSwatch::bound(color.clone())
                        .name(title.clone())
                        .on_activate(move |_| {
                            let mode = theme.mode()?;
                            draft.set(theme.palette(mode)?.color(role))?;
                            target.set((mode, role))?;
                            dialog.take_outcome()?;
                            dialog.open()
                        })
                        .key("edit-color"),
                    Element::new(
                        "description",
                        Column::new([
                            label("role-name", title),
                            Element::new(
                                "hex",
                                Label::new(color.map(|c| c.to_hex())?).style(TextStyle::Caption),
                            ),
                        ]),
                    ),
                ])
                .gap(MetricRole::IconGap),
            ))
        })
        .collect::<Result<Vec<_>, RuntimeError>>()?;
    let title = target.map(|(mode, role)| format!("{mode:?} · {role:?}"))?;
    let restore = {
        let (theme, target, dialog) = (theme.clone(), target.clone(), dialog.clone());
        Button::new("Restore palette value", move |_| {
            let (mode, role) = target.get()?;
            theme.set_palette(mode, theme.palette(mode)?.with_default_color(role))?;
            dialog.accept().map(|_| ())
        })
        .key("restore-color")
    };
    let save = {
        let (draft, dialog) = (draft.clone(), dialog.clone());
        Button::new("Apply color", move |_| {
            let (mode, role) = target.get()?;
            theme.set_color(mode, role, draft.get()?)?;
            dialog.accept().map(|_| ())
        })
        .key("apply-color")
    };
    let cancel = dialog.clone();
    Ok(page([
        mode_controls(ui)?,
        Element::new(
            "color-editor",
            Dialog::new(
                dialog,
                Element::new("color-grid", Wrap::new(tiles)),
                Element::new(
                    "color-dialog",
                    Column::new([
                        label("editing-color", title),
                        Element::new(
                            "edit-rgba",
                            ColorPicker::new(draft).alpha(true).name("Role color"),
                        ),
                        Element::new(
                            "color-actions",
                            Wrap::new([
                                save,
                                restore,
                                Button::new("Cancel", move |_| cancel.cancel().map(|_| ()))
                                    .key("cancel-color"),
                            ]),
                        ),
                    ]),
                ),
            ),
        ),
    ]))
}

pub(crate) fn metrics(ui: &Runtime) -> Result<Element, AppError> {
    let theme = ui.theme();
    let active = theme.metrics_binding()?;
    let dialog = DialogController::new(ui);
    let target = ui.signal((theme.density()?, MetricRole::CornerRadius));
    let draft = ui.signal(4_f64);
    let error = ui.signal(String::new());
    let mut rows = Vec::new();
    for &role in MetricRole::ALL {
        let title = active.map(move |values| format!("{role:?}   {} px", values.metric(role)))?;
        let (theme, draft, target, dialog) =
            (theme.clone(), draft.clone(), target.clone(), dialog.clone());
        let error = error.clone();
        rows.push(
            Button::new(title, move |_| {
                error.set(String::new())?;
                let density = theme.density()?;
                draft.set(f64::from(theme.metrics(density)?.metric(role)))?;
                target.set((density, role))?;
                dialog.take_outcome()?;
                dialog.open()
            })
            .key(format!("edit-{role:?}")),
        );
    }
    let profiles = [Density::Compact, Density::Standard, Density::Comfortable].map(|density| {
        let theme = theme.clone();
        let title = format!("{density:?}");
        Button::new(title.clone(), move |_| {
            theme.set_density(density).map(|_| ())
        })
        .key(title)
    });
    let title = target.map(|(density, role)| format!("{density:?} · {role:?}"))?;
    let actions = [
        ("apply-metric", "Apply value", false),
        ("restore-metric", "Restore default", true),
    ]
    .map(|(key, title, restore)| {
        let (theme, draft, target, dialog) =
            (theme.clone(), draft.clone(), target.clone(), dialog.clone());
        let error = error.clone();
        Button::new(title, move |_| {
            let (density, role) = target.get()?;
            let px = if restore {
                ThemeMetrics::for_density(density).metric(role)
            } else {
                draft.get()? as f32
            };
            let current = theme.metrics(density)?;
            let values = match Length::new(px).and_then(|value| current.with_metric(role, value)) {
                Ok(values) => values,
                Err(reason) => return error.set(format!("Invalid value for {role:?}: {reason}")),
            };
            theme.set_metrics(density, values)?;
            dialog.accept().map(|_| ())
        })
        .key(key)
    });
    let cancel = dialog.clone();
    Ok(page([
        label(
            "active-density",
            theme
                .density_binding()?
                .map(|d| format!("Editing the {d:?} density"))?,
        ),
        Element::new("profiles", Wrap::new(profiles)),
        Element::new(
            "measurement-editor",
            Dialog::new(
                dialog,
                Element::new("metric-grid", Wrap::new(rows)),
                Element::new(
                    "metric-dialog",
                    Column::new([
                        label("editing-metric", title),
                        label("metric-error", error.read_only()),
                        Element::new(
                            "edit-pixels",
                            InlineDecimal::new(draft)
                                .label("Logical pixels")
                                .stepper(true),
                        ),
                        Element::new(
                            "metric-actions",
                            Wrap::new(
                                actions.into_iter().chain([Button::new("Cancel", move |_| {
                                    cancel.cancel().map(|_| ())
                                })
                                .key("cancel-metric")]),
                            ),
                        ),
                    ]),
                ),
            ),
        ),
    ]))
}

pub(crate) fn typography(ui: &Runtime, status: &Signal<String>) -> Result<Element, AppError> {
    let fonts = ui.fonts();
    let sans = fonts.default_font(FontRole::Body)?;
    let mono = fonts.default_font(FontRole::Monospace)?;
    let mut rows = Vec::new();
    for (role, style) in [
        (FontRole::Body, TextStyle::Body),
        (FontRole::Heading, TextStyle::Heading),
        (FontRole::Monospace, TextStyle::Monospace),
    ] {
        let title = format!("{role:?}");
        let actions = [
            ("sans", "Noto Sans", Some(sans.clone())),
            ("mono", "Noto Sans Mono", Some(mono.clone())),
            ("reset", "Restore default", None),
        ]
        .map(|(key, name, font)| {
            let fonts = fonts.clone();
            Button::new(name, move |_| match &font {
                Some(font) => fonts.set_default(role, font.clone()),
                None => fonts.reset_default(role),
            })
            .key(key)
        });
        rows.push(section(
            &title,
            &title,
            [
                Element::new("sample", Label::new("Aa Bb 0123").style(style)),
                Element::new("font-choices", Column::new(actions)),
            ],
        ));
    }
    let icon = ui.signal(Icon::Settings);
    let name = ui.signal("settings".to_owned());
    let apply = {
        let (icon, name, status, icons) = (icon.clone(), name.clone(), status.clone(), ui.icons());
        Button::new("Apply glyph", move |_| {
            let role = icon.get()?;
            match fonts.material_icon(name.get()?.trim()) {
                Ok(glyph) => {
                    icons.set(role, glyph)?;
                    status.set(format!("Updated {role:?}."))
                }
                Err(error) => status.set(error.to_string()),
            }
        })
        .key("apply-glyph")
    };
    let reset = {
        let icons = ui.icons();
        let icon = icon.clone();
        Button::new("Restore glyph", move |_| icons.reset(icon.get()?)).key("reset-glyph")
    };
    rows.push(section(
        "icon-role-editor",
        "Icon glyphs",
        [
            Element::new(
                "icon-role",
                InlineSelect::new(
                    ui,
                    &icon,
                    Icon::ALL
                        .iter()
                        .map(|&role| Choice::new(role, format!("{role:?}"))),
                )?
                .label("Role"),
            ),
            Element::new(
                "glyph-name",
                Field::new(TextField::new(name).key("name")).label("Material icon name"),
            ),
            Element::new("glyph-actions", Column::new([apply, reset])),
            Element::new(
                "icon-sample",
                Label::new(
                    icon.map(|role| RichText::new().icon(*role).gap().text(format!("{role:?}")))?,
                ),
            ),
        ],
    ));
    Ok(page(rows))
}
