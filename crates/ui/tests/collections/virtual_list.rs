//! Virtualized list contracts through the facade: bounded mounting, identity
//! across scrolling, pinned focus and capture, reveal by focus and by key, and
//! content changes.
use pert_ui::testing::Driver;
use pert_ui::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Taller than a button's minimum, so a slot and its row coincide.
const ROW: f32 = 40.0;

struct Rows {
    count: usize,
    generation: u32,
}
impl ListItems for Rows {
    fn len(&self) -> usize {
        self.count
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < self.count).then(|| format!("row-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        let key = self.key(index)?;
        let label = format!("Row {index} (gen {})", self.generation);
        Some(Element::new(key, Button::new(label, |_| Ok(()))).into())
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        key.strip_prefix("row-")?
            .parse()
            .ok()
            .filter(|index| *index < self.count)
    }
}

fn rows(count: usize) -> ListSource {
    ListSource::new(Rows {
        count,
        generation: 0,
    })
}

/// The usual rows, except that row 50 cannot be built.
struct Broken(Rows);
impl ListItems for Broken {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn key(&self, index: usize) -> Option<String> {
        self.0.key(index)
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        if index == 50 {
            None
        } else {
            self.0.build(index)
        }
    }
}
fn broken_rows(count: usize) -> ListSource {
    ListSource::new(Broken(Rows {
        count,
        generation: 0,
    }))
}

struct Fixture {
    ui: Runtime,
    items: Signal<ListSource>,
    controller: ListController,
    list: WidgetId,
}

fn fixture(count: usize, height: f32) -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, height, 1.0)?)?;
    let items = ui.signal(rows(count));
    let controller = ListController::new(&ui);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?.controller(controller.clone()),
    ))?;
    ui.flush(ui.now())?;
    Ok(Fixture {
        ui,
        items,
        controller,
        list,
    })
}

fn keys(ui: &Runtime, list: &WidgetId) -> Vec<String> {
    ui.children(list)
        .unwrap()
        .iter()
        .map(|child| ui.key(child).unwrap().to_owned())
        .collect()
}

fn property(ui: &Runtime, key: &str, name: &str) -> f64 {
    match ui
        .inspect()
        .components
        .iter()
        .find(|item| item.key == key)
        .unwrap()
        .details
        .properties[name]
    {
        InspectValue::Number(value) => value,
        ref other => panic!("{name}: {other:?}"),
    }
}

fn wheel(ui: &mut Runtime, dy: f32) -> Result<(), Box<dyn std::error::Error>> {
    Driver::new(ui).pointer(
        Point::new(10.0, 10.0)?,
        PointerKind::Scroll(Point::new(0.0, dy)?),
    )?;
    Ok(())
}

#[test]
fn only_rows_near_the_viewport_are_mounted_at_their_logical_positions() -> TestResult {
    let f = fixture(100_000, 200.0)?;
    let mounted = keys(&f.ui, &f.list);
    // Five visible rows plus four overscan rows below; none above row 0.
    assert_eq!(mounted.len(), 9);
    assert_eq!(mounted[0], "row-0");
    assert_eq!(mounted[8], "row-8");
    let children = f.ui.children(&f.list)?;
    assert_eq!(
        f.ui.bounds(&children[0])?.unwrap().values(),
        [0.0, 0.0, 300.0, ROW]
    );
    assert_eq!(
        f.ui.bounds(&children[8])?.unwrap().values(),
        [0.0, 8.0 * ROW, 300.0, ROW]
    );
    assert_eq!(property(&f.ui, "list", "rows"), 100_000.0);
    assert_eq!(property(&f.ui, "list", "mounted"), 9.0);
    assert_eq!(
        f.ui.next_deadline(),
        None,
        "nothing is scheduled once settled"
    );
    Ok(())
}

