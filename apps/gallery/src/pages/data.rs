//! Collection, file, drag and drop, image and vector drawing examples.
mod drag_and_drop;
pub(crate) mod files;
use crate::card::Beside;
use crate::gallery::{intro, label, page, section, stage};
use crate::samples::{BoxShadows, PathShadows, ReceiptReadout, VectorShapes};
pub(crate) use drag_and_drop::drag_and_drop;
pub(crate) use files::file_browser;
use pert_ui::Density;
use pert_ui::component::*;
use pert_ui::images;
use pert_ui::prelude::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// A growing catalog, of which only the ones near the viewport exist.
struct Catalog {
    count: usize,
    status: Signal<String>,
}
impl ListItems for Catalog {
    fn len(&self) -> usize {
        self.count
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < self.count).then(|| format!("entry-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        if index >= self.count {
            return None;
        }
        let status = self.status.clone();
        Some(
            Row::new([
                label("name", format!("Entry {}", index + 1)),
                Element::new(
                    "pick",
                    Button::new("Pick", move |_| {
                        status.set(format!("Picked entry {}", index + 1))
                    }),
                ),
            ])
            .into(),
        )
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        key.strip_prefix("entry-")?
            .parse()
            .ok()
            .filter(|index| *index < self.count)
    }
}

/// Describes a row reveal's progress for the virtual list's readout.
fn describe_row_reveal(status: &ListRevealStatus) -> String {
    match status {
        ListRevealStatus::Pending => "Row reveal: waiting for the list".to_owned(),
        ListRevealStatus::Mounted(_) => "Row reveal: found and mounted".to_owned(),
        ListRevealStatus::NotFound => "Row reveal: no row has that key".to_owned(),
        ListRevealStatus::Superseded => "Row reveal: replaced by a newer jump".to_owned(),
        _ => "Row reveal: cancelled".to_owned(),
    }
}

pub(crate) fn virtual_list(ui: &Runtime) -> Result<Element, RuntimeError> {
    const ROWS: usize = 100_000;
    // Pick reports beside the list rather than in the window's status bar.
    let picked = ui.signal("No entry picked yet.".to_owned());
    let count = ui.signal(ROWS);
    let controller = ListController::new(ui);
    let summary =
        ReadSignal::combine((&controller.mounted_count(), &count), |(mounted, total)| {
            let Some(mounted) = mounted else {
                return "Waiting for layout".to_owned();
            };
            format!(
                "Mounted {mounted} of {},{:03} rows",
                total / 1000,
                total % 1000
            )
        })?;
    let status = picked.clone();
    let catalog = count.read_only().map(move |count| {
        ListSource::new(Catalog {
            count: *count,
            status: status.clone(),
        })
    })?;
    let follow = controller.clone();
    let stop = controller.clone();
    let position = controller
        .scroll_position()
        .map(|position| match position {
            None => "Waiting for layout".to_owned(),
            Some(p) => format!("{:?} · {:.0} / {:.0} px", p.follow, p.offset, p.maximum),
        })?;
    let receipt = ui.signal(None::<ListRevealReceipt>);
    let reveal = |key: &str, text: &str, row: String| {
        let (controller, receipt) = (controller.clone(), receipt.clone());
        Element::new(
            key,
            Button::new(text, move |_| {
                // The receipt reports whether the row was found and mounted,
                // which the readout below shows when the list has served it.
                let started = controller.reveal(row.clone())?;
                receipt.set(Some(started))
            }),
        )
    };
    let entry = |number: usize| format!("entry-{}", number - 1);
    Ok(page([section(
        "virtual",
        "How many rows does a virtual list need?",
        [
            intro(
                "help",
                "Scroll or jump to a row. The count includes extra rows just beyond the viewport and any focused row kept alive off screen.",
            ),
            Element::new(
                "jumps",
                Wrap::new([
                    reveal("jump-first", "Reveal entry 1", entry(1)),
                    reveal("jump-middle", "Reveal entry 50,000", entry(50_000)),
                    reveal("jump-last", "Reveal entry 100,000", entry(ROWS)),
                    reveal(
                        "jump-missing",
                        "Reveal a missing entry",
                        "entry-none".into(),
                    ),
                ]),
            ),
            Element::new(
                "jump-status",
                ReceiptReadout::new(
                    receipt.read_only(),
                    ListRevealReceipt::status_binding,
                    describe_row_reveal,
                    "No row revealed yet.",
                ),
            ),
            Beside::new(
                stage(
                    "virtual-stage",
                    240,
                    Element::new(
                        "catalog",
                        // A row holds a button, 40 px with the row's spacing;
                        // a shorter fixed row height would cut it off.
                        VirtualList::new(catalog, 40.0)?.controller(controller.clone()),
                    )
                    .with_label("Catalog"),
                ),
                310.,
                Column::new([
                    Label::new(summary)
                        .style(TextStyle::Heading)
                        .key("mounted-rows"),
                    label("picked", picked.read_only()),
                    label("catalog-position", position),
                ])
                .key("catalog-details"),
                260.,
            )
            .key("catalog-preview")
            .structural(),
            Element::new(
                "tail-controls",
                Wrap::new([
                    Element::new(
                        "follow-end",
                        Button::new("Follow / resume", move |_| follow.set_follow_end(true)),
                    ),
                    Element::new(
                        "append",
                        Button::new("Append 10", move |_| {
                            count.update(|n| *n = n.saturating_add(10))
                        }),
                    ),
                    Element::new(
                        "stop-follow",
                        Button::new("Stop following", move |_| stop.set_follow_end(false)),
                    ),
                ]),
            ),
        ],
    )]))
}

