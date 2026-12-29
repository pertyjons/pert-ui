//! Tooltip help: its size, its compass side and gap, window edges, presses,
//! and its own theme roles, as the tooltip help contract describes.
use crate::support::{self, find};
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::time::Duration;

const GAP: f32 = 6.0;

fn ui() -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0).unwrap())
        .unwrap();
    // A tooltip keeps its anchor's minimum size. These tests place buttons in
    // rectangles 30 high, so the control height is 30 here.
    let theme = ui.theme();
    let metrics = theme
        .metrics(Density::Standard)
        .unwrap()
        .with_metric(MetricRole::ControlHeight, Length::from(30))
        .unwrap();
    theme.set_metrics(Density::Standard, metrics).unwrap();
    ui
}

fn point(ui: &mut Runtime, x: f32, y: f32, kind: PointerKind) -> InputOutcome {
    ui.pointer_input(PointerEvent::new(Point::new(x, y).unwrap(), kind))
        .unwrap()
}

fn bounds(ui: &Runtime, root: &WidgetId, key: &str) -> [f32; 4] {
    ui.bounds(&find(ui, root, key).unwrap())
        .unwrap()
        .unwrap()
        .values()
}

/// The names of what has the role of a tooltip and shows its text now. The
/// `Tooltip` widget has the role for its anchor, without a name while it is closed.
fn help_texts(ui: &Runtime) -> Vec<String> {
    let components = ui.inspect().components.into_iter();
    let shown = components.filter(|component| component.visible);
    let texts = shown.filter_map(|component| component.details.semantics);
    texts
        .filter(|semantics| semantics.role == SemanticRole::Tooltip)
        .filter_map(|semantics| semantics.name)
        .collect()
}

/// Whether the only component with `key` is visible.
fn shown(ui: &Runtime, root: &WidgetId, key: &str) -> bool {
    assert!(find(ui, root, key).is_some());
    ui.inspect()
        .components
        .iter()
        .find(|c| c.key == key)
        .unwrap()
        .visible
}

/// Moves the pointer to `(x, y)` and lets the show delay pass.
fn hover(ui: &mut Runtime, x: f32, y: f32) {
    point(ui, x, y, PointerKind::Move);
    let now = ui.now();
    ui.flush(now).unwrap();
    ui.flush(now + Duration::from_millis(500)).unwrap();
}

/// Lets the show delay pass for activation that has already happened.
fn delay(ui: &mut Runtime) {
    let now = ui.now();
    ui.flush(now).unwrap();
    ui.flush(now + Duration::from_millis(500)).unwrap();
}

fn later(ui: &mut Runtime, millis: u64) {
    let now = ui.now();
    ui.flush(now + Duration::from_millis(millis)).unwrap();
}

/// Places each child at a rectangle in the window, which a signal can move.
struct Place {
    children: Vec<Element>,
    source: ReadSignal<Vec<Rect>>,
    rects: Vec<Rect>,
}

impl Component for Place {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let rects = cx.read(&self.source)?;
        if rects != self.rects {
            self.rects = rects;
            cx.request_layout();
        }
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(400.0, 300.0)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        for (index, rect) in self.rects.iter().enumerate() {
            let [_, _, w, h] = rect.values();
            cx.measure(index, Constraints::new(Some(w), Some(h))?)?;
            cx.place(index, *rect)?;
        }
        Ok(())
    }
}

/// One tooltip at the anchor rectangle `(x, y, w, h)` inside a canvas that
/// places it there, with a second button elsewhere.
fn placed(x: f32, y: f32, w: f32, h: f32, text: &str) -> (Runtime, WidgetId) {
    let tip = Tooltip::new(
        Element::new("button", Button::new("Help", |_| Ok(()))),
        text.to_owned(),
    );
    placed_element(ui(), [x, y, w, h], Element::new("tip", tip))
}

/// `tip` at the anchor rectangle `[x, y, w, h]`, with a second button elsewhere.
fn placed_element(ui: Runtime, at: [f32; 4], tip: Element) -> (Runtime, WidgetId) {
    let (ui, root, _) = movable(ui, at, tip);
    (ui, root)
}

/// As [`placed_element`], with the signal that moves the anchor rectangle.
fn movable(
    mut ui: Runtime,
    [x, y, w, h]: [f32; 4],
    tip: Element,
) -> (Runtime, WidgetId, Signal<Vec<Rect>>) {
    let rects = ui.signal(vec![
        Rect::new(x, y, w, h).unwrap(),
        Rect::new(0.0, 270.0, 60.0, 30.0).unwrap(),
    ]);
    let root = ui
        .mount_tree(Element::new(
            "canvas",
            Place {
                children: vec![tip, Element::new("other", Button::new("Other", |_| Ok(())))],
                source: rects.read_only(),
                rects: Vec::new(),
            },
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    (ui, root, rects)
}

#[test]
fn help_is_small_text_that_wraps_at_the_maximum_width() {
    let (mut ui, root) = placed(150.0, 120.0, 64.0, 32.0, "Undo");
    hover(&mut ui, 182.0, 136.0);
    assert!(shown(&ui, &root, "popup"));
    let [_, _, w, h] = bounds(&ui, &root, "popup");
    assert!(h < 32.0, "help is lower than the button: {h}");
    assert!(w < 64.0, "short help is narrower than the button: {w}");
    let long = "Details about this button, long enough to wrap before it becomes as wide as the window it is shown in.";
    let (mut ui, root) = placed(150.0, 200.0, 64.0, 32.0, long);
    hover(&mut ui, 182.0, 216.0);
    let [_, _, w, h] = bounds(&ui, &root, "popup");
    assert!(w <= 280.0, "help wraps at TooltipMaxWidth: {w}");
    assert!(h > 20.0, "wrapped help has several lines: {h}");
}

#[test]
fn the_pointer_over_the_anchor_chooses_one_of_eight_sides() {
    // The anchor spans 150..240 by 120..150; its thirds are 30 by 10 pixels.
    let cases = [
        ((155.0, 122.0), "north-west"),
        ((195.0, 122.0), "north"),
        ((235.0, 122.0), "north-east"),
        ((155.0, 135.0), "west"),
        ((195.0, 135.0), "north"),
        ((235.0, 135.0), "east"),
        ((155.0, 148.0), "south-west"),
        ((195.0, 148.0), "south"),
        ((235.0, 148.0), "south-east"),
    ];
    for ((x, y), side) in cases {
        let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
        hover(&mut ui, x, y);
        let [hx, hy, hw, hh] = bounds(&ui, &root, "popup");
        let horizontal = if side.ends_with("west") {
            assert_eq!(hx + hw, 150.0 - GAP, "{side}");
            "west"
        } else if side.ends_with("east") {
            assert_eq!(hx, 240.0 + GAP, "{side}");
            "east"
        } else {
            assert!((hx + hw / 2.0 - 195.0).abs() < 0.5, "{side} is centered");
            ""
        };
        if side.starts_with("north") {
            assert_eq!(hy + hh, 120.0 - GAP, "{side}");
        } else if side.starts_with("south") {
            assert_eq!(hy, 150.0 + GAP, "{side}");
        } else {
            assert!((hy + hh / 2.0 - 135.0).abs() < 0.5, "{side} {horizontal}");
        }
    }
}

#[test]
fn the_side_is_kept_while_shown_and_chosen_again_when_shown_again() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    hover(&mut ui, 195.0, 148.0);
    let south = bounds(&ui, &root, "popup");
    assert_eq!(south[1], 150.0 + GAP);
    // Moving over the anchor keeps the side.
    point(&mut ui, 195.0, 122.0, PointerKind::Move);
    later(&mut ui, 100);
    assert_eq!(bounds(&ui, &root, "popup"), south);
    // Leaving hides help; coming back over the upper third shows it north.
    point(&mut ui, 380.0, 10.0, PointerKind::Move);
    later(&mut ui, 0);
    assert!(!shown(&ui, &root, "popup"));
    hover(&mut ui, 195.0, 122.0);
    let [_, y, _, h] = bounds(&ui, &root, "popup");
    assert_eq!(y + h, 120.0 - GAP);
}

#[test]
fn a_side_without_room_gives_way_and_help_never_covers_its_anchor() {
    // At the top edge the preferred north has no room, so help goes south.
    let (mut ui, root) = placed(150.0, 0.0, 90.0, 30.0, "Help");
    hover(&mut ui, 195.0, 15.0);
    assert_eq!(bounds(&ui, &root, "popup")[1], 30.0 + GAP);
    // At the right edge north-east mirrors to south-west.
    let (mut ui, root) = placed(310.0, 120.0, 90.0, 30.0, "Help");
    hover(&mut ui, 395.0, 122.0);
    let [x, y, w, _] = bounds(&ui, &root, "popup");
    assert_eq!((x + w, y), (310.0 - GAP, 150.0 + GAP));
    // North slides along the edge to stay inside the window.
    // The anchor is a button's minimum width, which the tooltip keeps.
    let (mut ui, root) = placed(336.0, 120.0, 64.0, 30.0, "Somewhat longer help");
    hover(&mut ui, 368.0, 135.0);
    let [x, y, w, h] = bounds(&ui, &root, "popup");
    assert_eq!(x + w, 400.0);
    assert_eq!(y + h, 120.0 - GAP);
}

#[test]
fn a_click_hides_help_and_focus_from_it_does_not_bring_it_back() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    hover(&mut ui, 195.0, 135.0);
    assert!(shown(&ui, &root, "popup"));
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 0);
    assert!(!shown(&ui, &root, "popup"), "the press hid the help");
    assert!(ui.focused().is_some(), "the click focused the button");
    later(&mut ui, 5_000);
    assert!(
        !shown(&ui, &root, "popup"),
        "focus from the click shows none"
    );
    point(&mut ui, 380.0, 10.0, PointerKind::Move);
    later(&mut ui, 5_000);
    assert!(!shown(&ui, &root, "popup"), "nor after the pointer left");
    // Coming back with the pointer shows help again.
    hover(&mut ui, 195.0, 135.0);
    assert!(shown(&ui, &root, "popup"));
}

