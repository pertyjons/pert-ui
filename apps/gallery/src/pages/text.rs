//! Text editing, number entry, fonts and icon examples.
use crate::card::Beside;
use crate::gallery::{intro, label, page, section, setting_segments, stage};
use pert_ui::prelude::*;
use pert_ui::{FontData, FontRole, GeometryError, RegionLayout, TextRenderingMode};

pub(crate) fn text_rendering_page(ui: &Runtime) -> Result<Element, crate::GalleryError> {
    let settings = ui.ui_settings();
    let active = settings.text_rendering_binding()?;
    let scrolling = Column::new((0..24).map(|index| {
        Element::new(
            format!("sample-{index}"),
            Label::new(format!("Hamburgefonts 0123456789 — Il1 O0, row {index}")),
        )
    }));
    Ok(page([section(
        "live-text",
        "Live text rendering modes",
        [
            intro(
                "live-help",
                "Switch between the original line mask and the phase-aware one, which is the default. Edit and scroll the sample, then compare at different zoom levels and themes. Settings > Text rendering changes the same runtime setting.",
            ),
            setting_segments(
                ui,
                "live-mode-controls",
                "Text rendering",
                &active,
                &[
                    (TextRenderingMode::LineMask, "Original line mask"),
                    (
                        TextRenderingMode::PhaseLine,
                        "Phase-aware line mask (default)",
                    ),
                ],
                move |mode| settings.set_text_rendering(mode),
            ),
            Element::new(
                "live-input",
                TextField::new(ui.signal("LOAD\"*\",8,1".to_owned())),
            )
            .with_label("Text rendering comparison"),
            stage(
                "live-scroll-stage",
                220,
                Element::new(
                    "live-scroll",
                    ScrollArea::new(Element::new("rows", scrolling)),
                ),
            ),
        ],
    )]))
}

