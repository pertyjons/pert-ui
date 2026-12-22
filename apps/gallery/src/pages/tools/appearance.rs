//! Palette, density, typography and icon editors.
mod diagrams;
use super::desk::{Edit, Follow, ThemeDesk, built_in, cell, own_color};
use super::paint_widgets::{Face, Tile};
use crate::GalleryError;
use crate::card::Beside;
use crate::gallery::{label, panel, wide_page};
use diagrams::Diagram;
use pert_ui::{
    Density, FontFamilyId, FontRole, OpaqueColor, Palette, ThemeMetrics, component::*, prelude::*,
};

/// Splits a role's name into words: `OnSurface` reads "Text on surface".
fn words(name: &str) -> String {
    let mut text = String::new();
    for letter in name.chars() {
        if letter.is_uppercase() && !text.is_empty() {
            text.push(' ');
            text.extend(letter.to_lowercase());
        } else {
            text.push(letter);
        }
    }
    text
}
pub(super) fn role_title(role: ColorRole) -> String {
    let name = words(&format!("{role:?}"));
    match name.strip_prefix("On ") {
        Some(rest) => format!("Text on {rest}"),
        None => name,
    }
}

const COLOR_SECTIONS: &[(&str, &[ColorRole])] = {
    use ColorRole::*;
    &[
        (
            "Accents",
            &[Primary, OnPrimary, Secondary, OnSecondary, Link, Highlight],
        ),
        (
            "Backgrounds & text",
            &[
                Background,
                Surface,
                OnSurface,
                SurfaceHover,
                SurfaceContainer,
                OnSurfaceContainer,
                Muted,
                TextSelection,
                OnTextSelection,
                Selection,
                SelectionFocused,
                OnSelection,
                Scrim,
                Shadow,
            ],
        ),
        ("Tooltips", &[Tooltip, OnTooltip, TooltipBorder]),
        (
            "Buttons & tabs",
            &[
                Button,
                OnButton,
                ButtonHover,
                ButtonPressed,
                OnButtonPressed,
                Tab,
                TabSelected,
                OnTab,
            ],
        ),
        (
            "Lines & handles",
            &[
                Outline,
                PanelBorder,
                Divider,
                FocusRing,
                FocusRingContrast,
                ResizeHandle,
                ResizeHandleHover,
                ScrollbarThumb,
                ScrollbarThumbHover,
            ],
        ),
        (
            "Status",
            &[
                Error, OnError, Warning, OnWarning, Info, OnInfo, Success, OnSuccess,
            ],
        ),
        (
            "Tinted containers",
            &[
                PrimaryContainer,
                OnPrimaryContainer,
                SecondaryContainer,
                OnSecondaryContainer,
                ErrorContainer,
                OnErrorContainer,
                WarningContainer,
                OnWarningContainer,
                InfoContainer,
                OnInfoContainer,
                SuccessContainer,
                OnSuccessContainer,
            ],
        ),
    ]
};

/// The fill a text color is read on, when its name says so.
fn read_on(role: ColorRole) -> Option<ColorRole> {
    let name = format!("{role:?}");
    let fill = name.strip_prefix("On")?;
    ColorRole::ALL
        .iter()
        .copied()
        .find(|candidate| format!("{candidate:?}") == fill)
}
/// The text color read on a fill.
pub(super) fn text_on(role: ColorRole) -> Option<ColorRole> {
    ColorRole::ALL
        .iter()
        .copied()
        .find(|candidate| read_on(*candidate) == Some(role))
}
fn contrast(role: ColorRole, palette: &Palette) -> String {
    let (ink, fill) = match (read_on(role), text_on(role)) {
        (Some(fill), _) => (role, fill),
        (None, Some(ink)) => (ink, role),
        (None, None) => return String::new(),
    };
    let opaque = |role| OpaqueColor::try_from(palette.color(role));
    let (Ok(text), Ok(backdrop)) = (opaque(ink), opaque(fill)) else {
        return "Contrast depends on what shows through.".to_owned();
    };
    let ratio = text.contrast_ratio(backdrop);
    let verdict = if ratio >= 4.5 {
        "easy to read"
    } else if ratio >= 3. {
        "only for large text, aim for 4.5:1"
    } else {
        "hard to read, aim for 4.5:1"
    };
    let other = role_title(if role == ink { fill } else { ink }).to_lowercase();
    format!("Contrast with {other}: {ratio:.1}:1, {verdict}.")
}