#[test]
fn scrolling_reuses_rows_that_stay_in_range_and_mounts_the_rest() -> TestResult {
    let mut f = fixture(100_000, 200.0)?;
    let before = f.ui.children(&f.list)?;
    wheel(&mut f.ui, 5.0 * ROW)?;
    let after = f.ui.children(&f.list)?;
    let mounted = keys(&f.ui, &f.list);
    assert_eq!(mounted.first().map(String::as_str), Some("row-1"));
    assert_eq!(mounted.last().map(String::as_str), Some("row-13"));
    // Rows 1..=8 were mounted before and keep their identity.
    for index in 1..=8 {
        let key = format!("row-{index}");
        let old = before
            .iter()
            .find(|id| f.ui.key(id).is_ok_and(|k| k == key))
            .expect("mounted before");
        let new = after
            .iter()
            .find(|id| f.ui.key(id).is_ok_and(|k| k == key))
            .expect("mounted after");
        assert_eq!(old, new, "{key}");
    }
    assert_eq!(f.ui.bounds(&after[0])?.unwrap().y(), ROW - 5.0 * ROW);
    // Far away: an entirely new set, the old rows unmounted.
    wheel(&mut f.ui, 50_000.0 * ROW)?;
    let far = keys(&f.ui, &f.list);
    assert!(
        far.iter()
            .all(|key| key.strip_prefix("row-").unwrap().parse::<usize>().unwrap() > 49_000)
    );
    assert_eq!(far.len(), 13);
    assert_eq!(f.ui.inspect().components.len(), 1 + 13, "old rows are gone");
    Ok(())
}

#[test]
fn a_focused_row_stays_mounted_while_scrolled_away_and_traversal_reveals_the_next() -> TestResult {
    let mut f = fixture(1_000, 200.0)?;
    let third = f.ui.children(&f.list)?[3].clone();
    f.ui.focus(&third)?;
    f.ui.flush(f.ui.now())?;
    wheel(&mut f.ui, 400.0 * ROW)?;
    let mounted = keys(&f.ui, &f.list);
    assert_eq!(mounted[0], "row-3", "the focused row is pinned first");
    assert_eq!(f.ui.focused(), Some(third.clone()));
    assert!(
        f.ui.bounds(&third)?.unwrap().y() < 0.0,
        "outside the viewport"
    );
    // Traversal moves to the next mounted focusable row and reveals it.
    f.ui.focus_next(FocusDirection::Forward)?;
    let focused = f.ui.focused().expect("focus moved");
    let [_, y, _, h] = f.ui.bounds(&focused)?.unwrap().values();
    assert!(y >= 0.0 && y + h <= 200.0, "revealed: {y}");
    assert_ne!(focused, third);
    // The old row lost focus and is no longer pinned.
    f.ui.flush(f.ui.now())?;
    assert!(!keys(&f.ui, &f.list).contains(&"row-3".to_owned()));
    Ok(())
}

#[test]
fn explicit_focus_on_a_mounted_but_clipped_row_scrolls_it_into_view() -> TestResult {
    let mut f = fixture(1_000, 200.0)?;
    // Row 8 is mounted as overscan but below the 200-pixel viewport.
    let clipped = f.ui.children(&f.list)?[8].clone();
    assert!(f.ui.bounds(&clipped)?.unwrap().y() >= 200.0);
    f.ui.focus(&clipped)?;
    f.ui.flush(f.ui.now())?;
    let [_, y, _, h] = f.ui.bounds(&clipped)?.unwrap().values();
    assert!(y >= 0.0 && y + h <= 200.0);
    assert_eq!(property(&f.ui, "list", "scroll_y"), 160.0);
    Ok(())
}

#[test]
fn a_controller_reveals_an_unmounted_row_by_key() -> TestResult {
    let mut f = fixture(100_000, 200.0)?;
    let _ = f.controller.reveal("row-77777")?;
    f.ui.flush(f.ui.now())?;
    let mounted = keys(&f.ui, &f.list);
    assert!(mounted.contains(&"row-77777".to_owned()));
    let row =
        f.ui.children(&f.list)?
            .into_iter()
            .find(|id| f.ui.key(id).unwrap() == "row-77777")
            .unwrap();
    let [_, y, _, h] = f.ui.bounds(&row)?.unwrap().values();
    assert!(y >= 0.0 && y + h <= 200.0);
    // Revealed from above, the row ends up at the bottom edge.
    let expected = 77_778.0 * f64::from(ROW) - 200.0;
    assert_eq!(property(&f.ui, "list", "scroll_y"), expected);
    // An unknown key changes nothing.
    let _ = f.controller.reveal("row-nope")?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(property(&f.ui, "list", "scroll_y"), expected);
    Ok(())
}

#[test]
fn a_list_mounted_later_does_not_replay_a_served_reveal() -> TestResult {
    let mut f = fixture(100_000, 200.0)?;
    let _ = f.controller.reveal("row-77777")?;
    f.ui.flush(f.ui.now())?;
    f.ui.unmount(&f.list)?;
    // A list rebuilt with the same long-lived controller opens at its start.
    let list = f.ui.mount_tree(Element::new(
        "again",
        VirtualList::new(f.items.read_only(), ROW)?.controller(f.controller.clone()),
    ))?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(property(&f.ui, "again", "scroll_y"), 0.0);
    assert_eq!(keys(&f.ui, &list)[0], "row-0");
    // It serves the requests made after it was given the controller.
    let _ = f.controller.reveal("row-500")?;
    f.ui.flush(f.ui.now())?;
    assert!(keys(&f.ui, &list).contains(&"row-500".to_owned()));
    Ok(())
}

