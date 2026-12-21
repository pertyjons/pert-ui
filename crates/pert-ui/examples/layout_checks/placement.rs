//! Where a component is, whether it can be seen, and who gets the pointer.
use crate::{Checked, fixture::*};
use pert_ui::{ProfileOperation, prelude::*, testing::*};

/// What the committed geometry says about a component. None of it says that
/// the pointer reaches the component: another one can lie over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// Hidden, whatever geometry it has.
    Hidden,
    /// Not laid out yet in the window it is in.
    Unmeasured,
    /// Laid out with no visible area: scrolled out of view, cut off by a
    /// container, or without any size.
    NoVisibleArea,
    /// Cut by a clip.
    Cut,
    /// Inside every clip.
    InView,
}

/// The one component at `path`, read without changing anything.
pub fn component(ui: &Runtime, path: &[&str]) -> Checked<ComponentInspection> {
    let query = InspectionQuery::components(Selector::path(path.iter().copied()));
    let mut found = ui.query(&query.detail(Detail::Full)).components;
    match (found.pop(), found.len()) {
        (Some(component), 0) => Ok(component),
        (None, _) => Err(format!("no component at {path:?}").into()),
        (Some(_), others) => Err(format!("{} components at {path:?}", others + 1).into()),
    }
}

/// Classifies `component`, which [`component`] read with its geometry; a query
/// at `Detail::Identity` has none, and would look unmeasured. `visible` alone
/// is not enough: it is true for a component that is scrolled out of view or
/// not laid out yet.
pub fn placement(component: &ComponentInspection) -> Placement {
    if !component.visible {
        return Placement::Hidden;
    }
    let Some(bounds) = component.details.box_model.border_box else {
        return Placement::Unmeasured;
    };
    match component.details.validation.clip {
        Some([_, _, w, h]) if w <= 0.0 || h <= 0.0 => Placement::NoVisibleArea,
        Some(clip) if clip == bounds => Placement::InView,
        _ => Placement::Cut,
    }
}

/// The middle of a component's committed box, whether or not it is in view.
pub fn middle(component: &ComponentInspection) -> Checked<Point> {
    let [x, y, width, height] = component
        .details
        .box_model
        .border_box
        .ok_or("not laid out")?;
    Ok(Rect::new(x, y, width, height)?.center())
}