fn detail(key: &str, text: impl Into<pert_ui::TextSource>) -> Element {
    Label::new(text).style(TextStyle::Caption).key(key)
}

pub(crate) fn palette(ui: &Runtime, desk: &ThemeDesk) -> Result<Element, GalleryError> {
    let theme = desk.theme();
    let selected = ui.signal(ColorRole::Primary);
    let draft = ui.signal(theme.palette(theme.mode()?)?.color(ColorRole::Primary));
    let palette = theme.palette_binding()?;
    let mut lists = Vec::new();
    let listed: Vec<_> = COLOR_SECTIONS
        .iter()
        .flat_map(|(_, roles)| *roles)
        .collect();
    let rest: Vec<_> = ColorRole::ALL
        .iter()
        .copied()
        .filter(|role| !listed.contains(&role))
        .collect();
    let others = (!rest.is_empty()).then_some(("Other", &rest[..]));
    let halves = [Track::weighted(1.)?, Track::weighted(1.)?];
    for (title, roles) in COLOR_SECTIONS.iter().copied().chain(others) {
        let mut tiles = Vec::new();
        for &role in roles {
            let chosen = selected.clone();
            let changed = ReadSignal::combine(
                (&palette, &theme.mode_binding()?),
                move |(palette, mode)| palette.color(role) != built_in(*mode).color(role),
            )?;
            tiles.push(
                Tile::new(
                    Face::Color(role),
                    role_title(role),
                    Size::from([112, 34]),
                    palette.clone(),
                    move |_| chosen.set(role),
                )
                .captioned()
                .chosen(selected.map(move |selected| *selected == role)?)
                .marked(changed)
                .key(format!("{role:?}")),
            );
        }
        lists.push(Section::new(
            title,
            title,
            Container::new(Grid::new(halves, tiles)?.key("colors"))
                .padding(MetricRole::ItemGap)
                .key("color-section"),
        ));
    }
    let first = COLOR_SECTIONS[0].0;
    let lists = Accordion::new(lists)
        .mode(ExpandMode::Single)
        .expanded([first])
        .persist(false);
    let title = selected.map(|role| role_title(*role))?;
    let state = ReadSignal::combine(
        (&selected, &palette, &theme.mode_binding()?),
        |(role, palette, mode)| {
            // A color set to what it was is still set, and follows nothing.
            let own = own_color(*palette, *role).is_some();
            let changed = palette.color(*role) != built_in(*mode).color(*role);
            match (role.follows(), own, changed) {
                (Some(source), false, _) => format!(
                    "Follows {} until you change it.",
                    role_title(source).to_lowercase()
                ),
                (Some(source), true, false) => format!(
                    "Set to the built-in color. Restore it to follow {} again.",
                    role_title(source).to_lowercase()
                ),
                (None, _, false) => "The built-in color.".to_owned(),
                (_, _, true) => "Changed from the built-in color.".to_owned(),
            }
        },
    )?;
    let ratio = ReadSignal::combine((&selected, &palette), |(role, palette)| {
        contrast(*role, palette)
    })?;
    // A picker for each role of each mode: what was typed for one color and
    // not saved does not stay for the next one, even when their colors are
    // equal. `Follow` below writes it together with the color, so a new
    // picker never starts from the previous role's.
    let edited = ui.signal((selected.get()?, theme.mode()?));
    let picker = {
        let (desk, draft) = (desk.clone(), draft.clone());
        Dynamic::new(&edited, move |_, &(role, mode)| {
            let desk = desk.clone();
            ColorPicker::new(&draft)
                .alpha(true)
                .name("Role color")
                .on_change(move |cx, color| {
                    desk.edit(
                        cx.now(),
                        Edit::Commit(format!("color {mode:?} {role:?}")),
                        |theme| theme.set_color(mode, role, color).map(|_| ()),
                    )
                })
                .key(format!("{mode:?}-{role:?}"))
        })
    };
    let restore = {
        let (desk, selected) = (desk.clone(), selected.clone());
        Button::new("Restore this color", move |cx| {
            let role = selected.get()?;
            let mode = desk.theme().mode()?;
            desk.edit(cx.now(), Edit::Once, |theme| {
                let palette = theme.palette(mode)?.with_default_color(role);
                theme.set_palette(mode, palette).map(|_| ())
            })
        })
        .leading_icon(Icon::Refresh)
    };
    let current = ReadSignal::combine(
        (&selected, &theme.mode_binding()?, &palette),
        |(role, mode, palette)| (*role, *mode, palette.color(*role)),
    )?;
    let editor = Group::titled(
        "Edit color",
        Column::new([
            Label::new(title)
                .style(TextStyle::Heading)
                .key("editing-color"),
            detail("color-state", state),
            detail("color-contrast", ratio),
            picker.key("edit-rgba").structural(),
            Wrap::new([restore.key("restore-color")]).key("color-row"),
        ])
        .align(Align::Stretch)
        .key("content"),
    )
    .key("color-editor");
    let shown = draft.clone();
    let editor = Follow::new(current, editor, move |_, &(role, mode, color)| {
        shown.set_changed(color)?;
        edited.set_changed((role, mode)).map(|_| ())
    });
    let columns = Beside::new(
        lists.key("color-grid"),
        520.,
        Container::new(editor.key("color-detail").structural())
            .size_limits(SizeLimits::new(
                Size::ZERO,
                Constraints::new(Some(480.), None)?,
            )?)
            .key("color-panel")
            .structural(),
        360.,
    );
    Ok(wide_page([
        desk.toolbar(ui)?,
        columns.key("palette-columns").structural(),
    ]))
}