#[test]
fn rows_far_past_the_precision_of_f32_keep_distinct_slots() -> TestResult {
    // 20 million rows of 24 pixels are 480 million pixels, where neighbouring
    // `f32` values are 32 pixels apart.
    const COUNT: usize = 20_000_000;
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 240.0, 1.0)?)?;
    let items = ui.signal(rows(COUNT));
    let controller = ListController::new(&ui);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), 24.0)?.controller(controller.clone()),
    ))?;
    ui.flush(ui.now())?;
    let _ = controller.reveal(format!("row-{}", COUNT - 1))?;
    ui.flush(ui.now())?;
    let top = |ui: &Runtime, index: usize| -> f32 {
        let row = ui
            .children(&list)
            .unwrap()
            .into_iter()
            .find(|id| ui.key(id).unwrap() == format!("row-{index}"))
            .unwrap();
        ui.bounds(&row).unwrap().unwrap().y()
    };
    // The last ten rows fill the viewport one row apart.
    for back in 1..=10 {
        assert_eq!(top(&ui, COUNT - back), 240.0 - 24.0 * back as f32);
    }
    // A one-pixel scroll still moves them by one pixel.
    Driver::new(&mut ui).pointer(
        Point::new(10.0, 10.0)?,
        PointerKind::Scroll(Point::new(0.0, -1.0)?),
    )?;
    ui.flush(ui.now())?;
    assert_eq!(top(&ui, COUNT - 1), 217.0);
    assert_eq!(
        property(&ui, "list", "scroll_y"),
        COUNT as f64 * 24.0 - 240.0 - 1.0
    );
    Ok(())
}

#[test]
fn replacing_the_items_rebuilds_rows_and_clamps_the_offset() -> TestResult {
    let mut f = fixture(1_000, 200.0)?;
    wheel(&mut f.ui, 990.0 * ROW)?;
    assert_eq!(property(&f.ui, "list", "scroll_y"), 990.0 * f64::from(ROW));
    f.items.set(ListSource::new(Rows {
        count: 50,
        generation: 1,
    }))?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(property(&f.ui, "list", "rows"), 50.0);
    assert_eq!(
        property(&f.ui, "list", "scroll_y"),
        50.0 * f64::from(ROW) - 200.0
    );
    let mounted = keys(&f.ui, &f.list);
    assert_eq!(mounted.last().map(String::as_str), Some("row-49"));
    f.items.set(rows(0))?;
    f.ui.flush(f.ui.now())?;
    assert!(f.ui.children(&f.list)?.is_empty());
    assert_eq!(property(&f.ui, "list", "scroll_y"), 0.0);
    Ok(())
}

#[test]
fn keyboard_paging_scrolls_the_focused_list() -> TestResult {
    let mut f = fixture(1_000, 200.0)?;
    f.ui.focus(&f.list)?;
    f.ui.key_input(KeyCode::PageDown, KeyAction::Press)?;
    f.ui.key_input(KeyCode::PageDown, KeyAction::Release)?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(property(&f.ui, "list", "scroll_y"), 180.0);
    f.ui.key_input(KeyCode::End, KeyAction::Press)?;
    f.ui.key_input(KeyCode::End, KeyAction::Release)?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(
        property(&f.ui, "list", "scroll_y"),
        1_000.0 * f64::from(ROW) - 200.0
    );
    assert_eq!(
        keys(&f.ui, &f.list).last().map(String::as_str),
        Some("row-999")
    );
    Ok(())
}