// A grid, a tree and a table: three consumers of the one virtualized list and the
// one keyed selection. None of them virtualizes or navigates by itself.
struct Swatches(usize);
impl ListItems for Swatches {
    fn len(&self) -> usize {
        self.0
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < self.0).then(|| format!("swatch-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        if index >= self.0 {
            return None;
        }
        Some(
            Container::new(Element::new(
                "name",
                Label::new(format!("Item {}", index + 1)).overflow(TextOverflow::Ellipsis),
            ))
            .padding(Length::from(8))
            .into(),
        )
    }
    // What the item shows, so a filter matches what the user reads.
    fn text(&self, index: usize) -> Option<String> {
        (index < self.0).then(|| format!("Item {}", index + 1))
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        key.strip_prefix("swatch-")?
            .parse()
            .ok()
            .filter(|index| *index < self.0)
    }
}

/// A hierarchy generated from its keys: every folder has ten folders and ten
/// files, six levels deep, so it is far too large to build and is only ever asked
/// for the children of nodes the user expands.
struct Folders;
impl Folders {
    const DEPTH: usize = 6;
    fn is_folder(key: &str) -> bool {
        key.rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with("folder"))
            && key.split('/').count() < Self::DEPTH
    }
}
impl TreeItems for Folders {
    fn roots(&self) -> Vec<String> {
        (1..=10).map(|index| format!("folder-{index}")).collect()
    }
    fn children(&self, key: &str) -> Vec<String> {
        if !Self::is_folder(key) {
            return Vec::new();
        }
        (1..=10)
            .map(|index| format!("{key}/folder-{index}"))
            .chain((1..=10).map(|index| format!("{key}/file-{index}.txt")))
            .collect()
    }
    fn can_expand(&self, key: &str) -> bool {
        Self::is_folder(key)
    }
    fn build(&self, key: &str) -> Option<RowItem> {
        Some(Label::new(key.rsplit('/').next()?).into())
    }
    fn text(&self, key: &str) -> Option<String> {
        key.rsplit('/').next().map(str::to_owned)
    }
    // The hierarchy is generated, so the gallery treats its first levels as
    // the part already listed; a filter searches those and never generates
    // the millions of nodes below.
    fn known_children(&self, key: &str) -> Option<Vec<String>> {
        (key.split('/').count() < Self::FILTERED).then(|| self.children(key))
    }
}
impl Folders {
    /// How many levels a filter searches.
    const FILTERED: usize = 3;
}

/// Notes of one to five sentences, so their wrapped heights differ.
struct Notes(usize);
impl ListItems for Notes {
    fn len(&self) -> usize {
        self.0
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < self.0).then(|| format!("note-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        if index >= self.0 {
            return None;
        }
        let sentences = 1 + index % 5;
        let text = format!(
            "Note {}. {}",
            index + 1,
            "A sentence long enough to wrap in a narrow list. ".repeat(sentences)
        );
        Some(
            Container::new(Element::new("text", Label::new(text)))
                .padding(Length::from(6))
                .into(),
        )
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        key.strip_prefix("note-")?
            .parse()
            .ok()
            .filter(|index| *index < self.0)
    }
}

/// Notes the user wrote, by sample number, over the generated ones.
type WrittenNotes = Rc<RefCell<std::collections::HashMap<u32, String>>>;

