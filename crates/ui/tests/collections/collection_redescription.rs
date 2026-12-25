//! Re-described collections: `VirtualList`, `Tree` and `Table` keep their
//! controller, source and structure, while their callbacks follow the new
//! description, including removal.
use crate::support;
use pert_ui::testing::Driver;
use pert_ui::*;
use std::{cell::RefCell, rc::Rc};
use support::{key, settle};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Log = Rc<RefCell<Vec<String>>>;
const ROW: f32 = 24.0;

struct Rows;
impl ListItems for Rows {
    fn len(&self) -> usize {
        3
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < 3).then(|| format!("row{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        ListItems::key(self, index)
            .map(|key| Element::new(key, Label::new("Row")))
            .map(Into::into)
    }
}
impl TreeItems for Rows {
    fn roots(&self) -> Vec<String> {
        (0..3).map(|index| format!("row{index}")).collect()
    }
    fn children(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn build(&self, key: &str) -> Option<RowItem> {
        Some(Element::new(key, Label::new(key)).into())
    }
}
impl TableItems for Rows {
    fn len(&self) -> usize {
        3
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < 3).then(|| format!("row{index}"))
    }
    fn cell(&self, index: usize, _: &str) -> Option<Element> {
        TableItems::key(self, index).map(|_| Element::new("value", Label::new("Cell")))
    }
}

/// A callback that records `name` and what it received.
fn recorder(
    log: &Log,
    name: &'static str,
) -> impl FnMut(&mut EventContext, &str) -> Result<(), RuntimeError> + 'static {
    let log = log.clone();
    move |_, key| {
        log.borrow_mut().push(format!("{name}:{key}"));
        Ok(())
    }
}

fn selection_recorder(
    log: &Log,
    name: &'static str,
) -> impl FnMut(&mut EventContext, &ListSelectionChange) -> Result<(), RuntimeError> + 'static {
    let log = log.clone();
    move |_, change| {
        log.borrow_mut().push(format!(
            "{name}:{}",
            change.active.as_deref().unwrap_or("none")
        ));
        Ok(())
    }
}

/// The three collections over one selection, built by `kind`.
struct Stage {
    ui: Runtime,
    selection: ListSelection,
    items: Signal<ListSource>,
    tree: TreeController,
    table: TableController,
    root: WidgetId,
}

impl Stage {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(400.0, 240.0, 1.0)?)?;
        let root = ui.mount_tree(Element::new("root", Column::new([])))?;
        let selection = ListSelection::new(&ui, SelectionMode::Single);
        let items = ui.signal(ListSource::new(Rows));
        let tree = TreeController::new(&ui, selection.clone(), TreeSource::new(Rows))?;
        let table = TableController::new(
            &ui,
            selection.clone(),
            [TableColumn::new("a", "A").sortable(true)],
            TableSource::new(Rows),
        )?;
        Ok(Self {
            ui,
            selection,
            items,
            tree,
            table,
            root,
        })
    }
    fn list(&self) -> Result<VirtualList, GeometryError> {
        Ok(VirtualList::new(self.items.read_only(), ROW)?.selection(self.selection.clone()))
    }
    fn describe(&mut self, collection: Element) -> TestResult {
        self.ui.reconcile_children(&self.root, vec![collection])?;
        self.ui.flush(self.ui.now())?;
        Ok(())
    }
    /// The widget that takes the collection's focus: a table's body.
    fn focus(&mut self, table: bool) -> TestResult {
        let collection = support::widget(&self.ui, &self.root, "collection");
        let target = if table {
            self.ui.children(&collection)?[0].clone()
        } else {
            collection
        };
        self.ui.focus(&target)?;
        settle(&mut self.ui);
        Ok(())
    }
    fn enter(&mut self) {
        key(&mut self.ui, KeyCode::Enter);
        settle(&mut self.ui);
    }
}

