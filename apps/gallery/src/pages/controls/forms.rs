//! Forms that adapt to their panel, and the status of a field.
use crate::gallery::{frame, intro, page, section, stage};
use pert_ui::component::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

// The application owns the rules: the library only presents what is published.
pub(crate) fn adaptive_form(ui: &Runtime) -> Result<Element, RuntimeError> {
    let profile = Form::new([
        Element::new(
            "name-field",
            Field::new(Element::new(
                "name",
                TextField::new(ui.signal("Ada".to_owned())),
            ))
            .label("Name")
            .help("Keep typing while resizing this panel."),
        ),
        Element::new(
            "city-field",
            Field::new(Element::new(
                "city",
                TextField::new(ui.signal("Stockholm".to_owned())),
            ))
            .label("City"),
        ),
        Element::new(
            "count-field",
            Field::new(Element::new("count", IntegerInput::new(ui.signal(3))))
                .label("Copies")
                .help("A draft saves on Enter or focus loss."),
        ),
        Element::new(
            "notes-field",
            Field::new(Element::new(
                "notes",
                TextArea::new(
                    ui.signal("Bring the Amiga 500 and a box of blank disks.".to_owned()),
                ),
            ))
            .label("Notes"),
        ),
    ]);
    Ok(page([frame(
        "form-example",
        "A form in a panel",
        [
            intro(
                "form-help",
                "Drag the divider: fields use the panel width to choose columns. Narrow panels scroll instead of shrinking controls below a usable width. Labels and messages stay with their control.",
            ),
            stage(
                "form-stage",
                360,
                Element::new(
                    "form-split",
                    SplitPane::new(
                        SplitAxis::LeftRight,
                        Element::new(
                            "profile-viewport",
                            ScrollArea::new(Element::new("profile", profile))
                                .axes(ScrollAxes::Both),
                        ),
                        Element::new(
                            "explanation",
                            Label::new(
                                "The form adapts to its allocation, independently of the window.",
                            ),
                        ),
                    )
                    .sizing(SplitSizing::ratio(0.75)?),
                ),
            ),
        ],
    )]))
}

pub(crate) fn field_status(ui: &Runtime) -> Result<Element, RuntimeError> {
    let form = FormFields::new(ui);
    let name = ui.signal(String::new());
    let notes = ui.signal("Test the fast loader on a stock 1541.".to_owned());
    let name_status = form.field("name")?;
    let notes_status = form.field("notes")?;
    let outcome = ui.signal("Press Check to apply the application's rules.".to_owned());
    let (check_form, check_name, check_notes) = (form.clone(), name.clone(), notes.clone());
    let (check_name_status, check_notes_status) = (name_status.clone(), notes_status.clone());
    let check_outcome = outcome.clone();
    let (clear_name_status, clear_notes_status) = (name_status.clone(), notes_status.clone());
    let clear_outcome = outcome.clone();
    Ok(page([
        section(
            "field-status-page",
            "Label, help and status around any control",
            [Element::new(
                "field-status-form",
                Column::new([
                    intro(
                        "field-status-help",
                        "A Field wraps one control. The application checks its own rules and publishes a status; an error outlines the control, replaces the help line and receives focus.",
                    ),
                    Element::new(
                        "name-status-field",
                        Field::new(Element::new("status-name", TextField::new(name)))
                            .label("Name")
                            .help("Required. Leave it empty and press Check.")
                            .form(&name_status),
                    ),
                    Element::new(
                        "notes-status-field",
                        Field::new(Element::new("status-notes", TextArea::new(notes)))
                            .label("Notes")
                            .help("More than 40 characters produces a warning.")
                            .form(&notes_status),
                    ),
                    Element::new(
                        "field-status-actions",
                        Wrap::new([
                            Element::new(
                                "check-fields",
                                Button::new("Check", move |cx| {
                                    check_name_status.set(
                                        if check_name.get()?.trim().is_empty() {
                                            FieldStatus::error("A name is required")
                                        } else {
                                            FieldStatus::Normal
                                        },
                                    )?;
                                    check_notes_status.set(
                                        if check_notes.get()?.chars().count() > 40 {
                                            FieldStatus::warning(
                                                "Long notes are truncated in lists",
                                            )
                                        } else {
                                            FieldStatus::Normal
                                        },
                                    )?;
                                    let summary = check_form.summary().get()?;
                                    check_outcome.set(format!(
                                        "{} error(s), {} warning(s)",
                                        summary.errors(),
                                        summary.warnings()
                                    ))?;
                                    check_form.focus_first_error(cx).map(|_| ())
                                }),
                            ),
                            Element::new(
                                "clear-fields",
                                Button::new("Clear status", move |_| {
                                    clear_name_status.clear()?;
                                    clear_notes_status.clear()?;
                                    clear_outcome.set("Status cleared.".to_owned())
                                }),
                            ),
                        ]),
                    ),
                    Element::new("field-status-outcome", Label::new(outcome.read_only())),
                ]),
            )],
        ),
        every_field_status(ui)?,
    ]))
}

/// The four statuses side by side at rest, each as an application would
/// publish it for the value its field holds.
fn every_field_status(ui: &Runtime) -> Result<Element, RuntimeError> {
    // A fixed width each, so the four line up and reflow in a narrow window.
    let width = SizeLimits::new(Size::new(208., 0.)?, Constraints::new(Some(208.), None)?)?;
    let field = |key: &str, title: &str, value: &str, status: FieldStatus| {
        Container::new(Element::new(
            key,
            Field::new(Element::new(
                "input",
                TextField::new(ui.signal(value.to_owned())),
            ))
            .label(title)
            .help("Help says what belongs here.")
            .status(status),
        ))
        .size_limits(width)
        .key(format!("{key}-cell"))
    };
    Ok(section(
        "every-status",
        "Every status at rest",
        [
            intro(
                "every-status-help",
                "The application sets a field's status, typically from its own validation: a warning for a value it saves anyway, an error for one it will not save, and pending while a check runs. The message takes the help line's place. These fields keep a fixed status whatever is typed.",
            ),
            Element::new(
                "statuses",
                Wrap::new([
                    field("normal", "Normal", "Ada", FieldStatus::Normal),
                    field(
                        "warning",
                        "Warning",
                        "A rather long note",
                        FieldStatus::warning("Long notes are cut in lists"),
                    ),
                    field(
                        "error",
                        "Error",
                        "",
                        FieldStatus::error("A name is required"),
                    ),
                    field(
                        "pending",
                        "Pending",
                        "admin",
                        FieldStatus::pending("Checking the name"),
                    ),
                ])
                .gap(MetricRole::SectionGap),
            ),
        ],
    ))
}