pub(crate) fn number_inputs(ui: &mut Runtime) -> Result<Element, crate::GalleryError> {
    Ok(page([
        crate::pages::bench::number(ui)?,
        label(
            "number-inline-note",
            "One-line inline numeric rows for toolbars and strips live on the Toolbar page.",
        ),
        number_input_fields(ui)?,
    ]))
}
/// Presents a fraction as a percentage: one decimal at rest, the plain
/// percentage while editing, and typed percentages parsed back to fractions.
/// Formatting is presentation only; the field still rejects a parsed value
/// outside its range instead of clamping it.
fn percent() -> NumberFormat<f64> {
    NumberFormat::new(
        "100.0",
        |value: f64| format!("{:.1}", value * 100.0),
        |text| {
            text.trim()
                .replace(',', ".")
                .parse::<f64>()
                .map(|value| value / 100.0)
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    )
    .edit_text(|value| format!("{}", (value * 100.0 * 1e9).round() / 1e9))
}

fn number_input_fields(ui: &Runtime) -> Result<Element, RuntimeError> {
    const THREE: std::num::NonZeroU16 = std::num::NonZeroU16::new(3).unwrap();
    let count = ui.signal(12_i64);
    let amount = ui.signal(1.234567_f64);
    let voices = ui.signal(8_i64);
    let level = ui.signal(-6.0_f64);
    let mix = ui.signal(0.35_f64);
    let external_count = count.clone();
    let external_amount = amount.clone();
    let heading = |key: &str, text: &str| {
        Label::new(text)
            .style(TextStyle::Caption)
            .color_role(ColorRole::Muted)
            .key(key)
    };
    // One row per configuration: what the field accepts, the field and the
    // value the application holds, so that each rule sits beside its effect.
    let rows = [
        heading("rule-heading", "What it accepts"),
        heading("field-heading", "Field"),
        heading("saved-heading", "Saved value"),
        label("integer-label", "Integers from −100 to 100, step 1"),
        Element::new(
            "integer-input",
            IntegerInput::new(count.clone()).range(-100, 100)?,
        )
        .with_label("Integer"),
        Element::new("integer-saved", Label::new(count.map(|v| format!("{v}"))?)),
        label(
            "decimal-label",
            "Decimals from −10 to 10, step 0.1; shown with two decimals, saved at full precision",
        ),
        Element::new(
            "decimal-input",
            DecimalInput::new(amount.clone())
                .range(-10.0, 10.0)?
                .decimal_places(2)?,
        )
        .with_label("Decimal"),
        Element::new("decimal-saved", Label::new(amount.map(|v| format!("{v}"))?)),
        label(
            "stepper-label",
            "1 to 16 with step buttons; a press saves one step, holding repeats",
        ),
        Element::new(
            "stepper-input",
            IntegerInput::new(voices.clone())
                .range(1, 16)?
                .stepper(true),
        )
        .with_label("Voices"),
        Element::new("stepper-saved", Label::new(voices.map(|v| format!("{v}"))?)),
        label(
            "normalized-label",
            "±24 dB, rounded to tenths when saved and shown with its unit at rest",
        ),
        Element::new(
            "normalized-input",
            DecimalInput::new(level.clone())
                .range(-24.0, 24.0)?
                .unit("dB")
                .normalize(|value| Ok((value * 10.0).round() / 10.0))?,
        )
        .with_label("Level"),
        Element::new(
            "normalized-saved",
            Label::new(level.map(|v| format!("{v}"))?),
        ),
        label(
            "formatted-label",
            "A fraction from 0 to 1 shown and edited as a percentage through a NumberFormat, steps of 1 %",
        ),
        Element::new(
            "formatted-input",
            DecimalInput::new(mix.clone())
                .range(0.0, 1.0)?
                .step(0.01)?
                .unit("%")
                .stepper(true)
                .format(percent()),
        )
        .with_label("Mix"),
        Element::new("formatted-saved", Label::new(mix.map(|v| format!("{v}"))?)),
        label("readonly-label", "A read-only mirror of the decimal"),
        Element::new("decimal-readonly", DecimalInput::new(amount).read_only())
            .with_label("Saved decimal"),
        label("readonly-saved", ""),
        label("disabled-label", "A disabled mirror of the integer"),
        Element::new("integer-disabled", IntegerInput::new(count).disabled())
            .with_label("Disabled integer"),
        label("disabled-saved", ""),
    ];
    Ok(section(
        "number-input-page",
        "Integer and decimal fields",
        [Element::new(
            "number-fields",
            Column::new([
                intro(
                    "number-help",
                    "Enter or leaving the field saves. Escape restores the saved value. Up/Down or the wheel over a focused field changes the draft. Shift: finer steps.",
                ),
                Element::new(
                    "number-grid",
                    Grid::equal(THREE, Length::from(200), rows)?.row_gap(MetricRole::ItemGap),
                ),
                intro(
                    "number-invalid-help",
                    "Try an empty field, a lone minus or a value outside the range. The outline marks invalid drafts; saved values stay unchanged. Both . and , work as decimal separators.",
                ),
                Element::new(
                    "number-external",
                    Button::new("Replace numeric values", move |_| {
                        external_count.set(25)?;
                        external_amount.set(2.3456789)?;
                        Ok(())
                    }),
                ),
            ]),
        )],
    ))
}
const NOTES_TEXT: &str = "C64 BASIC
10 PRINT 21 * 2

Amiga 68000
    moveq   #21,d0
    add.w   d0,d0
    rts

Both give 42. Try changing 21 in each example.
Double-click a word, then try copy, paste and undo.";
/// A single-line field the application writes a value it refuses, such as a
/// line break, with `on_binding_refusal` reporting the refusal and its end.
fn refused_binding(ui: &Runtime) -> Element {
    let value = ui.signal("Single line".to_owned());
    let report = ui.signal("The application's writes are accepted.".to_owned());
    let (refuse, accept, shown) = (value.clone(), value.clone(), report.clone());
    Element::new(
        "refusal-example",
        Column::new([
            Element::new(
                "refusal-field",
                TextField::new(value).on_binding_refusal(move |_, refusal| {
                    shown.set(match refusal {
                        Some(reason) => format!("The field refused the write: {reason}"),
                        None => "The application's writes are accepted again.".to_owned(),
                    })
                }),
            )
            .with_label("Refusing field"),
            Element::new(
                "refusal-buttons",
                Row::new([
                    Element::new(
                        "write-line-break",
                        Button::new("Write a line break", move |_| {
                            refuse.set("Two\nlines".to_owned())
                        }),
                    ),
                    Element::new(
                        "write-single-line",
                        Button::new("Write one line", move |_| accept.set("One line".to_owned())),
                    ),
                ]),
            ),
            Element::new("refusal-report", Label::new(report.read_only())),
        ]),
    )
}

pub(crate) fn text_editing(ui: &Runtime) -> Result<Element, RuntimeError> {
    let name = ui.signal("Jeroen Tel".to_owned());
    let notes = ui.signal(NOTES_TEXT.to_owned());
    let submitted = ui.signal("Press Enter in the name field to submit.".to_owned());
    let tag = ui.signal("drums".to_owned());
    let tag_status = ui.signal(FieldStatus::Normal);
    let tag_status_view = tag_status.read_only();
    let submit_result = submitted.clone();
    let reset_name = name.clone();
    let reset_notes = notes.clone();
    Ok(page([
        crate::pages::bench::text(ui)?,
        section(
            "text-editing-page",
            "Submit a name",
            [
                intro(
                    "editing-help",
                    "Type in Name to update the disabled field, then press Enter to submit. Replace bound text changes both the name and the notes below.",
                ),
                label("name-label", "Name"),
                Element::new(
                    "name-field",
                    TextField::new(name.clone())
                        .on_submit(move |_, text| submit_result.set(format!("Submitted: {text}"))),
                )
                .with_label("Name"),
                Element::new("submitted-name", Label::new(submitted.read_only())),
                label("disabled-label", "Disabled mirror"),
                TextField::new(name)
                    .disabled()
                    .key("disabled-field")
                    .with_label("Disabled field"),
                Element::new(
                    "reset-text",
                    Button::new("Replace bound text", move |_| {
                        reset_name.set("External name".to_owned())?;
                        reset_notes
                            .set("External update\nEditing follows the new binding.".to_owned())?;
                        Ok(())
                    }),
                ),
            ],
        ),
        section(
            "tag-normalization",
            "Normalize a tag",
            [
                intro(
                    "tag-label",
                    "Press Enter or leave the field to trim spaces and convert the tag to lowercase. An empty tag is refused.",
                ),
                Element::new(
                    "tag-field",
                    Field::new(Element::new(
                        "tag-input",
                        TextField::new(tag.clone())
                            .normalize(|text| {
                                let text = text.trim().to_lowercase();
                                if text.is_empty() {
                                    Err(InputRejection::new("Enter a tag"))
                                } else {
                                    Ok(text)
                                }
                            })
                            .on_rejection(move |_, rejection| {
                                let next = rejection.map_or(FieldStatus::Normal, |r| {
                                    FieldStatus::error(r.message())
                                });
                                tag_status.set(next)
                            }),
                    ))
                    .label("Tag")
                    .status_signal(tag_status_view),
                ),
                Label::new(tag.map(|tag| format!("Saved tag: {tag}"))?).key("tag-saved"),
            ],
        ),
        section(
            "multiline",
            "Edit and copy notes",
            [
                intro(
                    "notes-help",
                    "Edit the notes and watch the read-only copy follow. Double-click a word or triple-click to select everything. Both fields support copying.",
                ),
                Beside::new(
                    Field::new(TextArea::new(notes.clone()).key("notes-field"))
                        .label("Notes")
                        .key("notes-editor"),
                    330.,
                    Field::new(TextArea::new(notes).read_only().key("notes-mirror"))
                        .label("Read-only copy")
                        .key("notes-copy"),
                    330.,
                )
                .key("note-views"),
                label("proportional-label", "Body typography instead of monospace"),
                Element::new(
                    "body-area",
                    TextArea::new(
                        ui.signal(
                            "The Amiga version leaves the result in D0. The C64 version prints it on screen.".to_owned(),
                        ),
                    )
                    .style(TextStyle::Body),
                )
                .with_label("Body text"),
            ],
        ),
        section(
            "selectable",
            "Select display text",
            [
                intro(
                    "selectable-label",
                    "Drag, double-click or use Shift and the arrows to select. Copy with Ctrl/Cmd+C or the context menu.",
                ),
                SelectableText::new(
                    "12:00:03.412 INFO Assembled DH0:Projects/MidnightCopper/main.s (68000), 0 errors",
                )
                .key("selectable-text"),
            ],
        ),
        section(
            "binding-check",
            "When an external update is refused",
            [
                intro(
                    "refusal-help",
                    "A single-line field keeps the last valid text when the application writes a line break. Try both buttons.",
                ),
                refused_binding(ui),
            ],
        ),
        search_example(ui)?,
        field_examples(ui),
    ]))
}

// A sign-in style form showing the input states: placeholders, required
// fields, length limits with a counter, a concealed password with a reveal
// button, and a pending check the application finishes later.
pub(crate) fn sign_in_example(ui: &Runtime) -> Result<Element, RuntimeError> {
    let form = FormFields::new(ui);
    let user = form.field("user")?;
    let password = form.field("password")?;
    let user_name = ui.signal(String::new());
    let secret = ui.signal(String::new());
    let outcome = ui.signal("Fill in both fields and press Sign in.".to_owned());
    let publish = |handle: &FieldHandle| {
        let handle = handle.clone();
        move |_: &mut EventContext, rejection: Option<&InputRejection>| {
            let next = rejection.map_or(FieldStatus::Normal, |r| FieldStatus::error(r.message()));
            handle.set(next)
        }
    };
    let delay = form.field("delay")?;
    let delay_text = ui.signal("250".to_owned());
    // Each field reports whether it holds an unsaved draft, and the form
    // counts them.
    let unsaved = |handle: &FieldHandle| {
        let handle = handle.clone();
        move |_: &mut EventContext, modified: bool| handle.set_modified(modified).map(|_| ())
    };
    let (check_user, finish_user, finish_name) = (user.clone(), user.clone(), user_name.clone());
    let (sign_form, sign_name, sign_secret, sign_outcome) = (
        form.clone(),
        user_name.clone(),
        secret.clone(),
        outcome.clone(),
    );
    // Revert clears the statuses the application published and asks every
    // shown field to discard its draft; the requests are delivered after the
    // action, and each editor that ends a draft reports it as Escape does.
    let (revert_form, revert_user, revert_password, revert_outcome) = (
        form.clone(),
        user.clone(),
        password.clone(),
        outcome.clone(),
    );
    let summary = form.summary();
    Ok(section(
        "sign-in-example",
        "Sign in",
        [
            intro(
                "sign-in-help",
                "Fill in both fields and press Sign in; a refused field says why, and Revert clears the refused draft. The server check is simulated: Ask the server marks the name pending, and Server answers settles it. Both fields are required (*), and their lengths are counted as you see them and checked when the field saves on Enter or focus loss. The password shows dots: press the eye or Alt+F8 to reveal it; it hides again when focus leaves. The × button clears a field; a dot in a field's corner marks an edit not saved yet, and the summary counts them. A refused entry keeps its draft for correction (focus leaving saves only a valid one), and Revert discards the unsaved drafts, keeping what was saved, and clears the error and pending marks. The delay field shows an icon and its unit around the text.",
            ),
            Element::new(
                "user-field",
                Field::new(Element::new(
                    "user-input",
                    TextField::new(user_name.clone())
                        .placeholder("Your user name")
                        .required(true)
                        .min_length(Some(3))
                        .max_length(Some(20))
                        .counter(true)
                        .clearable(true)
                        .modified_indicator(true)
                        .normalize(|text| Ok(text.trim().to_owned()))
                        .on_rejection(publish(&user))
                        .on_modified(unsaved(&user)),
                ))
                .label("User name")
                .help("3 to 20 characters.")
                .required(true)
                .form(&user),
            ),
            Element::new(
                "password-field",
                Field::new(Element::new(
                    "password-input",
                    TextField::new(secret.clone())
                        .concealed(true)
                        .revealable(true)
                        .clearable(true)
                        .placeholder("Your password")
                        .required(true)
                        .min_length(Some(8))
                        .counter(true)
                        .modified_indicator(true)
                        .on_rejection(publish(&password))
                        .on_modified(unsaved(&password)),
                ))
                .label("Password")
                .help("At least 8 characters.")
                .required(true)
                .form(&password),
            ),
            Element::new(
                "delay-field",
                Field::new(Element::new(
                    "delay-input",
                    TextField::new(delay_text)
                        .leading_icon(Icon::Timer)
                        .suffix("ms")
                        .max_length(Some(6))
                        .modified_indicator(true)
                        .on_modified(unsaved(&delay)),
                ))
                .label("Login delay")
                .form(&delay),
            ),
            Element::new(
                "sign-in-actions",
                Wrap::new([
                    Element::new(
                        "check-name",
                        Button::new("Ask the server", move |_| {
                            check_user
                                .set(FieldStatus::pending("Checking whether the name is free"))
                        }),
                    ),
                    Element::new(
                        "finish-check",
                        Button::new("Server answers", move |_| {
                            let next = if finish_name.get()? == "admin" {
                                FieldStatus::error("That name is taken")
                            } else {
                                FieldStatus::Normal
                            };
                            finish_user.set(next)
                        }),
                    ),
                    Label::new("The simulated server refuses \"admin\".")
                        .style(TextStyle::Caption)
                        .color_role(ColorRole::Muted)
                        .key("server-hint"),
                    Element::new(
                        "sign-in",
                        Button::new("Sign in", move |cx| {
                            let summary = sign_form.summary().get()?;
                            let text = if summary.pending() > 0 {
                                "Wait until the name check has finished.".to_owned()
                            } else if summary.errors() > 0 {
                                sign_form.focus_first_error(cx)?;
                                "Correct the marked fields first.".to_owned()
                            } else if sign_name.get()?.is_empty() || sign_secret.get()?.is_empty() {
                                "Both fields are required.".to_owned()
                            } else {
                                // The password's length is not shown: the
                                // field counts grapheme clusters, which
                                // `chars` would not match.
                                format!("Signed in as {}.", sign_name.get()?)
                            };
                            sign_outcome.set(text)
                        }),
                    ),
                    Element::new(
                        "revert",
                        Button::new("Revert", move |cx| {
                            revert_user.clear()?;
                            revert_password.clear()?;
                            let asked = revert_form.discard_drafts(cx)?;
                            revert_outcome.set(if asked == 1 {
                                "Reverted: 1 field asked to discard its draft.".to_owned()
                            } else {
                                format!("Reverted: {asked} fields asked to discard their drafts.")
                            })
                        }),
                    ),
                ])
                .gap(MetricRole::ItemGap),
            ),
            Element::new(
                "sign-in-summary",
                Label::new(summary.map(|summary| {
                    format!(
                        "Errors: {}, pending checks: {}, unsaved fields: {}",
                        summary.errors(),
                        summary.pending(),
                        summary.modified()
                    )
                })?),
            ),
            Element::new("sign-in-outcome", Label::new(outcome.read_only())),
        ],
    ))
}

const SEARCH_ITEMS: [&str; 8] = [
    "Compressor",
    "Delay",
    "Equalizer",
    "Gate",
    "Limiter",
    "Phaser",
    "Reverb",
    "Saturation",
];
fn search_matches(query: &str) -> Vec<&'static str> {
    let query = query.trim().to_lowercase();
    SEARCH_ITEMS
        .into_iter()
        .filter(|item| item.to_lowercase().contains(&query))
        .collect()
}