/// 100,000 rows in whatever order the gallery, playing the application, chose.
struct Measurements {
    count: u32,
    descending: bool,
    notes: WrittenNotes,
}
impl Measurements {
    /// A written note, or the generated one.
    fn note(&self, number: u32) -> String {
        match self.notes.borrow().get(&number) {
            Some(note) => note.clone(),
            None => (if number.is_multiple_of(7) {
                "every seventh"
            } else {
                ""
            })
            .to_owned(),
        }
    }
    fn number(&self, index: usize) -> Option<u32> {
        let index = u32::try_from(index)
            .ok()
            .filter(|index| *index < self.count)?;
        Some(if self.descending {
            self.count - index
        } else {
            index + 1
        })
    }
}
impl TableItems for Measurements {
    fn len(&self) -> usize {
        self.count as usize
    }
    fn key(&self, index: usize) -> Option<String> {
        self.number(index).map(|number| format!("sample-{number}"))
    }
    fn cell(&self, index: usize, column: &str) -> Option<Element> {
        if column == "progress" {
            // A growing bar beside its percentage: in a narrow column the bar
            // gives up width so the percentage stays in the cell.
            let percent = self.number(index)? % 101;
            return Some(
                Row::new([
                    ProgressBar::new(ProgressStatus::of(u64::from(percent), 100))
                        .key("bar")
                        .with_grow(1),
                    Label::new(format!("{percent}%")).key("percent"),
                ])
                .key("cell"),
            );
        }
        let text = self.text(index, column)?;
        Some(Element::new("text", Label::new(text)))
    }
    // The same text the cell shows, so content search finds rows that are
    // not mounted by what they would show.
    fn text(&self, index: usize, column: &str) -> Option<String> {
        let number = self.number(index)?;
        Some(match column {
            "sample" => format!("Sample {number}"),
            "value" => format!("{:.3}", f64::from(number).sqrt()),
            "note" => self.note(number),
            "square" => (u64::from(number) * u64::from(number)).to_string(),
            "cube" => (u64::from(number).pow(3)).to_string(),
            "parity" => (if number % 2 == 0 { "even" } else { "odd" }).to_owned(),
            "progress" => format!("{}%", number % 101),
            _ => return None,
        })
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        let number: u32 = key.strip_prefix("sample-")?.parse().ok()?;
        (1..=self.count).contains(&number).then(|| {
            (if self.descending {
                self.count - number
            } else {
                number - 1
            }) as usize
        })
    }
}

struct Soundtrack {
    key: &'static str,
    game: &'static str,
    composer: &'static str,
    platform: &'static str,
}

impl Soundtrack {
    fn column(&self, column: &str) -> &'static str {
        match column {
            "game" => self.game,
            "composer" => self.composer,
            _ => "",
        }
    }
}

