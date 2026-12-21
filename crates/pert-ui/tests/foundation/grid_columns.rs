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
    let mut ui = crate::support::noto_runtime();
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

#[test]
fn row_and_column_gaps_are_separate_in_equal_grids() {
    let grid = || {
        Grid::equal(
            n(3),
            Length::from(50),
            [
                tall("a", 10.0),
                tall("b", 10.0),
                tall("c", 10.0),
                tall("d", 10.0),
            ],
        )
        .unwrap()
        .gap(Length::from(0))
        .row_gap(Length::from(4))
        .key("grid")
    };
    let (ui, root, seen) = probed(grid());
    // The columns touch while the rows are 4 apart.
    let (a, b, d) = (
        bounds(&ui, &root, "a"),
        bounds(&ui, &root, "b"),
        bounds(&ui, &root, "d"),
    );
    assert_eq!(b.x(), a.x() + a.width());
    assert_eq!(d.y(), a.y() + a.height() + 4.0);
    // The hard minimum counts the column gap across and the row gap down.
    let minimum = seen.get().unwrap();
    assert_eq!((minimum.width(), minimum.height()), (150.0, 24.0));
    // An equal grid without visible children keeps only the column gaps.
    let (mut ui, root, seen) = probed(grid());
    for key in ["a", "b", "c", "d"] {
        let id = ui.find_descendant(&root, key).unwrap().unwrap();
        ui.set_visible(&id, false).unwrap();
    }
    ui.flush(Duration::ZERO).unwrap();
    let minimum = seen.get().unwrap();
    assert_eq!((minimum.width(), minimum.height()), (150.0, 0.0));
}

#[test]
fn a_span_counts_the_column_gap_inside_it() {
    let (ui, root) = mount(
        212.0,
        Grid::equal(
            n(3),
            Length::from(10),
            [block("wide", 500.0).with_column_span(n(2))],
        )
        .unwrap()
        .row_gap(Length::from(50))
        .column_gap(Length::from(6))
        .key("grid"),
    );
    // Three columns of 200 / 3 share 212 with two gaps of 6; the span holds
    // two of them and the gap between.
    assert_eq!(bounds(&ui, &root, "wide").width(), 2.0 * 200.0 / 3.0 + 6.0);
}

#[test]
fn row_and_column_gaps_are_separate_in_track_grids() {
    let (ui, root, seen) = probed(
        Grid::new(
            [
                Track::fixed(Length::from(40)),
                Track::fixed(Length::from(40)),
            ],
            [tall("a", 10.0), tall("b", 10.0), tall("c", 10.0)],
        )
        .unwrap()
        .column_gap(Length::from(0))
        .row_gap(Length::from(4))
        .key("grid"),
    );
    let (a, b, c) = (
        bounds(&ui, &root, "a"),
        bounds(&ui, &root, "b"),
        bounds(&ui, &root, "c"),
    );
    assert_eq!(b.x(), a.x() + 40.0);
    assert_eq!(c.y(), a.y() + a.height().max(b.height()) + 4.0);
    let minimum = seen.get().unwrap();
    assert_eq!((minimum.width(), minimum.height()), (80.0, 24.0));
}

#[test]
fn the_last_gap_setter_wins_for_each_axis() {
    let cells = || [tall("a", 10.0), tall("b", 10.0), tall("c", 10.0)];
    let gaps = |grid: Grid| {
        let (ui, root, _) = probed(grid.key("grid"));
        let (a, b, c) = (
            bounds(&ui, &root, "a"),
            bounds(&ui, &root, "b"),
            bounds(&ui, &root, "c"),
        );
        (b.x() - a.x() - a.width(), c.y() - a.y() - a.height())
    };
    let grid = || Grid::equal(n(2), Length::from(20), cells()).unwrap();
    assert_eq!(
        gaps(grid().row_gap(Length::from(9)).gap(Length::from(3))),
        (3.0, 3.0),
        "gap replaces both"
    );
    assert_eq!(
        gaps(grid().gap(Length::from(3)).row_gap(Length::from(9))),
        (3.0, 9.0),
        "row_gap replaces only the rows"
    );
    assert_eq!(
        gaps(grid().gap(Length::from(3)).column_gap(Length::from(9))),
        (9.0, 3.0),
        "column_gap replaces only the columns"
    );
}