/// The components one event was given to: the one it was aimed at, or that
/// captured the pointer, and the ancestors it bubbled to while ignored. Empty
/// when nothing was there, and when a surface used the event, as a press
/// outside an open menu or dialog.
pub struct Delivery(Vec<u64>);
impl Delivery {
    /// Whether `component` itself received the event. A part inside it, such
    /// as its clear button, is a component of its own and does not count.
    pub fn reached(&self, component: &ComponentInspection) -> bool {
        self.0.contains(&component.id)
    }
    /// Whether no component received the event.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Sends one event with `send` and reports who received it, from the runtime
/// profiler; `operation` is the profiler's name for that kind of event. The
/// profile collected so far is cleared; whether profiling is on stays as it
/// was. Callbacks must leave the profiler alone meanwhile: one that clears it
/// and then sends input of its own is not noticed.
pub fn observe(
    ui: &mut Runtime,
    operation: ProfileOperation,
    send: impl FnOnce(&mut Runtime) -> Result<(), RuntimeError>,
) -> Checked<Delivery> {
    let profiling = ui.profile().enabled;
    ui.set_profiling(true)?;
    ui.clear_profile()?;
    let sent = send(ui);
    let profile = ui.profile();
    ui.set_profiling(profiling)?;
    sent?;
    let scopes = || profile.stats.iter().filter(|s| s.operation == operation);
    // The event as a whole has one scope without a component. Several mean
    // that a callback sent further events, whose recipients cannot be told
    // from this one's.
    let events: u64 = scopes()
        .filter(|s| s.component.is_none())
        .map(|s| s.calls)
        .sum();
    if events != 1 || profile.dropped_scopes > 0 {
        return Err("the profile does not show this event alone".into());
    }
    Ok(Delivery(scopes().filter_map(|s| s.component).collect()))
}

/// Sends one press or release through the ordinary input path.
pub fn deliver(ui: &mut Runtime, at: Point, kind: PointerKind) -> Checked<Delivery> {
    observe(ui, ProfileOperation::PointerButton, |ui| {
        ui.pointer_input(PointerEvent::new(at, kind)).map(|_| ())
    })
}

/// Presses and releases at `at` and reports who received the press.
pub fn press_at(ui: &mut Runtime, at: Point) -> Checked<Delivery> {
    let pressed = deliver(ui, at, PointerKind::Press(PointerButton::Primary));
    // Released whatever the press did, so no check leaves a button held.
    let released = deliver(ui, at, PointerKind::Release(PointerButton::Primary));
    let pressed = match (pressed, released) {
        (Ok(pressed), Ok(_)) => pressed,
        (Err(error), Ok(_)) | (Ok(_), Err(error)) => return Err(error),
        (Err(press), Err(release)) => {
            return Err(format!("press: {press}; release: {release}").into());
        }
    };
    Driver::new(ui).settle()?;
    Ok(pressed)
}

/// Visible, scrolled out, covered and unmeasured fields are told apart, and
/// reading them changes nothing.
pub fn check() -> Checked {
    // Before the first layout there is no geometry, and no field to click.
    let unmeasured = Fixture::mounted(Cover::None)?;
    let gain = component(&unmeasured.ui, GAIN)?;
    assert!(gain.visible);
    assert_eq!(placement(&gain), Placement::Unmeasured);
    assert!(middle(&gain).is_err());

    // Hidden comes before unmeasured, and no size is no visible area.
    let mut ui = crate::fixture::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let empty = Container::default().preferred_size(Size::ZERO);
    let root = ui.mount_tree(Element::new(
        "main",
        Column::new([
            Element::new("hidden", Label::new("Hidden")),
            Element::new("empty", empty),
        ]),
    ))?;
    let hidden = Driver::new(&mut ui).find(&root, &["hidden"])?;
    ui.set_visible(&hidden, false)?;
    let path = ["main", "hidden"];
    assert_eq!(placement(&component(&ui, &path)?), Placement::Hidden);
    Driver::new(&mut ui).settle()?;
    assert_eq!(placement(&component(&ui, &path)?), Placement::Hidden);
    let empty = component(&ui, &["main", "empty"])?;
    assert_eq!(placement(&empty), Placement::NoVisibleArea);

    let mut fixture = Fixture::new(Cover::None)?;
    let ui = &mut fixture.ui;
    ui.paint()?;
    let before = ui.inspect();
    let gain = component(ui, GAIN)?;
    let monitor = component(ui, MONITOR_GAIN)?;
    let release = component(ui, RELEASE)?;
    assert_eq!(placement(&gain), Placement::InView);
    assert_eq!(placement(&release), Placement::NoVisibleArea);
    assert!(release.visible, "its container is shown");
    // Both gain fields have one role and name; the path tells them apart.
    let named = Selector::semantic(SemanticRole::NumberInput, Some("Gain"));
    assert_eq!(ui.query(&InspectionQuery::components(named)).matched, 2);
    assert_ne!(gain.id, monitor.id);
    assert_eq!(gain.window, monitor.window);
    // Focus, selection, scrolling and pending work are what they were.
    assert_eq!(ui.inspect(), before);
    assert!(!ui.needs_paint());

    // The visible field receives its press; its namesake does not.
    let pressed = press_at(ui, middle(&gain)?)?;
    assert!(pressed.reached(&gain) && !pressed.reached(&monitor));
    assert!(component(ui, GAIN)?.focused);

    // A press where the scrolled-out field would be goes to the field there.
    let pressed = press_at(ui, middle(&release)?)?;
    assert!(!pressed.reached(&release));
    assert!(pressed.reached(&component(ui, COMMENT)?));
    assert_eq!(
        placement(&component(ui, RELEASE)?),
        Placement::NoVisibleArea
    );

    // `Driver::click` scrolls to it first, which another run shows.
    let mut revealed = Fixture::new(Cover::None)?;
    let root = revealed.root.clone();
    let mut driver = Driver::new(&mut revealed.ui);
    let id = driver.find(&root, &RELEASE[1..])?;
    driver.click(&id)?;
    let release = component(&revealed.ui, RELEASE)?;
    assert_eq!(placement(&release), Placement::InView);
    assert!(release.focused);

    // A cover changes no field's geometry. Only delivery tells whether it
    // takes the pointer or lets it through.
    for (cover, reaches) in [(Cover::PassesPointer, true), (Cover::TakesPointer, false)] {
        let mut covered = Fixture::new(cover)?;
        let gain = component(&covered.ui, GAIN)?;
        assert_eq!(placement(&gain), Placement::InView);
        let veil = component(&covered.ui, VEIL)?;
        let pressed = press_at(&mut covered.ui, middle(&gain)?)?;
        assert_eq!(pressed.reached(&gain), reaches, "{cover:?}");
        assert_eq!(pressed.reached(&veil), !reaches, "{cover:?}");
    }
    Ok(())
}
