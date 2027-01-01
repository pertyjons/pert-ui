//! Buttons, switches, choices and the keyboard, and the other control pages.
mod colors;
mod families;
mod forms;
mod parameters;
mod popups;
mod progress;
mod toolbar;
mod typography;
mod wheel;
use crate::gallery::{counter, intro, label, page, section};
use crate::samples::KeyPad;
pub(crate) use colors::colors;
pub(crate) use families::parameter_families;
pub(crate) use forms::{adaptive_form, field_status};
pub(crate) use parameters::input;
use pert_ui::prelude::*;
pub(crate) use popups::popups;
pub(crate) use progress::progress;
#[cfg(target_arch = "wasm32")]
use std::{cell::RefCell, rc::Rc};
pub(crate) use toolbar::toolbar_page;
pub(crate) use typography::typography;

pub(crate) fn buttons(
    ui: &Runtime,
    status: &Signal<String>,
) -> Result<Element, crate::GalleryError> {
    let message = ui.signal("This label follows a signal.".to_owned());
    // Each completed press counts beside the button; a cancelled one does not.
    let presses = ui.signal(0_u32);
    let standard = {
        let (presses, status) = (presses.clone(), status.clone());
        Button::new("Standard action", move |_| {
            presses.update(|n| *n = n.saturating_add(1))?;
            status.set("Standard action activated".to_owned())
        })
        .key("standard")
    };
    let pressed = presses.map(|count| match count {
        0 => "Not pressed yet".to_owned(),
        1 => "Pressed once".to_owned(),
        count => format!("Pressed {count} times"),
    })?;
    Ok(page([
        crate::pages::bench::button(ui)?,
        section(
            "buttons",
            "Buttons and bound labels",
            [
                intro(
                    "help",
                    "Press Standard action, then drag outside or press Escape to cancel. Only a completed press changes its count.",
                ),
                Element::new(
                    "actions",
                    Wrap::new([
                        standard,
                        Label::new(pressed)
                            .color_role(ColorRole::Muted)
                            .key("standard-count"),
                        Element::new(
                            "change",
                            Button::new("Change bound text", {
                                let message = message.clone();
                                move |_| {
                                    message
                                        .set("The signal changed; this label refreshed.".to_owned())
                                }
                            }),
                        ),
                    ]),
                ),
                Element::new("bound", Label::new(message.read_only())),
                counter(ui, "counter")?,
            ],
        ),
        crate::pages::text::button_adornments(status),
    ]))
}
const KEY_PAD_HELP: &str = "The keys show physical positions on a US keyboard. Hold A and S, wait for repeats, then release one. Other keys appear in the readout.";
pub(crate) fn keyboard() -> Element {
    page([section(
        "keyboard",
        "Multi-key input",
        [
            intro("help", KEY_PAD_HELP),
            Element::new("key-pad", KeyPad::default()).with_label("Physical keyboard"),
        ],
    )])
}

pub(crate) fn controls(ui: &Runtime) -> Result<Element, RuntimeError> {
    let enabled = ui.signal(true);
    let mode = ui.signal("first");
    let options = [
        Choice::new("first", "Amiga 500"),
        Choice::new("unavailable", "Amiga 600").disabled(),
        Choice::new("second", "Amiga 1200"),
    ];
    Ok(page([
        crate::pages::bench::on_off(ui)?,
        crate::pages::bench::choice(ui)?,
        section(
            "shared-controls",
            "One value, different controls",
            [
                intro(
                    "shared-help",
                    "Change either switch or choose a computer. The other control follows the same binding, even when disabled.",
                ),
                Wrap::new([
                    Checkbox::new(enabled.clone(), "Enabled").key("checkbox"),
                    Toggle::new(enabled.clone(), "Enabled").key("toggle"),
                    Checkbox::new(enabled, "Disabled mirror")
                        .disabled()
                        .key("disabled"),
                ])
                .key("boolean"),
                Wrap::new([
                    RadioGroup::new(mode.clone(), options.clone())?
                        .key("radio")
                        .with_label("Computer"),
                    Select::new(ui, mode, options)?
                        .key("dropdown")
                        .with_label("Computer"),
                ])
                .key("shared-mode"),
            ],
        ),
        proposal_example(ui)?,
        changing_choices(ui)?,
        grouped_choices(ui)?,
    ]))
}