#[test]
fn describing_the_list_again_keeps_its_mounted_rows_and_their_state() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(rows(1000));
    let describe = |items: &Signal<ListSource>| -> Result<Vec<Element>, GeometryError> {
        Ok(vec![Element::new(
            "list",
            VirtualList::new(items.read_only(), ROW)?,
        )])
    };
    let root = ui.mount_tree(Element::new("root", Column::new(describe(&items)?)))?;
    ui.flush(ui.now())?;
    let list = ui.children(&root)?[0].clone();
    let before = ui.children(&list)?;
    assert!(!before.is_empty());
    ui.focus(&before[1])?;

    // An ordinary declarative rebuild of the surrounding view.
    ui.reconcile_children(&root, describe(&items)?)?;
    ui.flush(ui.now())?;
    assert_eq!(ui.children(&root)?[0], list);
    assert_eq!(
        ui.children(&list)?,
        before,
        "the rows survive with their identity"
    );
    assert_eq!(ui.focused(), Some(before[1].clone()));

    // Children described for a list that manages its own are rejected.
    let with_rows = Element::new("list", VirtualList::new(items.read_only(), ROW)?)
        .children([Element::new("row-0", Button::new("stray", |_| Ok(())))]);
    let result = ui.reconcile_children(&root, vec![with_rows]);
    assert!(
        matches!(result, Err(RuntimeError::Layout(LayoutError::InvalidChild))),
        "{result:?}"
    );
    assert_eq!(ui.children(&list)?, before);
    Ok(())
}

/// Rows built under one shared key: the list keys each by its position's key.
struct SharedKeyRows(usize);
impl ListItems for SharedKeyRows {
    fn len(&self) -> usize {
        self.0
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < self.0).then(|| format!("row-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        (index < self.0)
            .then(|| Label::new(format!("Row {index}")).key("row"))
            .map(Into::into)
    }
}

#[test]
fn the_list_keys_each_built_row_with_its_key() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 3.0 * ROW, 1.0)?)?;
    let items = ui.signal(ListSource::new(SharedKeyRows(10)));
    let list = ui.mount_tree(VirtualList::new(&items, ROW)?.key("list"))?;
    ui.flush(ui.now())?;
    let keys: Vec<String> = ui
        .children(&list)?
        .iter()
        .map(|row| ui.key(row).map(str::to_owned))
        .collect::<Result<_, _>>()?;
    assert!(!keys.is_empty());
    for (index, key) in keys.iter().enumerate() {
        assert_eq!(*key, format!("row-{index}"));
    }
    Ok(())
}

#[test]
fn a_kept_item_stays_mounted_out_of_range_until_released() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(rows(100));
    let kept = ui.signal(Some("row-0".to_owned()));
    let controller = ListController::new(&ui);
    let count = controller.mounted_count();
    assert_eq!(count.get()?, None);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?
            .controller(controller.clone())
            .keep_mounted(kept.read_only()),
    ))?;
    ui.flush(ui.now())?;
    let _ = controller.reveal("row-99")?;
    ui.flush(ui.now())?;
    assert!(ui.find_descendant(&list, "row-0")?.is_some(), "kept");
    assert!(ui.find_descendant(&list, "row-1")?.is_none(), "not kept");
    let pinned = ui.children(&list)?.len();
    assert_eq!(count.get()?, Some(pinned));
    kept.set(None)?;
    ui.flush(ui.now())?;
    assert!(ui.find_descendant(&list, "row-0")?.is_none(), "released");
    assert_eq!(count.get()?, Some(pinned - 1));
    // A key the source does not hold keeps nothing.
    kept.set(Some("row-500".to_owned()))?;
    ui.flush(ui.now())?;
    assert!(ui.find_descendant(&list, "row-500")?.is_none());
    Ok(())
}

#[test]
fn typed_text_reaches_the_focused_list_but_not_from_its_items() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(rows(10));
    let typed = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let sink = typed.clone();
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?
            .selection(ListSelection::new(&ui, SelectionMode::Single))
            .on_text_input(move |_, text| {
                sink.borrow_mut().push_str(text);
                Ok(())
            }),
    ))?;
    ui.flush(ui.now())?;
    ui.focus(&list)?;
    ui.text_input("ab")?;
    assert_eq!(*typed.borrow(), "ab");
    let row = ui.find_descendant(&list, "row-0")?.ok_or("mounted")?;
    ui.focus(&row)?;
    ui.text_input("c")?;
    assert_eq!(*typed.borrow(), "ab", "an item's text is its own");
    Ok(())
}

