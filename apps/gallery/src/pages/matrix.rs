//! Side-by-side control matrix across states, densities and narrow widths.
use crate::gallery::{intro, label, section, wide_page};
use pert_ui::Density;
use pert_ui::parameter::*;
use pert_ui::prelude::*;

pub(crate) fn control_matrix(ui: &mut Runtime) -> Result<Element, AppError> {
    let theme = ui.theme();
    let mode_binding = theme.mode_binding()?;
    let density_binding = theme.density_binding()?;
    let status = ReadSignal::combine((&mode_binding, &density_binding), |(mode, density)| {
        format!("{mode:?} theme · {density:?} density")
    })?;

    let mode_button = |key: &str, name: &str, target: ThemeMode| {
        let theme = theme.clone();
        Button::new(name, move |_| {
            theme.set_mode(target)?;
            Ok(())
        })
        .key(key)
    };
    let density_button = |key: &str, name: &str, target: Density| {
        let theme = theme.clone();
        Button::new(name, move |_| {
            theme.set_density(target)?;
            Ok(())
        })
        .key(key)
    };
    let switcher = Wrap::new([
        mode_button("matrix-dark-mode", "Dark", ThemeMode::Dark),
        mode_button("matrix-light-mode", "Light", ThemeMode::Light),
        density_button("matrix-compact", "Compact", Density::Compact),
        density_button("matrix-standard", "Standard", Density::Standard),
        density_button("matrix-comfortable", "Comfortable", Density::Comfortable),
        label("matrix-status", status),
    ])
    .gap(MetricRole::ItemGap)
    .key("matrix-switcher");

    let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
    let one_row = section(
        "matrix-row",
        "One row",
        [
            intro(
                "matrix-row-help",
                "Framed and inline controls share one height at every density (beside compact Chip and Link tokens). Switch theme or density to compare alignment and contrast.",
            ),
            switcher,
            Wrap::new([
                Button::new("Save", |_| Ok(())).key("row-button"),
                Select::new(ui, ui.signal(0_u8), choices())?
                    .key("row-select")
                    .with_label("Row select"),
                MultiSelect::new(ui, ui.signal(Vec::new()), choices())?
                    .placeholder("Tags")
                    .key("row-multi")
                    .with_label("Row multi-select"),
                TextField::new(ui.signal(String::from("Value")))
                    .key("row-field")
                    .with_label("Row text field"),
                SearchField::new(ui.signal(String::new()))
                    .key("row-search")
                    .with_label("Row search field"),
                Checkbox::new(ui.signal(true), "Check").key("row-check"),
                Toggle::new(ui.signal(true), "Switch").key("row-toggle"),
                InlineSelect::new(ui, ui.signal(0_u8), choices())?
                    .label("Snap")
                    .key("row-inline-select"),
                InlineInteger::new(ui.signal(8_i64))
                    .label("Vol")
                    .unit("%")
                    .key("row-inline-int"),
                SegmentedControl::new(ui.signal(0_u8), choices())?
                    .key("row-segmented")
                    .with_label("Row segmented control"),
                Chip::new("Tag").key("row-chip"),
                Link::new("Docs", |_| Ok(())).key("row-link"),
            ])
            .gap(MetricRole::ItemGap)
            .key("matrix-row-items"),
        ],
    );

    let (p_rw, h_rw) = ui.parameter(
        ParameterId::new(11, 1, "matrix_gain")?,
        ParameterSpec::new("Gain", 0.0, 1.0, 0.5)?,
    )?;
    let (p_ro, h_ro) = ui.parameter(
        ParameterId::new(11, 2, "matrix_gain_ro")?,
        ParameterSpec::new("Gain", 0.0, 1.0, 0.5)?.read_only(),
    )?;
    ui.keep_alive(h_rw);
    ui.keep_alive(h_ro);
    let caption = |key: &str, text: &str| {
        Label::new(text)
            .style(TextStyle::Caption)
            .color_role(ColorRole::Muted)
            .key(key)
    };
    let grid = Grid::new(
        [
            Track::fixed(Length::from(96)),
            Track::fixed(Length::from(170)),
            Track::fixed(Length::from(170)),
            Track::fixed(Length::from(170)),
        ],
        [
            caption("h-kind", "Control"),
            caption("h-def", "Default"),
            caption("h-ro", "Read-only"),
            caption("h-dis", "Disabled"),
            caption("r-btn", "Button"),
            Button::new("Save", |_| Ok(())).key("m-btn-def"),
            Label::new("—").color_role(ColorRole::Muted).key("m-btn-ro"),
            Button::new("Save", |_| Ok(())).disabled().key("m-btn-dis"),
            caption("r-sel", "Select"),
            Select::new(ui, ui.signal(0_u8), choices())?
                .key("m-sel-def")
                .with_label("Default select"),
            Select::new(ui, ui.signal(0_u8), choices())?
                .read_only()
                .key("m-sel-ro")
                .with_label("Read-only select"),
            Select::new(ui, ui.signal(0_u8), choices())?
                .disabled()
                .key("m-sel-dis")
                .with_label("Disabled select"),
            caption("r-multi", "MultiSelect"),
            MultiSelect::new(ui, ui.signal(Vec::new()), choices())?
                .placeholder("Tags")
                .key("m-multi-def")
                .with_label("Default multi-select"),
            MultiSelect::new(ui, ui.signal(vec![0_u8]), choices())?
                .read_only()
                .key("m-multi-ro")
                .with_label("Read-only multi-select"),
            MultiSelect::new(ui, ui.signal(Vec::new()), choices())?
                .placeholder("Tags")
                .disabled()
                .key("m-multi-dis")
                .with_label("Disabled multi-select"),
            caption("r-field", "TextField"),
            TextField::new(ui.signal(String::from("Editable")))
                .key("m-field-def")
                .with_label("Default text field"),
            TextField::new(ui.signal(String::from("Read-only")))
                .read_only()
                .key("m-field-ro")
                .with_label("Read-only text field"),
            TextField::new(ui.signal(String::from("Disabled")))
                .disabled()
                .key("m-field-dis")
                .with_label("Disabled text field"),
            caption("r-chk", "Checkbox"),
            Checkbox::new(ui.signal(true), "Active").key("m-chk-def"),
            Checkbox::new(ui.signal(true), "Active")
                .read_only()
                .key("m-chk-ro"),
            Checkbox::new(ui.signal(true), "Active")
                .disabled()
                .key("m-chk-dis"),
            caption("r-tog", "Toggle"),
            Toggle::new(ui.signal(true), "Active").key("m-tog-def"),
            Toggle::new(ui.signal(true), "Active")
                .read_only()
                .key("m-tog-ro"),
            Toggle::new(ui.signal(true), "Active")
                .disabled()
                .key("m-tog-dis"),
            caption("r-seg", "Segmented"),
            SegmentedControl::new(ui.signal(0_u8), choices())?
                .key("m-seg-def")
                .with_label("Default segmented control"),
            SegmentedControl::new(ui.signal(0_u8), choices())?
                .read_only()
                .key("m-seg-ro")
                .with_label("Read-only segmented control"),
            SegmentedControl::new(ui.signal(0_u8), choices())?
                .disabled()
                .key("m-seg-dis")
                .with_label("Disabled segmented control"),
            caption("r-sld", "Slider"),
            Slider::new(p_rw.clone()).key("m-sld-def"),
            Slider::new(p_ro.clone()).key("m-sld-ro"),
            Slider::new(p_rw.clone()).disabled().key("m-sld-dis"),
            caption("r-knb", "Knob"),
            Knob::new(p_rw.clone()).key("m-knb-def"),
            Knob::new(p_ro).key("m-knb-ro"),
            Knob::new(p_rw).disabled().key("m-knb-dis"),
        ],
    )?
    .gap(MetricRole::ItemGap)
    .key("matrix-state-grid");

    let states = section(
        "matrix-states",
        "State matrix",
        [
            intro(
                "matrix-states-help",
                "Default, read-only and disabled presentations side by side. Read-only controls keep full contrast and focus without editing.",
            ),
            ScrollArea::new(grid)
                .axes(ScrollAxes::Horizontal)
                .key("matrix-state-scroll"),
        ],
    );

    let long = "Very long label that exceeds a narrow box";
    let cap = |key: &str, child: Element| -> Result<Element, AppError> {
        Ok(Container::new(child)
            .limits(Size::ZERO, Some(Size::from([108, 80])))?
            .key(key))
    };
    let narrow = section(
        "matrix-narrow",
        "Narrow widths",
        [
            intro(
                "matrix-narrow-help",
                "Long captions inside 108-pixel slots clip within their padding and stay clear of borders and dropdown chevrons.",
            ),
            Wrap::new([
                cap("n-btn", Button::new(long, |_| Ok(())).key("n-btn-inner"))?,
                cap(
                    "n-sel",
                    Select::new(ui, ui.signal(0_u8), [Choice::new(0_u8, long)])?
                        .key("n-sel-inner")
                        .with_label("Narrow select"),
                )?,
                cap(
                    "n-multi",
                    MultiSelect::new(ui, ui.signal(Vec::new()), choices())?
                        .placeholder(long)
                        .key("n-multi-inner")
                        .with_label("Narrow multi-select"),
                )?,
                cap(
                    "n-chk",
                    Checkbox::new(ui.signal(true), long).key("n-chk-inner"),
                )?,
                cap(
                    "n-tog",
                    Toggle::new(ui.signal(true), long).key("n-tog-inner"),
                )?,
                cap(
                    "n-field",
                    TextField::new(ui.signal(long.to_owned()))
                        .key("n-field-inner")
                        .with_label("Narrow text field"),
                )?,
                cap("n-chip", Chip::new(long).key("n-chip-inner"))?,
            ])
            .gap(MetricRole::ItemGap)
            .key("matrix-narrow-items"),
        ],
    );

    Ok(wide_page([one_row, states, narrow]))
}