fn grouped_choices(ui: &Runtime) -> Result<Element, RuntimeError> {
    let source = ui.signal("none");
    let modules = [
        ("LFO 1", ["lfo1-out", "lfo1-inverted"]),
        ("LFO 2", ["lfo2-out", "lfo2-inverted"]),
        ("Envelope 1", ["env1-out", "env1-inverted"]),
    ];
    let options = [Choice::new("none", "None")]
        .into_iter()
        .chain(ChoiceGroup::new(
            "Macros",
            [
                Choice::new("macro1", "Macro 1"),
                Choice::new("macro2", "Macro 2"),
            ],
        ))
        .chain(modules.into_iter().flat_map(|(module, [out, inverted])| {
            ChoiceGroup::new(
                module,
                [Choice::new(out, "Out"), Choice::new(inverted, "Inverted")],
            )
        }));
    Ok(section(
        "grouped-choices",
        "Grouped options in one dropdown",
        [
            intro(
                "grouped-help",
                "Open the list: each module's outputs sit under its heading, and the closed dropdown names the module beside the output.",
            ),
            Element::new(
                "modulation-source",
                Select::new(ui, source.clone(), options)?,
            )
            .with_label("Source"),
            label(
                "saved-modulation-source",
                source.map(|value| format!("Saved source: {value}"))?,
            ),
        ],
    ))
}

fn proposal_example(ui: &Runtime) -> Result<Element, RuntimeError> {
    let accepted = ui.signal(false);
    let proposal = ui.signal(None::<bool>);
    let writer = proposal.clone();
    let control = Dynamic::new(&accepted, move |_, &value| {
        let writer = writer.clone();
        Checkbox::controlled(value, "Enable preview", move |_, proposed| {
            writer.set(Some(proposed))
        })
        .key("controlled-checkbox")
    })
    .key("accepted-model");
    let pending = proposal.map(Option::is_some)?;
    let summary = proposal.map(|p| {
        match p {
            Some(true) => "Proposed: on",
            Some(false) => "Proposed: off",
            None => "No pending change",
        }
        .to_owned()
    })?;
    Ok(section(
        "proposals",
        "Application-controlled checkbox",
        [
            intro(
                "proposal-help",
                "Check Enable preview. The proposal appears below; the check mark changes when you accept it.",
            ),
            control,
            label("proposal-value", summary),
            Element::new(
                "accept-proposal",
                Button::new("Accept proposal", move |_| {
                    if let Some(value) = proposal.get()? {
                        accepted.set(value)?;
                        proposal.set(None)?;
                    }
                    Ok(())
                })
                .enabled(pending),
            ),
        ],
    ))
}

fn changing_choices(ui: &Runtime) -> Result<Element, RuntimeError> {
    let value = ui.signal("local");
    let remote = ui.signal(false);
    let descending = ui.signal(false);
    let options = ReadSignal::combine((&remote, &descending), |(available, descending)| {
        let sources = DataSource::new([
            ("local", "Local"),
            ("studio", "Studio"),
            ("remote", "Remote"),
        ])
        .filtered(|row| *available || row.0 != "remote");
        let direction = if *descending {
            SortDirection::Descending
        } else {
            SortDirection::Ascending
        };
        sources
            .sorted_by(direction, |a, b| a.1.cmp(b.1))
            .choices(|row| row.0, |row| row.1)
    })?;
    Ok(section(
        "changing-choices",
        "A changing option list",
        [
            intro(
                "source-help",
                "Press Update sources, then open the list. The Remote option appears or disappears after two seconds. The saved choice changes only when you choose an option.",
            ),
            Element::new(
                "reload-sources",
                Button::new("Update sources", move |cx| {
                    let remote = remote.clone();
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        cx.spawn(
                            || std::thread::sleep(std::time::Duration::from_secs(2)),
                            move |()| remote.toggle(),
                        )
                        .map(|_| ())
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        cx.defer(move |ui| {
                            let slot: Rc<RefCell<Option<pert_ui::IntervalTimer>>> =
                                Rc::new(RefCell::new(None));
                            let cancel_slot = slot.clone();
                            let timer =
                                ui.start_interval(std::time::Duration::from_secs(2), move |_| {
                                    if let Some(timer) = cancel_slot.borrow_mut().take() {
                                        timer.cancel();
                                    }
                                    remote.toggle()
                                })?;
                            *slot.borrow_mut() = Some(timer);
                            Ok(())
                        })
                        .map(|_| ())
                    }
                }),
            ),
            Checkbox::new(descending, "Sort sources Z to A").key("sort-sources"),
            Element::new("source-choice", Select::bound(ui, value.clone(), options))
                .with_label("Source"),
            label(
                "saved-source",
                value.map(|value| format!("Saved source: {value}"))?,
            ),
        ],
    ))
}
