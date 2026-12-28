//! Lanes, orientation and keyed navigation and selection for virtualized
//! collections, through the facade. `virtual_list.rs` keeps the list's original
//! contracts; these are what the shared pieces added.
use crate::support;
use pert_ui::testing::Driver;
use pert_ui::*;
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};
use support::press;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const ROW: f32 = 40.0;

/// Rows of plain labels, so a press on a row is not handled by its content.
struct Labels(usize);
impl ListItems for Labels {
    fn len(&self) -> usize {
        self.0
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < self.0).then(|| format!("item-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        Some(Element::new(self.key(index)?, Label::new(format!("Item {index}"))).into())
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        key.strip_prefix("item-")?
            .parse()
            .ok()
            .filter(|index| *index < self.0)
    }
}

fn mounted(
    list: impl FnOnce(ReadSignal<ListSource>) -> Result<VirtualList, RuntimeError>,
    count: usize,
    size: (f32, f32),
) -> Result<(Runtime, WidgetId), Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(size.0, size.1, 1.0)?)?;
    let items = ui.signal(ListSource::new(Labels(count)));
    let id = ui.mount_tree(Element::new("list", list(items.read_only())?))?;
    ui.flush(ui.now())?;
    Ok((ui, id))
}
fn bounds(ui: &Runtime, list: &WidgetId, key: &str) -> Rect {
    let child = ui
        .children(list)
        .unwrap()
        .into_iter()
        .find(|child| ui.key(child).unwrap() == key)
        .unwrap_or_else(|| panic!("{key} is not mounted"));
    ui.bounds(&child).unwrap().unwrap()
}
fn is_mounted(ui: &Runtime, list: &WidgetId, key: &str) -> bool {
    ui.children(list)
        .unwrap()
        .iter()
        .any(|child| ui.key(child).unwrap() == key)
}
fn held(ui: &mut Runtime, modifier: KeyCode, key: KeyCode) {
    ui.key_input(modifier, KeyAction::Press).unwrap();
    press(ui, key);
    ui.key_input(modifier, KeyAction::Release).unwrap();
    ui.flush(ui.now()).unwrap();
}
fn click(ui: &mut Runtime, x: f32, y: f32) {
    support::click_at(ui, Point::new(x, y).unwrap());
}
/// The selection's keys, shared as `ListSelection::selected` holds them.
fn set(keys: &[&str]) -> Rc<BTreeSet<String>> {
    Rc::new(keys.iter().map(|key| (*key).to_owned()).collect())
}

#[test]
fn lanes_make_a_grid_with_equal_shares_and_whole_lines() -> TestResult {
    let (ui, list) = mounted(
        |items| Ok(VirtualList::new(items, ROW)?.overscan(0).lanes(3)?),
        1_000,
        (300.0, 100.0),
    )?;
    // Three 40-pixel lines touch a 100-pixel viewport: nine items, not three.
    assert_eq!(ui.children(&list)?.len(), 9);
    assert_eq!(
        bounds(&ui, &list, "item-0").values(),
        [0.0, 0.0, 100.0, ROW]
    );
    assert_eq!(
        bounds(&ui, &list, "item-2").values(),
        [200.0, 0.0, 100.0, ROW]
    );
    assert_eq!(
        bounds(&ui, &list, "item-4").values(),
        [100.0, ROW, 100.0, ROW]
    );
    assert_eq!(
        VirtualList::new(ui.signal(ListSource::new(Labels(1))).read_only(), ROW)?
            .lanes(0)
            .err(),
        Some(LayoutError::NoLanes)
    );
    Ok(())
}

#[test]
fn a_horizontal_list_scrolls_along_x_even_from_a_vertical_wheel() -> TestResult {
    let (mut ui, list) = mounted(
        |items| {
            Ok(VirtualList::new(items, 50.0)?
                .overscan(0)
                .orientation(Orientation::Horizontal))
        },
        1_000,
        (200.0, 60.0),
    )?;
    assert_eq!(ui.children(&list)?.len(), 4);
    assert_eq!(
        bounds(&ui, &list, "item-1").values(),
        [50.0, 0.0, 50.0, 60.0]
    );
    Driver::new(&mut ui).pointer(
        Point::new(10.0, 10.0)?,
        PointerKind::Scroll(Point::new(0.0, 500.0)?),
    )?;
    assert!(is_mounted(&ui, &list, "item-10") && !is_mounted(&ui, &list, "item-0"));
    assert_eq!(bounds(&ui, &list, "item-10").x(), 0.0);
    Ok(())
}

#[test]
fn navigation_crosses_items_that_are_not_mounted() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(ListSource::new(Labels(100_000)));
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let activated = Rc::new(RefCell::new(Vec::new()));
    let log = activated.clone();
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?
            .selection(selection.clone())
            .on_activate(move |_, key| {
                log.borrow_mut().push(key.to_owned());
                Ok(())
            }),
    ))?;
    ui.flush(ui.now())?;
    // With a selection the list is a Tab stop even before it has an active item.
    ui.focus(&list)?;
    assert_eq!(selection.active().get()?, None);
    press(&mut ui, KeyCode::ArrowDown);
    assert_eq!(selection.active().get()?.as_deref(), Some("item-0"));
    assert_eq!(
        selection.selected().get()?,
        set(&["item-0"]),
        "single follows active"
    );

    press(&mut ui, KeyCode::End);
    assert_eq!(selection.active().get()?.as_deref(), Some("item-99999"));
    assert!(
        is_mounted(&ui, &list, "item-99999"),
        "the active item is mounted"
    );
    assert!(!is_mounted(&ui, &list, "item-0"));
    // It is fully inside the 200-pixel viewport, at its bottom edge.
    assert_eq!(bounds(&ui, &list, "item-99999").y(), 200.0 - ROW);

    // A page is the viewport's five whole lines.
    press(&mut ui, KeyCode::PageUp);
    assert_eq!(selection.active().get()?.as_deref(), Some("item-99994"));
    press(&mut ui, KeyCode::Home);
    assert_eq!(selection.active().get()?.as_deref(), Some("item-0"));
    assert_eq!(bounds(&ui, &list, "item-0").y(), 0.0);
    // The ends hold, and a single lane leaves the cross arrows to an owner.
    press(&mut ui, KeyCode::ArrowUp);
    assert_eq!(selection.active().get()?.as_deref(), Some("item-0"));
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(selection.active().get()?.as_deref(), Some("item-0"));

    press(&mut ui, KeyCode::Enter);
    assert_eq!(*activated.borrow(), ["item-0"]);
    assert_eq!(ui.next_deadline(), None, "navigation schedules nothing");
    Ok(())
}