/// The result line with each match's matched part highlighted. The items are
/// ASCII, so a lowercase match position is also the original's.
fn match_line(query: &str) -> RichText {
    let needle = query.trim().to_lowercase();
    let matches = search_matches(query);
    if matches.is_empty() {
        return RichText::from("No matches");
    }
    let mut line = String::from("Matches: ");
    let mut ranges = Vec::new();
    for (index, item) in matches.iter().enumerate() {
        if index > 0 {
            line.push_str(", ");
        }
        if !needle.is_empty()
            && let Some(at) = item.to_lowercase().find(&needle)
        {
            ranges.push(line.len() + at..line.len() + at + needle.len());
        }
        line.push_str(item);
    }
    RichText::highlighted(&line, ranges).unwrap_or_else(|_| RichText::from(line))
}

// The saved index belongs to one committed query; presentation and submission
// resolve the same first-match fallback when that query changes.
fn search_highlight(query: &str, selected: &Option<(String, usize)>) -> Option<usize> {
    let count = search_matches(query).len();
    (count > 0).then(|| {
        selected
            .as_ref()
            .filter(|(saved, _)| saved == query)
            .map_or(0, |(_, index)| (*index).min(count - 1))
    })
}

// A search field as a palette or chooser uses it: the query filters a list,
// Up/Down move a highlight while focus stays in the field, Enter chooses and
// Escape clears. Debounced, so the list filters once the typing pauses.
fn search_example(ui: &Runtime) -> Result<Element, RuntimeError> {
    let query = ui.signal(String::new());
    let highlight = ui.signal(None::<(String, usize)>);
    let chosen = ui.signal("Nothing chosen yet.".to_owned());
    let (read_query, moved, chose) = (query.clone(), highlight.clone(), chosen.clone());
    Ok(section(
        "search-example",
        "Search field",
        [
            intro(
                "search-help",
                "Type to filter. Up/Down move the highlight without leaving the field, Enter chooses, Escape clears the query and a second Escape is left to the page. The list follows the query 150 ms after typing pauses.",
            ),
            Element::new(
                "search-field",
                SearchField::new(query.clone())
                    .placeholder("Search effects")
                    .debounce(std::time::Duration::from_millis(150))
                    .on_key(move |_, key| {
                        let query = read_query.get()?;
                        let count = search_matches(&query).len();
                        let current = search_highlight(&query, &moved.get()?).unwrap_or(0);
                        let next = match key {
                            SearchKey::Up => current.saturating_sub(1),
                            SearchKey::Down => (current + 1).min(count.saturating_sub(1)),
                            SearchKey::PageUp => 0,
                            SearchKey::PageDown => count.saturating_sub(1),
                            _ => current,
                        };
                        moved.set((count > 0).then(|| (query.clone(), next)))?;
                        if key == SearchKey::Submit {
                            let text = search_matches(&query)
                                .get(current)
                                .map_or("No match to choose.".to_owned(), |item| {
                                    format!("Chosen: {item}")
                                });
                            chose.set(text)?;
                        }
                        Ok(())
                    }),
            )
            .with_label("Search effects"),
            Element::new(
                "search-results",
                Label::new(query.map(|query| match_line(query))?),
            ),
            Element::new(
                "search-highlight",
                Label::new(ReadSignal::combine(
                    (&query, &highlight),
                    |(query, selected)| {
                        search_highlight(query, selected).map_or_else(
                            || "No highlighted match.".to_owned(),
                            |index| format!("Highlighted match: {}", index + 1),
                        )
                    },
                )?),
            ),
            Element::new("search-chosen", Label::new(chosen.read_only())),
        ],
    ))
}