#[test]
fn following_pauses_for_reading_and_resumes_by_navigation_or_request() -> TestResult {
    let Fixture {
        mut ui,
        items,
        controller,
        list,
    } = fixture(100_000, 200.)?;
    let position = controller.scroll_position();
    let start = position.get()?.unwrap();
    assert_eq!(
        (start.offset, start.maximum, start.viewport, start.follow),
        (0., 3_999_800., 200., ListFollow::Off)
    );
    controller.set_follow_end(true)?;
    ui.flush(ui.now())?;
    let end = position.get()?.unwrap();
    assert!(end.at_end());
    assert_eq!(
        (end.follow, end.origin),
        (ListFollow::Following, ChangeOrigin::Application)
    );
    items.set(rows(100_001))?;
    ui.flush(ui.now())?;
    assert_eq!(position.get()?.unwrap().offset, end.offset + 40.);
    assert!(keys(&ui, &list).contains(&"row-100000".to_owned()));
    wheel(&mut ui, -100.)?;
    let paused = position.get()?.unwrap();
    assert_eq!(
        (paused.follow, paused.origin),
        (ListFollow::Paused, ChangeOrigin::User)
    );
    items.set(rows(100_500))?;
    ui.flush(ui.now())?;
    let anchored = position.get()?.unwrap();
    assert_eq!(anchored.offset, paused.offset);
    assert_eq!(anchored.origin, ChangeOrigin::Redescription);
    assert!(!anchored.at_end());
    wheel(&mut ui, 50_000.)?;
    assert_eq!(position.get()?.unwrap().follow, ListFollow::Following);
    let request = controller.reveal("row-10")?;
    ui.flush(ui.now())?;
    assert!(matches!(request.status(), ListRevealStatus::Mounted(_)));
    let revealed = position.get()?.unwrap();
    assert_eq!(
        (revealed.follow, revealed.origin),
        (ListFollow::Paused, ChangeOrigin::Reveal)
    );
    controller.set_follow_end(true)?;
    ui.flush(ui.now())?;
    let resumed = position.get()?.unwrap();
    assert!(resumed.at_end());
    controller.set_follow_end(false)?;
    items.set(rows(100_550))?;
    ui.flush(ui.now())?;
    assert_eq!(position.get()?.unwrap().offset, resumed.offset);
    assert_eq!(position.get()?.unwrap().follow, ListFollow::Off);
    assert!(ui.children(&list)?.len() < 20);
    assert_eq!(ui.next_deadline(), None);
    Ok(())
}

#[test]
fn an_empty_following_list_tracks_the_first_batch_and_viewport_size() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(200., 120., 1.)?)?;
    let controller = ListController::new(&ui);
    let position = controller.scroll_position();
    controller.set_follow_end(true)?;
    let items = ui.signal(rows(0));
    let count = controller.mounted_count();
    let grid = ui.mount_tree(Element::new(
        "grid",
        VirtualList::new(items.read_only(), 160.)?
            .orientation(Orientation::Horizontal)
            .lanes(2)?
            .controller(controller),
    ))?;
    assert!(position.get()?.is_none());
    ui.flush(ui.now())?;
    assert!(position.get()?.unwrap().at_end());
    items.set(rows(21))?;
    ui.flush(ui.now())?;
    assert_eq!(position.get()?.unwrap().offset, 1560.);
    assert_eq!(count.get()?, Some(ui.children(&grid)?.len()));
    ui.set_viewport(Viewport::new(180., 120., 1.)?)?;
    ui.flush(ui.now())?;
    assert_eq!(position.get()?.unwrap().offset, 1580.);
    items.set(rows(1))?;
    ui.flush(ui.now())?;
    assert_eq!(position.get()?.unwrap().offset, 0.);
    Ok(())
}

#[test]
fn following_survives_remount_but_a_pause_belongs_to_the_viewport() -> TestResult {
    let mut f = fixture(100, 200.)?;
    let position = f.controller.scroll_position();
    f.controller.set_follow_end(true)?;
    let reveal = f.controller.reveal("row-0")?;
    f.ui.flush(f.ui.now())?;
    assert!(matches!(reveal.status(), ListRevealStatus::Mounted(_)));
    assert_eq!(position.get()?.unwrap().follow, ListFollow::Paused);
    f.items.set(rows(2))?;
    f.ui.flush(f.ui.now())?;
    let fitting = position.get()?.unwrap();
    assert!(fitting.at_end());
    assert_eq!(fitting.follow, ListFollow::Paused);
    f.ui.unmount(&f.list)?;
    f.items.set(rows(100))?;
    assert_eq!(position.get()?, Some(fitting));
    f.ui.mount_tree(Element::new(
        "again",
        VirtualList::new(f.items.read_only(), ROW)?.controller(f.controller),
    ))?;
    f.ui.flush(f.ui.now())?;
    let end = position.get()?.unwrap();
    assert!(end.at_end() && end.offset > 0.);
    assert_eq!(end.follow, ListFollow::Following);
    Ok(())
}