const METRIC_SECTIONS: &[(&str, Diagram, &[MetricRole])] = {
    use MetricRole::*;
    &[
        (
            "Corners & lines",
            Diagram::Corners,
            &[CornerRadius, BorderWidth, FocusWidth],
        ),
        (
            "Text sizes",
            Diagram::Text,
            &[BodySize, HeadingSize, CaptionSize, MicroSize, MonospaceSize],
        ),
        (
            "Spacing",
            Diagram::Spacing,
            &[ItemGap, SectionGap, GroupPadding, ContentMargin, IconGap],
        ),
        (
            "Buttons & fields",
            Diagram::Controls,
            &[
                ControlHeight,
                ControlWidth,
                ControlPaddingX,
                ControlPaddingY,
                IconSize,
            ],
        ),
        (
            "Tabs & dividers",
            Diagram::Tabs,
            &[TabHeight, TabGap, ResizeWidth],
        ),
        (
            "Tooltips",
            Diagram::Tooltip,
            &[TooltipPadding, TooltipGap, TooltipMaxWidth],
        ),
        (
            "Scrollbars",
            Diagram::Scrollbar,
            &[ScrollbarLane, ScrollbarThumb, ScrollbarMinimumThumb],
        ),
        (
            "Meters & pickers",
            Diagram::Meters,
            &[
                MeterThickness,
                ProgressHeight,
                ColorAreaSize,
                ColorStripThickness,
            ],
        ),
    ]
};