// Every status a Field can present, around the text editors of this page. The
// first field is live: its rule is the application's and runs on Enter. The rest
// hold a fixed status so each presentation can be compared side by side.
fn field_examples(ui: &Runtime) -> Element {
    let text = |value: &str| ui.signal(value.to_owned());
    let project = text("");
    let project_status = ui.signal(FieldStatus::Normal);
    let checked = project_status.clone();
    section(
        "field-examples",
        "Fields: label, help and status around an editor",
        [
            intro(
                "field-examples-help",
                "A Field adds a label above any control and a help line below it. A warning or error replaces the help line and outlines the control; the focus ring stays visible inside the outline.",
            ),
            Element::new(
                "field-live",
                Field::new(Element::new(
                    "field-live-input",
                    TextField::new(project).on_submit(move |_, value| {
                        let length = value.trim().chars().count();
                        checked.set(match length {
                            0 => FieldStatus::error("A project name is required"),
                            1..=20 => FieldStatus::Normal,
                            _ => FieldStatus::warning(
                                "Names over 20 characters are shortened in tab titles",
                            ),
                        })
                    }),
                ))
                .label("Project name — live")
                .help("Press Enter to check: empty is an error, over 20 characters a warning.")
                .status_signal(project_status.read_only()),
            ),
            Element::new(
                "field-normal",
                Field::new(Element::new(
                    "field-normal-input",
                    TextField::new(text("Ada Lovelace")),
                ))
                .label("Normal")
                .help("Help text stays visible in Muted while nothing is reported."),
            ),
            Element::new(
                "field-warning",
                Field::new(Element::new(
                    "field-warning-input",
                    TextField::new(text("untitled")),
                ))
                .label("Warning")
                .help("This help text is replaced while the warning is set.")
                .status(FieldStatus::warning(
                    "Accepted, but another project already uses this name",
                )),
            ),
            Element::new(
                "field-error",
                Field::new(Element::new(
                    "field-error-input",
                    TextField::new(text("")),
                ))
                .label("Error")
                .help("This help text is replaced while the error is set.")
                .status(FieldStatus::error("A value is required")),
            ),
            Element::new(
                "field-marked",
                Field::new(Element::new(
                    "field-marked-input",
                    TextField::new(text("reported elsewhere")),
                ))
                .label("Error with an empty message")
                .help("An empty message outlines the control and keeps the help line.")
                .status(FieldStatus::error("")),
            ),
            Element::new(
                "field-area",
                Field::new(Element::new(
                    "field-area-input",
                    TextArea::new(text(
                        "A multiline editor takes the same label, help and status.\nA long message wraps to the field's width instead of widening the form.",
                    )),
                ))
                .label("Multiline with a long warning")
                .status(FieldStatus::warning(
                    "This message is deliberately long, to show that a status wraps to the width of its field and lengthens it rather than pushing the surrounding form wider than its container.",
                )),
            ),
            Element::new(
                "field-read-only",
                Field::new(Element::new(
                    "field-read-only-input",
                    TextField::new(text("Generated identifier")).read_only(),
                ))
                .label("Read-only control")
                .help("The field never changes its control's own read-only or disabled state."),
            ),
            Element::new(
                "field-unlabelled",
                Field::new(Element::new(
                    "field-unlabelled-input",
                    TextField::new(text("No label, status only")),
                ).with_label("Status-only field"))
                .status(FieldStatus::error("A label is optional too")),
            ),
        ],
    )
}