#[test]
fn redescribing_a_row_gap_lays_the_grid_out_again() {
    let describe = |gap: u16| {
        Grid::equal(n(1), Length::from(20), [tall("a", 10.0), tall("b", 10.0)])
            .unwrap()
            .gap(Length::from(0))
            .row_gap(Length::from(gap))
            .key("grid")
    };
    let (mut ui, root) = mount(400.0, Column::new([describe(2)]).key("root"));
    let step = |ui: &Runtime| bounds(ui, &root, "b").y() - bounds(ui, &root, "a").y();
    assert_eq!(step(&ui), 12.0);
    ui.reconcile_children(&root, vec![describe(7)]).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(step(&ui), 17.0);
}

/// A control width from the theme plus room for its readout.
fn control_cell() -> ColumnMinimum {
    ColumnMinimum::metric_plus(MetricRole::ControlWidth, Length::from(46))
}

fn control_width(ui: &Runtime) -> f32 {
    let theme = ui.theme();
    theme
        .metrics(theme.density().unwrap())
        .unwrap()
        .metric(MetricRole::ControlWidth)
}

#[test]
fn a_theme_cell_minimum_follows_density_and_metric_changes_without_redescription() {
    let grid = |key: &str| {
        Grid::equal(n(4), control_cell(), [block(&format!("{key}-a"), 10.0)])
            .unwrap()
            .gap(Length::from(2))
            .key(key)
    };
    // A row gives "natural" its natural width, which the floor sets. The probe
    // gives "bounded" all 1000 pixels, and reports its hard minimum.
    let seen = std::rc::Rc::new(std::cell::Cell::new(None));
    let (ui, root) = mount(
        1000.0,
        Column::new([
            Row::new([grid("natural")]).key("row"),
            Element::new(
                "probe",
                Probe {
                    child: vec![grid("bounded")],
                    seen: seen.clone(),
                },
            ),
        ])
        .key("root"),
    );
    let check = |ui: &Runtime| {
        let floor = 4.0 * (control_width(ui) + 46.0) + 3.0 * 2.0;
        assert_eq!(bounds(ui, &root, "natural").width(), floor);
        assert_eq!(seen.get().unwrap().width(), floor);
        // A grid given more than its floor keeps sharing that width.
        assert_eq!(bounds(ui, &root, "bounded").width(), 1000.0);
        assert_eq!(bounds(ui, &root, "bounded-a").width(), (1000.0 - 6.0) / 4.0);
    };
    check(&ui);
    let mut ui = ui;
    let theme = ui.theme();
    assert!(theme.set_density(Density::Compact).unwrap());
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(control_width(&ui), 56.0);
    check(&ui);
    let larger = theme
        .metrics(Density::Compact)
        .unwrap()
        .with_metric(MetricRole::ControlWidth, Length::from(60))
        .unwrap();
    assert!(theme.set_metrics(Density::Compact, larger).unwrap());
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(control_width(&ui), 60.0);
    check(&ui);
}