#[test]
fn following_respects_minimal_reveals_and_forward_intent_after_clamping() -> TestResult {
    let mut f = fixture(10, 200.)?;
    let position = f.controller.scroll_position();
    for (row, offset) in [("row-4", 0.), ("row-5", 40.)] {
        f.controller.set_follow_end(true)?;
        let receipt = f.controller.reveal(row)?;
        f.ui.flush(f.ui.now())?;
        assert!(matches!(receipt.status(), ListRevealStatus::Mounted(_)));
        let pos = position.get()?.unwrap();
        assert_eq!(
            (pos.offset, pos.follow, pos.origin),
            (offset, ListFollow::Paused, ChangeOrigin::Reveal)
        );
    }
    f.items.set(rows(3))?;
    f.ui.flush(f.ui.now())?;
    wheel(&mut f.ui, -100.)?;
    assert_eq!(position.get()?.unwrap().follow, ListFollow::Paused);
    wheel(&mut f.ui, 100.)?;
    assert_eq!(position.get()?.unwrap().follow, ListFollow::Following);
    f.items.set(rows(20))?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(position.get()?.unwrap().offset, 600.);
    f.controller.set_follow_end(true)?;
    f.controller.set_follow_end(false)?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(position.get()?.unwrap().follow, ListFollow::Off);
    Ok(())
}

#[test]
fn following_defers_the_initial_end_check_until_layout() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    let controller = ListController::new(&ui);
    let list =
        VirtualList::new(ui.signal(rows(100)).read_only(), ROW)?.controller(controller.clone());
    controller.set_follow_end(true)?;
    let receipt = controller.reveal("row-99")?;
    ui.mount_tree(Element::new("list", list))?;
    ui.flush(ui.now())?;
    assert!(matches!(receipt.status(), ListRevealStatus::Mounted(_)));
    let position = controller.scroll_position().get()?.unwrap();
    assert!(position.at_end());
    assert_eq!(position.follow, ListFollow::Following);
    Ok(())
}

#[test]
fn resuming_follow_after_a_layout_error_discards_unapplied_alignment() -> TestResult {
    use std::{cell::Cell, rc::Rc};

    struct Frame {
        fail_once: Rc<Cell<bool>>,
    }
    impl Component for Frame {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }

        fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
            if self.fail_once.replace(false) {
                return Err(RuntimeError::BorrowConflict);
            }
            cx.place(0, Rect::from_size(size))
        }
    }

    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    let fail_once = Rc::new(Cell::new(false));
    let frame = Frame {
        fail_once: fail_once.clone(),
    };
    let controller = ListController::new(&ui);
    let list =
        VirtualList::new(ui.signal(rows(100)).read_only(), ROW)?.controller(controller.clone());
    ui.mount_tree(Element::new("root", frame).children([Element::new("list", list)]))?;
    ui.flush(ui.now())?;

    // Row 3 is already mounted, so its receipt completes before arrangement.
    fail_once.set(true);
    let receipt = controller.reveal_aligned("row-3", RevealAlignment::Center)?;
    assert!(matches!(
        ui.flush(ui.now()),
        Err(RuntimeError::BorrowConflict)
    ));
    let mounted = receipt.status();
    assert!(matches!(mounted, ListRevealStatus::Mounted(_)));

    controller.set_follow_end(true)?;
    ui.flush(ui.now())?;
    let position = controller.scroll_position().get()?.unwrap();
    assert!(position.at_end());
    assert_eq!(position.follow, ListFollow::Following);
    assert_eq!(position.origin, ChangeOrigin::Application);
    assert_eq!(receipt.status(), mounted);
    Ok(())
}

#[test]
fn newer_navigation_wins_after_a_row_build_error() -> TestResult {
    for target in [None, Some("row-99"), Some("row-52")] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
        let items = ui.signal(rows(100));
        let controller = ListController::new(&ui);
        let selection = ListSelection::new(&ui, SelectionMode::Single);
        ui.mount_tree(Element::new(
            "list",
            VirtualList::new(items.read_only(), ROW)?
                .controller(controller.clone())
                .selection(selection.clone()),
        ))?;
        ui.flush(ui.now())?;
        let before = controller.mounted_count().get()?;
        items.set(broken_rows(100))?;
        let receipt = if target == Some("row-52") {
            controller.reveal_aligned("row-50", RevealAlignment::End)?
        } else {
            controller.reveal("row-50")?
        };
        assert!(ui.flush(ui.now()).is_err());
        assert_eq!(receipt.status(), ListRevealStatus::Pending);
        assert_eq!(controller.mounted_count().get()?, before);
        items.set(rows(100))?;
        if let Some(key) = target {
            selection.set_active(Some(key.into()))?;
        } else {
            controller.set_follow_end(true)?;
        }
        ui.flush(ui.now())?;
        let position = controller.scroll_position().get()?.unwrap();
        if target == Some("row-52") {
            // Row 50 still mounts, but its delayed alignment must not push
            // the newly active row 52 below the viewport.
            assert!(matches!(receipt.status(), ListRevealStatus::Mounted(_)));
            assert_eq!(position.offset, f64::from(53. * ROW - 200.));
        } else {
            assert_eq!(receipt.status(), ListRevealStatus::Superseded);
            assert!(position.at_end());
        }
    }
    Ok(())
}