/// Labels that keep one line with an ellipsis, in columns of three widths.
fn truncation_example() -> Result<Element, GeometryError> {
    const PATH: &str = "/home/user/Amiga/MOD/Jogeir-Liljedahl/Sad-But-True.mod";
    const TITLE: &str = "Automation lane for the reverb send on the drum bus";
    let column = |key: &str, width: f32| -> Result<Element, GeometryError> {
        Ok(Element::new(
            key.to_owned(),
            Container::control(Element::new(
                "labels",
                Column::new([
                    Element::new(
                        format!("{key}-end"),
                        Label::new(TITLE).overflow(TextOverflow::Ellipsis),
                    ),
                    Element::new(
                        format!("{key}-middle"),
                        Label::new(PATH).overflow(TextOverflow::MiddleEllipsis),
                    ),
                ]),
            ))
            .border_role(ColorRole::PanelBorder)
            .limits(Size::new(0.0, 0.0)?, Some(Size::new(width, f32::MAX)?))?,
        ))
    };
    Ok(section(
        "truncation",
        "Truncation",
        [
            intro(
                "truncation-help",
                "Each box keeps its labels on one line: the first ends in an ellipsis, the second keeps both ends of a path. Rest the pointer on a cut label for its full text; inspection names each label with its full text.",
            ),
            Element::new(
                "truncation-columns",
                Wrap::new([
                    column("narrow", 140.0)?,
                    column("medium", 220.0)?,
                    column("wide", 420.0)?,
                ]),
            ),
        ],
    ))
}

