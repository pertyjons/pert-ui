use crate::*;

fn resize(ui: &mut Runtime, width: f32) -> Result<(), Box<dyn std::error::Error>> {
    ui.set_viewport(Viewport::new(width, 400.0, 1.0)?)?;
    ui.flush(ui.now())?;
    Ok(())
}

struct TextLeaf(String);
impl TextLeaf {
    fn new(text: &str) -> Self {
        Self(text.to_owned())
    }
}
impl Component for TextLeaf {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(cx.text(&self.0, available.width(), TextStyle::Body)?.size())
    }
}

struct Stack(Vec<Element>);
impl Stack {
    fn new(children: impl IntoIterator<Item = Element>) -> Self {
        Self(children.into_iter().collect())
    }
}
impl Component for Stack {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let mut width = 0.0_f32;
        let mut height = 0.0_f32;
        let child_constraints = Constraints::new(available.width(), None)?;
        for index in 0..cx.len() {
            let child = cx.measure(index, child_constraints)?;
            width = width.max(child.width());
            height += child.height();
        }
        let width = available.width().map_or(width, |max| width.min(max));
        let height = available.height().map_or(height, |max| height.min(max));
        Ok(Size::new(width, height)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let mut y = 0.0_f32;
        let child_constraints = Constraints::new(Some(size.width()), None)?;
        for index in 0..cx.len() {
            let child = cx.measure(index, child_constraints)?;
            let height = child.height().min((size.height() - y).max(0.0));
            cx.place(index, Rect::new(0.0, y, size.width(), height)?)?;
            y += child.height();
        }
        Ok(())
    }
}

/// Replaces its children when `changed` turns true.
struct Restructuring {
    changed: ReadSignal<bool>,
}
impl Component for Restructuring {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let changed = cx.read(&self.changed)?;
        let last = if changed {
            Element::new("added", TextLeaf::new("added"))
        } else {
            Element::new(
                "doomed",
                Doomed {
                    changed: self.changed.clone(),
                },
            )
        };
        cx.request_children(vec![Element::new("kept", TextLeaf::new("kept")), last]);
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let mut height = 0.0;
        for index in 0..cx.len() {
            height += cx.measure(index, Constraints::default())?.height();
        }
        Ok(Size::new(200.0, height)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let mut y = 0.0;
        for index in 0..cx.len() {
            let height = cx.measure(index, Constraints::default())?.height();
            cx.place(index, Rect::new(0.0, y, size.width(), height)?)?;
            y += height;
        }
        Ok(())
    }
}
/// Requests its own removal when `changed` turns true.
struct Doomed {
    changed: ReadSignal<bool>,
}
impl Component for Doomed {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if cx.read(&self.changed)? {
            cx.request_unmount();
        }
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(200.0, 20.0)?)
    }
}

#[test]
fn requested_children_and_removals_are_validated_once_the_flush_settles()
-> Result<(), Box<dyn std::error::Error>> {
    // Requested children and removals apply inside a flush, before the
    // changed tree is arranged; each used to run a validation pass on the
    // previous arrangement's bounds.
    let mut ui = crate::text::fonts::test_runtime();
    resize(&mut ui, 400.0)?;
    let changed = ui.signal(false);
    let root = ui.mount_tree(Element::new(
        "root",
        Restructuring {
            changed: changed.read_only(),
        },
    ))?;
    ui.flush(ui.now())?;
    let passes = ui.validator.passes;
    changed.set(true)?;
    ui.flush(ui.now())?;
    let keys = ui
        .children(&root)?
        .iter()
        .map(|child| ui.key(child).map(str::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(keys, ["kept", "added"]);
    assert_eq!(
        ui.validator.passes,
        passes + 1,
        "only the settled flush validated"
    );
    assert!(ui.validation_report().issues.is_empty());
    assert_eq!(ui.validator.logged_lines, 0);
    Ok(())
}

/// Reads `ControlWidth` at the first width it is measured at and
/// `IconSize` at every other.
struct TwoReads;
impl Component for TwoReads {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let width = available.width().unwrap_or(0.0);
        let role = if width == 1.0 {
            MetricRole::ControlWidth
        } else {
            MetricRole::IconSize
        };
        Ok(Size::new(width, cx.metric(role))?)
    }
}

#[test]
fn measurement_reads_outlive_an_evicted_entry_until_layout_is_invalidated()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::text::fonts::test_runtime();
    resize(&mut ui, 400.0)?;
    let root = ui.mount_tree(Element::new("probe", TwoReads))?;
    ui.flush(ui.now())?;
    let node = root.0.clone();
    node.invalidate_layout();
    let width = |value: f32| Constraints::new(Some(value), None);
    // Five widths: the first, which read `ControlWidth`, is evicted.
    for value in [1.0, 2.0, 3.0, 4.0, 5.0] {
        ui.measure_node(node.serial, width(value)?)?;
    }
    let mut measured = node.measured.get();
    assert!(
        measured.get(width(1.0)?).is_none(),
        "the first was replaced"
    );
    let reads = node.reads.measure.metrics.mask();
    assert_ne!(reads & MetricRole::ControlWidth.mask(), 0, "its read stays");
    assert_ne!(reads & MetricRole::IconSize.mask(), 0);
    node.invalidate_layout();
    assert!(node.measured.get().is_empty());
    assert_eq!(node.reads.measure.metrics.mask(), 0);
    assert_eq!(node.reads.measure.fonts.mask(), 0);
    Ok(())
}