#[test]
fn a_grid_moves_by_item_across_and_by_line_along() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(ListSource::new(Labels(100)));
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let list = ui.mount_tree(Element::new(
        "grid",
        VirtualList::new(items.read_only(), ROW)?
            .lanes(4)?
            .selection(selection.clone()),
    ))?;
    ui.flush(ui.now())?;
    ui.focus(&list)?;
    let active = |selection: &ListSelection| selection.active().get().unwrap().unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(active(&selection), "item-0");
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(active(&selection), "item-1");
    press(&mut ui, KeyCode::ArrowDown);
    assert_eq!(active(&selection), "item-5", "one line is four items");
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(active(&selection), "item-4");
    Ok(())
}

#[test]
fn multiple_selection_toggles_extends_and_moves_without_selecting() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 400.0, 1.0)?)?;
    let items = ui.signal(ListSource::new(Labels(50)));
    let selection = ListSelection::new(&ui, SelectionMode::Multiple);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?.selection(selection.clone()),
    ))?;
    ui.flush(ui.now())?;
    let selected = |selection: &ListSelection| selection.selected().get().unwrap();

    // A press on a row its content did not handle selects it and focuses the list.
    click(&mut ui, 20.0, ROW * 2.0 + 5.0);
    assert_eq!(selected(&selection), set(&["item-2"]));
    assert_eq!(ui.focused(), Some(list.clone()));

    // Shift extends from the anchor, whichever direction, and replaces the rest.
    held(&mut ui, KeyCode::ShiftLeft, KeyCode::ArrowDown);
    held(&mut ui, KeyCode::ShiftLeft, KeyCode::ArrowDown);
    assert_eq!(selected(&selection), set(&["item-2", "item-3", "item-4"]));
    held(&mut ui, KeyCode::ShiftLeft, KeyCode::Home);
    assert_eq!(selected(&selection), set(&["item-0", "item-1", "item-2"]));

    // Control moves the active item and leaves the selection alone; Space or
    // Ctrl+Space toggles it.
    held(&mut ui, KeyCode::ControlLeft, KeyCode::End);
    assert_eq!(selection.active().get()?.as_deref(), Some("item-49"));
    assert_eq!(selected(&selection), set(&["item-0", "item-1", "item-2"]));
    held(&mut ui, KeyCode::ControlLeft, KeyCode::Space);
    assert!(selection.is_selected("item-49")?);
    press(&mut ui, KeyCode::Space);
    assert!(!selection.is_selected("item-49")?);

    // A plain move replaces the selection with the active item.
    press(&mut ui, KeyCode::ArrowUp);
    assert_eq!(selected(&selection), set(&["item-48"]));
    Ok(())
}

#[test]
fn a_single_selection_is_the_active_item_whichever_is_written() -> TestResult {
    let ui = crate::support::noto_runtime();
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    selection.select(["a".to_owned(), "b".to_owned()])?;
    assert_eq!(selection.active().get()?.as_deref(), Some("a"));
    assert_eq!(selection.selected().get()?, set(&["a"]));
    selection.set_active(Some("b".into()))?;
    assert_eq!(
        selection.selected().get()?,
        set(&["b"]),
        "follows the active item"
    );
    selection.set_active(None)?;
    assert_eq!(selection.selected().get()?, set(&[]));
    selection.select(["c".to_owned()])?;
    selection.select(Vec::new())?;
    assert_eq!(selection.active().get()?, None);
    Ok(())
}

#[test]
fn a_rejected_write_leaves_the_range_anchor_where_it_was() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 400.0, 1.0)?)?;
    let items = ui.signal(ListSource::new(Labels(10)));
    let selection = ListSelection::new(&ui, SelectionMode::Multiple);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?.selection(selection.clone()),
    ))?;
    selection.set_active(Some("item-2".into()))?;
    ui.flush(ui.now())?;
    // A derived binding evaluates where writes are refused.
    let writer = selection.clone();
    let refused = ui
        .signal(0_u8)
        .map(move |_| writer.set_active(Some("item-7".into())))?;
    assert_eq!(refused.get()?, Err(RuntimeError::WriteDuringUpdate));
    assert_eq!(selection.active().get()?.as_deref(), Some("item-2"));
    ui.focus(&list)?;
    held(&mut ui, KeyCode::ShiftLeft, KeyCode::ArrowDown);
    assert_eq!(
        selection.selected().get()?,
        set(&["item-2", "item-3"]),
        "the range starts at the anchor the refused write did not move"
    );
    Ok(())
}

