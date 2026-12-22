use super::{
    Table,
    columns::{TableColumn, TableSort},
    controller::TableController,
    source::{TableItems, TableSource},
};
use crate::{
    Detail, InspectValue, InspectionQuery, Length, ListSelection, RestoreRejection, Runtime,
    SelectionMode, Selector, Viewport, WidgetId,
};
use crate::{Element, Label, SortDirection};
use std::{cell::Cell, rc::Rc};

#[test]
fn table_queries_borrow_once_per_lookup_and_leave_cells_unbuilt() {
    struct Data {
        items: Vec<u32>,
        reads: Cell<usize>,
    }
    let owner = Rc::new(Data {
        items: vec![7, 9],
        reads: Cell::new(0),
    });
    let source = crate::DataSource::from_owner(owner.clone(), |data| {
        data.reads.set(data.reads.get() + 1);
        &data.items
    })
    .cell_text(|id, _| Some(id.to_string()))
    .table_rows(u32::to_string, |_, _| panic!("metadata built a cell"));
    let rows = source.0;
    assert_eq!(rows.index_of("9"), Some(1));
    assert_eq!(owner.reads.get(), 1);
    assert_eq!(rows.key(0).as_deref(), Some("7"));
    assert_eq!(owner.reads.get(), 2);
    assert_eq!(rows.text(1, "id").as_deref(), Some("9"));
    assert_eq!(owner.reads.get(), 3);
    drop(rows);
    assert_eq!(Rc::strong_count(&owner), 1);
}

#[test]
fn tables_keep_identity_across_reorders_and_skip_missing_cells() {
    let source = |data: crate::DataSource<u32>| {
        data.table_rows(u32::to_string, |id, column| {
            (column == "value").then(|| Element::new("text", Label::new(id.to_string())))
        })
        .0
    };
    let data = crate::DataSource::new(Rc::<[u32]>::from([5, 2]));
    let rows = source(data.clone());
    assert_eq!(rows.index_of("2"), Some(1));
    assert_eq!(rows.text(0, "value"), None);
    let rows = source(
        data.sorted_by(SortDirection::Ascending, u32::cmp)
            .cell_text(|_, _| Some("stale".into()))
            .cell_text(|id, column| (column == "value").then(|| id.to_string())),
    );
    assert_eq!(rows.index_of("2"), Some(0));
    assert_eq!(rows.text(0, "value").as_deref(), Some("2"));
    assert!(rows.cell(0, "value").is_some());
    assert!(rows.cell(0, "unknown").is_none());
    assert_eq!(rows.text(0, "unknown"), None);
    assert!(rows.cell(2, "value").is_none());
    assert_eq!(rows.text(2, "value"), None);
    assert_eq!(rows.key(2), None);
}

#[test]
fn direction_only_reverses_comparisons_inside_apply() {
    use std::cmp::Ordering;
    for (direction, expected) in [
        (SortDirection::Ascending, Ordering::Less),
        (SortDirection::Descending, Ordering::Greater),
    ] {
        let sort = TableSort {
            column: "group".into(),
            direction,
        };
        assert_eq!(sort.apply(Ordering::Equal), Ordering::Equal);
        assert_eq!(sort.apply(Ordering::Equal.then(Ordering::Less)), expected);
        assert_eq!(
            sort.apply(Ordering::Equal).then(Ordering::Less),
            Ordering::Less
        );
    }
}

thread_local! {
    /// Makes the next republication fail, as a rejected signal write
    /// would; a test's signal borrow cannot reach the controller's items.
    pub(super) static FAIL_REPUBLISH: Cell<bool> = const { Cell::new(false) };
}

struct Rows;
impl TableItems for Rows {
    fn len(&self) -> usize {
        3
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < 3).then(|| format!("r{index}"))
    }
    fn cell(&self, _: usize, column: &str) -> Option<Element> {
        Some(Element::new("text", crate::Label::new(column)))
    }
}

/// Three movable 200 px columns in a 300 px table.
fn mounted() -> Result<(Runtime, TableController, WidgetId), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let controller = TableController::new(
        &ui,
        ListSelection::new(&ui, SelectionMode::Single),
        ["a", "b", "c"].map(|key| {
            TableColumn::new(key, key.to_uppercase())
                .width(Length::new(200.0).unwrap())
                .movable(true)
        }),
        TableSource::new(Rows),
    )?;
    let table = ui.mount_tree(Element::new("table", Table::new(&controller, 24.0)?))?;
    ui.flush(ui.now())?;
    Ok((ui, controller, table))
}

/// The scroll offset, the column widths and the title bounds inspection
/// reports.
fn presented(
    ui: &Runtime,
    table: &WidgetId,
) -> (InspectValue, InspectValue, Vec<Option<[f32; 4]>>) {
    let id = ui.inspection_id(table).unwrap();
    let mut record = ui
        .query(&InspectionQuery::components(Selector::id(id)).detail(Detail::Full))
        .components
        .remove(0);
    let property = |name: &str| record.details.properties[name].clone();
    let (offset, widths) = (property("scroll_x"), property("column_widths"));
    let bounds = record
        .details
        .semantics
        .take()
        .map(|semantics| {
            semantics
                .items
                .into_iter()
                .map(|item| item.bounds)
                .collect()
        })
        .unwrap_or_default();
    (offset, widths, bounds)
}

#[test]
fn a_rejected_restore_keeps_the_resolved_columns_and_the_offset()
-> Result<(), Box<dyn std::error::Error>> {
    // An entry that reorders the columns and narrows two of them, so the
    // scroll range it would give is shorter than the offset below.
    let (mut source, controller, _) = mounted()?;
    controller.0.shared.move_to(0, 3)?;
    controller.set_column_width("b", Length::new(100.0)?)?;
    controller.set_column_width("c", Length::new(100.0)?)?;
    source.flush(source.now())?;
    let entry = source.capture_workspace()?;

    // Scrolled to a nonzero offset, with a width change waiting for
    // layout; the twin gets the same and no restore.
    let prepare = |ui: &mut Runtime, controller: &TableController| {
        controller.0.shared.scroll_to(250.0)?;
        ui.flush(ui.now())?;
        controller.set_column_width("a", Length::new(300.0)?)
    };
    let (mut ui, controller, table) = mounted()?;
    prepare(&mut ui, &controller)?;
    let (mut twin, twin_controller, twin_table) = mounted()?;
    prepare(&mut twin, &twin_controller)?;

    FAIL_REPUBLISH.with(|fail| fail.set(true));
    let report = ui.restore_workspace(&entry);
    FAIL_REPUBLISH.with(|fail| fail.set(false));
    let report = report?;
    assert!(
        report
            .rejected()
            .any(|(_, reason)| matches!(reason, RestoreRejection::Runtime(_))),
        "{report:?}"
    );
    assert_eq!(presented(&ui, &table), presented(&twin, &twin_table));
    ui.flush(ui.now())?;
    twin.flush(twin.now())?;
    assert_eq!(presented(&ui, &table), presented(&twin, &twin_table));
    assert_eq!(
        presented(&ui, &table).0,
        InspectValue::Number(250.0),
        "the offset was kept"
    );
    Ok(())
}