#[test]
fn a_redescription_replaces_and_removes_the_activation_callback() -> TestResult {
    for kind in 0..3 {
        let mut f = Stage::new()?;
        let log: Log = Rc::default();
        let describe = |f: &Stage, name: Option<&'static str>| -> Result<Element, GeometryError> {
            Ok(match kind {
                0 => {
                    let list = f.list()?;
                    Element::new(
                        "collection",
                        match name {
                            Some(name) => list.on_activate(recorder(&log, name)),
                            None => list,
                        },
                    )
                }
                1 => {
                    let tree = Tree::new(&f.tree, ROW)?;
                    Element::new(
                        "collection",
                        match name {
                            Some(name) => tree.on_activate(recorder(&log, name)),
                            None => tree,
                        },
                    )
                }
                _ => {
                    let table = Table::new(&f.table, ROW)?;
                    let log = log.clone();
                    Element::new(
                        "collection",
                        match name {
                            Some(name) => table.on_activate(move |_, row, _| {
                                log.borrow_mut().push(format!("{name}:{row}"));
                                Ok(())
                            }),
                            None => table,
                        },
                    )
                }
            })
        };
        let first = describe(&f, Some("first"))?;
        f.describe(first)?;
        f.selection.set_active(Some("row1".into()))?;
        f.focus(kind == 2)?;
        f.enter();
        let second = describe(&f, Some("second"))?;
        f.describe(second)?;
        f.enter();
        let without = describe(&f, None)?;
        f.describe(without)?;
        f.enter();
        assert_eq!(*log.borrow(), ["first:row1", "second:row1"], "kind {kind}");
    }
    Ok(())
}

#[test]
fn a_redescription_replaces_removes_and_reinstalls_the_selection_callback() -> TestResult {
    for kind in 0..3 {
        let mut f = Stage::new()?;
        let log: Log = Rc::default();
        let describe = |f: &Stage, name: Option<&'static str>| -> Result<Element, GeometryError> {
            let element = match (kind, name) {
                (0, Some(name)) => Element::new(
                    "collection",
                    f.list()?
                        .on_selection_change(selection_recorder(&log, name)),
                ),
                (0, None) => Element::new("collection", f.list()?),
                (1, Some(name)) => Element::new(
                    "collection",
                    Tree::new(&f.tree, ROW)?.on_selection_change(selection_recorder(&log, name)),
                ),
                (1, None) => Element::new("collection", Tree::new(&f.tree, ROW)?),
                (_, Some(name)) => Element::new(
                    "collection",
                    Table::new(&f.table, ROW)?.on_selection_change(selection_recorder(&log, name)),
                ),
                (_, None) => Element::new("collection", Table::new(&f.table, ROW)?),
            };
            Ok(element)
        };
        let first = describe(&f, Some("first"))?;
        f.describe(first)?;
        f.selection.set_active(Some("row0".into()))?;
        settle(&mut f.ui);
        let second = describe(&f, Some("second"))?;
        f.describe(second)?;
        f.selection.set_active(Some("row1".into()))?;
        settle(&mut f.ui);
        let without = describe(&f, None)?;
        f.describe(without)?;
        f.selection.set_active(Some("row2".into()))?;
        settle(&mut f.ui);
        // A callback installed again starts from the selection it first sees,
        // so the change made without one is not reported to it.
        let third = describe(&f, Some("third"))?;
        f.describe(third)?;
        settle(&mut f.ui);
        f.selection.set_active(Some("row0".into()))?;
        settle(&mut f.ui);
        assert_eq!(
            *log.borrow(),
            ["first:row0", "second:row1", "third:row0"],
            "kind {kind}"
        );
    }
    Ok(())
}

