//! Swatches, the color picker and a quick pick of named colors.
use crate::gallery::{intro, label, page, section};
use pert_ui::component::*;
use pert_ui::prelude::*;

// Swatches present colors the gallery owns; the hex field parses with
// `Color::from_hex`, saves the canonical text and applies it on Enter.
pub(crate) fn colors(ui: &Runtime) -> Result<Element, RuntimeError> {
    let parse = |text: &str| Color::from_hex(text.trim()).map_err(|error| error.to_string());
    let initial = Color::from_srgb8(0x20, 0x90, 0xa0, 0xcc);
    let color = ui.signal(initial);
    let hex = ui.signal(initial.to_hex());
    let channels = color.map(|color| describe_color(*color))?;
    let activations = ui.signal("Activate the swatch with a click, Enter or Space.".to_owned());
    let apply_color = color.clone();
    let activated = activations.clone();
    let edits = ui.signal("No committed picker edit yet.".to_owned());
    let reported = edits.clone();
    let mut committed = 0;
    let mut count = 0_u32;
    let swatch = |key: &str, bytes: [u8; 4], name: &str| {
        let [r, g, b, a] = bytes;
        Element::new(
            key,
            ColorSwatch::new(Color::from_srgb8(r, g, b, a)).name(name),
        )
    };
    let accent = ui.signal(Color::from_srgb8(0xe0, 0x60, 0x20, 0xff));
    let named = named_colors(ui, &color, &hex)?;
    let picked_hex = hex.clone();
    Ok(page([
        section(
            "picker",
            "Pick a color, or type its code",
            [
                intro(
                    "picker-help",
                    "Drag in the area or along a strip, or type #rgb, #rgba, #rrggbb or \
                     #rrggbbaa and press Enter: the swatch and the readout show the saved \
                     color. Escape cancels a drag. Arrow keys step a focused part, Shift \
                     steps finer. Drag to black and back: the hue stays. Each committed \
                     picker edit is reported below the readout, as an application would \
                     record it for undo; typing a code is the application's own write and is \
                     not. A code that does not parse is refused with the reason.",
                ),
                Element::new(
                    "picker-inline",
                    ColorPicker::new(color.clone())
                        .alpha(true)
                        .name("Chosen color")
                        .on_change(move |_, written| {
                            committed += 1;
                            // The field shows the code of what the picker saved.
                            picked_hex.set(written.to_hex())?;
                            reported
                                .set(format!("Committed edit {committed}: {}", written.to_hex()))
                        }),
                ),
                label(
                    "hex-caption",
                    "A text field and a swatch of the application's own, bound to the same color:",
                ),
                Element::new(
                    "hex-row",
                    Wrap::new([
                        Element::new(
                            "hex-field",
                            TextField::new(hex.clone())
                                .normalize(move |text| {
                                    parse(&text).map(Color::to_hex).map_err(InputRejection::new)
                                })
                                .on_save(move |_, text| {
                                    if let Ok(parsed) = parse(text) {
                                        apply_color.set(parsed)?;
                                    }
                                    Ok(())
                                }),
                        )
                        .with_label("Hexadecimal color"),
                        Element::new(
                            "hex-swatch",
                            ColorSwatch::bound(color.read_only())
                                .name("Chosen color")
                                .on_activate(move |_| {
                                    count += 1;
                                    activated.set(format!(
                                        "Activated {count} time(s); an application would \
                                         open its color picker here."
                                    ))
                                }),
                        ),
                    ]),
                ),
                Element::new("hex-channels", Label::new(channels)),
                Element::new("picker-edits", Label::new(edits.read_only())),
                Element::new("hex-activations", Label::new(activations.read_only())),
            ],
        ),
        section(
            "picker-popover",
            "A color picker in a popover opened from its swatch",
            [Element::new(
                "accent",
                ColorPicker::new(accent).name("Accent color").into_popover(),
            )],
        ),
        section(
            "swatches",
            "Swatches show translucent colors over a checkerboard",
            [Element::new(
                "swatch-row",
                Wrap::new([
                    swatch("swatch-opaque", [0x20, 0x90, 0xa0, 0xff], "Opaque teal"),
                    swatch(
                        "swatch-half",
                        [0xff, 0x88, 0x00, 0x80],
                        "Half-transparent orange",
                    ),
                    swatch("swatch-faint", [0xff, 0xff, 0xff, 0x33], "Faint white"),
                    swatch("swatch-clear", [0, 0, 0, 0], "Fully transparent"),
                ]),
            )],
        ),
        named,
    ]))
}

