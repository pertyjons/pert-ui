//! The Controls › Chips & multiple choice page: static and removable chips owned
//! by application data, and breadcrumbs over a sample folder path.
use crate::card::Beside;
use crate::gallery::{intro, label, page, section};
use pert_ui::prelude::*;

const TAGS: [&str; 5] = ["Draft", "Review", "Urgent", "Shared", "Archived"];

/// The application side of the removable chips: one chip per tag keyed by the
/// tag, described again by a `Dynamic` whenever the data changes. A chip only
/// reports removal; this owner removes the tag.
fn tag_editor(tags: &Signal<Vec<String>>, status: &Signal<String>) -> Element {
    let (data, status) = (tags.clone(), status.clone());
    Dynamic::new(tags, move |_, tags| {
        if tags.is_empty() {
            return label("no-tags", "No tags. Press Reset tags.");
        }
        let chips = tags.iter().map(|tag| {
            let (data, status, removed) = (data.clone(), status.clone(), tag.clone());
            Chip::removable(tag.clone(), move |_| {
                data.update(|list| list.retain(|tag| *tag != removed))?;
                status.set(format!("Removed tag {removed}"))
            })
            .key(tag.clone())
        });
        Wrap::new(chips).key("chips")
    })
    .key("tag-editor")
}

fn all_tags() -> Vec<String> {
    TAGS.iter().map(|tag| (*tag).to_owned()).collect()
}

fn chips_section(ui: &Runtime, status: &Signal<String>) -> Result<Element, RuntimeError> {
    let tags = ui.signal(all_tags());
    let reset = tags.clone();
    let none_left = tags.map(Vec::is_empty)?;
    Ok(section(
        "chip-section",
        "Chips",
        [
            intro(
                "chip-help",
                "Static chips take no Tab stop. Removable chips take one each: Delete, \
                 Backspace or the × button asks the owner to remove the tag, and focus \
                 moves on to the next chip.",
            ),
            Element::new(
                "static-chips",
                Wrap::new([
                    Element::new("chip-info", Chip::new("Info").leading_icon(Icon::Info)),
                    Element::new("chip-plain", Chip::new("Plain")),
                    Element::new(
                        "chip-locked",
                        Chip::removable("Locked", |_| Ok(())).disabled(),
                    ),
                ]),
            ),
            tag_editor(&tags, status),
            Element::new(
                "reset-tags",
                Button::new("Reset tags", move |_| reset.set(all_tags())),
            ),
            intro("tag-list-help", "Remove a chip to update the list below."),
            Each::new(&tags, Clone::clone, |_, tag| Label::new(format!("• {tag}")))
                .within(|rows| Column::new(rows).key("rows"))
                .key("tag-list"),
            Show::new(none_left, |_| label("note", "Every tag was removed.")).key("no-tags-note"),
        ],
    ))
}

/// A sample folder path, outermost first: (key, label).
const FOLDERS: [(&str, &str); 6] = [
    ("/", "Computer"),
    ("/home", "home"),
    ("/home/user", "user"),
    ("/home/user/projects", "projects"),
    ("/home/user/projects/album", "album"),
    ("/home/user/projects/album/mixes", "mixes"),
];

/// The application side of a breadcrumb: it keeps the current folder, and a
/// `Dynamic` describes the breadcrumb again after a navigation. `crumbs` is the
/// breadcrumb's key, distinct for each location on the page.
fn location(
    key: &str,
    crumbs: &'static str,
    path: &Signal<String>,
    status: &Signal<String>,
) -> Element {
    let (target, status) = (path.clone(), status.clone());
    Dynamic::new(path, move |_, path| {
        let segments = FOLDERS
            .iter()
            .filter(|(key, _)| path.starts_with(key))
            .map(|(key, label)| BreadcrumbSegment::new(*key, *label));
        let (target, status) = (target.clone(), status.clone());
        let breadcrumb = Breadcrumb::new(segments, move |_, key| {
            target.set(key.to_owned())?;
            status.set(format!("Navigated to {key}"))
        });
        match breadcrumb {
            Ok(breadcrumb) => breadcrumb.key(crumbs),
            Err(error) => label(crumbs, format!("The folder path is invalid: {error}")),
        }
    })
    .key(key)
}

fn deepest() -> String {
    FOLDERS[FOLDERS.len() - 1].0.to_owned()
}