#[test]
fn a_grid_of_spans_is_as_wide_as_a_grid_of_single_cells() {
    let (ui, root) = mount(
        1000.0,
        Row::new([Column::new([
            Grid::equal(
                n(4),
                control_cell(),
                [
                    block("a", 10.0),
                    block("b", 10.0),
                    block("c", 10.0),
                    block("d", 10.0),
                ],
            )
            .unwrap()
            .gap(Length::from(3))
            .key("controls"),
            Grid::equal(
                n(4),
                control_cell(),
                [
                    block("shape", 10.0).with_column_span(n(2)),
                    block("mode", 10.0).with_column_span(n(2)),
                ],
            )
            .unwrap()
            .gap(Length::from(3))
            .key("menus"),
        ])
        .key("card")])
        .key("row"),
    );
    let cell = control_width(&ui) + 46.0;
    let floor = 4.0 * cell + 3.0 * 3.0;
    assert_eq!(bounds(&ui, &root, "controls").width(), floor);
    assert_eq!(bounds(&ui, &root, "menus").width(), floor);
    assert_eq!(bounds(&ui, &root, "shape").x(), bounds(&ui, &root, "a").x());
    assert_eq!(bounds(&ui, &root, "mode").x(), bounds(&ui, &root, "c").x());
    assert_eq!(bounds(&ui, &root, "shape").width(), 2.0 * cell + 3.0);
}

#[test]
fn a_wider_span_still_raises_a_theme_floor() {
    let (ui, root) = mount(
        1000.0,
        Row::new([Grid::equal(
            n(2),
            control_cell(),
            [Element::new(
                "wide",
                Block {
                    width: 0.0,
                    minimum: 410.0,
                },
            )
            .with_column_span(n(2))],
        )
        .unwrap()
        .gap(Length::from(10))
        .key("grid")])
        .key("row"),
    );
    // Two columns of 200 and the gap between hold the 410-wide minimum,
    // which is more than the theme floor.
    assert!(control_width(&ui) + 46.0 < 200.0);
    assert_eq!(bounds(&ui, &root, "grid").width(), 410.0);
}

#[test]
fn closing_the_only_control_section_keeps_the_card_width() {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(1000.0, 400.0, 1.0).unwrap())
        .unwrap();
    let open = ui.signal(true);
    let section = |key: &str, children: Vec<Element>| {
        Grid::equal(n(4), control_cell(), children)
            .unwrap()
            .gap(Length::from(0))
            .key(key)
    };
    let root = ui
        .mount_tree(
            Row::new([Column::new([
                section("menus", vec![block("shape", 10.0).with_column_span(n(2))]),
                Collapsible::new(
                    "Advanced",
                    section("controls", vec![block("rate", 10.0), block("depth", 10.0)]),
                )
                .bind_expanded(open.clone())
                .key("advanced"),
            ])
            .key("card")])
            .key("row"),
        )
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let floor = 4.0 * (control_width(&ui) + 46.0);
    assert_eq!(bounds(&ui, &root, "menus").width(), floor);
    let open_card = bounds(&ui, &root, "card").width();
    let rate = bounds(&ui, &root, "rate");
    open.set(false).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(bounds(&ui, &root, "card").width(), open_card);
    assert_eq!(bounds(&ui, &root, "menus").width(), floor);
    open.set(true).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(bounds(&ui, &root, "rate"), rate);
}