#[test]
fn a_press_before_the_delay_cancels_pending_help() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    point(&mut ui, 195.0, 135.0, PointerKind::Move);
    later(&mut ui, 200);
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 2_000);
    assert!(!shown(&ui, &root, "popup"));
}

#[test]
fn a_press_elsewhere_hides_help_and_still_reaches_its_target() {
    let mut ui = ui();
    let clicks = ui.signal(0);
    let count = clicks.clone();
    let root = ui
        .mount_tree(Element::new(
            "column",
            Column::new([
                Element::new(
                    "tip",
                    Tooltip::new(
                        Element::new("button", Button::new("Help", |_| Ok(()))),
                        "Help",
                    ),
                ),
                Element::new(
                    "other",
                    Button::new("Other", move |_| count.update(|n| *n += 1)),
                ),
            ]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    // Keyboard focus shows help with the pointer elsewhere.
    ui.focus(&find(&ui, &root, "button").unwrap()).unwrap();
    delay(&mut ui);
    assert!(shown(&ui, &root, "popup"));
    let [x, y, w, h] = bounds(&ui, &root, "other");
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    point(&mut ui, cx, cy, PointerKind::Move);
    point(&mut ui, cx, cy, PointerKind::Press(PointerButton::Primary));
    point(
        &mut ui,
        cx,
        cy,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 0);
    assert!(!shown(&ui, &root, "popup"));
    assert_eq!(clicks.get().unwrap(), 1, "hiding help consumed nothing");
}

#[test]
fn keyboard_focus_shows_help_north_of_its_anchor() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    ui.focus(&find(&ui, &root, "button").unwrap()).unwrap();
    delay(&mut ui);
    let [_, y, _, h] = bounds(&ui, &root, "popup");
    assert_eq!(y + h, 120.0 - GAP);
}

#[test]
fn help_has_its_own_theme_roles_and_gap() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    let fill = Color::from_linear(0.9, 0.1, 0.1, 1.0).unwrap();
    let ink = Color::from_linear(0.1, 0.9, 0.1, 1.0).unwrap();
    let edge = Color::from_linear(0.1, 0.1, 0.9, 1.0).unwrap();
    let theme = ui.theme();
    theme
        .set_color(ThemeMode::Dark, ColorRole::Tooltip, fill)
        .unwrap();
    theme
        .set_color(ThemeMode::Dark, ColorRole::OnTooltip, ink)
        .unwrap();
    theme
        .set_color(ThemeMode::Dark, ColorRole::TooltipBorder, edge)
        .unwrap();
    later(&mut ui, 0);
    let before = ui.paint().unwrap();
    assert!(
        !support::uses(&before, fill),
        "nothing else takes the roles"
    );
    hover(&mut ui, 195.0, 135.0);
    let scene = ui.paint().unwrap();
    for color in [fill, ink, edge] {
        assert!(support::uses(&scene, color), "{color:?}");
    }
    let metrics = ThemeMetrics::for_density(Density::Standard)
        .with_metric(MetricRole::TooltipGap, Length::from(12))
        .unwrap();
    theme.set_metrics(Density::Standard, metrics).unwrap();
    later(&mut ui, 0);
    let [_, y, _, h] = bounds(&ui, &root, "popup");
    assert_eq!(y + h, 120.0 - 12.0, "a changed gap places help again");
}

#[test]
fn built_in_help_follows_the_same_rules() {
    // An ellipsis label's help for its cut text.
    let label = Label::new("A caption far too long for its place")
        .overflow(TextOverflow::Ellipsis)
        .style(TextStyle::Body);
    let (mut ui, root) = placed_element(
        ui(),
        [150.0, 120.0, 60.0, 20.0],
        Element::new("label", label),
    );
    assert_eq!(help_texts(&ui), [""; 0]);
    hover(&mut ui, 205.0, 130.0);
    assert_eq!(help_texts(&ui), ["A caption far too long for its place"]);
    let [x, y, _, h] = bounds(&ui, &root, "help");
    assert_eq!(x, 210.0 + GAP, "the right third prefers east");
    assert!((y + h / 2.0 - 130.0).abs() < 0.5);
    // Micro text with its padding; the label's Body text would need 27.6.
    assert!(h < 24.0, "help uses small text: {h}");
    // An inline toggle's help for its name, shown for keyboard focus.
    let ui = self::ui();
    let on = ui.signal(false);
    let (mut ui, root) = placed_element(
        ui,
        [150.0, 120.0, 30.0, 30.0],
        Element::new("toggle", InlineToggle::new(on, "Bypass")),
    );
    ui.focus(&find(&ui, &root, "toggle").unwrap()).unwrap();
    assert_eq!(help_texts(&ui), [""; 0]);
    delay(&mut ui);
    assert_eq!(help_texts(&ui), ["Bypass"]);
    let [_, y, _, h] = bounds(&ui, &root, "help");
    assert_eq!(y + h, 120.0 - GAP, "keyboard focus prefers north");
    ui.clear_focus();
    later(&mut ui, 0);
    assert_eq!(help_texts(&ui), [""; 0]);
}

/// An owner can put help where an ordinary caption was, under the same key.
#[test]
fn a_caption_that_becomes_help_changes_its_role() {
    struct Owner {
        help: DragTooltip,
        is_help: ReadSignal<bool>,
    }
    impl Component for Owner {
        fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
            let child = if cx.read(&self.is_help)? {
                self.help.panel()
            } else {
                let caption = Element::new("text", Label::new("Caption"));
                Element::new("drag-tip", Container::new(caption))
            };
            cx.request_children(vec![child]);
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::from([120, 30]))
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
            cx.place(0, Rect::new(0.0, 0.0, size.width(), size.height())?)
        }
    }
    let ui = ui();
    let is_help = ui.signal(false);
    let owner = Owner {
        help: DragTooltip::new(&ui),
        is_help: is_help.read_only(),
    };
    let at = [100.0, 120.0, 120.0, 30.0];
    let (mut ui, root) = placed_element(ui, at, Element::new("owner", owner));
    let text = find(&ui, &root, "text").unwrap();
    for help in [true, false] {
        is_help.set(help).unwrap();
        later(&mut ui, 0);
        assert_eq!(find(&ui, &root, "text").as_ref(), Some(&text));
        let components = ui.inspect().components;
        let text = components.iter().find(|c| c.key == "text").unwrap();
        let role = text.details.semantics.as_ref().map(|s| s.role);
        let expected = if help {
            SemanticRole::Tooltip
        } else {
            SemanticRole::Label
        };
        assert_eq!(role, Some(expected));
    }
}