#[test]
fn a_focused_list_marks_its_active_selected_row_with_one_band() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let ring = Color::from_srgb8(255, 0, 255, 255);
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        ui.theme().set_color(mode, ColorRole::FocusRing, ring)?;
    }
    let items = ui.signal(ListSource::new(Labels(10)));
    let selection = ListSelection::new(&ui, SelectionMode::Multiple);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?.selection(selection.clone()),
    ))?;
    ui.flush(ui.now())?;
    selection.select(["item-1".to_owned(), "item-3".to_owned()])?;
    selection.set_active(Some("item-1".into()))?;
    ui.flush(ui.now())?;
    // The tops of what `role` fills, and of the rows the focus ring outlines.
    let seen = |ui: &mut Runtime, role: ColorRole| {
        let color = Palette::dark().color(role);
        let scene = ui.paint().unwrap();
        let tops = |color| {
            let mut tops: Vec<f32> = support::colored(&scene, color)
                .iter()
                .map(|rect| rect.y())
                .collect();
            tops.dedup();
            tops
        };
        (tops(color), tops(ring))
    };
    let none: [f32; 0] = [];
    // Without focus the selected rows take the resting fill and nothing is outlined.
    assert_eq!(
        seen(&mut ui, ColorRole::Selection),
        (vec![ROW, ROW * 3.0], vec![])
    );
    assert_eq!(seen(&mut ui, ColorRole::SelectionFocused).0, none);
    // With focus every selected row takes the focused fill, and the active
    // one among them gets no ring but one band in the text color, which
    // tells it from the other selected row.
    ui.focus(&list)?;
    ui.flush(ui.now())?;
    assert_eq!(
        seen(&mut ui, ColorRole::SelectionFocused),
        (vec![ROW, ROW * 3.0], vec![])
    );
    assert_eq!(seen(&mut ui, ColorRole::Selection).0, none);
    let band = |ui: &mut Runtime| {
        let text = Color::from_srgb8(0, 255, 255, 255);
        ui.theme()
            .set_color(ThemeMode::Dark, ColorRole::OnSelection, text)
            .unwrap();
        ui.flush(ui.now()).unwrap();
        let tops: Vec<f32> = support::colored(&ui.paint().unwrap(), text)
            .iter()
            .map(|rect| rect.y())
            .collect();
        tops
    };
    assert_eq!(band(&mut ui), [ROW]);
    selection.set_active(Some("item-3".into()))?;
    ui.flush(ui.now())?;
    assert_eq!(band(&mut ui), [ROW * 3.0]);
    // An active row that is not selected has no fill to show focus, so it
    // keeps the ring.
    selection.set_active(Some("item-2".into()))?;
    ui.flush(ui.now())?;
    assert_eq!(
        seen(&mut ui, ColorRole::SelectionFocused),
        (vec![ROW, ROW * 3.0], vec![ROW * 2.0])
    );
    assert_eq!(band(&mut ui), none);
    // A single selection's row gets the same band, and only with focus: the
    // two fills differ too little in luminance to show it.
    let single = ListSelection::new(&ui, SelectionMode::Single);
    ui.unmount(&list)?;
    let list = ui.mount_tree(Element::new(
        "single",
        VirtualList::new(items.read_only(), ROW)?.selection(single.clone()),
    ))?;
    ui.flush(ui.now())?;
    single.select(["item-1".to_owned()])?;
    single.set_active(Some("item-1".into()))?;
    // The list took over the focus of the one it replaced.
    pert_ui::testing::Driver::new(&mut ui).clear_focus()?;
    ui.flush(ui.now())?;
    assert_eq!(band(&mut ui), none);
    ui.focus(&list)?;
    ui.flush(ui.now())?;
    assert_eq!(
        seen(&mut ui, ColorRole::SelectionFocused),
        (vec![ROW], vec![])
    );
    assert_eq!(band(&mut ui), [ROW]);
    Ok(())
}

#[test]
fn the_selection_is_application_state_that_the_list_draws_and_never_prunes() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(ListSource::new(Labels(10)));
    let selection = ListSelection::new(&ui, SelectionMode::Multiple);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?.selection(selection.clone()),
    ))?;
    ui.flush(ui.now())?;
    let fill = |ui: &mut Runtime| {
        let theme = ui.theme();
        let color = theme
            .palette(theme.mode().unwrap())
            .unwrap()
            .color(ColorRole::Selection);
        ui.paint()
            .unwrap()
            .commands()
            .iter()
            .filter_map(|command| match command {
                DrawCommand::FillRect { rect, color: c } if *c == color => Some(rect.y()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(fill(&mut ui).is_empty());
    // The application writes the selection; the list draws it beneath the rows.
    selection.select(["item-1".to_owned(), "item-3".to_owned(), "gone".to_owned()])?;
    ui.flush(ui.now())?;
    assert_eq!(fill(&mut ui), [ROW, ROW * 3.0]);
    // The list holds the selection's own set, not a copy of it: the signal,
    // the list and this read share one allocation.
    assert_eq!(Rc::strong_count(&selection.selected().get()?), 3);

    // A smaller source drops rows from view; the selection is left as it was.
    items.set(ListSource::new(Labels(2)))?;
    ui.flush(ui.now())?;
    assert_eq!(fill(&mut ui), [ROW]);
    assert_eq!(
        selection.selected().get()?,
        set(&["gone", "item-1", "item-3"])
    );

    let semantics = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| component.key == "list")
        .and_then(|component| component.details.semantics)
        .unwrap();
    assert_eq!(semantics.role, SemanticRole::List);
    assert_eq!(
        semantics.value,
        Some(SemanticValue::Choice {
            selected: None,
            count: 2,
            label: None,
            group: None,
        })
    );
    assert!(semantics.items.is_empty(), "rows are never enumerated");
    let _ = list;
    Ok(())
}

#[test]
fn neighboring_lanes_share_an_exact_edge_at_awkward_widths() -> TestResult {
    // Widths that do not divide evenly are where a rounded lane width, multiplied
    // back, makes neighbors overlap by a fraction of a pixel.
    for width in [616.0, 333.0, 1001.0, 97.5] {
        let (ui, list) = mounted(
            |items| Ok(VirtualList::new(items, ROW)?.overscan(0).lanes(5)?),
            50,
            (width, 80.0),
        )?;
        for lane in 0..4 {
            let left = bounds(&ui, &list, &format!("item-{lane}"));
            let right = bounds(&ui, &list, &format!("item-{}", lane + 1));
            assert_eq!(
                left.x() + left.width(),
                right.x(),
                "width {width}, lane {lane}"
            );
        }
        let last = bounds(&ui, &list, "item-4");
        assert!(
            (last.x() + last.width() - width).abs() < 0.001,
            "width {width}"
        );
        assert!(ui.validation_report().issues.is_empty(), "width {width}");
    }
    Ok(())
}

/// A row whose height depends on its position: 20, 40 or 60 logical pixels.
struct Tall(f32);
impl Component for Tall {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(a.width().unwrap_or(10.0), self.0)?)
    }
}
struct Mixed(usize);
impl Mixed {
    fn height(index: usize) -> f32 {
        20.0 + (index % 3) as f32 * 20.0
    }
}
impl ListItems for Mixed {
    fn len(&self) -> usize {
        self.0
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < self.0).then(|| format!("row-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        Some(Element::new(self.key(index)?, Tall(Self::height(index))).into())
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        key.strip_prefix("row-")?
            .parse()
            .ok()
            .filter(|index| *index < self.0)
    }
}
fn wheel(ui: &mut Runtime, delta: f32) {
    support::pointer_at(
        ui,
        Point::new(10.0, 10.0).unwrap(),
        PointerKind::Scroll(Point::new(0.0, delta).unwrap()),
    );
}
fn mounted_rows(ui: &Runtime, list: &WidgetId) -> Vec<(usize, Rect)> {
    let mut rows: Vec<_> = ui
        .children(list)
        .unwrap()
        .iter()
        .map(|child| {
            let key = ui.key(child).unwrap().to_owned();
            let index = key.strip_prefix("row-").unwrap().parse().unwrap();
            (index, ui.bounds(child).unwrap().unwrap())
        })
        .collect();
    rows.sort_by_key(|(index, _)| *index);
    rows
}

#[test]
fn estimated_rows_take_their_own_heights_and_stack_without_gaps() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(ListSource::new(Mixed(3_000)));
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::estimated(items.read_only(), 30.0)?.overscan(1),
    ))?;
    ui.flush(ui.now())?;
    let rows = mounted_rows(&ui, &list);
    assert_eq!(rows[0].1.y(), 0.0);
    for pair in rows.windows(2) {
        let ((index, above), (_, below)) = (&pair[0], &pair[1]);
        assert_eq!(above.height(), Mixed::height(*index), "row {index}");
        assert_eq!(above.y() + above.height(), below.y(), "after row {index}");
    }
    // Far fewer than 3,000 rows are mounted, and the list settled.
    assert!(rows.len() < 20, "{} rows", rows.len());
    assert_eq!(ui.next_deadline(), None);

    // Jumping to the end lands on the real last row, flush with the viewport.
    ui.focus(&list)?;
    press(&mut ui, KeyCode::End);
    let rows = mounted_rows(&ui, &list);
    let (last, bounds) = rows.last().unwrap();
    assert_eq!(*last, 2_999);
    assert!(
        (bounds.y() + bounds.height() - 200.0).abs() < 0.01,
        "{bounds:?}"
    );
    Ok(())
}

