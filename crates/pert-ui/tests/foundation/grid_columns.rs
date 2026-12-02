//! Equal-column grids share one column width and let children span columns.
use pert_ui::*;
use std::num::NonZeroU16;
use std::time::Duration;

/// A block with a fixed natural size and an optional hard minimum width.
struct Block {
    width: f32,
    minimum: f32,
}
impl Component for Block {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        _: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let width = available.width().map_or(self.width, |w| w.min(self.width));
        Ok(Size::new(width.max(self.minimum), 20.0)?)
    }
    fn measure_limits(&self, _: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        Ok(SizeLimits::at_least(Size::new(self.minimum, 10.0)?))
    }
}

fn block(key: &str, width: f32) -> Element {
    Element::new(
        key,
        Block {
            width,
            minimum: 0.0,
        },
    )
}

fn n(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).unwrap()
}

fn mount(width: f32, root: Element) -> (Runtime, WidgetId) {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(width, 400.0, 1.0).unwrap())
        .unwrap();
    let root = ui.mount_tree(root).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    (ui, root)
}

fn bounds(ui: &Runtime, root: &WidgetId, key: &str) -> Rect {
    let id = ui.find_descendant(root, key).unwrap().unwrap();
    ui.bounds(&id).unwrap().unwrap()
}

#[test]
fn single_and_spanning_cells_of_two_grids_start_on_the_same_lines() {
    let (ui, root) = mount(
        410.0,
        Column::new([
            Grid::equal(
                n(4),
                Length::from(40),
                [
                    block("a", 10.0),
                    block("b", 10.0),
                    block("c", 10.0),
                    block("d", 10.0),
                ],
            )
            .unwrap()
            .gap(Length::from(10))
            .key("singles"),
            Grid::equal(
                n(4),
                Length::from(40),
                [
                    block("wide-1", 10.0).with_column_span(n(2)),
                    block("wide-2", 10.0).with_column_span(n(2)),
                ],
            )
            .unwrap()
            .gap(Length::from(10))
            .key("spans"),
        ])
        .align(Align::Stretch)
        .key("card"),
    );
    // (410 - 3 gaps) / 4 = 95 per column.
    for (key, x, width) in [("a", 0.0, 95.0), ("b", 105.0, 95.0), ("d", 315.0, 95.0)] {
        let b = bounds(&ui, &root, key);
        assert_eq!((b.x(), b.width()), (x, width), "{key}");
    }
    let first = bounds(&ui, &root, "wide-1");
    let second = bounds(&ui, &root, "wide-2");
    assert_eq!(first.x(), bounds(&ui, &root, "a").x());
    assert_eq!(second.x(), bounds(&ui, &root, "c").x());
    assert_eq!(first.width(), 200.0, "two columns and the gap between them");
}

#[test]
fn the_hard_minimum_is_columns_times_the_cell_minimum_plus_gaps() {
    let (ui, root) = mount(
        100.0,
        ScrollArea::new(
            Grid::equal(n(3), Length::from(50), [block("a", 10.0)])
                .unwrap()
                .gap(Length::from(5))
                .key("grid"),
        )
        .axes(ScrollAxes::Both)
        .key("scroll"),
    );
    let grid = bounds(&ui, &root, "grid");
    assert_eq!(grid.width(), 160.0, "3 × 50 + 2 × 5");
    assert_eq!(bounds(&ui, &root, "a").width(), 50.0);
}

#[test]
fn a_childs_hard_minimum_widens_every_column_across_its_span() {
    let (ui, root) = mount(
        50.0,
        ScrollArea::new(
            Grid::equal(
                n(2),
                Length::from(10),
                [
                    Element::new(
                        "wide",
                        Block {
                            width: 0.0,
                            minimum: 110.0,
                        },
                    )
                    .with_column_span(n(2)),
                    block("left", 5.0),
                    block("right", 5.0),
                ],
            )
            .unwrap()
            .gap(Length::from(10))
            .key("grid"),
        )
        .axes(ScrollAxes::Both)
        .key("scroll"),
    );
    // Two columns of 50 and a gap of 10 hold the 110-wide minimum.
    assert_eq!(bounds(&ui, &root, "grid").width(), 110.0);
    let right = bounds(&ui, &root, "right");
    assert_eq!((right.x(), right.width()), (60.0, 50.0));
}

#[test]
fn a_span_that_does_not_fit_the_row_starts_the_next_one() {
    let (ui, root) = mount(
        300.0,
        Grid::equal(
            n(3),
            Length::from(10),
            [
                block("a", 10.0),
                block("b", 10.0),
                block("wide", 10.0).with_column_span(n(2)),
                block("after", 10.0),
            ],
        )
        .unwrap()
        .gap(Length::from(0))
        .key("grid"),
    );
    let a = bounds(&ui, &root, "a");
    let wide = bounds(&ui, &root, "wide");
    let after = bounds(&ui, &root, "after");
    assert_eq!((wide.x(), wide.width()), (0.0, 200.0));
    assert!(wide.y() > a.y());
    assert_eq!((after.x(), after.y()), (200.0, wide.y()));
}

#[test]
fn unbounded_width_spreads_the_widest_intrinsic_width_over_its_span() {
    // A row gives the grid its natural width, measured without a width bound.
    let (ui, root) = mount(
        1000.0,
        Row::new([Grid::equal(
            n(2),
            Length::from(10),
            [
                block("wide", 300.0).with_column_span(n(2)),
                block("one", 20.0),
            ],
        )
        .unwrap()
        .gap(Length::from(0))
        .key("grid")])
        .key("row"),
    );
    assert_eq!(bounds(&ui, &root, "grid").width(), 300.0);
    assert_eq!(bounds(&ui, &root, "one").width(), 150.0);
}