pub(crate) fn fonts_and_icons(
    ui: &Runtime,
    alternate_font: Option<FontData>,
    material_icons: &pert_ui_material_icons::MaterialIcons,
    material_symbols: &pert_ui_material_symbols::MaterialSymbols,
) -> Result<Element, crate::GalleryError> {
    let fonts = ui.fonts();
    let alternate = alternate_font
        .map(|data| fonts.register(data))
        .transpose()?;
    let with_alt = |span: TextSpan| match &alternate {
        Some(font) => span.font(font.clone()),
        None => span,
    };
    let alternate_icon = material_icons.icon("expand_circle_down")?;
    let symbol_samples = [
        (
            "Match case",
            Icon::MatchCase,
            material_symbols.icon("match_case")?,
        ),
        (
            "Match word",
            Icon::WholeWord,
            material_symbols.icon("match_word")?,
        ),
        (
            "Settings",
            Icon::Settings,
            material_symbols.icon("settings")?,
        ),
        ("Search", Icon::Search, material_symbols.icon("search")?),
        ("Save", Icon::Save, material_symbols.icon("save")?),
        (
            "Folder",
            Icon::Folder,
            material_symbols.icon("folder_open")?,
        ),
    ];
    let status = ui.signal("Ready".to_owned());
    let rich = RichText::new()
        .icon(Icon::Settings)
        .gap()
        .text("Settings ")
        .span(with_alt(TextSpan::new("42.00")).color_role(ColorRole::Warning));
    let mut examples = Vec::new();
    // Every icon the library has, so a new one is shown without listing it.
    for &icon in Icon::ALL {
        let name = format!("{icon:?}");
        let output = status.clone();
        let message = name.clone();
        examples.push(Element::new(
            name.clone(),
            Tooltip::new(
                Element::new(
                    "icon",
                    Button::icon(icon, name.clone(), move |_| {
                        output.set(format!("{message} activated"))
                    }),
                ),
                name,
            ),
        ));
    }
    let inline_font = alternate.clone();
    let font_manager = fonts.clone();
    let reset_fonts = fonts.clone();
    let icon_manager = ui.icons();
    let reset_icons = ui.icons();
    Ok(page([
        section(
            "rich-labels",
            "Mixed fonts and colors",
            [
                label("body-sample", "Body    ·    SID 6581   $D400   −6.0 dB"),
                Label::new(
                    RichText::new()
                        .text("Fixed    ·    ")
                        .span(with_alt(TextSpan::new("SID 6581   $D400   −6.0 dB"))),
                )
                .key("mono-sample"),
                Element::new("mixed", Label::new(rich.clone())),
                Element::new("rich-button", Button::new(rich, |_| Ok(()))),
                Element::new(
                    "font-actions",
                    Wrap::new([
                        Element::new(
                            "alternate-font",
                            Button::new("Use monospace for body text", move |_| match &alternate {
                                Some(font) => {
                                    font_manager.set_default(FontRole::Body, font.clone())
                                }
                                None => {
                                    let mono = font_manager.default_font(FontRole::Monospace)?;
                                    font_manager.set_default(FontRole::Body, mono)
                                }
                            })
                            .leading_icon(Icon::Settings),
                        ),
                        Element::new(
                            "default-font",
                            Button::new("Restore default font", move |_| {
                                reset_fonts.reset_default(FontRole::Body)
                            })
                            .leading_icon(Icon::Refresh),
                        ),
                    ]),
                ),
            ],
        ),
        truncation_example()?,
        section(
            "inline-icon-examples",
            "Icons within text",
            [
                Element::new(
                    "inline-workflow",
                    Label::new(
                        RichText::from("Find a file")
                            .gap()
                            .tinted_icon(Icon::Search, TextColor::Role(ColorRole::Primary))
                            .gap()
                            .text("then save")
                            .gap()
                            .tinted_icon(Icon::Save, TextColor::Role(ColorRole::Success))
                            .gap()
                            .text("or download a copy")
                            .gap()
                            .icon(Icon::Download)
                            .text("."),
                    ),
                ),
                Element::new(
                    "inline-status",
                    Label::new(
                        RichText::from("Connection")
                            .gap()
                            .tinted_icon(Icon::Link, TextColor::Role(ColorRole::Primary))
                            .gap()
                            .span(
                                TextSpan::new("online")
                                    .style(TextStyle::Micro)
                                    .color_role(ColorRole::Success),
                            )
                            .text(" · Checks")
                            .gap()
                            .tinted_icon(Icon::Check, TextColor::Role(ColorRole::Success))
                            .gap()
                            .text("passed · Updates")
                            .gap()
                            .tinted_icon(Icon::Refresh, TextColor::Role(ColorRole::Warning))
                            .gap()
                            .text("pending"),
                    ),
                ),
                Element::new(
                    "inline-feedback",
                    Label::new(
                        RichText::from("One warning")
                            .gap()
                            .tinted_icon(Icon::Warning, TextColor::Role(ColorRole::Warning))
                            .gap()
                            .text("needs attention; an error")
                            .gap()
                            .tinted_icon(Icon::Error, TextColor::Role(ColorRole::Error))
                            .gap()
                            .text("can be opened for details")
                            .gap()
                            .tinted_icon(Icon::Info, TextColor::Role(ColorRole::Primary))
                            .text("."),
                    ),
                ),
                Element::new(
                    "inline-mixed-size",
                    Label::new(
                        RichText::new()
                            .span(TextSpan::new("Workspace").size(Length::new(20.0)?))
                            .gap()
                            .tinted_icon(Icon::Settings, TextColor::Role(ColorRole::Primary))
                            .gap()
                            .text("contains ")
                            .span({
                                let span = TextSpan::new("24").color_role(ColorRole::Warning);
                                match inline_font {
                                    Some(font) => span.font(font),
                                    None => span,
                                }
                            })
                            .text(" saved items")
                            .gap()
                            .tinted_icon(Icon::Save, TextColor::Role(ColorRole::Success))
                            .gap()
                            .text("ready to share")
                            .gap()
                            .icon(Icon::Link)
                            .text("."),
                    ),
                ),
            ],
        ),
        section(
            "shared-icons",
            "Shared icons across controls",
            [
                Element::new(
                    "select",
                    Select::new(
                        ui,
                        ui.signal(0),
                        [
                            Choice::new(0, "Settings").leading_icon(Icon::Settings),
                            Choice::new(1, "Saved items").leading_icon(Icon::Save),
                        ],
                    )?,
                )
                .with_label("Shared icon choice"),
                Element::new(
                    "menu",
                    Menu::new(
                        ui,
                        RichText::from("Actions").leading_icon(Icon::MoreHorizontal),
                        vec![
                            MenuItem::new("save", "Save", |_| Ok(())).leading_icon(Icon::Save),
                            MenuItem::submenu(
                                "more",
                                "More",
                                vec![
                                    MenuItem::new("info", "Information", |_| Ok(()))
                                        .leading_icon(Icon::Info),
                                ],
                            ),
                        ],
                    )?,
                ),
                Element::new(
                    "icon-actions",
                    Wrap::new([
                        Element::new(
                            "alternate-icon",
                            Button::new("Change expand icon", move |_| {
                                icon_manager.set(Icon::ChevronDown, alternate_icon.clone())
                            })
                            .leading_icon(Icon::ChevronDown),
                        ),
                        Element::new(
                            "default-icons",
                            Button::new("Restore icons", move |_| reset_icons.set_overrides([]))
                                .leading_icon(Icon::Refresh),
                        ),
                    ]),
                ),
            ],
        ),
        section(
            "icon-packs",
            "Built-in roles alongside Material Symbols",
            [Element::new(
                "symbol-comparison",
                Wrap::new(symbol_samples.into_iter().map(|(title, builtin, symbol)| {
                    Element::new(
                        title,
                        Label::new(
                            RichText::new()
                                .icon(builtin)
                                .gap()
                                .icon(symbol)
                                .gap()
                                .text(title),
                        ),
                    )
                })),
            )],
        ),
        section(
            "icon-catalog",
            "Icon buttons",
            [
                Element::new("icons", Wrap::new(examples)),
                Element::new(
                    "icon-status",
                    Label::new(status.read_only()).leading_icon(Icon::Info),
                ),
            ],
        ),
        section(
            "panel-header",
            "Panel header composition",
            [
                Element::new(
                    "header",
                    RegionLayout::new()
                        .center(Element::new(
                            "title",
                            Label::new("Output 1").leading_icon(Icon::Power),
                        ))
                        .right(Element::new(
                            "actions",
                            Row::new([
                                Element::new(
                                    "settings",
                                    Button::icon(Icon::Settings, "Panel settings", |_| Ok(())),
                                ),
                                Element::new(
                                    "more",
                                    Button::icon(Icon::MoreHorizontal, "Panel actions", |_| Ok(())),
                                ),
                                Element::new(
                                    "close",
                                    Button::icon(Icon::Close, "Close panel", |_| Ok(())),
                                ),
                            ]),
                        )),
                ),
                label("content", "Ordinary content can follow the header."),
                Element::new(
                    "footer",
                    Row::new([
                        Element::new(
                            "download",
                            Button::new("Export", |_| Ok(())).leading_icon(Icon::Download),
                        ),
                        Element::new(
                            "link",
                            Button::new("Link", |_| Ok(())).leading_icon(Icon::Link),
                        ),
                    ]),
                ),
            ],
        ),
    ]))
}