#[test]
fn a_cancelled_alignment_is_not_replayed_by_wheel_or_density_after_a_row_error() -> TestResult {
    #[derive(Clone, Copy, Debug)]
    enum Later {
        Wheel,
        Density,
    }
    for later in [
        [Later::Wheel, Later::Density],
        [Later::Density, Later::Wheel],
    ] {
        let case = format!("{later:?}");
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
        let items = ui.signal(rows(100));
        let controller = ListController::new(&ui);
        let selection = ListSelection::new(&ui, SelectionMode::Single);
        ui.mount_tree(Element::new(
            "list",
            VirtualList::new(items.read_only(), MetricRole::ControlHeight)?
                .controller(controller.clone())
                .selection(selection.clone()),
        ))?;
        ui.flush(ui.now())?;
        let height = |ui: &Runtime, density| -> Result<f64, RuntimeError> {
            Ok(ui
                .theme()
                .metrics(density)?
                .metric(MetricRole::ControlHeight)
                .into())
        };
        let offset = || -> Result<f64, RuntimeError> {
            Ok(controller.scroll_position().get()?.unwrap().offset)
        };
        let mut row = height(&ui, Density::Standard)?;

        items.set(broken_rows(100))?;
        let receipt = controller.reveal_aligned("row-50", RevealAlignment::End)?;
        assert!(ui.flush(ui.now()).is_err(), "{case}");
        assert_eq!(receipt.status(), ListRevealStatus::Pending, "{case}");
        items.set(rows(100))?;
        // Newer navigation takes over before the target mounts.
        selection.set_active(Some("row-52".into()))?;
        ui.flush(ui.now())?;
        let mut expected = 53. * row - 200.;
        assert_eq!(offset()?, expected, "{case}");
        assert!(
            matches!(receipt.status(), ListRevealStatus::Mounted(_)),
            "{case}"
        );
        for step in later {
            match step {
                Later::Wheel => {
                    wheel(&mut ui, 5.)?;
                    expected += 5.;
                    assert_eq!(offset()?, expected, "{case}");
                }
                Later::Density => {
                    // The row at the top stays there. Row 50 is not
                    // aligned with the end of the viewport again.
                    let top = (expected / row).floor();
                    ui.theme().set_density(Density::Comfortable)?;
                    ui.flush(ui.now())?;
                    row = height(&ui, Density::Comfortable)?;
                    expected = offset()?;
                    assert_eq!((expected / row).floor(), top, "{case}");
                    assert_ne!(expected, 51. * row - 200., "{case}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn keyboard_navigation_pauses_and_resumes_following() -> TestResult {
    let mut f = fixture(100, 200.)?;
    f.ui.focus(&f.list)?;
    f.controller.set_follow_end(true)?;
    f.ui.flush(f.ui.now())?;
    for (key, follow) in [
        (KeyCode::Home, ListFollow::Paused),
        (KeyCode::End, ListFollow::Following),
    ] {
        f.ui.key_input(key, KeyAction::Press)?;
        f.ui.key_input(key, KeyAction::Release)?;
        f.ui.flush(f.ui.now())?;
        let p = f.controller.scroll_position().get()?.unwrap();
        assert_eq!((p.follow, p.origin), (follow, ChangeOrigin::User));
    }
    Ok(())
}

#[test]
fn mounted_count_tracks_adopted_rows_even_without_scroll_changes() -> TestResult {
    let mut f = fixture(1000, 200.)?;
    let count = f.controller.mounted_count();
    let check = |f: &Fixture| -> TestResult {
        let mounted = f.ui.children(&f.list)?.len();
        assert_eq!(count.get()?, Some(mounted));
        assert_eq!(property(&f.ui, "list", "mounted"), mounted as f64);
        Ok(())
    };
    check(&f)?;
    let first = f.ui.children(&f.list)?[0].clone();
    for visible in [false, true] {
        f.ui.set_visible(&first, visible)?;
        f.ui.flush(f.ui.now())?;
        check(&f)?;
    }
    let third = f.ui.children(&f.list)?[2].clone();
    f.ui.focus(&third)?;
    wheel(&mut f.ui, 400. * ROW)?;
    check(&f)?;
    let pinned = count.get()?.unwrap();
    let position = f.controller.scroll_position();
    let revision = position.revision();
    f.ui.focus(&f.list)?;
    f.ui.flush(f.ui.now())?;
    check(&f)?;
    assert_eq!(count.get()?, Some(pinned - 1));
    assert_eq!(position.revision(), revision);
    f.ui.set_viewport(Viewport::new(300., 400., 1.)?)?;
    f.ui.flush(f.ui.now())?;
    check(&f)?;
    let last = count.get()?;
    f.ui.set_visible(&f.list, false)?;
    f.items.set(rows(0))?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(count.get()?, last);
    f.ui.set_visible(&f.list, true)?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(count.get()?, Some(0));
    f.ui.unmount(&f.list)?;
    assert_eq!(count.get()?, Some(0));
    f.items.set(rows(2))?;
    f.ui.mount_tree(Element::new(
        "again",
        VirtualList::new(f.items.read_only(), ROW)?.controller(f.controller),
    ))?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(count.get()?, Some(2));
    Ok(())
}

/// A list with a selection and `count` rows, and whether `row` is in view.
fn selected_fixture(
    count: usize,
) -> Result<(Runtime, Signal<ListSource>, ListSelection), Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(rows(count));
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?.selection(selection.clone()),
    ))?;
    crate::support::settle(&mut ui);
    Ok((ui, items, selection))
}
fn in_view(ui: &Runtime, row: &str) -> bool {
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.key == row)
        .and_then(|component| component.details.box_model.border_box)
        .is_some_and(|[_, y, _, height]| y >= 0.0 && y + height <= 200.0)
}

#[test]
fn an_active_item_set_before_its_row_exists_is_shown_when_it_arrives() -> TestResult {
    let (mut ui, items, selection) = selected_fixture(10)?;
    selection.set_active(Some("row-90".into()))?;
    crate::support::settle(&mut ui);
    items.set(rows(20))?;
    crate::support::settle(&mut ui);
    assert!(in_view(&ui, "row-0"), "still missing, so nothing moves");
    items.set(rows(100))?;
    crate::support::settle(&mut ui);
    assert!(in_view(&ui, "row-90"));

    // Shown once: a later source keeps where the user scrolled.
    let wheel = PointerKind::Scroll(Point::new(0.0, -10_000.0)?);
    crate::support::pointer(&mut ui, 100.0, 100.0, wheel);
    crate::support::settle(&mut ui);
    assert!(in_view(&ui, "row-0"));
    items.set(rows(120))?;
    crate::support::settle(&mut ui);
    assert!(in_view(&ui, "row-0") && !in_view(&ui, "row-90"));
    Ok(())
}

#[test]
fn scrolling_before_the_active_row_arrives_keeps_the_list_where_it_is() -> TestResult {
    let (mut ui, items, selection) = selected_fixture(30)?;
    selection.set_active(Some("row-90".into()))?;
    crate::support::settle(&mut ui);
    let wheel = PointerKind::Scroll(Point::new(0.0, 80.0)?);
    crate::support::pointer(&mut ui, 100.0, 100.0, wheel);
    crate::support::settle(&mut ui);
    assert!(in_view(&ui, "row-2") && !in_view(&ui, "row-0"));
    items.set(rows(100))?;
    crate::support::settle(&mut ui);
    assert!(in_view(&ui, "row-2") && !in_view(&ui, "row-90"));
    Ok(())
}

#[test]
fn following_the_end_comes_before_an_active_row_that_is_still_missing() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(rows(30));
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let controller = ListController::new(&ui);
    ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?
            .selection(selection.clone())
            .controller(controller.clone()),
    ))?;
    crate::support::settle(&mut ui);
    selection.set_active(Some("row-60".into()))?;
    controller.set_follow_end(true)?;
    crate::support::settle(&mut ui);
    items.set(rows(200))?;
    crate::support::settle(&mut ui);
    assert!(in_view(&ui, "row-199") && !in_view(&ui, "row-60"));
    Ok(())
}