#[test]
fn a_zoomed_anchor_keeps_the_gap_in_window_pixels() {
    let mut ui = ui();
    let zoom = ZoomController::new(&ui);
    zoom.set(ViewTransform::new(
        ViewScale::new(2.0).unwrap(),
        Point::ZERO,
    ))
    .unwrap();
    let tip = Tooltip::new(
        Element::new("button", Button::new("Help", |_| Ok(()))),
        "Help",
    );
    let root = ui
        .mount_tree(Element::new(
            "zoom",
            ZoomView::new([(Point::new(60.0, 50.0).unwrap(), Element::new("tip", tip))])
                .controller(&zoom),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let [ax, ay, aw, ah] = bounds(&ui, &root, "button");
    assert!(aw > 100.0, "the anchor is magnified: {aw}");
    hover(&mut ui, ax + aw / 2.0, ay + ah - 2.0);
    let [x, y, w, h] = bounds(&ui, &root, "popup");
    assert_eq!(y, ay + ah + GAP, "south of the magnified anchor");
    assert!((x + w / 2.0 - (ax + aw / 2.0)).abs() < 0.5);
    assert!(h < 24.0, "help itself is not magnified: {h}");
}

fn tooltip(text: &str) -> Element {
    Element::new(
        "tip",
        Tooltip::new(
            Element::new("button", Button::new("Help", |_| Ok(()))),
            text.to_owned(),
        ),
    )
}

#[test]
fn help_never_paints_over_an_anchor_without_room() {
    let fill = Color::from_linear(0.9, 0.1, 0.1, 1.0).unwrap();
    // The anchor fills the window: no help is visible at all.
    let (mut ui, _root) = placed_element(self::ui(), [0.0, 0.0, 400.0, 300.0], tooltip("Help"));
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::Tooltip, fill)
        .unwrap();
    hover(&mut ui, 200.0, 150.0);
    assert!(!support::uses(&ui.paint().unwrap(), fill));
    // Less room above than the panel needs: help is cut to that room.
    let (mut ui, _root) = placed_element(self::ui(), [0.0, 10.0, 400.0, 290.0], tooltip("Help"));
    ui.theme()
        .set_color(ThemeMode::Dark, ColorRole::Tooltip, fill)
        .unwrap();
    hover(&mut ui, 200.0, 150.0);
    let scene = ui.paint().unwrap();
    let mut painted = 0;
    for command in scene.commands() {
        if !support::paints_with(command, fill) {
            continue;
        }
        painted += 1;
        let visible = match command {
            DrawCommand::DrawShape {
                clip: Some(clip), ..
            } => *clip,
            other => support::extent(other).unwrap(),
        };
        let [_, y, _, h] = visible.values();
        assert!(y + h <= 10.0 - GAP + 0.01, "help reaches {}", y + h);
    }
    assert_eq!(painted, 1, "the cut help is still drawn");
}

#[test]
fn a_direct_press_without_a_move_does_not_show_help_afterwards() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 0);
    later(&mut ui, 2_000);
    assert!(ui.focused().is_some());
    assert!(!shown(&ui, &root, "popup"));
}

#[test]
fn a_click_that_renames_a_control_does_not_bring_its_help_back() {
    let ui = self::ui();
    let on = ui.signal(false);
    let name = on
        .read_only()
        .map(|on| if *on { "Disable" } else { "Enable" }.to_owned())
        .unwrap();
    let (mut ui, root) = placed_element(
        ui,
        [150.0, 120.0, 30.0, 30.0],
        Element::new("toggle", InlineToggle::new(on.clone(), name)),
    );
    hover(&mut ui, 165.0, 135.0);
    assert!(shown(&ui, &root, "help"));
    point(
        &mut ui,
        165.0,
        135.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(
        &mut ui,
        165.0,
        135.0,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 0);
    assert!(on.get().unwrap(), "the click toggled");
    later(&mut ui, 2_000);
    assert!(!shown(&ui, &root, "help"));
}

#[test]
fn focus_that_leaves_and_returns_shows_help_again() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    point(&mut ui, 195.0, 135.0, PointerKind::Move);
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 1_000);
    assert!(!shown(&ui, &root, "popup"));
    // The pointer stays; focus goes to the other button and comes back.
    ui.focus(&find(&ui, &root, "other").unwrap()).unwrap();
    later(&mut ui, 0);
    ui.focus(&find(&ui, &root, "button").unwrap()).unwrap();
    delay(&mut ui);
    assert!(shown(&ui, &root, "popup"));
}

#[test]
fn shown_help_keeps_the_side_it_took_while_the_anchor_moves() {
    // Keyboard focus at the top edge prefers north and takes south.
    let (mut ui, root, rects) = movable(self::ui(), [150.0, 0.0, 90.0, 30.0], tooltip("Help"));
    ui.focus(&find(&ui, &root, "button").unwrap()).unwrap();
    delay(&mut ui);
    assert_eq!(bounds(&ui, &root, "popup")[1], 30.0 + GAP);
    // Moved down with room on both sides, it stays south.
    rects
        .update(|rects| rects[0] = Rect::new(150.0, 120.0, 90.0, 30.0).unwrap())
        .unwrap();
    later(&mut ui, 0);
    assert_eq!(bounds(&ui, &root, "button")[1], 120.0);
    assert_eq!(bounds(&ui, &root, "popup")[1], 150.0 + GAP);
}

#[test]
fn a_changed_maximum_width_wraps_shown_help_again() {
    let long = "Details about this button, long enough to wrap before it becomes as wide as the window it is shown in.";
    let (mut ui, root) = placed(150.0, 200.0, 64.0, 32.0, long);
    hover(&mut ui, 182.0, 216.0);
    let [_, _, wide, tall] = bounds(&ui, &root, "popup");
    let metrics = ThemeMetrics::for_density(Density::Standard)
        .with_metric(MetricRole::TooltipMaxWidth, Length::from(140))
        .unwrap();
    ui.theme().set_metrics(Density::Standard, metrics).unwrap();
    later(&mut ui, 0);
    let [_, y, w, h] = bounds(&ui, &root, "popup");
    assert!(w <= 140.0 && w < wide, "{w} after {wide}");
    assert!(h > tall, "narrower help has more lines: {h} after {tall}");
    assert_eq!(y + h, 200.0 - GAP, "placed again north of the anchor");
}

/// A custom help owner whose help is always shown, and whose dismissal fails
/// when `fails` is set.
struct Stubborn {
    children: Vec<Element>,
    fails: bool,
}

impl Component for Stubborn {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        if self.fails {
            Err(RuntimeError::Exhausted)
        } else {
            Ok(())
        }
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(60.0, 30.0)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let help = cx.measure(0, Constraints::new(None, None)?)?;
        cx.place(
            0,
            Rect::new(0.0, size.height(), help.width(), help.height())?,
        )
    }
}