/// Reads `ControlWidth`, or prepares body text when `font`, in its
/// measurement and, when `paint`, in its paint; measures its children as
/// the default does.
struct Reader {
    font: bool,
    paint: bool,
    children: Vec<Element>,
}
impl Component for Reader {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        if self.font {
            cx.text("Reader", None, TextStyle::Body)?;
        } else {
            let _ = cx.metric(MetricRole::ControlWidth);
        }
        let (mut width, mut height) = (10.0f32, 10.0f32);
        for index in 0..cx.len() {
            let size = cx.measure(index, available)?;
            width = width.max(size.width());
            height = height.max(size.height());
        }
        Ok(Size::new(width, height)?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        if self.paint {
            if self.font {
                painter.text("Reader", None, TextStyle::Body)?;
            } else {
                let _ = painter.metric(MetricRole::ControlWidth);
            }
        }
        Ok(())
    }
}

/// An ancestor that reads in measurement and paint above a descendant
/// that reads in measurement, the notifiers visiting the descendant
/// first when `descendant_first`; returns the runtime and the two
/// components after the value they read changed.
fn notified(
    descendant_first: bool,
    font: bool,
) -> Result<(Runtime, WidgetId, WidgetId), Box<dyn std::error::Error>> {
    let mut ui = crate::text::fonts::test_runtime();
    resize(&mut ui, 400.0)?;
    let reader = |paint: bool, children: Vec<Element>| Reader {
        font,
        paint,
        children,
    };
    let root = if descendant_first {
        // Mounted before its ancestor, the descendant has the lower
        // serial, which the notifiers visit first.
        let root = ui.mount_tree(Element::new(
            "root",
            Stack::new([
                Element::new("descendant", reader(false, Vec::new())),
                Element::new("ancestor", reader(true, Vec::new())),
            ]),
        ))?;
        ui.flush(ui.now())?;
        let children = ui.children(&root)?;
        ui.reparent(&children[0], &children[1], 0)?;
        root
    } else {
        ui.mount_tree(Element::new(
            "root",
            Stack::new([Element::new(
                "ancestor",
                reader(
                    true,
                    vec![Element::new("descendant", reader(false, Vec::new()))],
                ),
            )]),
        ))?
    };
    ui.flush(ui.now())?;
    ui.paint()?;
    let ancestor = ui.find_descendant(&root, "ancestor")?.ok_or("mounted")?;
    let descendant = ui.find_descendant(&root, "descendant")?.ok_or("mounted")?;
    assert_eq!(descendant.0.serial < ancestor.0.serial, descendant_first);
    assert_eq!(ancestor.0.dirty.get(), None);
    if font {
        let fonts = ui.fonts();
        let mono = fonts.register(FontData::from_static(pert_ui_noto::SANS_MONO))?;
        fonts.set_default(FontRole::Body, mono)?;
    } else {
        ui.theme().set_metrics(
            Density::Standard,
            ThemeMetrics::for_density(Density::Standard)
                .with_metric(MetricRole::ControlWidth, Length::from(72))?,
        )?;
    }
    Ok((ui, ancestor, descendant))
}

#[test]
fn notifiers_select_every_layout_reader_in_either_visiting_order()
-> Result<(), Box<dyn std::error::Error>> {
    for font in [false, true] {
        for descendant_first in [false, true] {
            let (_ui, ancestor, descendant) = notified(descendant_first, font)?;
            let case = format!("font: {font}, descendant first: {descendant_first}");
            // The ancestor's measurement read the value, so its layout is
            // invalidated, not only its paint.
            assert_eq!(ancestor.0.dirty.get(), Some(Invalidation::Layout), "{case}");
            assert_eq!(
                descendant.0.dirty.get(),
                Some(Invalidation::Layout),
                "{case}"
            );
        }
    }
    Ok(())
}