#[test]
fn redescribing_the_cell_minimum_keeps_the_children_and_drops_the_old_role() {
    let describe = |minimum: ColumnMinimum| {
        Grid::equal(n(2), minimum, [block("a", 10.0), block("b", 10.0)])
            .unwrap()
            .gap(Length::from(0))
            .key("grid")
    };
    // The probe reports the grid's hard minimum each time it is laid out.
    let (mut ui, root, seen) = probed(describe(control_cell()));
    let a = ui.find_descendant(&root, "a").unwrap().unwrap();
    let width = || seen.get().unwrap().width();
    let standard = control_width(&ui);
    assert_eq!(width(), 2.0 * (standard + 46.0));
    let redescribe = |ui: &mut Runtime, minimum: ColumnMinimum| {
        ui.reconcile_children(&root, vec![describe(minimum)])
            .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        assert_eq!(ui.find_descendant(&root, "a").unwrap(), Some(a.clone()));
    };
    redescribe(
        &mut ui,
        ColumnMinimum::metric_plus(MetricRole::ControlWidth, Length::from(10)),
    );
    assert_eq!(width(), 2.0 * (standard + 10.0));
    redescribe(&mut ui, ColumnMinimum::metric(MetricRole::ControlHeight));
    let control = metric_of(&ui, MetricRole::ControlHeight);
    assert!(control > 10.0);
    assert_eq!(width(), 2.0 * control);
    let set_control = |ui: &Runtime, value: u16| {
        let theme = ui.theme();
        let changed = theme
            .metrics(Density::Standard)
            .unwrap()
            .with_metric(MetricRole::ControlHeight, Length::from(value))
            .unwrap();
        assert!(theme.set_metrics(Density::Standard, changed).unwrap());
    };
    // While the grid reads the role, a change lays it out again.
    seen.set(None);
    set_control(&ui, 90);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(width(), 180.0);
    redescribe(&mut ui, 70.into());
    assert_eq!(width(), 140.0);
    // After the switch to a fixed minimum, the former role reaches nothing.
    seen.set(None);
    set_control(&ui, 100);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(seen.get(), None, "the grid was laid out again");
}

fn metric_of(ui: &Runtime, role: MetricRole) -> f32 {
    let theme = ui.theme();
    theme
        .metrics(theme.density().unwrap())
        .unwrap()
        .metric(role)
}

#[test]
fn an_empty_grid_keeps_a_live_minimum_through_a_density_change() {
    let grid = || {
        Grid::equal(n(3), control_cell(), [])
            .unwrap()
            .gap(Length::from(5))
            .key("grid")
    };
    let (mut ui, root, seen) = probed(grid());
    let floor = |ui: &Runtime| 3.0 * (control_width(ui) + 46.0) + 2.0 * 5.0;
    assert_eq!(seen.get().unwrap(), Size::new(floor(&ui), 0.0).unwrap());
    ui.theme().set_density(Density::Comfortable).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(seen.get().unwrap(), Size::new(floor(&ui), 0.0).unwrap());
    let grid = bounds(&ui, &root, "grid");
    assert_eq!((grid.width(), grid.height()), (floor(&ui), 0.0));
}

#[test]
fn a_cell_minimum_that_overflows_fails_layout() {
    let huge = Length::try_from(f32::MAX).unwrap();
    for (columns, minimum, children) in [
        // The metric plus the offset overflows in a single column.
        (
            1,
            ColumnMinimum::metric_plus(MetricRole::ControlWidth, huge),
            vec![block("a", 10.0)],
        ),
        // The columns together overflow, with and without visible children.
        (2, ColumnMinimum::fixed(huge), vec![block("a", 10.0)]),
        (2, ColumnMinimum::fixed(huge), Vec::new()),
    ] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(400.0, 400.0, 1.0).unwrap())
            .unwrap();
        let theme = ui.theme();
        let metrics = theme
            .metrics(Density::Standard)
            .unwrap()
            .with_metric(MetricRole::ControlWidth, huge)
            .unwrap();
        theme.set_metrics(Density::Standard, metrics).unwrap();
        ui.mount_tree(
            Grid::equal(n(columns), minimum, children)
                .unwrap()
                .gap(Length::from(0))
                .key("grid"),
        )
        .unwrap();
        assert!(
            matches!(
                ui.flush(Duration::ZERO),
                Err(RuntimeError::Geometry(GeometryError::NonFinite))
            ),
            "{minimum:?}"
        );
    }
}

#[test]
fn one_column_at_the_largest_width_starts_at_zero() {
    // A column and a gap together overflow, but one column has no gap.
    let huge = Length::try_from(f32::MAX).unwrap();
    let (ui, root, _) = probed(
        Grid::equal(n(1), huge, [block("a", 10.0)])
            .unwrap()
            .gap(huge)
            .key("grid"),
    );
    let a = bounds(&ui, &root, "a");
    assert_eq!((a.x(), a.width()), (0.0, f32::MAX));
}