pub(crate) fn metrics(ui: &Runtime, desk: &ThemeDesk) -> Result<Element, GalleryError> {
    let theme = desk.theme();
    let active = theme.metrics_binding()?;
    let current = theme.metrics(theme.density()?)?;
    let listed: Vec<_> = METRIC_SECTIONS
        .iter()
        .flat_map(|(_, _, roles)| *roles)
        .collect();
    let rest: Vec<_> = MetricRole::ALL
        .iter()
        .copied()
        .filter(|role| !listed.contains(&role))
        .collect();
    let others = (!rest.is_empty()).then_some(("Other", None, &rest[..]));
    let mut values = Vec::new();
    let mut sections = Vec::new();
    let groups = METRIC_SECTIONS
        .iter()
        .map(|&(title, diagram, roles)| (title, Some(diagram), roles));
    for (title, diagram, roles) in groups.chain(others) {
        let mut rows = Vec::new();
        for &role in roles {
            let value = ui.signal(f64::from(current.metric(role)));
            values.push((role, value.clone()));
            let set = {
                let desk = desk.clone();
                let value = value.clone();
                move |cx: &EventContext, step: Edit, px: f32| {
                    let density = desk.theme().density()?;
                    let current = desk.theme().metrics(density)?;
                    let changed = Length::new(px).and_then(|px| current.with_metric(role, px));
                    match changed {
                        Ok(changed) => desk.edit(cx.now(), step, |theme| {
                            theme.set_metrics(density, changed).map(|_| ())
                        }),
                        Err(reason) => {
                            desk.say(format!("{}: {reason}.", words(&format!("{role:?}"))))?;
                            value.set(f64::from(current.metric(role)))
                        }
                    }
                }
            };
            let restore = set.clone();
            let changed = ReadSignal::combine(
                (&active, &theme.density_binding()?),
                move |(metrics, density)| {
                    metrics.metric(role) != ThemeMetrics::for_density(*density).metric(role)
                },
            )?;
            let density = desk.clone();
            let context = desk.clone();
            let name = words(&format!("{role:?}"));
            rows.push(
                Row::new([
                    label("name", name.clone()).with_grow(1),
                    InlineDecimal::new(&value)
                        .unit("px")
                        .range(0., 512.)?
                        .step(1.)?
                        .stepper(true)
                        .on_save(move |cx, px| {
                            set(
                                cx,
                                Edit::Step(format!(
                                    "metric {:?} {role:?}",
                                    context.theme().density()?
                                )),
                                px as f32,
                            )
                        })
                        .key(format!("edit-{role:?}"))
                        .with_label(name.clone()),
                    Button::icon(
                        Icon::Refresh,
                        format!("Restore {}", name.to_lowercase()),
                        move |cx| {
                            let density = density.theme().density()?;
                            let px = ThemeMetrics::for_density(density).metric(role);
                            restore(cx, Edit::Once, px)
                        },
                    )
                    .frameless()
                    .enabled(changed)
                    .key(format!("restore-{role:?}")),
                ])
                .align(Align::Center)
                .key(format!("{role:?}")),
            );
        }
        sections.push(panel(
            title,
            title,
            diagram
                .into_iter()
                .map(|sample| sample.key("diagram"))
                .chain([Column::new(rows).align(Align::Stretch).key("measurements")]),
        ));
    }
    let density = ui.signal(theme.density()?);
    let shown = density.clone();
    let (chosen, merges) = (desk.clone(), desk.clone());
    let switch = SegmentedControl::new(
        &density,
        [Density::Compact, Density::Standard, Density::Comfortable]
            .map(|density| Choice::new(density, format!("{density:?}"))),
    )?
    .on_change(move |_, density| chosen.theme().set_density(*density).map(|_| ()));
    let switch = Follow::new(
        theme.density_binding()?,
        switch.key("density").with_label("Density"),
        move |_, density| {
            merges.end_merge();
            shown.set_changed(*density).map(|_| ())
        },
    );
    let reset = {
        let desk = desk.clone();
        Button::new("Restore this density", move |cx| {
            let density = desk.theme().density()?;
            desk.edit(cx.now(), Edit::Once, |theme| {
                theme
                    .set_metrics(density, ThemeMetrics::for_density(density))
                    .map(|_| ())
            })
        })
        .leading_icon(Icon::Refresh)
    };
    let fields = Follow::new(
        active,
        Form::new(sections).key("metric-grid"),
        move |_, metrics| {
            for (role, value) in &values {
                value.set_changed(f64::from(metrics.metric(*role)))?;
            }
            Ok(())
        },
    );
    Ok(wide_page([
        desk.toolbar(ui)?,
        panel(
            "density-choice",
            "Density",
            [switch.key("density-switch"), reset.key("restore-density")],
        ),
        fields.key("measurement-editor"),
    ]))
}

/// The typefaces a role can use here: the bundled ones, or its own default.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Typeface {
    Default,
    Sans,
    Mono,
    /// A font chosen on another page.
    Other,
}