pub(crate) fn collections(ui: &Runtime) -> Result<Element, RuntimeError> {
    // The gallery switches density on this mounted page, and a mounted table
    // keeps its row height, so its rows hold the Note editor at the largest
    // ControlHeight of the densities the gallery offers.
    let theme = ui.theme();
    let mut row_height = 0.0_f32;
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        row_height = row_height.max(theme.metrics(density)?.metric(MetricRole::ControlHeight));
    }
    const ROWS: u32 = 100_000;
    // A selection's active key is an `Option<String>`; mapping it to text
    // gives an ordinary bound label that follows the selection.
    let picked = |key: &str, selection: &ListSelection| -> Result<Element, RuntimeError> {
        let text = selection.active().map(|active| match active {
            Some(key) => format!("Active item: {key}"),
            None => "Active item: none".to_owned(),
        })?;
        Ok(Element::new(key, Label::new(text)))
    };
    // Each collection reports its selection changes with their origin.
    let changes = |key: &str, name: &'static str| {
        let line = ui.signal(format!("{name}: no selection change yet."));
        let writer = line.clone();
        let report = move |_: &mut EventContext, change: &ListSelectionChange| {
            let origin = if change.origin == ChangeOrigin::User {
                "you"
            } else {
                "the application"
            };
            let active = change.active.as_deref().unwrap_or("none");
            writer.set(format!(
                "{name}: {} selected, active {active}, changed by {origin}.",
                change.selected.len()
            ))
        };
        (Element::new(key, Label::new(line.read_only())), report)
    };
    let (grid_changes, report_grid) = changes("grid-changes", "Grid");
    let (tree_changes, report_tree) = changes("tree-changes", "Tree");
    let (table_changes, report_table) = changes("table-changes", "Table");
    let grid_selection = ListSelection::new(ui, SelectionMode::Multiple);
    let swatches = ui.signal(ListSource::new(Swatches(10_000)));
    let grid_filter = ListFilter::new(ui, swatches.read_only())?.selection(grid_selection.clone());
    let grid = VirtualList::new(grid_filter.items(), 48.0)?
        .lanes(5)?
        .selection(grid_selection.clone())
        .on_selection_change(report_grid);
    // A filter applies once typing pauses, since each query reads every row.
    let pause = std::time::Duration::from_millis(200);
    let tree_state = TreeController::new(
        ui,
        ListSelection::new(ui, SelectionMode::Single),
        TreeSource::new(Folders),
    )?;
    let written = WrittenNotes::default();
    let table_state = TableController::new(
        ui,
        ListSelection::new(ui, SelectionMode::Single),
        [
            TableColumn::new("sample", "Sample")
                .width(Length::new(160.0)?)
                .resizable(true)
                .sortable(true),
            TableColumn::new("value", "Square root")
                .width(Length::new(160.0)?)
                .resizable(true)
                .movable(true),
            TableColumn::new("square", "Square")
                .width(Length::new(160.0)?)
                .resizable(true)
                .movable(true),
            TableColumn::new("cube", "Cube")
                .width(Length::new(200.0)?)
                .resizable(true)
                .movable(true),
            TableColumn::new("parity", "Parity")
                .width(Length::new(120.0)?)
                .resizable(true)
                .movable(true),
            TableColumn::new("note", "Note")
                .width(Length::new(200.0)?)
                .editable(true),
            TableColumn::new("progress", "Progress")
                .width(Length::new(160.0)?)
                .resizable(true),
        ],
        TableSource::new(Measurements {
            count: ROWS,
            descending: false,
            notes: written.clone(),
        }),
    )?;
    table_state.set_row_markers([
        ("sample-2".into(), ColorRole::Primary),
        ("sample-5".into(), ColorRole::Warning),
        ("sample-99999".into(), ColorRole::Success),
    ])?;
    let sorted = table_state.clone();
    // The order the gallery shows, which a saved note keeps.
    let descending = Rc::new(std::cell::Cell::new(false));
    let (order, sorted_notes) = (descending.clone(), written.clone());
    let (editing, saved_order) = (written.clone(), descending.clone());
    let republish = table_state.clone();
    let cell = ui.signal("Press Enter on a cell.".to_owned());
    let opened = cell.clone();
    let notes = VirtualList::estimated(ui.signal(ListSource::new(Notes(5_000))).read_only(), 40.0)?;
    // Two views of the same records share keys, even when their orders differ.
    let soundtracks = DataSource::new([
        Soundtrack {
            key: "turrican-ii",
            game: "Turrican II",
            composer: "Chris Hülsbeck",
            platform: "Amiga",
        },
        Soundtrack {
            key: "karate",
            game: "International Karate",
            composer: "Rob Hubbard",
            platform: "C64",
        },
        Soundtrack {
            key: "last-ninja",
            game: "The Last Ninja",
            composer: "Ben Daglish & Anthony Lees",
            platform: "C64",
        },
        Soundtrack {
            key: "beast",
            game: "Shadow of the Beast",
            composer: "David Whittaker",
            platform: "Amiga",
        },
    ])
    .search_text(|track| track.game.to_owned())
    .cell_text(|track, column| Some(track.column(column).to_owned()));
    let key = |track: &Soundtrack| track.key.to_owned();
    let choices = soundtracks.list_rows(key, |track| {
        // Centered and padded as the table's cells beside it are.
        Container::new(
            Column::new([Label::new(format!("{} · {}", track.game, track.platform))
                .overflow(TextOverflow::Ellipsis)
                .key("title")])
            .justify(Justify::Center)
            .key("center"),
        )
        .padding_x(MetricRole::ControlPaddingX)
    });
    let simple = ListSelection::new(ui, SelectionMode::Single);
    simple.set_active(Some("karate".into()))?;
    let presses = ui.signal((0_u64, String::new()));
    let feedback = presses.map(|(count, key)| match count {
        0 => "Press the same row twice in either view.".to_owned(),
        _ => format!("Row presses {count} · Last key {key}"),
    })?;
    let press = move |_: &mut EventContext, key: &str| {
        presses.update(|(count, last)| {
            *count = count.saturating_add(1);
            key.clone_into(last);
        })
    };
    let list = VirtualList::new(ui.signal(choices), 32.)?
        .selection(simple.clone())
        .on_row_press(press.clone());
    let track_cell = |track: &Soundtrack, column: &str| {
        Some(
            Label::new(track.column(column))
                .overflow(TextOverflow::Ellipsis)
                .key("text"),
        )
    };
    let shared = TableController::new(
        ui,
        simple.clone(),
        [
            TableColumn::new("game", "Game").sortable(true).flex(2.)?,
            TableColumn::new("composer", "Composer")
                .sortable(true)
                .flex(3.)?,
        ],
        soundtracks.table_rows(key, track_cell),
    )?;
    let table = Table::new(&shared, 32.)?
        .on_row_press(press)
        .on_sort(move |_, sort| {
            let ordered = soundtracks.sorted_by(sort.direction, |a, b| {
                a.column(&sort.column).cmp(b.column(&sort.column))
            });
            shared.set_source(ordered.table_rows(key, track_cell))
        });
    Ok(page([
        section(
            "simple-list",
            "Game soundtracks · One selection across two views",
            [
                stage(
                    "simple-stage",
                    176,
                    Row::new([
                        table
                            .key("short-table")
                            .with_label("Soundtracks in sorted order")
                            .with_grow(2),
                        Column::new([
                            Container::new(
                                Column::new([label("caption", "Original order")])
                                    .justify(Justify::Center)
                                    .key("order"),
                            )
                            .padding_x(MetricRole::ControlPaddingX)
                            .preferred_size(Size::from([120, 32]))
                            .key("heading"),
                            list.key("short-list")
                                .with_label("Soundtracks in original order")
                                .with_grow(1),
                        ])
                        .gap(0)
                        .align(Align::Stretch)
                        .key("original")
                        .structural()
                        .with_grow(1),
                    ])
                    .gap(MetricRole::ItemGap)
                    .key("shared-selection"),
                ),
                picked("simple-choice", &simple)?,
                Label::new(feedback).key("simple-presses"),
            ],
        ),
        section(
            "table-section",
            "Table: 100,000 rows under a header that stays",
            [
                crate::gallery::help(
                    "table-help",
                    "Editing, sorting and moving columns",
                    "Click Sample to sort; the gallery reorders its own data and hands it back. Drag a column edge to resize it. Drag the titles from Square root to Parity to reorder those columns, or press Alt with Left or Right on a cell; Sample and Note stay where they are. Use the horizontal wheel, the bottom scrollbar or Left and Right to reach Note. Sample stays visible on the left unless the table is too narrow to leave room for the other columns. Drag across cells or hold Shift while clicking or using the arrows to select a rectangle. Escape clears it. Press Enter to activate the end cell. Note is edited in place: Enter, F2, a double-click or typing edits it, Enter and Tab save and open the next row's note. Escape cancels. Colored stripes mark samples 2, 5 and 99999 by key, independently of selection and sorting. The last column, Progress, draws a bar beside its percentage: drag its edge narrower and the bar gives up width so the percentage stays in the cell.",
                ),
                stage(
                    "table-stage",
                    280,
                    Element::new(
                        "table-filter",
                        CollectionFilter::new(
                            ui,
                            table_state.clone(),
                            Element::new(
                                "collections-table",
                                Table::new(&table_state, row_height)?
                                    .frozen_columns(1)
                                    .cell_ranges(true)
                                    .enter_advance(EnterAdvance::NextRow)
                                    .on_selection_change(report_table)
                                    .on_sort(move |_, sort| {
                                        order.set(sort.direction == SortDirection::Descending);
                                        sorted.set_source(TableSource::new(Measurements {
                                            count: ROWS,
                                            descending: order.get(),
                                            notes: sorted_notes.clone(),
                                        }))
                                    })
                                    // The Note column is edited in place; the
                                    // gallery keeps what the user wrote.
                                    .cell_editor(move |edit| {
                                        let number: u32 = edit
                                            .row()
                                            .strip_prefix("sample-")
                                            .and_then(|number| number.parse().ok())
                                            .unwrap_or(0);
                                        let written = editing.clone();
                                        let current = Measurements {
                                            count: ROWS,
                                            descending: saved_order.get(),
                                            notes: written.clone(),
                                        }
                                        .note(number);
                                        let (republish, order) =
                                            (republish.clone(), saved_order.clone());
                                        Ok(Element::new(
                                            "note-editor",
                                            TextField::new(edit.owner().signal(current))
                                                .max_length(Some(60))
                                                .on_save(move |_, note| {
                                                    written
                                                        .borrow_mut()
                                                        .insert(number, note.to_owned());
                                                    republish.set_source(TableSource::new(
                                                        Measurements {
                                                            count: ROWS,
                                                            descending: order.get(),
                                                            notes: written.clone(),
                                                        },
                                                    ))
                                                })
                                                .session(edit.session()),
                                        ))
                                    })
                                    .on_activate(move |_, row, column| {
                                        opened.set(format!(
                                            "Activated {row}, column {}.",
                                            column.unwrap_or("none")
                                        ))
                                    }),
                            )
                            .with_label("Measurements"),
                        )
                        .name("Filter samples")
                        .debounce(pause),
                    ),
                ),
                picked("table-active", &table_state.selection())?,
                Element::new(
                    "table-range",
                    Label::new(table_state.cell_range().map(|range| match range {
                        None => "No cell range".to_owned(),
                        Some(range) => format!(
                            "Cell range: {} × {}",
                            range.anchor.row_index.abs_diff(range.end.row_index) + 1,
                            range.anchor.column_index.abs_diff(range.end.column_index) + 1
                        ),
                    })?),
                ),
                Element::new("table-cell", Label::new(cell.read_only())),
                table_changes,
            ],
        ),
        section(
            "grid-section",
            "Grid: a list with five lanes, 10,000 items, multiple selection",
            [
                crate::gallery::help(
                    "grid-help",
                    "Grid selection and filtering",
                    "Click an item, then use the arrows: Left and Right move by item, Up and Down by line, Page and Home/End further. Shift extends a range, Control moves without selecting and Space toggles. The filter hides items whose name does not match; selected items stay selected while hidden, and Down in the filter moves into the grid.",
                ),
                stage(
                    "grid-stage",
                    240,
                    Element::new(
                        "grid-filter",
                        CollectionFilter::new(
                            ui,
                            grid_filter,
                            Element::new("collections-grid", grid).with_label("Grid"),
                        )
                        .name("Filter items")
                        .debounce(pause),
                    ),
                ),
                picked("grid-active", &grid_selection)?,
                grid_changes,
            ],
        ),
        section(
            "tree-section",
            "Tree: folders asked for their children only when expanded",
            [
                crate::gallery::help(
                    "tree-help",
                    "Tree navigation and filtering",
                    "Click an arrow to expand, or use the keyboard: Right expands and then enters a folder, Left collapses and then leaves it. The hierarchy has over two million nodes and none of them exists until its parent opens. Type in the filter to show the matching folders and files of the first three levels with the folders above them; your own expansion returns when the filter clears.",
                ),
                stage(
                    "tree-stage",
                    260,
                    Element::new(
                        "tree-filter",
                        CollectionFilter::new(
                            ui,
                            tree_state.clone(),
                            Element::new(
                                "collections-tree",
                                Tree::new(&tree_state, 26.0)?.on_selection_change(report_tree),
                            )
                            .with_label("Tree"),
                        )
                        .name("Filter folders and files")
                        .debounce(pause),
                    ),
                ),
                picked("tree-active", &tree_state.selection())?,
                tree_changes,
            ],
        ),
        section(
            "notes-section",
            "Rows of their own height: 5,000 wrapped notes over an estimate",
            [
                intro(
                    "notes-help",
                    "Each row is as tall as its wrapped text. Rows are estimated at 40 pixels until they are mounted and measured, so the scrollbar grows more exact as you scroll. Jump to the end and scroll upwards: rows measured above the view correct the offset, so what is on screen does not jump.",
                ),
                stage(
                    "notes-stage",
                    220,
                    Element::new("collections-notes", notes).with_label("Notes"),
                ),
            ],
        ),
    ]))
}