#[test]
fn a_callback_removed_and_reinstalled_before_delivery_discards_the_undelivered_change() -> TestResult
{
    for table in [false, true] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(600.0, 240.0, 1.0)?)?;
        let selection = ListSelection::new(&ui, SelectionMode::Single);
        let items = ui.signal(ListSource::new(Rows));
        let state = TableController::new(
            &ui,
            selection.clone(),
            [TableColumn::new("a", "A")],
            TableSource::new(Rows),
        )?;
        // 0: the old callback; 1: none; 2: a new callback.
        let phase = ui.signal(0_u8);
        let log: Log = Rc::default();
        // Two lists sharing the selection report first: the first removes the
        // last collection's callback and the second installs a new one, both
        // while the last collection's change waits for delivery.
        let sharing = |next: u8| -> Result<VirtualList, GeometryError> {
            let phase = phase.clone();
            Ok(VirtualList::new(items.read_only(), ROW)?
                .selection(selection.clone())
                // Only the first change moves the phase on.
                .on_selection_change(move |_, _| {
                    if phase.get()? + 1 == next {
                        phase.set(next)?;
                    }
                    Ok(())
                }))
        };
        let (removing, reinstalling) = (sharing(1)?, sharing(2)?);
        let (record, rows, shared) = (log.clone(), items.clone(), selection.clone());
        let last = Dynamic::new(&phase, move |_, phase| {
            let name = match phase {
                0 => Some("old"),
                1 => None,
                _ => Some("new"),
            };
            let callback = name.map(|name| {
                let log = record.clone();
                move |_: &mut EventContext, change: &ListSelectionChange| {
                    log.borrow_mut().push(format!(
                        "{name}:{}",
                        change.active.as_deref().unwrap_or("none")
                    ));
                    Ok(())
                }
            });
            if table {
                let table = Table::new(&state, ROW).unwrap();
                Element::new(
                    "last",
                    match callback {
                        Some(callback) => table.on_selection_change(callback),
                        None => table,
                    },
                )
            } else {
                let list = VirtualList::new(rows.read_only(), ROW)
                    .unwrap()
                    .selection(shared.clone());
                Element::new(
                    "last",
                    match callback {
                        Some(callback) => list.on_selection_change(callback),
                        None => list,
                    },
                )
            }
        });
        ui.mount_tree(Element::new(
            "root",
            Row::new([
                Element::new("removing", removing),
                Element::new("reinstalling", reinstalling),
                Element::new("wiring", last),
            ]),
        ))?;
        ui.flush(ui.now())?;
        selection.set_active(Some("row1".into()))?;
        settle(&mut ui);
        assert_eq!(phase.get()?, 2, "both sharing callbacks ran");
        // The new callback starts from the selection it first sees.
        selection.set_active(Some("row2".into()))?;
        settle(&mut ui);
        assert_eq!(*log.borrow(), ["new:row2"], "table {table}");
    }
    Ok(())
}

#[test]
fn a_redescription_replaces_and_removes_the_text_input_callback() -> TestResult {
    let mut f = Stage::new()?;
    let log: Log = Rc::default();
    let first = f.list()?.on_text_input(recorder(&log, "first"));
    f.describe(Element::new("collection", first))?;
    f.selection.set_active(Some("row0".into()))?;
    f.focus(false)?;
    f.ui.text_input("a")?;
    let second = f.list()?.on_text_input(recorder(&log, "second"));
    f.describe(Element::new("collection", second))?;
    f.ui.text_input("b")?;
    let without = f.list()?;
    f.describe(Element::new("collection", without))?;
    f.ui.text_input("c")?;
    assert_eq!(*log.borrow(), ["first:a", "second:b"]);
    Ok(())
}

#[test]
fn a_redescribed_table_replaces_and_removes_its_sort_callback() -> TestResult {
    let mut f = Stage::new()?;
    let log: Log = Rc::default();
    let sorting = |name: &'static str| {
        let log = log.clone();
        move |_: &mut EventContext, sort: &TableSort| {
            log.borrow_mut().push(format!("{name}:{}", sort.column));
            Ok(())
        }
    };
    let click = |f: &mut Stage| -> TestResult {
        Driver::new(&mut f.ui).click_at(Point::new(40.0, 10.0)?)?;
        settle(&mut f.ui);
        Ok(())
    };
    let first = Table::new(&f.table, ROW)?.on_sort(sorting("first"));
    f.describe(Element::new("collection", first))?;
    click(&mut f)?;
    let second = Table::new(&f.table, ROW)?.on_sort(sorting("second"));
    f.describe(Element::new("collection", second))?;
    click(&mut f)?;
    let without = Table::new(&f.table, ROW)?;
    f.describe(Element::new("collection", without))?;
    click(&mut f)?;
    assert_eq!(*log.borrow(), ["first:a", "second:a"]);
    Ok(())
}