pub(crate) fn button_adornments(status: &Signal<String>) -> Element {
    let mut trailing_buttons = Vec::new();
    for (key, title, icon, role) in [
        ("save-right", "Save changes", Icon::Save, ColorRole::Success),
        (
            "download-right",
            "Download",
            Icon::Download,
            ColorRole::Primary,
        ),
        (
            "review-right",
            "Review warnings",
            Icon::Warning,
            ColorRole::Warning,
        ),
        (
            "delete-right",
            "Delete item",
            Icon::Delete,
            ColorRole::Error,
        ),
        (
            "search-right",
            "Search library",
            Icon::Search,
            ColorRole::Primary,
        ),
        (
            "continue-right",
            "Continue",
            Icon::ChevronRight,
            ColorRole::Success,
        ),
    ] {
        let output = status.clone();
        // Semantic color stays in the icon; labels on neutral buttons keep OnButton.
        let content = RichText::new()
            .span(TextSpan::new(title))
            .gap()
            .tinted_icon(icon, TextColor::Role(role));
        trailing_buttons.push(Element::new(
            key,
            Button::new(content, move |_| output.set(format!("{title} activated"))),
        ));
    }
    section(
        "trailing-icon-buttons",
        "Color the icon, keep the label neutral",
        [
            intro(
                "tint-help",
                "The trailing icons use theme colors for success, warnings and errors. The labels keep the standard button text color.",
            ),
            Element::new("colored-actions", Wrap::new(trailing_buttons)),
        ],
    )
}

