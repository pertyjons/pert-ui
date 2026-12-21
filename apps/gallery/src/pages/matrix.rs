//! Side-by-side control matrix across states, densities and narrow widths.
use crate::gallery::{intro, label, page, section, setting_segments};
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::{Density, component::*};
use pert_ui_extras::Knob;

// Read-only access is a parameter specification. Mirror the current gain
// into the separate read-only parameter during the writable event phase.
struct GainComparison {
    grid: Option<Element>,
    source: ReadSignal<f32>,
    target: ParameterHost<f32>,
    mirrored: f32,
}

impl Component for GainComparison {
    fn take_children(&mut self) -> Vec<Element> {
        self.grid.take().into_iter().collect()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if cx.read_paint(&self.source)? != self.mirrored {
            cx.notifier().request();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        let value = self.source.get()?;
        self.target.write_base(value)?;
        self.mirrored = value;
        Ok(())
    }
}

pub(crate) fn control_matrix(ui: &mut Runtime) -> Result<Element, AppError> {
    let theme = ui.theme();
    let mode_binding = theme.mode_binding()?;
    let density_binding = theme.density_binding()?;
    // The theme's own mode and density, so the Settings menu moves them too.
    let (for_mode, for_density) = (theme.clone(), theme.clone());
    let [mode_segments, density_segments] = [
        setting_segments(
            ui,
            "matrix-mode",
            "Theme mode",
            &mode_binding,
            &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")],
            move |mode| for_mode.set_mode(mode),
        ),
        setting_segments(
            ui,
            "matrix-density",
            "Density",
            &density_binding,
            &[
                (Density::Compact, "Compact"),
                (Density::Standard, "Standard"),
                (Density::Comfortable, "Comfortable"),
            ],
            move |density| for_density.set_density(density),
        ),
    ];

    let choices = || [Choice::new(0_u8, "Alpha"), Choice::new(1, "Beta")];
    let one_row = section(
        "matrix-row",
        "One row",
        [
            intro(
                "matrix-row-help",
                "Framed and inline controls share one height at every density (beside compact Chip and Link tokens). Switch theme or density to compare alignment and contrast.",
            ),
            mode_segments,
            density_segments,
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
    let gain = p_rw.snapshot().map(|value| value.effective)?;
    let selection = ui.signal(0_u8);
    let tags = ui.signal(vec![0_u8]);
    let text = ui.signal(String::from("Channel 1"));
    let checked = ui.signal(true);
    let toggled = ui.signal(true);
    let segment = ui.signal(0_u8);
    let caption = |key: &str, text: &str| {
        Row::new([Label::new(text)
            .style(TextStyle::Caption)
            .color_role(ColorRole::Muted)
            .key("caption")])
        .align(Align::Center)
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
            Select::new(ui, selection.clone(), choices())?
                .key("m-sel-def")
                .with_label("Default select"),
            Select::new(ui, selection.clone(), choices())?
                .read_only()
                .key("m-sel-ro")
                .with_label("Read-only select"),
            Select::new(ui, selection, choices())?
                .disabled()
                .key("m-sel-dis")
                .with_label("Disabled select"),
            caption("r-multi", "MultiSelect"),
            MultiSelect::new(ui, tags.clone(), choices())?
                .placeholder("Tags")
                .key("m-multi-def")
                .with_label("Default multi-select"),
            MultiSelect::new(ui, tags.clone(), choices())?
                .placeholder("Tags")
                .read_only()
                .key("m-multi-ro")
                .with_label("Read-only multi-select"),
            MultiSelect::new(ui, tags, choices())?
                .placeholder("Tags")
                .disabled()
                .key("m-multi-dis")
                .with_label("Disabled multi-select"),
            caption("r-field", "TextField"),
            TextField::new(text.clone())
                .key("m-field-def")
                .with_label("Default text field"),
            TextField::new(text.clone())
                .read_only()
                .key("m-field-ro")
                .with_label("Read-only text field"),
            TextField::new(text)
                .disabled()
                .key("m-field-dis")
                .with_label("Disabled text field"),
            caption("r-chk", "Checkbox"),
            Checkbox::new(checked.clone(), "Active").key("m-chk-def"),
            Checkbox::new(checked.clone(), "Active")
                .read_only()
                .key("m-chk-ro"),
            Checkbox::new(checked, "Active").disabled().key("m-chk-dis"),
            caption("r-tog", "Toggle"),
            Toggle::new(toggled.clone(), "Active").key("m-tog-def"),
            Toggle::new(toggled.clone(), "Active")
                .read_only()
                .key("m-tog-ro"),
            Toggle::new(toggled, "Active").disabled().key("m-tog-dis"),
            caption("r-seg", "Segmented"),
            SegmentedControl::new(segment.clone(), choices())?
                .key("m-seg-def")
                .with_label("Default segmented control"),
            SegmentedControl::new(segment.clone(), choices())?
                .read_only()
                .key("m-seg-ro")
                .with_label("Read-only segmented control"),
            SegmentedControl::new(segment, choices())?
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

    let grid = GainComparison {
        grid: Some(grid),
        mirrored: gain.get()?,
        source: gain,
        target: h_ro,
    }
    .key("gain-comparison")
    .structural();
    let states = section(
        "matrix-states",
        "State matrix",
        [
            intro(
                "matrix-states-help",
                "Hover over a control, then press Tab to compare focus rings. Read-only controls accept focus. Disabled controls skip it. Compare validation errors on Field status.",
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

    let tall = section(
        "tall-controls",
        "Text alignment in tall controls",
        [
            label(
                "tall-field-label",
                "Tall single-line field and button: compare their text height and center.",
            ),
            Element::new(
                "tall-field-row",
                Wrap::new([
                    Element::new(
                        "tall-field-box",
                        Container::new(
                            Element::new(
                                "tall-field",
                                TextField::new(ui.signal("Centered text".to_owned())),
                            )
                            .with_label("Tall field"),
                        )
                        .preferred_size(Size::from([240, 64])),
                    ),
                    Element::new(
                        "tall-button-box",
                        Container::new(Element::new(
                            "tall-button",
                            Button::new("Compare", |_| Ok(())),
                        ))
                        .preferred_size(Size::from([120, 64])),
                    ),
                ])
                .gap(MetricRole::ItemGap),
            ),
        ],
    );
    Ok(page([one_row, states, narrow, tall]))
}