#[test]
fn a_redescribed_table_builds_later_edits_with_its_new_cell_editor() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 240.0, 1.0)?)?;
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let state = TableController::new(
        &ui,
        selection.clone(),
        [TableColumn::new("a", "A").editable(true)],
        TableSource::new(Rows),
    )?;
    let log: Log = Rc::default();
    let value = ui.signal(String::from("Cell"));
    let describe = |name: Option<&'static str>| -> Result<Element, GeometryError> {
        let activated = log.clone();
        let table = Table::new(&state, ROW)?.on_activate(move |_, row, _| {
            activated.borrow_mut().push(format!("activate:{row}"));
            Ok(())
        });
        let Some(name) = name else {
            return Ok(Element::new("table", table));
        };
        let (built, value) = (log.clone(), value.clone());
        Ok(Element::new(
            "table",
            table.cell_editor(move |edit| {
                built.borrow_mut().push(format!("{name}:{}", edit.row()));
                Ok(Element::new(
                    "field",
                    TextField::new(value.clone()).session(edit.session()),
                ))
            }),
        ))
    };
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([describe(Some("first"))?]),
    ))?;
    settle(&mut ui);
    let table = support::widget(&ui, &root, "table");
    let body = ui.children(&table)?[0].clone();
    let edit = |ui: &mut Runtime, row: &str| -> TestResult {
        ui.focus(&body)?;
        selection.set_active(Some(row.into()))?;
        state.set_active_column(Some("a".into()))?;
        settle(ui);
        key(ui, KeyCode::Enter);
        settle(ui);
        // Escape closes the edit, returning focus to the body.
        key(ui, KeyCode::Escape);
        settle(ui);
        Ok(())
    };
    edit(&mut ui, "row0")?;
    ui.reconcile_children(&root, vec![describe(Some("second"))?])?;
    settle(&mut ui);
    edit(&mut ui, "row1")?;
    ui.reconcile_children(&root, vec![describe(None)?])?;
    settle(&mut ui);
    // Without an editor, Enter activates the cell instead of editing it.
    edit(&mut ui, "row2")?;
    assert_eq!(
        *log.borrow(),
        ["first:row0", "second:row1", "activate:row2"]
    );
    Ok(())
}

// ---- Reordering through replaced callbacks ----

/// Rows tall enough for a drag over three of them in the stage's viewport.
const TALL: f32 = 40.0;

/// A reorder callback that records its name, the drop position and the
/// operation, and accepts the drop.
fn dropping(
    log: &Log,
    name: &'static str,
) -> impl FnMut(&mut EventContext, &ListDrop<'_>) -> Result<bool, RuntimeError> + 'static {
    let log = log.clone();
    move |_, drop| {
        log.borrow_mut().push(format!(
            "{name}:{:?}:{:?}",
            drop.position(),
            drop.operation()
        ));
        Ok(true)
    }
}

/// Drags the first row down over the third and drops it there.
fn drag_first_row(ui: &mut Runtime) -> TestResult {
    for (y, kind) in [
        (20.0, PointerKind::Press(PointerButton::Primary)),
        (70.0, PointerKind::Move),
        (90.0, PointerKind::Move),
        (90.0, PointerKind::Release(PointerButton::Primary)),
    ] {
        Driver::new(ui).pointer(Point::new(80.0, y)?, kind)?;
        settle(ui);
    }
    Ok(())
}

/// A placement rule that drops everything into the row keyed `key`, at
/// shown position `index`.
fn into(
    key: &'static str,
    index: usize,
) -> impl Fn(&[String], &ListDropPoint) -> Option<ListDropPlacement> + 'static {
    move |_, _| {
        Some(ListDropPlacement::new(
            ListDropPosition::Into(key.to_owned()),
            ListDropMark::Into(index),
        ))
    }
}