/// Keeps the selectors equal to the default fonts, which other pages change too,
/// by subscribing directly to [`pert_ui::FontManager::default_font_binding`].
struct FollowFonts {
    faces: Vec<(
        ReadSignal<Option<FontFamilyId>>,
        FontFamilyId,
        Signal<Typeface>,
    )>,
    sans: FontFamilyId,
    mono: FontFamilyId,
    seen: Vec<Option<FontFamilyId>>,
    notifier: Option<Notifier>,
    content: Option<Element>,
}
impl Component for FollowFonts {
    fn take_children(&mut self) -> Vec<Element> {
        self.content.take().into_iter().collect()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let notifier = self.notifier.get_or_insert_with(|| cx.notifier());
        let now: Vec<Option<FontFamilyId>> = self
            .faces
            .iter()
            .map(|(binding, ..)| cx.read_paint(binding))
            .collect::<Result<_, _>>()?;
        if self.seen != now {
            self.seen = now;
            notifier.request();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        for (binding, default, face) in &self.faces {
            let font = binding.get()?;
            let shows = |face| match face {
                Typeface::Default => font.as_ref() == Some(default),
                Typeface::Sans => font.as_ref() == Some(&self.sans),
                Typeface::Mono => font.as_ref() == Some(&self.mono),
                Typeface::Other => false,
            };
            // A font that has two names keeps the one chosen here.
            if !shows(face.get()?) {
                let found = [Typeface::Default, Typeface::Sans, Typeface::Mono]
                    .into_iter()
                    .find(|face| shows(*face));
                face.set_changed(found.unwrap_or(Typeface::Other))?;
            }
        }
        Ok(())
    }
}

/// Names from the optional Material Icons Outlined pack catalog.
fn material_names() -> impl Iterator<Item = &'static str> {
    pert_ui_material_icons::MaterialIcons::names()
}

fn material_browser(
    ui: &Runtime,
    material_icons: &pert_ui_material_icons::MaterialIcons,
    draft: &Signal<String>,
) -> Result<Element, RuntimeError> {
    let material_icons = material_icons.clone();
    let source = DataSource::new(material_names().collect::<Vec<_>>())
        .search_text(|name| name.to_string())
        .list_rows(
            |name| name.to_string(),
            move |name| {
                let text = match material_icons.icon(name) {
                    Ok(glyph) => RichText::new().icon(glyph).gap().text(*name),
                    Err(error) => RichText::from(format!("{name} · {error}")),
                };
                Label::new(text).overflow(TextOverflow::Ellipsis)
            },
        );
    let selection = ListSelection::new(ui, SelectionMode::Single);
    let filter = ListFilter::new(ui, ui.signal(source))?.selection(selection.clone());
    let counts = filter.counts().map(|counts| match counts.shown {
        0 => "No matches. Try a shorter name.".to_owned(),
        n => format!("{n} of {} Material icons", counts.total),
    })?;
    let choose = {
        let draft = draft.clone();
        move |_: &mut EventContext, key: &str| draft.set_changed(key.to_owned()).map(|_| ())
    };
    let pick = choose.clone();
    let list = VirtualList::new(filter.items(), 32.)?
        .selection(selection)
        .on_selection_change(move |cx, change| {
            if let Some(key) = &change.active {
                pick(cx, key)?;
            }
            Ok(())
        })
        .on_row_press(choose.clone())
        .on_activate(choose);
    let browser = CollectionFilter::new(
        ui,
        filter,
        list.key("material-list").with_label("Material icons"),
    )
    .name("Search Material icons")
    .placeholder("Search icons, e.g. folder");
    Ok(Column::new([
        crate::gallery::stage("material-stage", 194, browser.key("material-filter")),
        detail("material-count", counts),
    ])
    .align(Align::Stretch)
    .key("material-browser"))
}