#[test]
fn a_failed_help_dismissal_does_not_take_the_press_from_its_target() {
    let mut ui = self::ui();
    let count = ui.signal(0);
    let counter = count.clone();
    let stubborn = Stubborn {
        children: vec![Element::new("help", Label::new("Always shown"))],
        fails: true,
    };
    let rects = ui.signal(vec![
        Rect::new(150.0, 120.0, 60.0, 30.0).unwrap(),
        Rect::new(0.0, 270.0, 60.0, 30.0).unwrap(),
    ]);
    let root = ui
        .mount_tree(Element::new(
            "canvas",
            Place {
                children: vec![
                    Element::new("stubborn", stubborn),
                    Element::new(
                        "other",
                        Button::new("Other", move |_| counter.update(|n| *n += 1)),
                    ),
                ],
                source: rects.read_only(),
                rects: Vec::new(),
            },
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(shown(&ui, &root, "help"));
    let press = ui.pointer_input(PointerEvent::new(
        Point::new(30.0, 285.0).unwrap(),
        PointerKind::Press(PointerButton::Primary),
    ));
    assert_eq!(
        press,
        Err(RuntimeError::Exhausted),
        "reported after dispatch"
    );
    point(
        &mut ui,
        30.0,
        285.0,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 0);
    assert_eq!(
        count.get().unwrap(),
        1,
        "the button still received its click"
    );
}

#[test]
fn focus_that_leaves_and_returns_between_updates_shows_help_again() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    point(&mut ui, 195.0, 135.0, PointerKind::Move);
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Press(PointerButton::Primary),
    );
    point(
        &mut ui,
        195.0,
        135.0,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 1_000);
    // Both transfers happen before the next update.
    ui.focus(&find(&ui, &root, "other").unwrap()).unwrap();
    ui.focus(&find(&ui, &root, "button").unwrap()).unwrap();
    delay(&mut ui);
    assert!(shown(&ui, &root, "popup"));
}

#[test]
fn after_escape_keyboard_focus_entering_shows_help() {
    let (mut ui, root) = placed(150.0, 120.0, 90.0, 30.0, "Help");
    hover(&mut ui, 195.0, 135.0);
    assert!(shown(&ui, &root, "popup"));
    ui.key_input(KeyCode::Escape, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::Escape, KeyAction::Release).unwrap();
    later(&mut ui, 0);
    assert!(!shown(&ui, &root, "popup"));
    // Tab into the anchor with the pointer still resting on it.
    ui.focus(&find(&ui, &root, "button").unwrap()).unwrap();
    delay(&mut ui);
    assert!(shown(&ui, &root, "popup"));
}