#[test]
fn rows_measured_above_the_viewport_do_not_move_what_is_on_screen() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(ListSource::new(Mixed(3_000)));
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::estimated(items.read_only(), 30.0)?.overscan(0),
    ))?;
    ui.flush(ui.now())?;
    // Jump far down in one step, so every row above is still an estimate.
    wheel(&mut ui, 30_000.0);
    for _ in 0..40 {
        let before = mounted_rows(&ui, &list);
        // Follow a row in the middle of the viewport through a small scroll up,
        // which mounts and measures rows above it whose heights differ from the
        // estimate. It must move by the scroll and by nothing else.
        let (tracked, was) = before[before.len() / 2];
        wheel(&mut ui, -7.0);
        let after = mounted_rows(&ui, &list);
        let (_, now) = after
            .iter()
            .find(|(index, _)| *index == tracked)
            .copied()
            .expect("the tracked row stays mounted");
        assert!(
            (now.y() - (was.y() + 7.0)).abs() < 0.01,
            "row {tracked} moved from {} to {}",
            was.y(),
            now.y()
        );
    }
    Ok(())
}

#[test]
fn rows_given_a_theme_measurement_follow_the_density() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let items = ui.signal(ListSource::new(Labels(100)));
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), MetricRole::ControlHeight)?,
    ))?;
    let fixed = ui.mount_tree(Element::new(
        "fixed",
        VirtualList::new(items.read_only(), ROW)?,
    ))?;
    let control = |ui: &Runtime, density| -> Result<f32, RuntimeError> {
        Ok(ui
            .theme()
            .metrics(density)?
            .metric(MetricRole::ControlHeight))
    };
    for density in [Density::Standard, Density::Comfortable, Density::Compact] {
        ui.theme().set_density(density)?;
        ui.flush(ui.now())?;
        let height = control(&ui, density)?;
        assert_eq!(bounds(&ui, &list, "item-0").height(), height, "{density:?}");
        assert_eq!(bounds(&ui, &list, "item-1").y(), height, "{density:?}");
        // Every row that fits the viewport is mounted at the new height.
        let last = (200.0 / height).ceil() as usize - 1;
        assert!(
            is_mounted(&ui, &list, &format!("item-{last}")),
            "{density:?}"
        );
        assert_eq!(bounds(&ui, &fixed, "item-0").height(), ROW, "{density:?}");
    }
    // A measurement the theme sets to zero is refused at layout.
    let theme = ui.theme();
    let zero = theme
        .metrics(Density::Compact)?
        .with_metric(MetricRole::ControlHeight, Length::from(0))?;
    theme.set_metrics(Density::Compact, zero)?;
    assert!(matches!(
        ui.flush(ui.now()),
        Err(RuntimeError::Geometry(GeometryError::Empty))
    ));
    Ok(())
}

#[test]
fn a_density_change_keeps_the_top_row_and_a_pending_reveal() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    // Rows are created at the Standard height and laid out at Comfortable.
    ui.theme().set_density(Density::Comfortable)?;
    let items = ui.signal(ListSource::new(Labels(1000)));
    let controller = ListController::new(&ui);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), MetricRole::ControlHeight)?
            .controller(controller.clone()),
    ))?;
    let receipt = controller.reveal("item-500")?;
    ui.flush(ui.now())?;
    assert!(
        matches!(receipt.status(), ListRevealStatus::Mounted(_)),
        "{:?}",
        receipt.status()
    );
    let shown = bounds(&ui, &list, "item-500");
    assert!(
        shown.y() >= 0.0 && shown.y() + shown.height() <= 200.0,
        "{shown:?}"
    );
    // Another density keeps the row at the top of the viewport there.
    let top = (0..1000)
        .map(|index| format!("item-{index}"))
        .find(|key| is_mounted(&ui, &list, key) && bounds(&ui, &list, key).y() >= 0.0)
        .unwrap();
    let before = bounds(&ui, &list, &top).y();
    for density in [Density::Compact, Density::Standard] {
        ui.theme().set_density(density)?;
        ui.flush(ui.now())?;
        assert!(is_mounted(&ui, &list, &top), "{density:?}");
        let y = bounds(&ui, &list, &top).y();
        assert!((y - before).abs() <= 40.0 && y >= -40.0, "{density:?}: {y}");
    }
    Ok(())
}