pub(crate) fn typography(
    ui: &Runtime,
    status: &Signal<String>,
    material_icons: &pert_ui_material_icons::MaterialIcons,
) -> Result<Element, GalleryError> {
    let fonts = ui.fonts();
    let sans = fonts.default_font(FontRole::Body)?;
    let mono = fonts.default_font(FontRole::Monospace)?;
    let mut rows = Vec::new();
    let mut faces = Vec::new();
    for (role, style) in [
        (FontRole::Body, TextStyle::Body),
        (FontRole::Heading, TextStyle::Heading),
        (FontRole::Monospace, TextStyle::Monospace),
    ] {
        let face = ui.signal(Typeface::Default);
        faces.push((
            fonts.default_font_binding(role)?,
            fonts.default_font(role)?,
            face.clone(),
        ));
        let (fonts, sans, mono) = (fonts.clone(), sans.clone(), mono.clone());
        let title = format!("{role:?}");
        let choice = Select::new(
            ui,
            face,
            [
                Choice::new(Typeface::Default, "Theme default"),
                Choice::new(Typeface::Sans, "Body default"),
                Choice::new(Typeface::Mono, "Monospace default"),
                // What another page chose.
                Choice::new(Typeface::Other, "Another font").disabled(),
            ],
        )?
        .on_change(move |_, face| match face {
            Typeface::Default => fonts.reset_default(role),
            Typeface::Sans => fonts.set_default(role, sans.clone()),
            Typeface::Mono => fonts.set_default(role, mono.clone()),
            Typeface::Other => Ok(()),
        });
        rows.push(
            Wrap::new([
                cell("name", 96, label("text", title.clone())),
                cell(
                    "font",
                    180,
                    choice
                        .key(format!("{title}-font"))
                        .with_label(format!("{title} typeface")),
                ),
                Label::new("The quick brown fox, 0123456789")
                    .style(style)
                    .key("sample"),
            ])
            .key(title),
        );
    }
    let icon = ui.signal(Icon::Settings);
    let name = ui.signal("settings".to_owned());
    let palette = ui.theme().palette_binding()?;
    let mut glyphs = Vec::new();
    for &role in Icon::ALL {
        let set = icon.clone();
        glyphs.push(
            Tile::new(
                Face::Icon(role),
                words(&format!("{role:?}")),
                Size::from([102, 52]),
                palette.clone(),
                move |_| set.set(role),
            )
            .captioned()
            .chosen(icon.map(move |chosen| *chosen == role)?)
            .key(format!("choose-{role:?}")),
        );
    }
    let browser = material_browser(ui, material_icons, &name)?;
    let apply = {
        let (icon, name, status, icons, material_icons) = (
            icon.clone(),
            name.clone(),
            status.clone(),
            ui.icons(),
            material_icons.clone(),
        );
        Button::new("Use this glyph", move |_| {
            let role = icon.get()?;
            match material_icons.icon(name.get()?.trim()) {
                Ok(glyph) => {
                    icons.set(role, glyph)?;
                    status.set(format!("Updated {role:?}."))
                }
                Err(error) => status.set(error.to_string()),
            }
        })
    };
    let reset = {
        let icons = ui.icons();
        let (icon, status) = (icon.clone(), status.clone());
        Button::new("Restore glyph", move |_| {
            let role = icon.get()?;
            icons.reset(role)?;
            status.set(format!("Restored {role:?}."))
        })
        .leading_icon(Icon::Refresh)
    };
    let preview_icons = material_icons.clone();
    let preview = name.map(move |name| match preview_icons.icon(name.trim()) {
        Ok(glyph) => RichText::new().icon(glyph).gap().text("Preview"),
        Err(_) => RichText::from("No Material icon has this name.".to_owned()),
    })?;
    let chosen = icon.map(|role| {
        RichText::new()
            .text("Glyph for ")
            .icon(*role)
            .gap()
            .text(words(&format!("{role:?}")))
    })?;
    Ok(wide_page([
        panel(
            "icon-role-editor",
            "Icon glyphs",
            [
                detail(
                    "icon-help",
                    "Choose a role. Select a search result or type an exact name, then press Use this glyph.",
                ),
                Beside::new(
                    crate::gallery::stage(
                        "roles-stage",
                        396,
                        ScrollArea::new(Wrap::new(glyphs).key("icon-roles"))
                            .key("role-scroll")
                            .with_label("Icon roles"),
                    ),
                    472.,
                    Column::new([
                        Label::new(chosen)
                            .style(TextStyle::Heading)
                            .key("icon-sample"),
                        browser,
                        Field::new(TextField::new(name).key("name"))
                            .label("Material icon name")
                            .key("glyph-name"),
                        Label::new(preview)
                            .style(TextStyle::Heading)
                            .key("glyph-preview"),
                        Wrap::new([apply.key("apply-glyph"), reset.key("reset-glyph")])
                            .key("glyph-actions"),
                    ])
                    .align(Align::Stretch)
                    .key("glyph-editor"),
                    330.,
                )
                .key("glyph-columns"),
            ],
        ),
        panel(
            "typefaces",
            "Typefaces",
            [FollowFonts {
                faces,
                sans,
                mono,
                seen: Vec::new(),
                notifier: None,
                content: Some(Column::new(rows).key("rows").structural()),
            }
            .key("font-rows")],
        ),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_measurement_repaints_its_own_diagram() {
        for &(_, diagram, roles) in METRIC_SECTIONS {
            let mut ui = crate::noto_runtime();
            ui.set_viewport(pert_ui::Viewport::new(360., 120., 1.).unwrap())
                .unwrap();
            ui.mount_tree(diagram.key("diagram")).unwrap();
            let theme = ui.theme();
            let density = theme.density().unwrap();
            let defaults = theme.metrics(density).unwrap();
            let render = |ui: &mut Runtime| {
                ui.flush(ui.now()).unwrap();
                pert_ui::cpu::CpuRenderer::new()
                    .render(&ui.paint().unwrap())
                    .unwrap()
            };
            let baseline = render(&mut ui);
            for &role in roles {
                let changed = defaults
                    .with_metric(role, Length::new(defaults.metric(role) + 3.).unwrap())
                    .unwrap();
                theme.set_metrics(density, changed).unwrap();
                assert!(render(&mut ui).pixels() != baseline.pixels(), "{role:?}");
                theme.set_metrics(density, defaults).unwrap();
                assert!(render(&mut ui).pixels() == baseline.pixels(), "{role:?}");
            }
            assert!(ui.next_deadline().is_none());
        }
    }

    #[test]
    fn metric_diagrams_paint_at_the_editor_limits() {
        for &(_, diagram, roles) in METRIC_SECTIONS {
            let mut ui = crate::noto_runtime();
            ui.set_viewport(pert_ui::Viewport::new(204., 120., 1.25).unwrap())
                .unwrap();
            ui.mount_tree(diagram.key("diagram")).unwrap();
            let theme = ui.theme();
            for density in [Density::Compact, Density::Standard, Density::Comfortable] {
                theme.set_density(density).unwrap();
                ui.flush(ui.now()).unwrap();
                ui.paint().unwrap();
            }
            let density = theme.density().unwrap();
            let defaults = theme.metrics(density).unwrap();
            for &role in roles {
                for px in [0., 1., 512.] {
                    if let Ok(changed) = defaults.with_metric(role, Length::new(px).unwrap()) {
                        theme.set_metrics(density, changed).unwrap();
                        ui.flush(ui.now()).unwrap();
                        ui.paint().unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn material_names_are_unique_and_resolve_in_the_icon_pack() {
        let ui = crate::noto_runtime();
        let material_icons = pert_ui_material_icons::MaterialIcons::register(&ui.fonts()).unwrap();
        let mut keys = std::collections::BTreeSet::new();
        for name in material_names() {
            assert!(keys.insert(name), "{name}");
            assert!(material_icons.icon(name).is_ok(), "{name}");
        }
        assert!(keys.contains("folder_open"));
    }

    #[test]
    fn every_role_is_listed_once() {
        for &role in ColorRole::ALL {
            let count = COLOR_SECTIONS
                .iter()
                .flat_map(|(_, roles)| *roles)
                .filter(|listed| **listed == role)
                .count();
            assert_eq!(count, 1, "{role:?}");
        }
        for &role in MetricRole::ALL {
            let count = METRIC_SECTIONS
                .iter()
                .flat_map(|(_, _, roles)| *roles)
                .filter(|listed| **listed == role)
                .count();
            assert_eq!(count, 1, "{role:?}");
        }
    }
    #[test]
    fn roles_read_as_words_and_pair_text_with_its_fill() {
        assert_eq!(
            role_title(ColorRole::OnButtonPressed),
            "Text on button pressed"
        );
        assert_eq!(read_on(ColorRole::OnPrimary), Some(ColorRole::Primary));
        assert_eq!(text_on(ColorRole::Button), Some(ColorRole::OnButton));
        assert_eq!(contrast(ColorRole::Divider, &Palette::dark()), "");
        assert!(contrast(ColorRole::OnSurface, &Palette::dark()).contains("easy to read"));
    }
}