#[test]
fn a_replacement_reorder_callback_performs_the_drop() -> TestResult {
    for tree in [false, true] {
        let mut f = Stage::new()?;
        let log: Log = Rc::default();
        let describe = |f: &Stage, name: &'static str| -> Result<Element, GeometryError> {
            Ok(if tree {
                Element::new(
                    "collection",
                    Tree::new(&f.tree, TALL)?.reorderable(dropping(&log, name)),
                )
            } else {
                Element::new(
                    "collection",
                    VirtualList::new(f.items.read_only(), TALL)?
                        .selection(f.selection.clone())
                        .reorderable(dropping(&log, name)),
                )
            })
        };
        let first = describe(&f, "first")?;
        f.describe(first)?;
        let second = describe(&f, "second")?;
        f.describe(second)?;
        drag_first_row(&mut f.ui)?;
        let log = log.borrow();
        assert_eq!(log.len(), 1, "tree {tree}: {log:?}");
        assert!(log[0].starts_with("second:"), "tree {tree}: {log:?}");
    }
    Ok(())
}

#[test]
fn a_list_follows_a_replaced_and_a_removed_placement_rule() -> TestResult {
    let mut f = Stage::new()?;
    let log: Log = Rc::default();
    let list = |f: &Stage| -> Result<VirtualList, GeometryError> {
        Ok(VirtualList::new(f.items.read_only(), TALL)?
            .selection(f.selection.clone())
            .reorderable(dropping(&log, "drop")))
    };
    let first = list(&f)?.placement(into("row0", 0));
    f.describe(Element::new("collection", first))?;
    let second = list(&f)?.placement(into("row1", 1));
    f.describe(Element::new("collection", second))?;
    drag_first_row(&mut f.ui)?;
    // Without a rule the list drops at an item boundary.
    let without = list(&f)?;
    f.describe(Element::new("collection", without))?;
    drag_first_row(&mut f.ui)?;
    let log = log.borrow();
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!(log[0], r#"drop:Into("row1"):Move"#);
    assert!(
        log[1].starts_with("drop:Before(") || log[1].starts_with("drop:After("),
        "{log:?}"
    );
    Ok(())
}

#[test]
fn a_redescribed_tree_places_drops_against_its_retained_controller() -> TestResult {
    let mut f = Stage::new()?;
    let log: Log = Rc::default();
    let first = Tree::new(&f.tree, TALL)?.reorderable(dropping(&log, "first"));
    f.describe(Element::new("collection", first))?;
    // A description over another controller, whose hierarchy is empty: the
    // mounted tree keeps its controller, and its placement rule reads it.
    struct Empty;
    impl TreeItems for Empty {
        fn roots(&self) -> Vec<String> {
            Vec::new()
        }
        fn children(&self, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn build(&self, _: &str) -> Option<pert_ui::RowItem> {
            None
        }
    }
    let other = TreeController::new(
        &f.ui,
        ListSelection::new(&f.ui, SelectionMode::Single),
        TreeSource::new(Empty),
    )?;
    let second = Tree::new(&other, TALL)?.reorderable(dropping(&log, "second"));
    f.describe(Element::new("collection", second))?;
    drag_first_row(&mut f.ui)?;
    let log = log.borrow();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].starts_with("second:"), "{log:?}");
    assert!(
        log[0].contains("\"row"),
        "a position among the retained rows: {log:?}"
    );
    Ok(())
}