/// Named colors offered by the quick pick, with the kind each row shows.
const NAMED_COLORS: [(&str, &str, [u8; 3]); 7] = [
    ("tomato", "Tomato", [0xff, 0x63, 0x47]),
    ("gold", "Gold", [0xff, 0xd7, 0x00]),
    ("coral", "Coral", [0xff, 0x7f, 0x50]),
    ("teal", "Teal", [0x00, 0x80, 0x80]),
    ("steel-blue", "Steel blue", [0x46, 0x82, 0xb4]),
    ("slate", "Slate gray", [0x70, 0x80, 0x90]),
    ("silver", "Silver", [0xc0, 0xc0, 0xc0]),
];

/// A nonmodal quick pick over named colors that sets the chosen color, with
/// one disabled row whose choice is refused with a message.
fn named_colors(
    ui: &Runtime,
    color: &Signal<Color>,
    hex: &Signal<String>,
) -> Result<Element, RuntimeError> {
    let picker = QuickPickController::new(ui);
    let status = ui.signal("No named color chosen yet.".to_owned());
    let (opener, chosen, text, report) =
        (picker.clone(), color.clone(), hex.clone(), status.clone());
    let kind = |name: &str| match name {
        "tomato" | "gold" | "coral" => "Warm",
        "teal" | "steel-blue" => "Cool",
        _ => "Neutral",
    };
    let items = move || {
        let mut items: Vec<PickItem> = NAMED_COLORS
            .iter()
            .map(|(key, name, [r, g, b])| {
                PickItem::new(*key, *name)
                    .detail(Color::from_srgb8(*r, *g, *b, 0xff).to_hex())
                    .kind(kind(key))
            })
            .collect();
        items.push(
            PickItem::new("ultraviolet", "Ultraviolet")
                .detail("outside sRGB")
                .kind("Unavailable")
                .disabled(true),
        );
        items
    };
    let quick = QuickPick::new(
        picker,
        Element::new(
            "named-open",
            Button::new("Pick a named color…", move |_| opener.open(items())),
        ),
        move |_, item| {
            let Some((_, name, [r, g, b])) = NAMED_COLORS.iter().find(|(key, ..)| *key == item.key)
            else {
                return Ok(PickChoice::Refused(format!(
                    "{} cannot be shown on this display.",
                    item.label
                )));
            };
            let picked = Color::from_srgb8(*r, *g, *b, 0xff);
            chosen.set(picked)?;
            text.set(picked.to_hex())?;
            report.set(format!("Chose {name}."))?;
            Ok(PickChoice::Done)
        },
    )
    .nonmodal()
    .name("Named colors")
    .list_name("Colors")
    .placeholder("Type a color name")
    .empty_text("No color with that name");
    Ok(section(
        "named-colors",
        "A quick pick over named colors",
        [
            intro(
                "named-help",
                "Open the nonmodal picker, type to filter, move with Up and Down and press Enter, or click a row. Each row shows its hexadecimal value and its kind. Ultraviolet is disabled: choosing it is refused with a message and the picker stays open.",
            ),
            Element::new("named-picker", quick),
            Element::new("named-status", Label::new(status.read_only())),
        ],
    ))
}

fn describe_color(color: Color) -> String {
    let [r, g, b, a] = color.to_srgb8();
    format!(
        "sRGB bytes {r}, {g}, {b}, alpha {a}; linear {:.4}, {:.4}, {:.4}, alpha {:.4}",
        color.red(),
        color.green(),
        color.blue(),
        color.alpha()
    )
}
