//! One Soundtracker pattern, displayed as a read-only table.
use crate::gallery::{intro, page, section, stage};
use pert_ui::prelude::*;

pub(crate) fn pattern(ui: &Runtime) -> Result<Element, RuntimeError> {
    let selection = ListSelection::new(ui, SelectionMode::Single);
    selection.set_active(Some("00".into()))?;
    let table = TableController::new(
        ui,
        selection,
        [
            TableColumn::new("row", "Row").width(60.into()),
            TableColumn::new("ch1", "Channel 1").width(210.into()),
            TableColumn::new("ch2", "Channel 2").width(210.into()),
            TableColumn::new("ch3", "Channel 3").width(210.into()),
            TableColumn::new("ch4", "Channel 4").width(210.into()),
        ],
        TableSource::new(Pattern),
    )?;
    table.set_active_column(Some("ch1".into()))?;
    Ok(page([section(
        "echoing",
        "Echoing  ·  Banana  ·  Pattern 00",
        [
            intro(
                "legend",
                "Each channel shows the note, instrument and effect. C20 sets the volume to hexadecimal 20. Dots mark empty fields.",
            ),
            stage(
                "pattern-stage",
                440,
                Table::new(&table, 24.)?
                    .frozen_columns(1)
                    .cell_ranges(true)
                    .key("pattern-table")
                    .with_label("Echoing by Banana, pattern 00"),
            ),
        ],
    )]))
}

struct Pattern;

impl TableItems for Pattern {
    fn len(&self) -> usize {
        ECHOING.len()
    }
    fn key(&self, index: usize) -> Option<String> {
        ECHOING.get(index).map(|_| format!("{index:02}"))
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        let index = key.parse().ok()?;
        (self.key(index)? == key).then_some(index)
    }
    fn text(&self, index: usize, column: &str) -> Option<String> {
        let row = ECHOING.get(index)?;
        let value = match column {
            "row" => return self.key(index),
            "ch1" => row[0],
            "ch2" => row[1],
            "ch3" => row[2],
            "ch4" => row[3],
            _ => return None,
        };
        Some(value.to_owned())
    }
    fn cell(&self, index: usize, column: &str) -> Option<Element> {
        let text = self.text(index, column)?;
        let label = if column == "row" {
            let ink = if index.is_multiple_of(4) {
                ColorRole::Primary
            } else {
                ColorRole::Muted
            };
            Label::new(text).style(TextStyle::Monospace).color_role(ink)
        } else {
            let mut fields = text.split_whitespace();
            let span = |value: &str, role| {
                TextSpan::new(value.to_owned())
                    .style(TextStyle::Monospace)
                    .color_role(if value.starts_with('.') {
                        ColorRole::Muted
                    } else {
                        role
                    })
            };
            Label::new(
                RichText::new()
                    .span(span(fields.next()?, ColorRole::OnSurface))
                    .text("  ")
                    .span(span(fields.next()?, ColorRole::Info))
                    .text("  ")
                    .span(span(fields.next()?, ColorRole::Warning)),
            )
        };
        Some(label.key("value"))
    }
}

// Banana / The Electronic Knights, Echoing, Soundtracker pattern 00.
// https://demozoo.org/music/21901/ — note data only, no samples.
const ECHOING: [[&str; 4]; 64] = [
    ["C-2 01 ...", "C-2 05 ...", "C-2 07 ...", "C-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["C-2 01 C20", "C-2 06 ...", "... .. ...", "... .. ..."],
    ["... .. ...", "... .. ...", "... .. ...", "C-2 08 C20"],
    ["G-2 03 ...", "C-2 06 ...", "... .. ...", "A#1 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["C-2 02 ...", "C-3 05 ...", "... .. ...", "C-2 08 C10"],
    ["... .. ...", "... .. ...", "... .. ...", "A#1 08 C20"],
    ["G-2 04 ...", "C-2 06 ...", "C-2 07 ...", "C-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["C-2 02 ...", "G-1 06 ...", "... .. ...", "A#1 08 C10"],
    ["... .. ...", "... .. ...", "... .. ...", "C-2 08 C30"],
    ["C-2 01 ...", "A#1 06 ...", "... .. ...", "... .. ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["G-2 03 ...", "C-2 05 ...", "... .. ...", "C-2 08 C20"],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["C-2 01 ...", "C-2 05 ...", "C-2 07 ...", "... .. ..."],
    ["... .. ...", "... .. ...", "... .. ...", "C-2 08 C10"],
    ["C-2 01 C20", "C-2 06 ...", "... .. ...", "A#1 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["G-2 03 ...", "C-2 06 ...", "... .. ...", "C-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "A#1 08 C20"],
    ["C-2 02 ...", "C-3 05 ...", "... .. ...", "D-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "C-2 08 C20"],
    ["G-2 04 ...", "C-2 06 ...", "C-2 07 ...", "D#2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "D-2 08 C20"],
    ["C-2 02 ...", "G-1 06 ...", "... .. ...", "D-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "D#2 08 C20"],
    ["C-2 01 ...", "A#1 06 ...", "... .. ...", "C-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "D-2 08 C20"],
    ["G-2 03 ...", "G-1 06 ...", "... .. ...", "A#1 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "C-2 08 C20"],
    ["C-2 01 ...", "G-1 05 ...", "G-1 07 ...", "D-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "A#1 08 C20"],
    ["C-2 01 C20", "G-1 06 ...", "... .. ...", "... .. ..."],
    ["... .. ...", "... .. ...", "... .. ...", "D-2 08 C20"],
    ["G-2 03 ...", "G-1 06 ...", "... .. ...", "A#1 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["C-2 02 ...", "G-2 05 ...", "... .. ...", "... .. ..."],
    ["... .. ...", "... .. ...", "... .. ...", "A#1 08 C20"],
    ["G-2 04 ...", "G-1 06 ...", "G-1 07 ...", "G-1 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["C-2 02 ...", "D#1 06 ...", "... .. ...", "... .. ..."],
    ["... .. ...", "... .. ...", "... .. ...", "G-1 08 C30"],
    ["C-2 01 ...", "F-1 06 ...", "... .. ...", "... .. ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["G-2 03 ...", "G-1 05 ...", "... .. ...", "G-1 08 C20"],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["C-2 01 ...", "G-1 05 ...", "G-1 07 ...", "... .. ..."],
    ["... .. ...", "... .. ...", "... .. ...", "G-1 08 C10"],
    ["C-2 01 C20", "G-1 06 ...", "... .. ...", "G-1 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "... .. ..."],
    ["G-2 03 ...", "G-1 06 ...", "... .. ...", "A#1 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "G-1 08 C20"],
    ["C-2 02 ...", "G-2 05 ...", "... .. ...", "C-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "A#1 08 C20"],
    ["G-2 04 ...", "G-1 06 ...", "G-1 07 ...", "D#2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "C-2 08 C20"],
    ["C-2 02 ...", "G-1 06 ...", "... .. ...", "D-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "D#2 08 C20"],
    ["C-2 01 ...", "G-1 06 ...", "... .. ...", "C-2 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "D-2 08 C20"],
    ["G-2 03 ...", "A#1 05 ...", "... .. ...", "A#1 08 ..."],
    ["... .. ...", "... .. ...", "... .. ...", "C-2 08 C20"],
];