#[test]
fn a_density_change_reaims_a_pending_reveal_even_when_the_mounted_range_is_unchanged() -> TestResult
{
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    // The list starts with the Standard row height (32 px) before layout, then
    // lays out at Comfortable (40 px). With 10 rows and overscan 4, every row
    // is mounted in both heights, so the mounted range (0..10) does not change
    // when the row height grows.
    ui.theme().set_density(Density::Comfortable)?;
    let items = ui.signal(ListSource::new(Labels(10)));
    let controller = ListController::new(&ui);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), MetricRole::ControlHeight)?
            .controller(controller.clone()),
    ))?;
    let receipt = controller.reveal("item-9")?;
    ui.flush(ui.now())?;
    assert!(
        matches!(receipt.status(), ListRevealStatus::Mounted(_)),
        "{:?}",
        receipt.status()
    );
    let shown = bounds(&ui, &list, "item-9");
    assert!(
        shown.y() >= 0.0 && shown.y() + shown.height() <= 200.0,
        "item-9 should be visible after density re-aim, got {shown:?}"
    );
    Ok(())
}

#[test]
fn following_estimated_lines_settles_against_the_last_measured_row() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    let items = ui.signal(ListSource::new(Mixed(3000)));
    let controller = ListController::new(&ui);
    controller.set_follow_end(true)?;
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::estimated(items.read_only(), 30.)?.controller(controller.clone()),
    ))?;
    for count in [3000, 3011, 3020] {
        items.set(ListSource::new(Mixed(count)))?;
        ui.flush(ui.now())?;
        let rows = mounted_rows(&ui, &list);
        let (index, row) = rows.last().unwrap();
        assert_eq!(*index, count - 1);
        assert_eq!(row.y() + row.height(), 200.);
        assert!(controller.scroll_position().get()?.unwrap().at_end());
        assert!(rows.len() < 20);
        assert_eq!(ui.next_deadline(), None);
    }
    Ok(())
}

#[test]
fn row_markers_follow_keys_and_only_paint_mounted_items() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    let items = ui.signal(ListSource::new(Labels(100_000)));
    let controller = ListController::new(&ui);
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), ROW)?
            .selection(selection.clone())
            .controller(controller.clone()),
    ))?;
    ui.flush(ui.now())?;
    let before = ui.children(&list)?;
    let position = controller.scroll_position().get()?;
    let theme = ui.theme();
    let color = theme.palette(theme.mode()?)?.color(ColorRole::Error);
    let stripes = |ui: &mut Runtime| support::colored(&ui.paint().unwrap(), color);
    controller.set_row_markers([
        ("item-2".into(), ColorRole::Primary),
        ("item-2".into(), ColorRole::Error),
        ("item-99999".into(), ColorRole::Error),
    ])?;
    ui.flush(ui.now())?;
    assert_eq!(ui.children(&list)?, before);
    assert_eq!(controller.scroll_position().get()?, position);
    assert!(selection.active().get()?.is_none());
    assert_eq!(stripes(&mut ui).len(), 1);
    assert_eq!(stripes(&mut ui)[0].y(), ROW * 2.);
    wheel(&mut ui, ROW * 2.5);
    let partial = stripes(&mut ui);
    assert_eq!((partial[0].y(), partial[0].height()), (0., ROW * 0.5));
    wheel(&mut ui, -ROW * 2.5);
    selection.select(["item-2".into()])?;
    ui.flush(ui.now())?;
    assert_eq!(stripes(&mut ui).len(), 1);
    items.set(ListSource::new(Labels(1)))?;
    ui.flush(ui.now())?;
    assert!(stripes(&mut ui).is_empty());
    items.set(ListSource::new(Labels(100_000)))?;
    ui.flush(ui.now())?;
    let _ = controller.reveal("item-99999")?;
    ui.flush(ui.now())?;
    assert_eq!(stripes(&mut ui).len(), 1);
    assert_eq!(stripes(&mut ui)[0].y(), 200. - ROW);
    controller.set_row_markers([])?;
    ui.flush(ui.now())?;
    assert!(stripes(&mut ui).is_empty());
    assert!(ui.children(&list)?.len() < 30);
    Ok(())
}

#[test]
fn horizontal_markers_move_with_the_key_and_resolve_the_current_theme() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 100., 1.)?)?;
    let rows = |order| {
        DataSource::new(order).list_rows(|id: &u32| id.to_string(), |id| Label::new(id.to_string()))
    };
    let data = ui.signal(rows([1, 2, 3]));
    let controller = ListController::new(&ui);
    controller.set_row_markers([("1".into(), ColorRole::Error)])?;
    ui.mount_tree(Element::new(
        "list",
        VirtualList::new(data.read_only(), 100.)?
            .orientation(Orientation::Horizontal)
            .controller(controller),
    ))?;
    ui.flush(ui.now())?;
    let theme = ui.theme();
    let color = theme.palette(theme.mode()?)?.color(ColorRole::Error);
    let first = support::colored(&ui.paint()?, color);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].x(), 0.);
    data.set(rows([2, 3, 1]))?;
    let changed = Color::from_srgb8(255, 0, 255, 255);
    theme.set_color(theme.mode()?, ColorRole::Error, changed)?;
    ui.flush(ui.now())?;
    let last = support::colored(&ui.paint()?, changed);
    assert_eq!(last.len(), 1);
    assert_eq!((last[0].x(), last[0].width()), (200., 100.));
    assert!(last[0].height() < 100.);
    Ok(())
}