/// A translucent PNG decoded on demand by the background example.
const BADGE: &[u8] = include_bytes!("../../assets/badge.png");
const MARK: &[u8] = include_bytes!("../../assets/mark.svg");
const DIAL: &[u8] = include_bytes!("../../assets/dial.svg");

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameShape {
    Wide,
    Square,
    Tall,
}

pub(crate) fn images(ui: &Runtime) -> Result<Element, crate::GalleryError> {
    // A captioned image in a fixed box, so the three fits can be compared.
    let framed = |key: &str, caption: &str, image: Image| {
        Element::new(
            key,
            Column::new([
                Element::new(
                    "frame",
                    Container::new(Element::new("image", image))
                        .background_role(ColorRole::SurfaceContainer)
                        .border_role(ColorRole::PanelBorder),
                ),
                label("caption", caption),
            ])
            .gap(MetricRole::ItemGap),
        )
    };
    let shape = ui.signal(FrameShape::Wide);
    let shape_choice = SegmentedControl::new(
        &shape,
        [
            Choice::new(FrameShape::Wide, "Wide"),
            Choice::new(FrameShape::Square, "Square"),
            Choice::new(FrameShape::Tall, "Tall"),
        ],
    )?
    .key("frame-shape")
    .with_label("Image frame shape");
    // A square test card with straight edges, built in code: four colored
    // quadrants, a light border and a ring, so that what each fit keeps, cuts
    // or stretches can be seen.
    let card: Vec<u8> = (0..64 * 64)
        .flat_map(|i| {
            let (x, y) = ((i % 64) as f32 + 0.5, (i / 64) as f32 + 0.5);
            let radius = (x - 32.0).hypot(y - 32.0);
            let edge = x < 3.0 || y < 3.0 || x > 61.0 || y > 61.0;
            if edge || (17.0..20.0).contains(&radius) {
                [240, 240, 235, 255]
            } else {
                match (x < 32.0, y < 32.0) {
                    (true, true) => [230, 120, 20, 255],
                    (false, true) => [30, 110, 210, 255],
                    (true, false) => [40, 160, 90, 255],
                    (false, false) => [150, 70, 200, 255],
                }
            }
        })
        .collect();
    let fits = match RasterImage::from_srgba8(64, 64, card) {
        Ok(card) => Dynamic::new(shape, move |_, shape| {
            let size = Size::from(match shape {
                FrameShape::Wide => [200, 120],
                FrameShape::Square => [160, 160],
                FrameShape::Tall => [120, 200],
            });
            let sample = |key, title, fit| {
                framed(
                    key,
                    title,
                    Image::new(card.clone())
                        .size(size)
                        .fit(fit)
                        .description("A square test card with four quadrants and a ring"),
                )
            };
            Wrap::new([
                sample("contain", "Contain", ImageFit::Contain),
                sample("cover", "Cover", ImageFit::Cover),
                sample("fill", "Fill", ImageFit::Fill),
            ])
            .gap(MetricRole::SectionGap)
            .key("comparison")
        })
        .key("fits"),
        Err(error) => label("fits", format!("The test card is invalid: {error}")),
    };
    // Pixel art built in code, which needs no decoder feature at all.
    let checker: Vec<u8> = (0..64)
        .flat_map(|i| {
            if (i % 8 + i / 8) % 2 == 0 {
                [230, 120, 20, 255]
            } else {
                [20, 90, 200, 255]
            }
        })
        .collect();
    let sampling = match RasterImage::from_srgba8(8, 8, checker) {
        Ok(checker) => Element::new(
            "sampling",
            Wrap::new([
                framed(
                    "nearest",
                    "Nearest: hard pixel edges",
                    Image::new(checker.clone())
                        .size(Size::from([96, 96]))
                        .sampling(ImageSampling::Nearest),
                ),
                framed(
                    "linear",
                    "Linear: filtered",
                    Image::new(checker).size(Size::from([96, 96])),
                ),
            ])
            .gap(MetricRole::SectionGap),
        ),
        Err(error) => label("sampling", format!("The checker image is invalid: {error}")),
    };
    // Decoding off the UI thread: `Runtime::spawn` runs the work on a thread
    // of its own and delivers the result on the UI thread, where it writes the
    // binding. Each press counts a generation, so a result that a later press
    // overtook is dropped instead of shown.
    let decoded = ui.signal(None::<RasterImage>);
    let decode_status = ui.signal("Not decoded yet.".to_owned());
    let latest = Rc::new(Cell::new(0_u64));
    // Every result counts here, a dropped one too.
    let received = ui.signal(0_u64);
    let received_text = received.map(|count| format!("Results received: {count}"))?;
    let (target, status) = (decoded.clone(), decode_status.clone());
    let decode = Button::new("Decode PNG", move |cx| {
        latest.set(latest.get().checked_add(1).ok_or(RuntimeError::Exhausted)?);
        let (generation, current) = (latest.get(), latest.clone());
        let (target, status) = (target.clone(), status.clone());
        let received = received.clone();
        status.set("Decoding…".to_owned())?;
        #[cfg(not(target_arch = "wasm32"))]
        cx.spawn(
            || images::decode(BADGE),
            move |result| {
                received.update(|count| *count += 1)?;
                if generation != current.get() {
                    return Ok(());
                }
                match result {
                    Ok(image) => {
                        target.set(Some(image))?;
                        status.set(format!(
                            "Decoded on a worker thread (request {generation})."
                        ))
                    }
                    Err(error) => status.set(format!("Decoding failed: {error}")),
                }
            },
        )?;
        #[cfg(target_arch = "wasm32")]
        cx.defer(move |_| {
            let result = images::decode(BADGE);
            received.update(|count| *count += 1)?;
            if generation != current.get() {
                return Ok(());
            }
            match result {
                Ok(image) => {
                    target.set(Some(image))?;
                    status.set(format!(
                        "Decoded on the browser UI thread (request {generation})."
                    ))
                }
                Err(error) => status.set(format!("Decoding failed: {error}")),
            }
        })?;
        Ok(())
    });
    // SVG: one monochrome mark rasterized at three sizes and tinted by the
    // theme, and one drawing that keeps the colors it declares.
    let icon = |key: &str, extent: u16, role: ColorRole| match Svg::tinted(MARK, role) {
        Ok(mark) => Element::new(
            key,
            mark.size(Size::from([extent, extent]))
                .description("A waveform mark"),
        ),
        Err(error) => label(key, format!("The mark did not parse: {error}")),
    };
    let dial = match Svg::new(DIAL) {
        Ok(dial) => dial
            .size(Size::from([144, 144]))
            .description("A blue dial with white hands pointing to twelve and four")
            .key("dial"),
        Err(error) => label("dial", format!("The dial did not parse: {error}")),
    };
    let drawings = Wrap::new([
        Column::new([dial, label("original-caption", "Original colors")])
            .align(Align::Center)
            .key("original"),
        Column::new([
            Row::new([
                icon("mark-small", 16, ColorRole::OnSurface),
                icon("mark-medium", 24, ColorRole::Primary),
                icon("mark-large", 48, ColorRole::Success),
            ])
            .align(Align::Center)
            .gap(MetricRole::SectionGap)
            .key("marks"),
            label("tint-caption", "Theme tints · 16, 24, 48 px"),
        ])
        .align(Align::Center)
        .key("tinted"),
    ])
    .gap(MetricRole::SectionGap)
    .key("drawings");
    let formats: Vec<_> = images::ImageFormat::enabled()
        .map(|format| format!("{format:?}"))
        .collect();
    Ok(page([
        section(
            "fits-section",
            "Compare image fitting",
            [
                intro(
                    "fits-help",
                    "Watch the white border and ring. Contain keeps the whole card. Cover crops the edges. Fill stretches the card to the frame.",
                ),
                shape_choice,
                fits,
            ],
        ),
        section(
            "svg-section",
            "SVG colors and scale",
            [
                drawings,
                intro(
                    "svg-help",
                    "Switch themes to change the waveform colors. The dial keeps its SVG colors at three times its original size. Convert SVG text to paths before importing.",
                ),
            ],
        ),
        section(
            "sampling-section",
            "An 8x8 image magnified twelve times",
            [sampling],
        ),
        section(
            "worker-section",
            "Decode a PNG in the background",
            [
                intro(
                    "worker-help",
                    "Press twice to start two requests. Only the latest result updates the image.",
                ),
                Wrap::new([
                    Container::new(
                        Image::bound(decoded.read_only())
                            .size(Size::from([96, 64]))
                            .description("A translucent badge")
                            .key("worker-image"),
                    )
                    .background_role(ColorRole::SurfaceContainer)
                    .border_role(ColorRole::PanelBorder)
                    .key("badge-frame"),
                    Column::new([
                        Element::new("decode-on-worker", decode),
                        label("worker-status", decode_status.read_only()),
                        label("worker-received", received_text),
                    ])
                    .key("decode-results"),
                ])
                .gap(MetricRole::SectionGap)
                .key("worker"),
            ],
        ),
        section(
            "formats-section",
            "Decoders in this build",
            [label(
                "formats",
                format!(
                    "Enabled by Cargo features: {}. Every other format reports which feature it needs.",
                    formats.join(", ")
                ),
            )],
        ),
    ]))
}