/// A 200 × 20 parent that measures its child at the width `width` holds
/// and places it at its own rectangle, clipped, reporting a fixed height.
struct Strip {
    child: Option<Element>,
    width: ReadSignal<f32>,
    measure_at: f32,
}
impl Component for Strip {
    fn take_children(&mut self) -> Vec<Element> {
        self.child.take().into_iter().collect()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.measure_at = cx.read(&self.width)?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(200.0, 20.0)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if cx.is_empty() {
            return Ok(());
        }
        cx.measure(0, Constraints::new(Some(self.measure_at), None)?)?;
        let own = Rect::from_size(size);
        cx.place_clipped(0, own, own)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.validation.fixed_height = true;
        details
    }
}

/// A leaf that fails to arrange while `fail` holds true.
struct Failing {
    fail: ReadSignal<bool>,
    failing: bool,
}
impl Component for Failing {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.failing = cx.read(&self.fail)?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(20.0, 20.0)?)
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        if self.failing {
            Err(LayoutError::InvalidChild.into())
        } else {
            Ok(())
        }
    }
}

struct Moving {
    ui: Runtime,
    view: WidgetId,
    label: u64,
    width: Signal<f32>,
    outside: Signal<bool>,
    inside: Signal<bool>,
}
/// A view holding a strip around a label and a failing leaf, beside a
/// failing leaf outside it.
fn moving() -> Result<Moving, Box<dyn std::error::Error>> {
    let mut ui = crate::text::fonts::test_runtime();
    resize(&mut ui, 400.0)?;
    let (width, outside, inside) = (ui.signal(400.0_f32), ui.signal(false), ui.signal(false));
    let failing = |key: &str, fail: &Signal<bool>| {
        Element::new(
            key,
            Failing {
                fail: fail.read_only(),
                failing: false,
            },
        )
    };
    let root = ui.mount_tree(Element::new(
        "page",
        Stack::new([
            Element::new(
                "view",
                Stack::new([Element::new(
                    "content",
                    Stack::new([
                        Element::new(
                            "strip",
                            Strip {
                                child: Some(Element::new(
                                    "label",
                                    TextLeaf::new("alpha beta gamma"),
                                )),
                                width: width.read_only(),
                                measure_at: 0.0,
                            },
                        ),
                        failing("inside", &inside),
                    ]),
                )]),
            ),
            failing("outside", &outside),
        ]),
    ))?;
    ui.flush(ui.now())?;
    let view = ui.find(&root, &["view"])?.ok_or("view")?;
    let label = ui
        .find(&view, &["content", "strip", "label"])?
        .ok_or("label")?
        .0
        .serial;
    Ok(Moving {
        ui,
        view,
        label,
        width,
        outside,
        inside,
    })
}

fn queued(window: &NativeWindowId, serial: u64) -> bool {
    window.0.measure_changes.borrow().contains(&serial)
}

#[test]
fn a_move_takes_queued_measurements_out_of_the_source_window()
-> Result<(), Box<dyn std::error::Error>> {
    let Moving {
        mut ui,
        view,
        label,
        width,
        outside,
        inside,
    } = moving()?;
    let primary = ui.primary_window();
    width.set(60.0)?;
    outside.set(true)?;
    assert!(ui.flush(ui.now()).is_err());
    assert!(queued(&primary, label), "queued by the failed layout");
    let prepared = ui.prepare_detach(&view, NativeWindowOptions::new("Strip")?)?;
    let detached = ui.commit_detach(prepared)?;
    assert!(!queued(&primary, label), "the detach took it out");
    width.set(400.0)?;
    inside.set(true)?;
    assert!(ui.flush(ui.now()).is_err());
    assert!(queued(&detached, label), "queued in the detached window");
    ui.redock(&detached)?;
    assert!(!queued(&detached, label), "the redock took it out");
    Ok(())
}

#[test]
fn an_unmount_takes_a_queued_measurement_out_of_its_window()
-> Result<(), Box<dyn std::error::Error>> {
    let Moving {
        mut ui,
        view,
        label,
        width,
        outside,
        ..
    } = moving()?;
    let primary = ui.primary_window();
    width.set(60.0)?;
    outside.set(true)?;
    assert!(ui.flush(ui.now()).is_err());
    assert!(queued(&primary, label));
    let strip = ui.find(&view, &["content", "strip"])?.ok_or("strip")?;
    ui.unmount(&strip)?;
    assert!(!queued(&primary, label));
    Ok(())
}

#[test]
fn idle_flushes_after_a_measurement_change_run_no_validation_pass()
-> Result<(), Box<dyn std::error::Error>> {
    let Moving { mut ui, width, .. } = moving()?;
    for at in [60.0, 400.0, 60.0] {
        width.set(at)?;
        ui.flush(ui.now())?;
    }
    let passes = ui.validator.passes;
    for _ in 0..3 {
        ui.flush(ui.now())?;
    }
    assert_eq!(ui.validator.passes, passes);
    Ok(())
}