#[test]
fn spans_are_refused_before_adoption() {
    let too_wide = Grid::equal(
        n(2),
        Length::from(10),
        [block("menu", 10.0).with_column_span(n(3))],
    );
    assert_eq!(
        too_wide.err(),
        Some(LayoutError::SpanTooWide {
            key: "menu".into(),
            span: 3,
            columns: 2
        })
    );
    let tracks = Grid::new(
        [Track::CONTENT, Track::CONTENT],
        [block("menu", 10.0).with_column_span(n(2))],
    );
    assert!(matches!(
        tracks.err(),
        Some(LayoutError::SpanTooWide { columns: 1, .. })
    ));
    assert_eq!(block("plain", 1.0).column_span(), n(1));
}

#[test]
fn redescribing_a_span_moves_the_child_in_place() {
    let describe = |span: u16| {
        Grid::equal(
            n(4),
            Length::from(10),
            [
                block("first", 10.0).with_column_span(n(span)),
                block("next", 10.0),
            ],
        )
        .unwrap()
        .gap(Length::from(0))
        .key("grid")
    };
    let (mut ui, root) = mount(400.0, Column::new([describe(1)]).key("root"));
    let first = ui.find_descendant(&root, "first").unwrap().unwrap();
    assert_eq!(bounds(&ui, &root, "next").x(), 100.0);
    ui.reconcile_children(&root, vec![describe(3)]).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.find_descendant(&root, "first").unwrap(), Some(first));
    assert_eq!(bounds(&ui, &root, "next").x(), 300.0);
}

/// A parent that records its child's hard minimum, as a layout reads it.
struct Probe {
    child: Vec<Element>,
    seen: std::rc::Rc<std::cell::Cell<Option<Size>>>,
}
impl Component for Probe {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.child)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        self.seen.set(Some(cx.limits(0)?.minimum()));
        cx.measure(0, available)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let child = cx.measure(0, Constraints::bounded(size))?;
        cx.place(0, Rect::new(0.0, 0.0, child.width(), child.height())?)
    }
}

fn probed(
    grid: Element,
) -> (
    Runtime,
    WidgetId,
    std::rc::Rc<std::cell::Cell<Option<Size>>>,
) {
    let seen = std::rc::Rc::new(std::cell::Cell::new(None));
    let (ui, root) = mount(
        1000.0,
        Element::new(
            "probe",
            Probe {
                child: vec![grid],
                seen: seen.clone(),
            },
        ),
    );
    (ui, root, seen)
}

fn tall(key: &str, height: f32) -> Element {
    struct Tall(f32);
    impl Component for Tall {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(10.0, self.0)?)
        }
        fn measure_limits(&self, _: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
            Ok(SizeLimits::at_least(Size::new(0.0, self.0)?))
        }
    }
    Element::new(key, Tall(height))
}

#[test]
fn the_hard_limits_count_columns_and_row_minimums_but_not_hidden_children() {
    let (mut ui, root, seen) = probed(
        Grid::equal(
            n(3),
            Length::from(50),
            [
                tall("a", 10.0),
                tall("b", 30.0),
                tall("c", 5.0),
                tall("d", 7.0),
                tall("hidden", 100.0),
            ],
        )
        .unwrap()
        .gap(Length::from(5))
        .key("grid"),
    );
    let minimum = seen.get().unwrap();
    // Hard minimums, not preferred sizes: 3 × 50 + 2 × 5 wide; rows of 30
    // and 100 (the last cell's) with one gap.
    assert_eq!((minimum.width(), minimum.height()), (160.0, 135.0));
    let hidden = ui.find_descendant(&root, "hidden").unwrap().unwrap();
    ui.set_visible(&hidden, false).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let minimum = seen.get().unwrap();
    assert_eq!((minimum.width(), minimum.height()), (160.0, 42.0));
}

#[test]
fn an_empty_equal_grid_keeps_its_minimum_width() {
    let (mut ui, root, seen) = probed(
        Grid::equal(n(3), Length::from(50), [tall("only", 10.0)])
            .unwrap()
            .gap(Length::from(5))
            .key("grid"),
    );
    let only = ui.find_descendant(&root, "only").unwrap().unwrap();
    ui.set_visible(&only, false).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let minimum = seen.get().unwrap();
    assert_eq!((minimum.width(), minimum.height()), (160.0, 0.0));
    let grid = bounds(&ui, &root, "grid");
    assert_eq!((grid.width(), grid.height()), (160.0, 0.0));
}

#[test]
fn a_large_gap_does_not_round_away_the_height_of_one_row() {
    // The probe places the grid at the size it measures to.
    let (ui, root, _) = probed(
        Grid::equal(n(1), Length::from(10), [block("a", 10.0)])
            .unwrap()
            .gap(Length::try_from(134_217_728.0_f32).unwrap())
            .key("grid"),
    );
    assert_eq!(bounds(&ui, &root, "grid").height(), 20.0);
}

#[test]
fn a_grid_described_without_children_keeps_its_minimum_width() {
    let (ui, root, seen) = probed(
        Grid::equal(n(3), Length::from(50), [])
            .unwrap()
            .gap(Length::from(5))
            .key("grid"),
    );
    let minimum = seen.get().unwrap();
    assert_eq!((minimum.width(), minimum.height()), (160.0, 0.0));
    let grid = bounds(&ui, &root, "grid");
    assert_eq!((grid.width(), grid.height()), (160.0, 0.0));
}