#[test]
fn explicit_alignment_uses_the_measured_line_and_first_viewport() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    let items = ui.signal(ListSource::new(Mixed(3000)));
    let controller = ListController::new(&ui);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::estimated(items.read_only(), 30.)?.controller(controller.clone()),
    ))?;
    let old = controller.reveal("row-0")?;
    for (key, alignment, y) in [
        ("row-500", RevealAlignment::Center, 70.),
        ("row-500", RevealAlignment::Start, 0.),
        ("row-500", RevealAlignment::End, 140.),
        ("row-500", RevealAlignment::Nearest, 140.),
        ("row-2000", RevealAlignment::Center, 70.),
    ] {
        let receipt = controller.reveal_aligned(key, alignment)?;
        ui.flush(ui.now())?;
        assert!(matches!(receipt.status(), ListRevealStatus::Mounted(_)));
        assert_eq!(bounds(&ui, &list, key).y(), y, "{key} {alignment:?}");
    }
    assert_eq!(old.status(), ListRevealStatus::Superseded);
    Ok(())
}

#[test]
fn first_reveal_keeps_alignment_while_preceding_lines_are_measured() -> TestResult {
    for (height, alignment, overscan) in [
        (400., RevealAlignment::End, None),
        (400., RevealAlignment::End, Some(0)),
        (400., RevealAlignment::Center, Some(0)),
        (200., RevealAlignment::End, Some(0)),
    ] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(300., height, 1.)?)?;
        let items = ui.signal(ListSource::new(Mixed(3000)));
        let controller = ListController::new(&ui);
        let mut rows =
            VirtualList::estimated(items.read_only(), 30.)?.controller(controller.clone());
        if let Some(extra) = overscan {
            rows = rows.overscan(extra);
        }
        let list = ui.mount_tree(Element::new("list", rows))?;
        if alignment == RevealAlignment::Center {
            controller.set_follow_end(true)?;
        }
        let receipt = controller.reveal_aligned("row-500", alignment)?;
        ui.flush(ui.now())?;
        let ListRevealStatus::Mounted(id) = receipt.status() else {
            panic!("target did not mount");
        };
        assert_eq!(ui.find_descendant(&list, "row-500")?, Some(id.clone()));
        let row = ui.bounds(&id)?.unwrap();
        let spare = height - Mixed::height(500);
        let expected = if alignment == RevealAlignment::Center {
            spare / 2.
        } else {
            spare
        };
        assert_eq!(row.y(), expected, "{height} {alignment:?} {overscan:?}");
        // Once settled the request must not keep the row aligned on resize.
        ui.set_viewport(Viewport::new(300., height + 80., 1.)?)?;
        ui.flush(ui.now())?;
        assert_eq!(bounds(&ui, &list, "row-500").y(), expected);
    }
    Ok(())
}

#[test]
fn horizontal_grids_align_whole_lines_and_do_not_replay_after_navigation() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(320., 100., 1.)?)?;
    let items = ui.signal(ListSource::new(Labels(1000)));
    let controller = ListController::new(&ui);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::new(items.read_only(), 80.)?
            .orientation(Orientation::Horizontal)
            .lanes(2)?
            .controller(controller.clone()),
    ))?;
    let receipt = controller.reveal_aligned("item-501", RevealAlignment::Center)?;
    ui.flush(ui.now())?;
    assert!(matches!(receipt.status(), ListRevealStatus::Mounted(_)));
    for key in ["item-500", "item-501"] {
        assert_eq!(bounds(&ui, &list, key).center().x(), 160.);
    }
    let missing = controller.reveal_aligned("unknown", RevealAlignment::Start)?;
    ui.flush(ui.now())?;
    assert_eq!(missing.status(), ListRevealStatus::NotFound);
    assert_eq!(bounds(&ui, &list, "item-501").center().x(), 160.);
    let next = controller.reveal("item-505")?;
    ui.flush(ui.now())?;
    assert!(matches!(next.status(), ListRevealStatus::Mounted(_)));
    assert_eq!(bounds(&ui, &list, "item-505").x(), 240.);
    assert_eq!(bounds(&ui, &list, "item-501").x(), 80.);
    assert!(ui.validation_report().issues.is_empty());
    Ok(())
}

/// Two items to a line, one always 30 logical pixels wide. The other takes
/// turns between the lanes and is 60, 80 or 100 wide, so it sizes the line.
struct Uneven {
    broken: Option<usize>,
}
impl Uneven {
    const COUNT: usize = 1000;
    fn line_width(index: usize) -> f32 {
        60. + (index / 2 % 3) as f32 * 20.
    }
    fn width(index: usize) -> f32 {
        if index % 2 == index / 2 % 2 {
            Self::line_width(index)
        } else {
            30.
        }
    }
}
/// A cell with a natural width that fills the height it is given.
struct Wide(f32);
impl Component for Wide {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(self.0, a.height().unwrap_or(10.))?)
    }
}
impl ListItems for Uneven {
    fn len(&self) -> usize {
        Self::COUNT
    }
    fn key(&self, index: usize) -> Option<String> {
        (index < Self::COUNT).then(|| format!("row-{index}"))
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        (self.broken != Some(index))
            .then(|| self.key(index))
            .flatten()
            .map(|key| Element::new(key, Wide(Self::width(index))).into())
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        key.strip_prefix("row-")?
            .parse()
            .ok()
            .filter(|index| *index < Self::COUNT)
    }
}
struct UnevenGrid {
    ui: Runtime,
    items: Signal<ListSource>,
    controller: ListController,
    selection: ListSelection,
    list: WidgetId,
}
fn uneven_grid(overscan: usize) -> Result<UnevenGrid, Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(320., 100., 1.)?)?;
    let items = ui.signal(ListSource::new(Uneven { broken: None }));
    let controller = ListController::new(&ui);
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::estimated(items.read_only(), 50.)?
            .orientation(Orientation::Horizontal)
            .lanes(2)?
            .overscan(overscan)
            .controller(controller.clone())
            .selection(selection.clone()),
    ))?;
    Ok(UnevenGrid {
        ui,
        items,
        controller,
        selection,
        list,
    })
}