#[test]
fn a_redescription_replaces_the_drag_operations() -> TestResult {
    for tree in [false, true] {
        let mut f = Stage::new()?;
        let log: Log = Rc::default();
        let describe = |f: &Stage, operations: DropOperations| -> Result<Element, GeometryError> {
            Ok(if tree {
                Element::new(
                    "collection",
                    Tree::new(&f.tree, TALL)?
                        .reorderable(dropping(&log, "drop"))
                        .drag_operations(operations),
                )
            } else {
                Element::new(
                    "collection",
                    VirtualList::new(f.items.read_only(), TALL)?
                        .selection(f.selection.clone())
                        .reorderable(dropping(&log, "drop"))
                        .drag_operations(operations),
                )
            })
        };
        let first = describe(&f, DropOperations::MOVE)?;
        f.describe(first)?;
        let second = describe(&f, DropOperations::COPY)?;
        f.describe(second)?;
        drag_first_row(&mut f.ui)?;
        let log = log.borrow();
        assert_eq!(log.len(), 1, "tree {tree}: {log:?}");
        assert!(log[0].ends_with(":Copy"), "tree {tree}: {log:?}");
    }
    Ok(())
}

#[test]
fn repeated_row_presses_are_independent_of_selection_and_activation() -> TestResult {
    for kind in 0..3 {
        let mut f = Stage::new()?;
        let log: Log = Rc::default();
        for name in [Some("press"), Some("new"), None] {
            macro_rules! describe {
                ($control:expr) => {{
                    let control = $control.on_selection_change(selection_recorder(&log, "select"));
                    match name {
                        Some(name) => control.on_row_press(recorder(&log, name)),
                        None => control,
                    }
                }};
            }
            let element = match kind {
                0 => Element::new(
                    "collection",
                    describe!(f.list()?).on_activate(recorder(&log, "enter")),
                ),
                1 => Element::new(
                    "collection",
                    describe!(Tree::new(&f.tree, ROW)?).on_activate(recorder(&log, "enter")),
                ),
                _ => {
                    let mut record = recorder(&log, "enter");
                    Element::new(
                        "collection",
                        describe!(Table::new(&f.table, ROW)?)
                            .on_activate(move |cx, key, _| record(cx, key)),
                    )
                }
            };
            f.describe(element)?;
            let collection = support::widget(&f.ui, &f.root, "collection");
            let body = if kind == 2 {
                f.ui.children(&collection)?[0].clone()
            } else {
                collection
            };
            let row = f.ui.children(&body)?[1].clone();
            let point = f.ui.bounds(&row)?.ok_or("row")?.center();
            Driver::new(&mut f.ui).click_at(point)?;
            if name == Some("press") {
                Driver::new(&mut f.ui).click_at(point)?;
                f.enter();
            }
        }
        assert_eq!(
            *log.borrow(),
            [
                "press:row1",
                "select:row1",
                "press:row1",
                "enter:row1",
                "new:row1"
            ],
            "kind {kind}"
        );
    }
    Ok(())
}

#[test]
fn row_presses_without_selection_exclude_empty_space_and_secondary_input() -> TestResult {
    let mut f = Stage::new()?;
    let log: Log = Rc::default();
    let list = VirtualList::new(f.items.read_only(), ROW)?.on_row_press(recorder(&log, "row"));
    f.describe(Element::new("collection", list))?;
    let point = Point::new(30., 10.)?;
    let mut driver = Driver::new(&mut f.ui);
    driver.pointer(point, PointerKind::Press(PointerButton::Secondary))?;
    driver.pointer(point, PointerKind::Release(PointerButton::Secondary))?;
    driver.click_at(Point::new(30., 150.)?)?;
    assert!(log.borrow().is_empty());
    driver.click_at(point)?;
    assert_eq!(*log.borrow(), ["row:row0"]);
    Ok(())
}