/// Keep the large scrolling example reproducible without repeating the guide.
fn interrupt_document() -> String {
    let mut text = include_str!("../../assets/VBlank.ReadMe")
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    text.push_str("\n9. Simulated display loop trace\n\nEvery 128th pass takes three fields. The counter starts at $FFFE.\n\n    Pass     Previous   Current   Elapsed\n");
    let mut previous = 0xfffe_u16;
    for pass in 1..=36_000 {
        let elapsed = if pass % 128 == 0 { 3 } else { 1 };
        let current = previous.wrapping_add(elapsed);
        text.push_str(&format!(
            "    {pass:05}       ${previous:04X}     ${current:04X}         {elapsed}\n"
        ));
        previous = current;
    }
    text
}

#[test]
fn simulated_interrupt_trace_wraps_and_accounts_for_slow_passes() {
    let text = interrupt_document();
    assert!(!text.contains('\r'));
    assert!(pert_ui_extras::document::TextDocument::new(&text).is_ok());
    let mut trace = text
        .lines()
        .skip_while(|line| !line.starts_with("    00001"));
    assert_eq!(
        trace.next(),
        Some("    00001       $FFFE     $FFFF         1")
    );
    assert_eq!(
        trace.next(),
        Some("    00002       $FFFF     $0000         1")
    );
    assert_eq!(
        trace.nth(125),
        Some("    00128       $007D     $0080         3")
    );
    assert_eq!(
        trace.last(),
        Some("    36000       $8ECF     $8ED0         1")
    );
}

pub(crate) fn documents(ui: &Runtime) -> Result<Element, crate::GalleryError> {
    use pert_ui_extras::document::{
        Document, DocumentDecoration::*, DocumentDecorations, TextDocument,
    };
    let text = interrupt_document();
    // Review the original snapshot once. Editing hides this review until undo
    // restores the exact text revision. The preview stays undecorated.
    let doc = TextDocument::new(&text).map_err(pert_ui::ApplicationError::new)?;
    let mut marks = Vec::new();
    let mut start = 0;
    for (line, paragraph) in text.split_inclusive('\n').enumerate() {
        let content = paragraph.trim_end();
        if content == "VBlank.ReadMe"
            || content
                .split_once(". ")
                .is_some_and(|(number, _)| number.parse::<u8>().is_ok())
        {
            marks.push(Foreground(start..start + content.len(), ColorRole::Primary));
        }
        if content.starts_with("WARNING") {
            marks.push(Underline(
                start..start + "WARNING".len(),
                ColorRole::Warning,
            ));
            marks.push(Gutter(line, ColorRole::Warning));
        }
        start += paragraph.len();
    }
    let review = DocumentDecorations::new(&doc, marks).map_err(pert_ui::ApplicationError::new)?;
    let marks = ui.signal(Some(review));
    let value = ui.signal(doc);
    Ok(page([section(
        "document-pair",
        "One document, two views",
        [
            intro(
                "document-help",
                "The editor highlights headings and marks warnings in the margin of an Amiga interrupt guide. Edit the text to hide the original review, then undo to restore it. The preview shares the text and keeps its own selection.",
            ),
            stage(
                "document-edit-stage",
                220,
                Element::new(
                    "document-edit",
                    Document::edit(value.clone())
                        .decorations(marks.read_only())
                        .line_numbers(true)
                        .highlight_caret_line(true),
                )
                .with_label("Document editor"),
            ),
            label("document-preview-label", "Read-only preview"),
            stage(
                "document-view-stage",
                145,
                Element::new("document-view", Document::view(value.read_only()))
                    .with_label("Document preview"),
            ),
        ],
    )]))
}