pub(crate) fn vector_shapes() -> Result<Element, crate::GalleryError> {
    let drop = Shadow::new(Length::new(3.0)?).with_offset(Point::new(2.0, 2.0)?);
    let drop_color = Color::from_linear(0.0, 0.0, 0.0, 0.6)?;
    let hard = Shadow::new(Length::new(0.0)?).with_offset(Point::new(2.0, 2.0)?);
    let glow = Shadow::new(Length::new(8.0)?).with_spread(1.0)?;
    let outline = Shadow::new(Length::new(0.0)?).with_spread(1.5)?;
    Ok(page([
        section(
            "shapes-section",
            "Paths, strokes and ellipses",
            [
                intro(
                    "shapes-help",
                    "The same star filled by two rules, the three caps over a thin line marking where each stroke ends, the three joins, and the outlines an application draws most. Every shape is recorded as its path; the renderer covers the strokes from their segments and the fills from a coverage mask.",
                ),
                Element::new("vector-shapes", VectorShapes),
            ],
        ),
        section(
            "shadows-section",
            "Analytic box shadows",
            [
                intro(
                    "shadows-help",
                    "A shadow under a box is computed exactly rather than drawn from pixels: a soft rounded elevation, a smaller cut-corner shadow from a negative spread, a crisp offset without blur and an accent glow. Popovers, dialogs, toasts and floating windows use the theme's shadow color. The Shadow editor tries every setting on text, a box and a path.",
                ),
                Element::new("box-shadows", BoxShadows),
            ],
        ),
        section(
            "coverage-shadows-section",
            "Text and path shadows",
            [
                intro(
                    "coverage-shadows-help",
                    "The same Shadow cast by text and paths instead of a box: Label::shadow and Label::shadow_role give a drop shadow with an offset and a blur, a hard shadow with an offset alone, a glow with a blur and a spread and an outline with a spread alone, and Painter::shadow_path casts one from a stroked trace or a filled star. The shadow is derived from the coverage once and redrawn from a cache.",
                ),
                Element::new(
                    "text-shadows",
                    Wrap::new([
                        Element::new(
                            "text-drop",
                            Label::new("Drop shadow")
                                .style(TextStyle::Heading)
                                .shadow(drop, drop_color),
                        ),
                        Element::new(
                            "text-hard",
                            Label::new("Hard shadow")
                                .style(TextStyle::Heading)
                                .shadow_role(hard, ColorRole::Secondary),
                        ),
                        Element::new(
                            "text-glow",
                            Label::new("Glow")
                                .style(TextStyle::Heading)
                                .shadow_role(glow, ColorRole::Primary),
                        ),
                        Element::new(
                            "text-outline",
                            Label::new("Outline")
                                .style(TextStyle::Heading)
                                .color_role(ColorRole::Surface)
                                .shadow_role(outline, ColorRole::OnSurface),
                        ),
                    ]),
                ),
                Element::new("path-shadows", PathShadows),
            ],
        ),
    ]))
}