#[test]
fn a_press_that_focuses_nothing_leaves_keyboard_help_alone() {
    // One tooltip around a caption and a button: the caption takes no focus.
    let mut ui = ui();
    let root = ui
        .mount_tree(Element::new(
            "column",
            Column::new([Element::new(
                "tip",
                Tooltip::new(
                    Element::new(
                        "row",
                        Row::new([
                            Element::new("caption", Label::new("Caption")),
                            Element::new("button", Button::new("Go", |_| Ok(()))),
                        ]),
                    ),
                    "Help",
                ),
            )]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let [x, y, w, h] = bounds(&ui, &root, "caption");
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    point(&mut ui, cx, cy, PointerKind::Move);
    point(&mut ui, cx, cy, PointerKind::Press(PointerButton::Primary));
    point(
        &mut ui,
        cx,
        cy,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 1_000);
    assert!(ui.focused().is_none());
    assert!(!shown(&ui, &root, "popup"));
    // Keyboard focus entering later shows help.
    ui.focus(&find(&ui, &root, "button").unwrap()).unwrap();
    delay(&mut ui);
    assert!(shown(&ui, &root, "popup"));
}

#[test]
fn a_failed_dismissal_survives_the_press_on_another_tooltip_anchor() {
    // The pressed button has help of its own, which the press also hides.
    let mut ui = self::ui();
    let count = ui.signal(0);
    let counter = count.clone();
    let stubborn = Stubborn {
        children: vec![Element::new("help", Label::new("Always shown"))],
        fails: true,
    };
    let tip = Tooltip::new(
        Element::new(
            "button",
            Button::new("Other", move |_| counter.update(|n| *n += 1)),
        ),
        "Help",
    );
    let rects = ui.signal(vec![
        Rect::new(150.0, 120.0, 60.0, 30.0).unwrap(),
        Rect::new(20.0, 200.0, 60.0, 30.0).unwrap(),
    ]);
    let root = ui
        .mount_tree(Element::new(
            "canvas",
            Place {
                children: vec![Element::new("stubborn", stubborn), Element::new("tip", tip)],
                source: rects.read_only(),
                rects: Vec::new(),
            },
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    hover(&mut ui, 50.0, 215.0);
    assert!(shown(&ui, &root, "popup"));
    let press = ui.pointer_input(PointerEvent::new(
        Point::new(50.0, 215.0).unwrap(),
        PointerKind::Press(PointerButton::Primary),
    ));
    assert_eq!(
        press,
        Err(RuntimeError::Exhausted),
        "reported once the press is dispatched"
    );
    point(
        &mut ui,
        50.0,
        215.0,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 0);
    assert_eq!(count.get().unwrap(), 1, "the button received its click");
    assert!(!shown(&ui, &root, "popup"));
}

#[test]
fn a_custom_owner_s_help_moves_when_the_gap_changes() {
    let mut ui = self::ui();
    let owner = Stubborn {
        children: vec![Element::new("help", Label::new("Always shown"))],
        fails: false,
    };
    let rects = ui.signal(vec![Rect::new(150.0, 120.0, 60.0, 30.0).unwrap()]);
    let root = ui
        .mount_tree(Element::new(
            "canvas",
            Place {
                children: vec![Element::new("owner", owner)],
                source: rects.read_only(),
                rects: Vec::new(),
            },
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let [_, y, _, h] = bounds(&ui, &root, "help");
    assert_eq!(y + h, 120.0 - GAP, "north of the anchor");
    let metrics = ThemeMetrics::for_density(Density::Standard)
        .with_metric(MetricRole::TooltipGap, Length::from(12))
        .unwrap();
    ui.theme().set_metrics(Density::Standard, metrics).unwrap();
    later(&mut ui, 0);
    let [_, y, _, h] = bounds(&ui, &root, "help");
    assert_eq!(y + h, 120.0 - 12.0, "the owner never read the gap itself");
}

#[test]
fn help_is_never_narrower_than_its_padding_and_outline() {
    let (mut ui, root) = placed(150.0, 200.0, 64.0, 32.0, "Help text");
    let metrics = ThemeMetrics::for_density(Density::Standard)
        .with_metric(MetricRole::TooltipMaxWidth, Length::from(1))
        .unwrap();
    ui.theme().set_metrics(Density::Standard, metrics).unwrap();
    hover(&mut ui, 182.0, 216.0);
    assert!(shown(&ui, &root, "popup"));
    let [_, y, w, h] = bounds(&ui, &root, "popup");
    let [_, ty, tw, th] = bounds(&ui, &root, "help");
    // Standard padding is 4 on each side, inside a 1 pixel outline.
    assert!(w >= 2.0 * (4.0 + 1.0), "{w}");
    assert!(
        tw >= 0.0 && ty >= y && ty + th <= y + h,
        "text inside the panel"
    );
    assert_eq!(y + h, 200.0 - GAP, "still placed one gap north");
}

#[test]
fn a_detached_window_places_help_inside_its_own_viewport() {
    let mut ui = self::ui();
    let rects = ui.signal(vec![Rect::new(130.0, 30.0, 60.0, 30.0).unwrap()]);
    let root = ui
        .mount_tree(Element::new(
            "column",
            Column::new([Element::new(
                "view",
                Place {
                    children: vec![Element::new(
                        "tip",
                        Tooltip::new(
                            Element::new("button", Button::new("Help", |_| Ok(()))),
                            "Help",
                        ),
                    )],
                    source: rects.read_only(),
                    rects: Vec::new(),
                },
            )]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let view = find(&ui, &root, "view").unwrap();
    let prepared = ui
        .prepare_detach(&view, NativeWindowOptions::new("Detached").unwrap())
        .unwrap();
    let detached = ui.commit_detach(prepared).unwrap();
    ui.select_window(&detached).unwrap();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    // The east third prefers east, which the main window has room for but
    // this window does not, so help takes the opposite side.
    hover(&mut ui, 180.0, 45.0);
    assert!(shown(&ui, &root, "popup"));
    let [x, y, w, h] = bounds(&ui, &root, "popup");
    assert_eq!(x + w, 130.0 - GAP, "west of the anchor");
    assert!(y >= 0.0 && y + h <= 100.0, "inside the detached window");
    let snapshot = ui.inspect();
    let window = |key: &str| {
        snapshot
            .components
            .iter()
            .find(|c| c.key == key)
            .unwrap()
            .window
    };
    assert_eq!(window("popup"), window("button"));
    assert_eq!(
        ui.window_of(&find(&ui, &root, "popup").unwrap()).unwrap(),
        detached
    );
}

#[test]
fn a_sibling_moved_over_the_pointer_as_help_shows_leaves_it_north() {
    // The pointer rests in the anchor's east third while it has focus.
    let tip = Tooltip::new(
        Element::new("button", Button::new("Help", |_| Ok(()))),
        "Help",
    );
    let (mut ui, root, rects) = movable(ui(), [150.0, 120.0, 90.0, 30.0], Element::new("tip", tip));
    point(&mut ui, 225.0, 135.0, PointerKind::Move);
    ui.focus(&find(&ui, &root, "button").unwrap()).unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();
    // In the flush that shows help, the later drawn sibling moves over the
    // pointer, so the pointer is no longer over the anchor.
    rects
        .set(vec![
            Rect::new(150.0, 120.0, 90.0, 30.0).unwrap(),
            Rect::new(200.0, 110.0, 60.0, 50.0).unwrap(),
        ])
        .unwrap();
    ui.flush(now + Duration::from_millis(500)).unwrap();
    assert!(shown(&ui, &root, "popup"));
    let [_, y, _, h] = bounds(&ui, &root, "popup");
    assert_eq!(y + h, 120.0 - GAP, "north, as for keyboard focus");
}

/// A custom help owner that paints two parts side by side and anchors its
/// always-shown help to the one `part` names.
struct Parted {
    children: Vec<Element>,
    part: ReadSignal<usize>,
    shown: usize,
}

impl Component for Parted {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let part = cx.read(&self.part)?;
        if part != self.shown {
            self.shown = part;
            // The anchor is declared during arrangement.
            cx.request_layout();
        }
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(120.0, 30.0)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if self.shown < 2 {
            cx.set_help_anchor(Rect::new(
                60.0 * self.shown as f32,
                0.0,
                60.0,
                size.height(),
            )?);
        }
        let help = cx.measure(0, Constraints::new(None, None)?)?;
        cx.place(
            0,
            Rect::new(0.0, size.height(), help.width(), help.height())?,
        )
    }
}

#[test]
fn a_custom_owner_anchors_its_help_to_a_part_of_itself() {
    let mut ui = self::ui();
    let part = ui.signal(1usize);
    let owner = Parted {
        children: vec![Element::new("help", Label::new("Part"))],
        part: part.read_only(),
        shown: usize::MAX,
    };
    let rects = ui.signal(vec![Rect::new(100.0, 120.0, 120.0, 30.0).unwrap()]);
    let root = ui
        .mount_tree(Element::new(
            "canvas",
            Place {
                children: vec![Element::new("owner", owner)],
                source: rects.read_only(),
                rects: Vec::new(),
            },
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    // North of the second part and centered on it, not on the owner.
    let [x, y, w, h] = bounds(&ui, &root, "help");
    assert_eq!(y + h, 120.0 - GAP);
    assert!(
        (x + w / 2.0 - 190.0).abs() < 0.5,
        "centered at {}",
        x + w / 2.0
    );
    // The part changes: the next arrangement declares the other anchor.
    part.set(0).unwrap();
    later(&mut ui, 0);
    let [x, _, w, _] = bounds(&ui, &root, "help");
    assert!(
        (x + w / 2.0 - 130.0).abs() < 0.5,
        "centered at {}",
        x + w / 2.0
    );
    // The owner moves without arranging again: the part goes with it.
    rects
        .set(vec![Rect::new(40.0, 200.0, 120.0, 30.0).unwrap()])
        .unwrap();
    later(&mut ui, 0);
    let [x, y, w, h] = bounds(&ui, &root, "help");
    assert_eq!(y + h, 200.0 - GAP);
    assert!(
        (x + w / 2.0 - 70.0).abs() < 0.5,
        "centered at {}",
        x + w / 2.0
    );
    rects
        .set(vec![Rect::new(100.0, 120.0, 120.0, 30.0).unwrap()])
        .unwrap();
    later(&mut ui, 0);
    // An arrangement that declares none anchors to the whole owner again.
    part.set(2).unwrap();
    later(&mut ui, 0);
    let [x, _, w, _] = bounds(&ui, &root, "help");
    assert!(
        (x + w / 2.0 - 160.0).abs() < 0.5,
        "centered at {}",
        x + w / 2.0
    );
}

#[test]
fn an_inline_choice_shows_help_beside_the_segment_it_names() {
    let ui = self::ui();
    let tool = ui.signal("select");
    let group = InlineChoice::new(
        tool,
        [
            Choice::icon("select", Icon::Edit, "Select"),
            Choice::icon("erase", Icon::Delete, "Erase"),
            Choice::icon("fill", Icon::Folder, "Fill"),
        ],
    )
    .unwrap();
    let (mut ui, root) =
        placed_element(ui, [150.0, 120.0, 90.0, 30.0], Element::new("tools", group));
    // The pointer in the middle of the last segment: help is north of that
    // segment, centered on it.
    hover(&mut ui, 225.0, 135.0);
    assert_eq!(help_texts(&ui), ["Fill"]);
    let [x, y, w, h] = bounds(&ui, &root, "help");
    assert_eq!(y + h, 120.0 - GAP);
    assert!(
        (x + w / 2.0 - 225.0).abs() < 0.5,
        "centered at {}",
        x + w / 2.0
    );
    // Keyboard focus names the active segment, the first one.
    point(&mut ui, 5.0, 5.0, PointerKind::Move);
    ui.focus(&find(&ui, &root, "tools").unwrap()).unwrap();
    delay(&mut ui);
    let [x, _, w, _] = bounds(&ui, &root, "help");
    assert!(
        (x + w / 2.0 - 165.0).abs() < 0.5,
        "centered at {}",
        x + w / 2.0
    );
}

#[test]
fn tooltip_shadow_extends_into_the_gap_but_stops_at_the_anchor() {
    let tip = Tooltip::new(
        Element::new("button", Button::new("Help", |_| Ok(()))),
        "Help",
    )
    .shadow_role(Shadow::POPUP, ColorRole::Shadow)
    .shadow(Shadow::POPUP, Color::SURFACE);
    let (mut ui, root) = placed_element(ui(), [150.0, 120.0, 90.0, 30.0], Element::new("tip", tip));
    hover(&mut ui, 195.0, 135.0);
    let [_, y, _, h] = bounds(&ui, &root, "popup");
    assert_eq!(y + h, 120.0 - GAP);
    let scene = ui.paint().unwrap();
    let shadows: Vec<_> = scene
        .commands()
        .iter()
        .filter_map(|command| match *command {
            DrawCommand::DrawShadow { color, clip, .. } => Some((color, clip)),
            _ => None,
        })
        .collect();
    assert_eq!(
        shadows,
        [(
            Color::SURFACE,
            Some(Rect::new(0.0, 0.0, 400.0, 120.0).unwrap())
        )]
    );
}

#[test]
fn part_help_tracks_a_moving_hit_and_coexists_with_another_child() {
    struct Owner {
        help: PartTooltip<u64>,
        reject: ReadSignal<bool>,
        hit: ReadSignal<Option<(u64, Rect, String)>>,
    }
    impl Component for Owner {
        fn take_children(&mut self) -> Vec<Element> {
            vec![Element::new("other-label", Label::new("Sibling"))]
        }
        fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
            (key == "help").then_some(SurfaceKind::Tooltip)
        }
        fn dismiss_surface(
            &mut self,
            cx: &mut EventContext,
            _: SurfaceDismissal,
        ) -> Result<(), RuntimeError> {
            self.help.dismiss(cx);
            Ok(())
        }
        fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
            let reject = cx.read_paint(&self.reject)?;
            let hit = cx.read_paint(&self.hit)?;
            let part = hit.as_ref().map(|(id, rect, _)| (*id, *rect));
            let changed = self.help.update(cx, part, false, |_| hit.unwrap().2)?;
            if changed {
                let mut children = vec![Element::new("other-label", Label::new("Sibling"))];
                children.extend(self.help.panel());
                if reject {
                    children.push(Element::new("other-label", Label::new("Duplicate")));
                }
                cx.request_children(children);
            }
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::from([120, 30]))
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
            cx.place(0, Rect::new(0.0, 0.0, 40.0, 20.0)?)?;
            self.help.arrange(cx, 1)
        }
    }
    let ui = ui();
    let left = Rect::new(0.0, 0.0, 60.0, 30.0).unwrap();
    let right = Rect::new(60.0, 0.0, 60.0, 30.0).unwrap();
    let hit = ui.signal(Some((1, left, String::from("First"))));
    let reject = ui.signal(true);
    let owner = Owner {
        reject: reject.read_only(),
        hit: hit.read_only(),
        help: PartTooltip::new()
            .shadow(Shadow::POPUP, Color::SURFACE)
            .shadow_role(Shadow::POPUP, ColorRole::Shadow),
    };
    let (mut ui, root) = placed_element(
        ui,
        [100.0, 120.0, 120.0, 30.0],
        Element::new("owner", owner),
    );
    let sibling = find(&ui, &root, "other-label").unwrap();
    later(&mut ui, 499);
    assert!(find(&ui, &root, "help").is_none());
    hit.set(Some((2, right, "Second".into()))).unwrap();
    later(&mut ui, 0);
    later(&mut ui, 499);
    assert!(find(&ui, &root, "help").is_none());
    // A refused show keeps just the sibling until a retry succeeds.
    let now = ui.now() + Duration::from_millis(1);
    assert!(matches!(ui.flush(now), Err(RuntimeError::DuplicateKey(_))));
    later(&mut ui, 0);
    assert!(find(&ui, &root, "help").is_none());
    reject.set(false).unwrap();
    later(&mut ui, 0);
    assert_eq!(help_texts(&ui), ["Second"]);
    let [x, _, w, _] = bounds(&ui, &root, "help");
    assert_eq!(x + w / 2.0, 190.0);
    assert!(ui.paint().unwrap().commands().iter().any(
        |c| matches!(c, DrawCommand::DrawShadow { clip: Some(clip), .. } if clip.width() > w)
    ));
    hit.set(Some((2, left, "Second".into()))).unwrap();
    later(&mut ui, 0);
    let [x, _, w, _] = bounds(&ui, &root, "help");
    assert_eq!(x + w / 2.0, 130.0);
    hit.set(Some((2, left, "A longer description".into())))
        .unwrap();
    later(&mut ui, 0);
    assert!(bounds(&ui, &root, "help")[2] > w);
    let narrow = ThemeMetrics::for_density(Density::Standard)
        .with_metric(MetricRole::TooltipMaxWidth, Length::from(64))
        .unwrap();
    ui.theme().set_metrics(Density::Standard, narrow).unwrap();
    later(&mut ui, 0);
    assert!(bounds(&ui, &root, "help")[2] <= 64.0);
    // A refused hide still places the old panel.
    let old = bounds(&ui, &root, "help");
    reject.set(true).unwrap();
    assert!(matches!(
        ui.key_input(KeyCode::Escape, KeyAction::Press),
        Err(RuntimeError::DuplicateKey(_))
    ));
    later(&mut ui, 0);
    assert_eq!(bounds(&ui, &root, "help"), old);
    reject.set(false).unwrap();
    ui.key_input(KeyCode::Escape, KeyAction::Release).unwrap();
    later(&mut ui, 0);
    later(&mut ui, 1000);
    assert!(find(&ui, &root, "help").is_none());
    hit.set(None).unwrap();
    later(&mut ui, 0);
    assert_eq!(find(&ui, &root, "other-label"), Some(sibling));
    assert!(ui.next_deadline().is_none());
}

#[test]
fn drag_help_remeasures_at_a_fixed_anchor_and_clamps_during_capture() {
    use std::{cell::Cell, rc::Rc};
    struct Pad {
        tip: DragTooltip,
        held: bool,
        layouts: Rc<Cell<usize>>,
    }
    impl Component for Pad {
        fn take_children(&mut self) -> Vec<Element> {
            vec![self.tip.panel()]
        }
        fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
            (key == "drag-tip").then_some(SurfaceKind::Tooltip)
        }
        fn child_visible(&self, _: &str) -> bool {
            self.tip.is_visible()
        }
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::from([120, 30]))
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
            self.layouts.set(self.layouts.get() + 1);
            if self.tip.is_visible() {
                assert!(matches!(
                    self.tip.arrange(cx, 1, size),
                    Err(RuntimeError::Layout(_))
                ));
            }
            self.tip.arrange(cx, 0, size)
        }
        fn dismiss_surface(
            &mut self,
            cx: &mut EventContext,
            _: SurfaceDismissal,
        ) -> Result<(), RuntimeError> {
            self.tip.dismiss(cx);
            Ok(())
        }
        fn input_reset(&mut self) {
            self.held = false;
            self.tip.reset();
        }
        fn pointer_input(
            &mut self,
            cx: &mut EventContext,
            e: PointerEvent,
        ) -> Result<InputOutcome, RuntimeError> {
            match e.kind() {
                PointerKind::Press(PointerButton::Primary) => {
                    cx.capture_pointer()?;
                    self.held = true;
                }
                PointerKind::Move if self.held => {}
                PointerKind::Release(PointerButton::Primary) => {
                    self.held = false;
                    self.tip.finish(cx);
                    cx.release_pointer();
                    return Ok(InputOutcome::Handled);
                }
                _ => return Ok(InputOutcome::Ignored),
            }
            let p = cx.to_local(e.position()).unwrap();
            let at = if p.x() < 120. {
                Point::new(60., 15.)?
            } else {
                p
            };
            self.tip
                .show(cx, at, if p.x() <= 60. { "1" } else { "123456789" })?;
            Ok(InputOutcome::Handled)
        }
    }
    let ui = ui();
    let layouts = Rc::new(Cell::new(0));
    let pad = Pad {
        tip: DragTooltip::new(&ui)
            .shadow_role(Shadow::POPUP, ColorRole::Shadow)
            .shadow(Shadow::POPUP, Color::SURFACE),
        held: false,
        layouts: layouts.clone(),
    };
    let (mut ui, root) = placed_element(ui, [100., 120., 120., 30.], Element::new("pad", pad));
    let send = |ui: &mut Runtime, x, kind| {
        point(ui, x, 135., kind);
        later(ui, 0);
        bounds(ui, &root, "drag-tip")
    };
    let short = send(&mut ui, 160., PointerKind::Press(PointerButton::Primary));
    assert!(
        ui.paint()
            .unwrap()
            .commands()
            .iter()
            .any(|c| matches!(c, DrawCommand::DrawShadow{color,..} if *color == Color::SURFACE))
    );
    let wide = send(&mut ui, 170., PointerKind::Move);
    assert_eq!(help_texts(&ui), ["123456789"]);
    assert!(wide[2] > short[2]);
    assert_eq!(wide[0] + wide[2] / 2., short[0] + short[2] / 2.);
    let count = layouts.get();
    assert_eq!(send(&mut ui, 175., PointerKind::Move), wide);
    assert_eq!(layouts.get(), count);
    let edge = send(&mut ui, 220., PointerKind::Move);
    assert_eq!(send(&mut ui, 350., PointerKind::Move), edge);
    point(
        &mut ui,
        350.,
        135.,
        PointerKind::Release(PointerButton::Primary),
    );
    later(&mut ui, 0);
    assert!(!shown(&ui, &root, "drag-tip"));
    assert_eq!(help_texts(&ui), [""; 0]);
}

fn runtime() -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0).unwrap())
        .unwrap();
    ui
}

fn tooltip_open(ui: &Runtime) -> bool {
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.key == "tip")
        .map(|component| component.details.properties["open"] == InspectValue::Bool(true))
        .unwrap()
}

#[test]
fn escape_dismisses_a_shown_tooltip_and_passes_when_none_is_shown() {
    let mut ui = runtime();
    ui.mount_tree(Element::new(
        "column",
        Column::new([Element::new(
            "tip",
            Tooltip::new(
                Element::new("button", Button::new("Save", |_| Ok(()))),
                "Saves the file",
            ),
        )]),
    ))
    .unwrap();
    ui.flush(ui.now()).unwrap();
    support::pointer(&mut ui, 10.0, 10.0, PointerKind::Move);
    ui.flush(ui.now() + Duration::from_millis(500)).unwrap();
    assert!(tooltip_open(&ui), "hover shows the help after the delay");
    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = hits.clone();
    ui.register_command(
        "Back",
        CommandScope::Application,
        vec![KeyChord::new(
            CommandKey::Named(KeyCode::Escape),
            Modifiers::default(),
        )],
        move |_, _| {
            counted.set(counted.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    let escape = |ui: &mut Runtime| {
        for action in [KeyAction::Press, KeyAction::Release] {
            ui.command_key_input(CommandKeyInput::new(
                KeyCode::Escape,
                action,
                CommandKey::Named(KeyCode::Escape),
            ))
            .unwrap();
        }
        ui.flush(ui.now()).unwrap();
    };
    escape(&mut ui);
    assert!(!tooltip_open(&ui), "Escape dismisses the help");
    assert_eq!(hits.get(), 0, "and takes that Escape");
    escape(&mut ui);
    assert_eq!(hits.get(), 1, "with no help shown, Escape reaches commands");
    assert!(!tooltip_open(&ui), "dismissed help stays suppressed");
}

#[test]
fn a_modified_escape_leaves_shown_help_to_its_command() {
    let mut ui = runtime();
    ui.mount_tree(Element::new(
        "column",
        Column::new([Element::new(
            "tip",
            Tooltip::new(
                Element::new("button", Button::new("Save", |_| Ok(()))),
                "Saves the file",
            ),
        )]),
    ))
    .unwrap();
    ui.flush(ui.now()).unwrap();
    support::pointer(&mut ui, 10.0, 10.0, PointerKind::Move);
    ui.flush(ui.now() + Duration::from_millis(500)).unwrap();
    assert!(tooltip_open(&ui));
    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = hits.clone();
    ui.register_command(
        "Chord",
        CommandScope::Application,
        vec![KeyChord::new(
            CommandKey::Named(KeyCode::Escape),
            Modifiers::PRIMARY,
        )],
        move |_, _| {
            counted.set(counted.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    ui.native_modifiers(Modifiers::PRIMARY).unwrap();
    for action in [KeyAction::Press, KeyAction::Release] {
        ui.command_key_input(CommandKeyInput::new(
            KeyCode::Escape,
            action,
            CommandKey::Named(KeyCode::Escape),
        ))
        .unwrap();
    }
    ui.native_modifiers(Modifiers::default()).unwrap();
    ui.flush(ui.now()).unwrap();
    assert_eq!(hits.get(), 1, "the modified Escape reaches its command");
    assert!(tooltip_open(&ui), "and leaves the help shown");
}

#[test]
fn help_owner_reports_tooltip_and_embedded_help_without_leaking_to_popups_or_containers() {
    let mut ui = self::ui();
    let toggle_val = ui.signal(false);
    let choice_val = ui.signal(0_u8);
    let select_val = ui.signal(0_u8);
    let text_val = ui.signal(String::new());
    let menu_plain =
        Menu::new(&ui, "Plain menu", vec![MenuItem::new("a", "A", |_| Ok(()))]).unwrap();
    let menu_icon = Menu::icon(
        &ui,
        Icon::Settings,
        "Icon menu",
        vec![MenuItem::new("b", "B", |_| Ok(()))],
    )
    .unwrap();
    let inline_select = InlineSelect::new(
        &ui,
        select_val,
        [Choice::new(0_u8, "Sine"), Choice::new(1_u8, "Saw")],
    )
    .unwrap();
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([
                Element::new("bare-icon", Button::icon(Icon::Save, "Save", |_| Ok(()))),
                Element::new(
                    "wrapped-tip",
                    Tooltip::new(
                        Element::new("helped-icon", Button::icon(Icon::Undo, "Undo", |_| Ok(()))),
                        "Undo last change",
                    ),
                ),
                Element::new(
                    "empty-tip",
                    Tooltip::new(
                        Element::new("empty-helped", Button::icon(Icon::Redo, "Redo", |_| Ok(()))),
                        "",
                    ),
                ),
                Element::new(
                    "menu-tip",
                    Tooltip::new(Element::new("wrapped-menu", menu_plain), "Menu help"),
                ),
                Element::new("icon-menu", menu_icon),
                Element::new(
                    "select-tip",
                    Tooltip::new(
                        Element::new("wrapped-select", inline_select),
                        "Waveform help",
                    ),
                ),
                Element::new(
                    "group-tip",
                    Tooltip::new(
                        Element::new(
                            "group-col",
                            Column::new([Element::new(
                                "inner-btn",
                                Button::new("Inside column", |_| Ok(())),
                            )]),
                        ),
                        "Container tip",
                    ),
                ),
                Element::new("inline-toggle", InlineToggle::new(toggle_val, "Mute")),
                Element::new(
                    "inline-choice",
                    InlineChoice::new(choice_val, [Choice::new(0_u8, "A"), Choice::new(1_u8, "B")])
                        .unwrap(),
                ),
                Element::new(
                    "field",
                    Field::new(Element::new("field-input", TextField::new(text_val)))
                        .label("Name")
                        .help("Supporting text"),
                ),
                Element::new(
                    "ellipsis",
                    Label::new("Very long label text that clips").overflow(TextOverflow::Ellipsis),
                ),
            ]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let snapshot = ui.inspect();
    let by_key = |key: &str| {
        snapshot
            .components
            .iter()
            .find(|c| c.key == key)
            .unwrap_or_else(|| panic!("missing component {key}"))
    };
    let by_id = |id: &WidgetId| {
        let serial = ui.inspection_id(id).unwrap();
        snapshot
            .components
            .iter()
            .find(|c| c.id == serial)
            .expect("component by id")
    };

    // Bare icon button vs Tooltip-wrapped icon button.
    assert_eq!(by_key("bare-icon").help_owner, None);
    let wrapped_tip_id = by_key("wrapped-tip").id;
    assert_eq!(by_key("helped-icon").help_owner, Some(wrapped_tip_id));
    assert_eq!(
        by_key("wrapped-tip").help_owner,
        None,
        "Tooltip itself does not report itself as explained"
    );

    // Fixed empty tooltip text does not count as help.
    assert_eq!(by_key("empty-helped").help_owner, None);

    // Tooltip popup labels never inherit help_owner.
    let tip_popup_help = ui
        .find_descendant(&find(&ui, &root, "wrapped-tip").unwrap(), "help")
        .unwrap()
        .unwrap();
    assert_eq!(by_id(&tip_popup_help).help_owner, None);

    // Menu::icon trigger and Tooltip-wrapped Menu::new / InlineSelect.
    let icon_menu_trigger = ui
        .find_descendant(&find(&ui, &root, "icon-menu").unwrap(), "button")
        .unwrap()
        .unwrap();
    let icon_menu_tip = ui
        .find_descendant(&find(&ui, &root, "icon-menu").unwrap(), "trigger")
        .unwrap()
        .unwrap();
    assert_eq!(
        by_id(&icon_menu_trigger).help_owner,
        Some(ui.inspection_id(&icon_menu_tip).unwrap())
    );
    let wrapped_menu_trigger = ui
        .find_descendant(&find(&ui, &root, "wrapped-menu").unwrap(), "trigger")
        .unwrap()
        .unwrap();
    assert_eq!(
        by_id(&wrapped_menu_trigger).help_owner,
        Some(by_key("menu-tip").id)
    );
    // Inside InlineSelect -> Select -> Popover -> "anchor" (Container) -> "anchor" (SelectAnchor).
    let select_anchor_id = snapshot
        .components
        .iter()
        .find(|c| {
            c.details
                .semantics
                .as_ref()
                .is_some_and(|s| s.role == SemanticRole::ComboBox)
        })
        .expect("SelectAnchor ComboBox")
        .id;
    assert_eq!(
        snapshot
            .components
            .iter()
            .find(|c| c.id == select_anchor_id)
            .unwrap()
            .help_owner,
        Some(by_key("select-tip").id)
    );

    // A Tooltip wrapping a non-structural Column does not mark buttons inside it.
    assert_eq!(by_key("inner-btn").help_owner, None);

    // Embedded help owners report themselves.
    assert_eq!(
        by_key("inline-toggle").help_owner,
        Some(by_key("inline-toggle").id)
    );
    assert_eq!(
        by_key("inline-choice").help_owner,
        Some(by_key("inline-choice").id)
    );

    // Field::help (in description) and Label ellipsis help do not set help_owner.
    assert_eq!(by_key("field-input").help_owner, None);
    assert_eq!(by_key("ellipsis").help_owner, None);

    // Runtime::query at Detail::Semantics agrees with Runtime::inspect,
    // and below Detail::Semantics help_owner stays None.
    for target_id in [
        by_key("helped-icon").id,
        ui.inspection_id(&wrapped_menu_trigger).unwrap(),
        select_anchor_id,
        by_key("inline-toggle").id,
        by_key("bare-icon").id,
    ] {
        let expected = snapshot
            .components
            .iter()
            .find(|c| c.id == target_id)
            .unwrap()
            .help_owner;
        let sem_query = ui
            .query(&InspectionQuery::components(Selector::id(target_id)).detail(Detail::Semantics));
        assert_eq!(sem_query.components[0].help_owner, expected);
        let min_query = ui
            .query(&InspectionQuery::components(Selector::id(target_id)).detail(Detail::Geometry));
        assert_eq!(min_query.components[0].help_owner, None);
    }
}

#[test]
fn help_owner_follows_bound_tooltips_icons_stripes_open_menus_nesting_and_detach() {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(640.0, 400.0, 1.0).unwrap())
        .unwrap();
    let dynamic_tip = ui.signal(String::new());
    let open_menu =
        Menu::new(&ui, "Tools", vec![MenuItem::new("item", "Run", |_| Ok(()))]).unwrap();
    let tw_controller = ToolWindowController::new();
    let tw = ToolWindowLayout::new(Element::new("center", Label::new("Center")))
        .controller(&tw_controller)
        .show_names(false)
        .edge(ToolEdge::Right, EdgeMode::Stripe)
        .window(
            ToolWindow::new("files", "Files", Element::new("list", Label::new("Files")))
                .edge(ToolEdge::Left)
                .icon(Icon::Folder),
        );
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([
                Element::new(
                    "dyn-tip",
                    Tooltip::new(
                        Element::new("dyn-btn", Button::new("Dynamic", |_| Ok(()))),
                        dynamic_tip.read_only(),
                    ),
                ),
                Element::new(
                    "icon-tip",
                    Tooltip::new(
                        Element::new("icon-btn", Button::new("IconTip", |_| Ok(()))),
                        RichText::new().icon(Icon::Info),
                    ),
                ),
                Element::new(
                    "outer-tip",
                    Tooltip::new(
                        Element::new(
                            "inner-tip",
                            Tooltip::new(
                                Element::new("nested-btn", Button::new("Nested", |_| Ok(()))),
                                "Inner help",
                            ),
                        ),
                        "Outer help",
                    ),
                ),
                Element::new(
                    "menu-tip",
                    Tooltip::new(Element::new("m", open_menu), "Tools menu"),
                ),
                Element::new(
                    "detach-tip",
                    Tooltip::new(
                        Element::new("detach-btn", Button::new("Detachable", |_| Ok(()))),
                        "Primary window help",
                    ),
                ),
                Element::new("tw", tw),
            ]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();

    let inspect_owner = |ui: &Runtime, key: &str| {
        let snap = ui.inspect();
        let comp = snap
            .components
            .iter()
            .find(|c| c.key == key)
            .unwrap_or_else(|| panic!("missing {key}"));
        let q =
            ui.query(&InspectionQuery::components(Selector::id(comp.id)).detail(Detail::Semantics));
        assert_eq!(
            q.components[0].help_owner, comp.help_owner,
            "query and inspect agree for {key}"
        );
        comp.help_owner
    };

    // 1. Bound tooltip empty -> non-empty -> empty updates provides_help and help_owner.
    let dyn_tip_id = ui
        .inspection_id(&find(&ui, &root, "dyn-tip").unwrap())
        .unwrap();
    assert_eq!(inspect_owner(&ui, "dyn-btn"), None);
    dynamic_tip.set("Saved status".into()).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(inspect_owner(&ui, "dyn-btn"), Some(dyn_tip_id));
    dynamic_tip.set("   ".into()).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(inspect_owner(&ui, "dyn-btn"), None);

    // 2. Icon-only RichText tooltip counts as providing help.
    let icon_tip_id = ui
        .inspection_id(&find(&ui, &root, "icon-tip").unwrap())
        .unwrap();
    assert_eq!(inspect_owner(&ui, "icon-btn"), Some(icon_tip_id));

    // 3. Nested Tooltip wrapper itself never inherits help_owner from outer Tooltip.
    assert_eq!(inspect_owner(&ui, "inner-tip"), None);
    let inner_tip_id = ui
        .inspection_id(&find(&ui, &root, "inner-tip").unwrap())
        .unwrap();
    assert_eq!(inspect_owner(&ui, "nested-btn"), Some(inner_tip_id));

    // 4. Open Menu inside a Tooltip: popup items/panel keep help_owner == None.
    let menu_trigger = ui
        .find_descendant(&find(&ui, &root, "m").unwrap(), "trigger")
        .unwrap()
        .unwrap();
    pert_ui::testing::Driver::new(&mut ui)
        .click(&menu_trigger)
        .unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();
    let snap = ui.inspect();
    let open_list = snap
        .components
        .iter()
        .find(|c| {
            c.visible
                && c.details
                    .semantics
                    .as_ref()
                    .is_some_and(|s| s.role == SemanticRole::Menu && !s.items.is_empty())
        })
        .expect("open menu surface");
    assert_eq!(open_list.help_owner, None);
    pert_ui::testing::Driver::new(&mut ui)
        .key(KeyCode::Escape)
        .unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();

    // 5. Stripe: icon-only stripe provides help for itself; named stripe does not.
    let left_stripe = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| {
            c.details.semantics.as_ref().is_some_and(|s| {
                s.role == SemanticRole::Toolbar && s.name.as_deref() == Some("Left tool windows")
            })
        })
        .expect("left stripe");
    assert_eq!(left_stripe.help_owner, Some(left_stripe.id));
    assert!(
        left_stripe
            .details
            .semantics
            .as_ref()
            .unwrap()
            .provides_help
    );

    let empty_stripe = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| {
            c.details.semantics.as_ref().is_some_and(|s| {
                s.role == SemanticRole::Toolbar && s.name.as_deref() == Some("Right tool windows")
            })
        })
        .expect("empty right stripe");
    assert!(
        !empty_stripe
            .details
            .semantics
            .as_ref()
            .unwrap()
            .provides_help
    );
    assert_eq!(empty_stripe.help_owner, None);

    tw_controller.set_show_names(true).unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();
    let named_stripe = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.id == left_stripe.id)
        .unwrap();
    assert!(
        !named_stripe
            .details
            .semantics
            .as_ref()
            .unwrap()
            .provides_help
    );
    assert_eq!(named_stripe.help_owner, None);

    // 6. Detaching a Tooltip's child into another native window drops help_owner;
    //    redocking restores it.
    let detach_tip_id = ui
        .inspection_id(&find(&ui, &root, "detach-tip").unwrap())
        .unwrap();
    let detach_btn = find(&ui, &root, "detach-btn").unwrap();
    assert_eq!(inspect_owner(&ui, "detach-btn"), Some(detach_tip_id));
    let prepared = ui
        .prepare_detach(&detach_btn, NativeWindowOptions::new("Detached").unwrap())
        .unwrap();
    let second = ui.commit_detach(prepared).unwrap();
    ui.select_window(&second).unwrap();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();
    assert_eq!(
        inspect_owner(&ui, "detach-btn"),
        None,
        "detached view must not inherit Tooltip ownership across native windows"
    );
    ui.redock(&second).unwrap();
    let now = ui.now();
    ui.flush(now).unwrap();
    assert_eq!(inspect_owner(&ui, "detach-btn"), Some(detach_tip_id));
}