pub(crate) fn breadcrumb_section(
    ui: &Runtime,
    status: &Signal<String>,
) -> Result<Element, RuntimeError> {
    let path = ui.signal(deepest());
    let reset = path.clone();
    let location = |key: &str, crumbs| location(key, crumbs, &path, status);
    let narrow = SizeLimits::new(Size::new(0.0, 0.0)?, Constraints::new(Some(260.0), None)?)?;
    Ok(section(
        "breadcrumb-section",
        "Breadcrumbs",
        [
            intro(
                "breadcrumb-help",
                "Activate a folder to navigate up; the last segment is the current folder. \
                 Both breadcrumbs follow one location. The narrow one collapses its middle \
                 folders behind the … button.",
            ),
            location("wide-location", "wide-crumbs"),
            Element::new(
                "narrow-frame",
                Container::new(location("narrow-location", "narrow-crumbs"))
                    .size_limits(narrow)
                    .padding(MetricRole::ItemGap)
                    .background_role(ColorRole::SurfaceContainer)
                    .border_role(ColorRole::PanelBorder),
            ),
            Element::new(
                "current-folder",
                Label::new(
                    path.read_only()
                        .map(|path| format!("Current folder: {path}"))?,
                ),
            ),
            Element::new(
                "open-deepest",
                Button::new("Open mixes", move |_| reset.set(deepest())),
            ),
        ],
    ))
}

/// Sample options for the multi-select choosers: (value, label).
const INSTRUMENTS: [(&str, &str); 16] = [
    ("bass", "Bass"),
    ("cello", "Cello"),
    ("clarinet", "Clarinet"),
    ("drums", "Drums"),
    ("flute", "Flute"),
    ("guitar", "Guitar"),
    ("harp", "Harp"),
    ("horn", "Horn"),
    ("oboe", "Oboe"),
    ("organ", "Organ"),
    ("piano", "Piano"),
    ("synth", "Synthesizer"),
    ("trombone", "Trombone"),
    ("trumpet", "Trumpet"),
    ("viola", "Viola"),
    ("violin", "Violin"),
];

fn instruments() -> Vec<Choice<&'static str>> {
    INSTRUMENTS
        .iter()
        .map(|(value, label)| {
            let choice = Choice::new(*value, *label);
            if *value == "organ" {
                choice.disabled()
            } else {
                choice
            }
        })
        .collect()
}

/// A chooser with a line below that mirrors its bound value.
fn chooser(
    ui: &Runtime,
    key: &str,
    chosen: &[&'static str],
    commit: MultiSelectCommit,
) -> Result<[Element; 2], RuntimeError> {
    let value = ui.signal(chosen.to_vec());
    let mirror = value.map(|values| format!("Bound value: [{}]", values.join(", ")))?;
    let chooser = MultiSelect::new(ui, value, instruments())?
        .commit(commit)
        .placeholder("Choose instruments…");
    Ok([
        Element::new(key, chooser).with_label("Instruments"),
        Element::new(format!("{key}-value"), Label::new(mirror)),
    ])
}

fn multi_select_section(ui: &Runtime) -> Result<Element, RuntimeError> {
    let [each, each_value] = chooser(
        ui,
        "instruments",
        &["piano", "violin"],
        MultiSelectCommit::EachToggle,
    )?;
    let [close, close_value] = chooser(ui, "ensemble", &["cello"], MultiSelectCommit::OnClose)?;
    Ok(section(
        "multi-select-section",
        "Multi-select",
        [
            intro(
                "multi-select-help",
                "Open either chooser, toggle an instrument and watch the bound value. Press Escape to compare the results. If you typed a filter, the first Escape clears it.",
            ),
            Beside::new(
                Column::new([
                    Label::new("On each toggle")
                        .style(TextStyle::Heading)
                        .key("each-title"),
                    each,
                    each_value,
                    intro(
                        "each-help",
                        "Each change is saved immediately, even if you close with Escape.",
                    ),
                ])
                .key("each-toggle"),
                330.,
                Column::new([
                    Label::new("On close")
                        .style(TextStyle::Heading)
                        .key("close-title"),
                    close,
                    close_value,
                    intro(
                        "close-help",
                        "Tab out or click outside to save. Escape discards the changes.",
                    ),
                ])
                .key("on-close"),
                330.,
            )
            .key("commit-modes"),
            intro(
                "chooser-keys",
                "Type to filter, move with the arrows and press Enter to toggle. Organ is disabled. Remove a chip with ×, Delete or Backspace.",
            ),
        ],
    ))
}

pub(crate) fn chips_and_choices(
    ui: &Runtime,
    status: &Signal<String>,
) -> Result<Element, RuntimeError> {
    Ok(page([
        multi_select_section(ui)?,
        chips_section(ui, status)?,
    ]))
}