#[test]
fn estimated_horizontal_grids_align_by_the_widest_item_of_a_line() -> TestResult {
    // The narrow item of each line is the target, in either lane.
    for target in [501, 502] {
        let line = target / 2 * 2;
        assert_eq!(Uneven::width(target), 30.);
        let spare = 320. - Uneven::line_width(target);
        for overscan in [0, 4] {
            for (alignment, x) in [
                (RevealAlignment::Start, 0.),
                (RevealAlignment::Center, spare / 2.),
                (RevealAlignment::End, spare),
            ] {
                let mut grid = uneven_grid(overscan)?;
                let receipt = grid
                    .controller
                    .reveal_aligned(format!("row-{target}"), alignment)?;
                grid.ui.flush(grid.ui.now())?;
                let case = format!("row {target}, overscan {overscan}, {alignment:?}");
                assert!(
                    matches!(receipt.status(), ListRevealStatus::Mounted(_)),
                    "{case}"
                );
                for index in [line, line + 1] {
                    let cell = bounds(&grid.ui, &grid.list, &format!("row-{index}"));
                    assert_eq!(cell.x(), x, "{case}");
                    assert_eq!(cell.width(), Uneven::line_width(target), "{case}");
                }
                // The next line starts where the widest item ends.
                if alignment != RevealAlignment::End {
                    let next = bounds(&grid.ui, &grid.list, &format!("row-{}", line + 2));
                    assert_eq!(next.x(), x + Uneven::line_width(target), "{case}");
                }
                assert_eq!(grid.ui.next_deadline(), None, "{case}");
                assert!(grid.ui.validation_report().issues.is_empty(), "{case}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_cancelled_alignment_in_an_estimated_grid_is_not_replayed_after_a_row_error() -> TestResult {
    let mut grid = uneven_grid(4)?;
    grid.ui.flush(grid.ui.now())?;
    grid.items
        .set(ListSource::new(Uneven { broken: Some(501) }))?;
    let receipt = grid
        .controller
        .reveal_aligned("row-501", RevealAlignment::End)?;
    assert!(grid.ui.flush(grid.ui.now()).is_err());
    assert_eq!(receipt.status(), ListRevealStatus::Pending);
    grid.items.set(ListSource::new(Uneven { broken: None }))?;
    // Newer navigation to a later line takes over before the target mounts.
    grid.selection.set_active(Some("row-504".into()))?;
    grid.ui.flush(grid.ui.now())?;
    dbg!(
        receipt.status(),
        mounted_rows(&grid.ui, &grid.list),
        grid.controller.scroll_position().get()?
    );
    assert!(matches!(receipt.status(), ListRevealStatus::Mounted(_)));
    let end = 320. - Uneven::line_width(501);
    let mut x = bounds(&grid.ui, &grid.list, "row-501").x();
    assert_ne!(x, end, "the cancelled alignment is applied");
    for delta in [15., -10.] {
        wheel(&mut grid.ui, delta);
        let now = bounds(&grid.ui, &grid.list, "row-501").x();
        assert!((now - (x - delta)).abs() < 0.01, "{x} to {now} by {delta}");
        x = now;
    }
    grid.ui.theme().set_density(Density::Comfortable)?;
    grid.ui.flush(grid.ui.now())?;
    assert_eq!(bounds(&grid.ui, &grid.list, "row-501").x(), x);
    Ok(())
}

/// How a test moves an estimated list to a row far from the viewport.
#[derive(Clone, Copy, Debug)]
enum Jump {
    Reveal,
    Select,
}

/// Asserts that a settled list shows the whole of `key` in a viewport of
/// `extent` logical pixels.
#[track_caller]
fn assert_shown(
    ui: &Runtime,
    list: &WidgetId,
    key: &str,
    horizontal: bool,
    extent: f32,
    case: &str,
) {
    assert!(is_mounted(ui, list, key), "{key} is not mounted: {case}");
    let row = bounds(ui, list, key);
    let (start, length) = if horizontal {
        (row.x(), row.width())
    } else {
        (row.y(), row.height())
    };
    assert!(
        start >= -0.01 && start + length <= extent + 0.01,
        "{key} is at {start}, {length} long, in {extent}: {case}"
    );
    assert_eq!(ui.next_deadline(), None);
}

#[test]
fn long_jumps_in_estimated_lists_end_with_the_row_in_view() -> TestResult {
    for overscan in [0, 1, 4] {
        for estimate in [10., 30., 90.] {
            for jump in [Jump::Reveal, Jump::Select] {
                let mut ui = crate::support::noto_runtime();
                ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
                let items = ui.signal(ListSource::new(Mixed(3000)));
                let controller = ListController::new(&ui);
                let selection = ListSelection::new(&ui, SelectionMode::Single);
                let list = ui.mount_tree(Element::new(
                    "list",
                    VirtualList::estimated(items.read_only(), estimate)?
                        .overscan(overscan)
                        .controller(controller.clone())
                        .selection(selection.clone()),
                ))?;
                ui.flush(ui.now())?;
                // Forwards, to the end, backwards and to the start.
                for index in [500, 2999, 2000, 1999, 40, 0] {
                    let key = format!("row-{index}");
                    let receipt = match jump {
                        Jump::Reveal => Some(controller.reveal(key.clone())?),
                        Jump::Select => {
                            selection.set_active(Some(key.clone()))?;
                            None
                        }
                    };
                    ui.flush(ui.now())?;
                    let case = format!("{jump:?}, overscan {overscan}, estimate {estimate}");
                    assert_shown(&ui, &list, &key, false, 200., &case);
                    let position = controller.scroll_position().get()?.unwrap();
                    if let Some(receipt) = receipt {
                        let ListRevealStatus::Mounted(id) = receipt.status() else {
                            panic!("{:?}", receipt.status());
                        };
                        assert_eq!(ui.find_descendant(&list, &key)?, Some(id));
                        assert_eq!(position.origin, ChangeOrigin::Reveal);
                    } else {
                        assert_eq!(position.origin, ChangeOrigin::Application);
                    }
                    // Once settled, the view no longer follows the row: a
                    // viewport that shrinks past it leaves it behind.
                    ui.set_viewport(Viewport::new(300., 10., 1.)?)?;
                    ui.flush(ui.now())?;
                    assert_eq!(
                        controller.scroll_position().get()?.unwrap().offset,
                        position.offset,
                        "{case}, {key}"
                    );
                    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
                    ui.flush(ui.now())?;
                }
            }
        }
    }
    Ok(())
}

/// Rows of 10, however tall the list expects them to be.
struct Low(usize);
impl ListItems for Low {
    fn len(&self) -> usize {
        self.0
    }
    fn key(&self, index: usize) -> Option<String> {
        Mixed(self.0).key(index)
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        Some(Element::new(self.key(index)?, Tall(10.)).into())
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        Mixed(self.0).index_of(key)
    }
}

#[test]
fn an_estimate_far_above_the_real_heights_settles_in_one_flush() -> TestResult {
    for overscan in [0, 4] {
        for estimate in [100., 200., 1000., 10_000.] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(300., 1000., 1.)?)?;
            let items = ui.signal(ListSource::new(Low(3000)));
            let controller = ListController::new(&ui);
            let list = VirtualList::estimated(items.read_only(), estimate)?
                .overscan(overscan)
                .controller(controller.clone());
            let list = ui.mount_tree(Element::new("list", list))?;
            let case = format!("overscan {overscan}, estimate {estimate}");
            // The rows in view, and no more than the overscan around them.
            let settled = |ui: &mut Runtime, step: &str| -> TestResult {
                ui.flush(ui.now())
                    .map_err(|error| format!("{case}, {step}: {error}"))?;
                let mounted = ui.children(&list)?.len();
                let expected = 100..=101 + 2 * overscan;
                assert!(expected.contains(&mounted), "{case}, {step}: {mounted}");
                Ok(())
            };
            settled(&mut ui, "mount")?;
            for index in [1500, 2999, 700, 0] {
                let key = format!("row-{index}");
                drop(controller.reveal(key.clone())?);
                settled(&mut ui, &key)?;
                assert_shown(&ui, &list, &key, false, 1000., &case);
            }
            for _ in 0..3 {
                wheel(&mut ui, 5000.);
                settled(&mut ui, "wheel")?;
            }
            ui.focus(&list)?;
            for (code, row) in [(KeyCode::End, "row-2999"), (KeyCode::Home, "row-0")] {
                press(&mut ui, code);
                settled(&mut ui, row)?;
                assert_shown(&ui, &list, row, false, 1000., &case);
            }
        }
    }
    Ok(())
}

#[test]
fn a_row_activated_with_a_new_source_is_shown_at_its_measured_place() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
    let items = ui.signal(ListSource::new(Labels(3)));
    let selection = ListSelection::new(&ui, SelectionMode::Single);
    let list = ui.mount_tree(Element::new(
        "list",
        VirtualList::estimated(items.read_only(), 10.)?
            .overscan(0)
            .selection(selection.clone()),
    ))?;
    ui.flush(ui.now())?;
    // By the estimate, row 19 already ends at the bottom of the viewport.
    items.set(ListSource::new(Mixed(3000)))?;
    selection.set_active(Some("row-19".into()))?;
    ui.flush(ui.now())?;
    assert_shown(&ui, &list, "row-19", false, 200., "new source");
    Ok(())
}

#[test]
fn long_jumps_in_estimated_grids_end_with_the_line_in_view() -> TestResult {
    for overscan in [0, 4] {
        for jump in [Jump::Reveal, Jump::Select] {
            let mut grid = uneven_grid(overscan)?;
            grid.ui.flush(grid.ui.now())?;
            for index in [504, 999, 501, 0] {
                let key = format!("row-{index}");
                match jump {
                    Jump::Reveal => drop(grid.controller.reveal(key.clone())?),
                    Jump::Select => grid.selection.set_active(Some(key.clone()))?,
                }
                grid.ui.flush(grid.ui.now())?;
                let case = format!("{jump:?}, overscan {overscan}");
                assert_shown(&grid.ui, &grid.list, &key, true, 320., &case);
            }
        }
    }
    Ok(())
}

#[test]
fn keys_reach_the_measured_ends_of_an_estimated_list_in_one_press() -> TestResult {
    for overscan in [0, 4] {
        for selecting in [false, true] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(300., 200., 1.)?)?;
            let items = ui.signal(ListSource::new(Mixed(3000)));
            let controller = ListController::new(&ui);
            let selection = ListSelection::new(&ui, SelectionMode::Single);
            let mut rows = VirtualList::estimated(items.read_only(), 30.)?
                .overscan(overscan)
                .controller(controller.clone());
            if selecting {
                rows = rows.selection(selection.clone());
            }
            let list = ui.mount_tree(Element::new("list", rows))?;
            ui.flush(ui.now())?;
            ui.focus(&list)?;
            let case = format!("overscan {overscan}, selecting {selecting}");
            let at_end = |ui: &Runtime| -> TestResult {
                assert_shown(ui, &list, "row-2999", false, 200., &case);
                let position = controller.scroll_position().get()?.unwrap();
                assert!(position.at_end(), "{position:?}");
                assert_eq!(position.origin, ChangeOrigin::User);
                Ok(())
            };
            press(&mut ui, KeyCode::End);
            ui.flush(ui.now())?;
            at_end(&ui)?;
            // The active row does not change when only the view moved away.
            wheel(&mut ui, -20_000.);
            press(&mut ui, KeyCode::End);
            ui.flush(ui.now())?;
            at_end(&ui)?;
            press(&mut ui, KeyCode::Home);
            ui.flush(ui.now())?;
            assert_eq!(bounds(&ui, &list, "row-0").y(), 0.);
            if selecting {
                for step in 1..40 {
                    press(&mut ui, KeyCode::ArrowDown);
                    ui.flush(ui.now())?;
                    assert_shown(&ui, &list, &format!("row-{step}"), false, 200., &case);
                }
            }
        }
    }
    Ok(())
}