#[test]
fn a_failed_row_press_does_not_leave_a_reorder_armed() -> TestResult {
    let mut f = Stage::new()?;
    let log: Log = Rc::default();
    let list = f
        .list()?
        .reorderable(dropping(&log, "drop"))
        .on_row_press(|_, _| Err(RuntimeError::Closed));
    f.describe(Element::new("collection", list))?;
    let point = Point::new(30., 10.)?;
    assert!(
        f.ui.pointer_input(PointerEvent::new(
            point,
            PointerKind::Press(PointerButton::Primary)
        ))
        .is_err()
    );
    settle(&mut f.ui);
    assert_eq!(f.selection.active().get()?.as_deref(), Some("row0"));
    let other = Point::new(30., 60.)?;
    let mut driver = Driver::new(&mut f.ui);
    driver.pointer(other, PointerKind::Move)?;
    driver.pointer(other, PointerKind::Release(PointerButton::Primary))?;
    assert!(log.borrow().is_empty());
    Ok(())
}

#[test]
fn following_tracks_table_and_tree_bodies_without_selecting() -> TestResult {
    for table in [true, false] {
        let mut f = Stage::new()?;
        f.ui.set_viewport(Viewport::new(400., 80., 1.)?)?;
        let (element, position) = if table {
            f.table.set_follow_end(true)?;
            (
                Element::new("collection", Table::new(&f.table, TALL)?),
                f.table.scroll_position(),
            )
        } else {
            f.tree.set_follow_end(true)?;
            (
                Element::new("collection", Tree::new(&f.tree, TALL)?),
                f.tree.scroll_position(),
            )
        };
        f.describe(element.with_grow(1))?;
        let end = position.get()?.unwrap();
        assert!(end.at_end() && end.offset > 0., "table {table} {end:?}");
        assert_eq!(end.follow, ListFollow::Following);
        let receipt = if table {
            f.table.reveal("row0")?
        } else {
            f.tree.reveal("row0")?
        };
        settle(&mut f.ui);
        assert!(matches!(receipt.status(), ListRevealStatus::Mounted(_)));
        assert_eq!(position.get()?.unwrap().follow, ListFollow::Paused);
        assert!(f.selection.active().get()?.is_none());
        f.selection.set_active(Some("row2".into()))?;
        settle(&mut f.ui);
        let last = position.get()?.unwrap();
        assert_eq!(
            (last.follow, last.origin),
            (ListFollow::Following, ChangeOrigin::Application)
        );
    }
    Ok(())
}

#[test]
fn a_table_and_a_tree_draw_markers_without_selecting_rows() -> TestResult {
    for table in [true, false] {
        let mut f = Stage::new()?;
        let markers = [("row1".to_owned(), ColorRole::Warning)];
        let element = if table {
            f.table.set_row_markers(markers)?;
            Element::new("collection", Table::new(&f.table, TALL)?)
        } else {
            f.tree.set_row_markers(markers)?;
            Element::new("collection", Tree::new(&f.tree, TALL)?)
        };
        f.describe(element.with_grow(1))?;
        let theme = f.ui.theme();
        let color = theme.palette(theme.mode()?)?.color(ColorRole::Warning);
        let marks = support::colored(&f.ui.paint()?, color);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].height(), TALL);
        assert!(f.selection.active().get()?.is_none());
        if table {
            f.table.set_row_markers([])?;
        } else {
            f.tree.set_row_markers([])?;
        }
        settle(&mut f.ui);
        assert!(support::colored(&f.ui.paint()?, color).is_empty());
    }
    Ok(())
}

#[test]
fn row_markers_belong_to_the_retained_controller() -> TestResult {
    let mut f = Stage::new()?;
    let controller = ListController::new(&f.ui);
    controller.set_row_markers([("row1".into(), ColorRole::Warning)])?;
    f.describe(Element::new(
        "collection",
        f.list()?.controller(controller.clone()),
    ))?;
    let theme = f.ui.theme();
    let color = theme.palette(theme.mode()?)?.color(ColorRole::Warning);
    f.describe(Element::new("collection", f.list()?))?;
    assert!(support::uses(&f.ui.paint()?, color));
    controller.set_row_markers([])?;
    settle(&mut f.ui);
    assert!(!support::uses(&f.ui.paint()?, color));
    Ok(())
}
