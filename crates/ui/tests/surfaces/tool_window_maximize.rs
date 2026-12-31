//! Maximizing a tool window over its layout: the header's button, what shows
//! and works meanwhile, and what returns the tool window to its place.
use crate::support;
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Log = Rc<RefCell<Vec<ToolWindowChange>>>;
/// What a test compares of a [`ToolWindowChange`]: the key, the kind, whether it
/// is maximized and the origin.
type Reported = (String, ToolWindowChangeKind, bool, ChangeOrigin);

const VIEW: [f32; 2] = [800.0, 500.0];

/// Counts how often it is updated, arranged and painted.
struct Probe {
    work: Rc<Cell<[u32; 3]>>,
    value: Signal<u32>,
}
impl Probe {
    fn count(&self, at: usize) {
        let mut work = self.work.get();
        work[at] += 1;
        self.work.set(work);
    }
}
impl Component for Probe {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        cx.read(&self.value)?;
        cx.request_layout();
        self.count(0);
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(80.0, 20.0)?)
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        self.count(1);
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.count(2);
        p.fill_rect(
            Rect::new(0.0, 0.0, 80.0, 20.0)?,
            p.color(ColorRole::Primary),
        );
        Ok(())
    }
}

fn button(key: &str) -> Element {
    Button::new(key, |_| Ok(())).key(key)
}
fn log_window(draft: &Signal<String>) -> ToolWindow {
    let rows = (0..60).map(|index| button(&format!("row-{index}")));
    let body = Column::new([
        TextField::new(draft).key("filter"),
        ScrollArea::new(Column::new(rows).key("rows"))
            .key("scroll")
            .with_grow(1),
    ]);
    ToolWindow::new("log", "Log", body.key("log-body"))
        .icon(Icon::File)
        .edge(ToolEdge::Bottom)
        .extent(Length::from(180))
        .expanded(true)
}

/// `files` on the left and `other`, collapsed, on the right around a center
/// with a button and a probe, and the `log` to maximize at the bottom.
struct Rig {
    ui: Runtime,
    parent: WidgetId,
    tools: ToolWindowController,
    draft: Signal<String>,
    value: Signal<u32>,
    work: Rc<Cell<[u32; 3]>>,
    log: Log,
}
impl Rig {
    fn new(change: impl FnOnce(ToolWindow) -> ToolWindow) -> Self {
        let mut ui = support::noto_runtime();
        let draft = ui.signal(String::new());
        let empty = Container::new(Label::new("empty").key("empty"));
        let parent = ui.mount_tree(empty.key("parent")).unwrap();
        let mut rig = Self {
            parent,
            tools: ToolWindowController::new(),
            value: ui.signal(0),
            work: Rc::default(),
            log: Log::default(),
            draft,
            ui,
        };
        rig.resize(VIEW);
        let layout = rig.layout(change(log_window(&rig.draft)));
        rig.describe(layout);
        rig
    }
    fn layout(&self, log: ToolWindow) -> ToolWindowLayout {
        let probe = Probe {
            work: self.work.clone(),
            value: self.value.clone(),
        };
        let changes = self.log.clone();
        ToolWindowLayout::new(Column::new([probe.key("probe"), button("main")]).key("editor"))
            .window(ToolWindow::new("files", "Files", button("files-body")).expanded(true))
            .window(log)
            .window(ToolWindow::new("other", "Other", button("other-body")).edge(ToolEdge::Right))
            .on_change(move |_, change| {
                changes.borrow_mut().push(change.clone());
                Ok(())
            })
            .controller(&self.tools)
    }
    fn describe(&mut self, layout: ToolWindowLayout) {
        self.ui
            .reconcile_children(&self.parent, vec![layout.key("frame")])
            .unwrap();
        self.flush();
    }
    fn flush(&mut self) {
        support::frame(&mut self.ui);
    }
    fn resize(&mut self, [width, height]: [f32; 2]) {
        let viewport = Viewport::new(width, height, 1.0).unwrap();
        self.ui.set_viewport(viewport).unwrap();
        self.flush();
    }
    fn find(&self, key: &str) -> WidgetId {
        support::widget(&self.ui, &self.parent, key)
    }
    /// A part of the log's header, which the other panels have too.
    fn header_part(&self, key: &str) -> WidgetId {
        let part = self.ui.find_descendant(&self.find("log"), key);
        part.unwrap().unwrap()
    }
    fn bounds(&self, key: &str) -> Rect {
        self.ui.bounds(&self.find(key)).unwrap().unwrap()
    }
    fn mounted(&self, key: &str) -> bool {
        support::find(&self.ui, &self.parent, key).is_some()
    }
    fn shown(&self, key: &str) -> bool {
        let components = self.ui.inspect().components;
        components.iter().any(|c| c.key == key && c.visible)
    }
    /// The name of the maximize button and whether it is enabled.
    fn button(&self) -> (String, bool) {
        let semantics = support::semantics_of(&self.ui, &self.find("maximize-button")).unwrap();
        (semantics.name.unwrap_or_default(), !semantics.disabled)
    }
    /// Clicks a button of the log's header.
    fn click(&mut self, key: &str) {
        let at = support::center(&self.ui, &self.header_part(key));
        support::click_at(&mut self.ui, at);
        self.flush();
    }
    fn press(&mut self, code: KeyCode) {
        support::press(&mut self.ui, code);
        self.flush();
    }
    fn focused(&self) -> Option<String> {
        let id = self.ui.focused()?;
        Some(self.ui.key(&id).unwrap().to_owned())
    }
    fn maximize(&mut self) {
        assert!(self.tools.set_maximized("log", true).unwrap());
        self.flush();
        assert!(self.is_maximized());
        self.log.borrow_mut().clear();
    }
    fn restore(&mut self) {
        self.tools.set_maximized("log", false).unwrap();
        self.flush();
    }
    fn is_maximized(&self) -> bool {
        let maximized = self.tools.is_maximized("log").unwrap();
        assert_eq!(maximized, !self.shown("editor"), "the center shows again");
        maximized
    }
    /// The changes since the last call.
    fn changes(&self) -> Vec<Reported> {
        let changes = self.log.borrow_mut().drain(..).collect::<Vec<_>>();
        changes
            .into_iter()
            .map(|change| (change.key, change.kind, change.maximized, change.origin))
            .collect()
    }
}
fn offered(window: ToolWindow) -> ToolWindow {
    window.maximizable(true)
}
fn whole() -> Rect {
    Rect::new(0.0, 0.0, VIEW[0], VIEW[1]).unwrap()
}
/// The report that the log returned to its place.
fn ended(origin: ChangeOrigin) -> Reported {
    let kind = ToolWindowChangeKind::Maximization;
    ("log".to_owned(), kind, false, origin)
}
/// A report of a change the application made, with nothing maximized any more.
fn by_application(key: &str, kind: ToolWindowChangeKind) -> Reported {
    (key.to_owned(), kind, false, ChangeOrigin::Application)
}

#[test]
fn only_a_tool_window_that_asks_for_it_has_the_button() {
    let rig = Rig::new(|window| window);
    assert!(!rig.mounted("maximize-button"));
    let rig = Rig::new(|window| window.maximizable(false));
    assert!(!rig.mounted("maximize-button"));

    let mut rig = Rig::new(offered);
    assert_eq!(rig.button(), ("Maximize Log".to_owned(), true));
    let buttons = ["options", "maximize", "hide"]
        .map(|key| rig.ui.bounds(&rig.header_part(key)).unwrap().unwrap());
    assert!(buttons.is_sorted_by(|a, b| a.x() + a.width() <= b.x()));

    // A locked layout denies it, as every capability.
    let layout = rig.layout(offered(log_window(&rig.draft))).locked();
    rig.describe(layout);
    assert!(!rig.mounted("maximize-button"));
}

#[test]
fn the_button_fills_the_layout_and_returns_the_panel_with_its_state() {
    for mode in [ToolWindowMode::Docked, ToolWindowMode::Floating] {
        let mut rig = Rig::new(|window| offered(window).mode(mode));
        let panel = rig.find("log");
        rig.ui.focus(&rig.find("filter")).unwrap();
        rig.ui.text_input("half typed").unwrap();
        let row = rig.find("row-30");
        rig.ui.reveal(&row).unwrap();
        rig.flush();
        let places = |rig: &Rig| ["log", "row-30", "files", "editor"].map(|key| rig.bounds(key));
        let before = places(&rig);
        rig.log.borrow_mut().clear();

        rig.click("maximize-button");
        assert!(rig.is_maximized());
        assert_eq!(rig.bounds("log"), whole(), "{mode:?}");
        assert_eq!(rig.button(), ("Restore Log".to_owned(), true));
        assert_eq!(
            rig.focused().as_deref(),
            Some("maximize-button"),
            "the same button brings it back"
        );
        for hidden in ["editor", "files", "stripe-left", "stripe-bottom", "other"] {
            assert!(!rig.shown(hidden), "{hidden}");
        }
        // It follows the layout's size.
        rig.resize([700.0, 450.0]);
        assert_eq!(rig.bounds("log").width(), 700.0);
        rig.resize(VIEW);

        rig.click("maximize-button");
        assert!(!rig.is_maximized());
        assert_eq!(places(&rig), before, "{mode:?}");
        assert_eq!(rig.find("log"), panel, "the same panel");
        assert_eq!(rig.draft.get().unwrap(), "half typed");
        assert_eq!(rig.tools.mode("log").unwrap(), mode);
        let user = ChangeOrigin::User;
        let kind = ToolWindowChangeKind::Maximization;
        let began = ("log".to_owned(), kind, true, user);
        assert_eq!(rig.changes(), [began, ended(user)]);
    }
}

/// A maximized panel has one look, that of a docked one: a floating frame's
/// border, rounded corners and grip are gone.
#[test]
fn a_maximized_floating_frame_is_painted_as_a_docked_panel() {
    let [docked, floating] = [ToolWindowMode::Docked, ToolWindowMode::Floating].map(|mode| {
        let mut rig = Rig::new(|window| offered(window).mode(mode));
        rig.maximize();
        rig.ui.paint().unwrap()
    });
    assert_eq!(docked.commands(), floating.commands());
}

#[test]
fn what_is_behind_does_no_work_and_takes_no_focus() {
    let mut rig = Rig::new(offered);
    let main = rig.find("main");
    rig.ui.focus(&main).unwrap();
    rig.flush();
    rig.maximize();
    assert_eq!(rig.focused().as_deref(), Some("filter"), "focus moves in");

    let work = rig.work.get();
    rig.value.set(1).unwrap();
    rig.resize([700.0, 450.0]);
    assert_eq!(rig.work.get(), work);

    let log = rig.find("log");
    for _ in 0..70 {
        rig.press(KeyCode::Tab);
        let focused = rig.ui.focused().unwrap();
        let key = rig.ui.key(&focused).unwrap();
        assert_eq!(rig.ui.find_descendant(&log, key).unwrap(), Some(focused));
    }
    // Escape has no center to go to, and restores nothing.
    rig.ui.focus(&rig.find("filter")).unwrap();
    rig.press(KeyCode::Escape);
    assert_eq!(rig.focused().as_deref(), Some("filter"));
    assert!(rig.is_maximized());

    // The latest value shows as soon as the center does.
    rig.restore();
    assert_eq!(rig.work.get()[0], work[0] + 1);
}

#[test]
fn its_hide_button_ends_it_and_maximizing_expands_it_again() {
    let mut rig = Rig::new(offered);
    rig.maximize();
    rig.click("hide-button");
    assert!(!rig.is_maximized() && !rig.tools.is_expanded("log").unwrap());
    assert_eq!(rig.focused().as_deref(), Some("main"));
    let user = ChangeOrigin::User;
    let collapsed = (
        "log".to_owned(),
        ToolWindowChangeKind::Expansion,
        false,
        user,
    );
    assert_eq!(rig.changes(), [ended(user), collapsed]);

    rig.tools.set_maximized("log", true).unwrap();
    rig.flush();
    assert!(rig.is_maximized() && rig.tools.is_expanded("log").unwrap());
    // Another one takes over.
    rig.tools.set_maximized("files", true).unwrap();
    rig.flush();
    assert!(!rig.shown("log") && rig.bounds("files") == whole());
}

#[test]
fn what_needs_the_layout_ends_it_and_is_reported_after_it() {
    use ToolWindowChangeKind::{Expansion, Mode, Placement};
    let ended = ended(ChangeOrigin::Application);
    let mut rig = Rig::new(offered);
    type Change = fn(&ToolWindowController) -> Result<bool, RuntimeError>;
    let changes: [(Change, &str, ToolWindowChangeKind); 5] = [
        (|tools| tools.expand("other"), "other", Expansion),
        (
            |tools| tools.set_mode("log", ToolWindowMode::Floating),
            "log",
            Mode,
        ),
        (|tools| tools.set_overlay("files", true), "files", Mode),
        (
            |tools| tools.move_to("log", ToolEdge::Left, StripeGroup::End),
            "log",
            Placement,
        ),
        (
            |tools| tools.set_mode("files", ToolWindowMode::Floating),
            "files",
            Mode,
        ),
    ];
    let mut before = (ToolEdge::Bottom, ToolWindowMode::Docked, false);
    for (change, key, kind) in changes {
        rig.maximize();
        assert!(change(&rig.tools).unwrap());
        rig.flush();
        assert!(!rig.is_maximized(), "{key} {kind:?}");
        // The first report has the log where it was, and the second where it is.
        let place = |change: &ToolWindowChange| (change.edge, change.mode, change.overlay);
        let reported = rig.log.borrow().iter().map(place).collect::<Vec<_>>();
        assert_eq!(reported[0], before, "{key} {kind:?}");
        if key == "log" {
            assert_ne!(reported[1], before, "{kind:?}");
            before = reported[1];
        }
        assert_eq!(rig.changes(), [ended.clone(), by_application(key, kind)]);
    }

    // Also before what gives way to the expanded one, here in its group.
    let layout = rig.layout(offered(log_window(&rig.draft)));
    let peer = ToolWindow::new("peer", "Peer", button("peer-body")).edge(ToolEdge::Right);
    rig.describe(layout.window(peer));
    assert!(rig.tools.is_expanded("other").unwrap());
    rig.maximize();
    rig.tools.expand("peer").unwrap();
    rig.flush();
    let [gives_way, expanded] = ["other", "peer"].map(|key| by_application(key, Expansion));
    assert_eq!(rig.changes(), [ended, gives_way, expanded]);
}

#[test]
fn a_collapse_behind_it_leaves_it_and_a_reveal_there_ends_it() {
    let mut rig = Rig::new(offered);
    rig.tools.expand("other").unwrap();
    rig.flush();

    // Collapsing one that is hidden anyway leaves it.
    rig.maximize();
    rig.tools.collapse("other").unwrap();
    rig.flush();
    assert!(rig.is_maximized());

    // A reveal of something behind it.
    let main = rig.find("main");
    rig.ui.reveal_and_focus(&main).unwrap();
    rig.flush();
    assert!(!rig.is_maximized());
    assert_eq!(rig.focused().as_deref(), Some("main"));
    assert_eq!(rig.changes().last(), Some(&ended(ChangeOrigin::Reveal)));

    // A reveal inside it does not.
    rig.maximize();
    let row = rig.find("row-50");
    rig.ui.reveal(&row).unwrap();
    rig.flush();
    assert!(rig.is_maximized());
}

#[test]
fn a_bound_permission_disables_the_button_but_never_the_way_back() -> TestResult {
    let mut rig = Rig::new(|window| window);
    let allowed = rig.ui.signal(false);
    let layout = rig.layout(log_window(&rig.draft).maximizable(&allowed));
    rig.describe(layout);
    assert_eq!(rig.button(), ("Maximize Log".to_owned(), false));
    rig.click("maximize-button");
    assert!(!rig.is_maximized());

    allowed.set(true)?;
    rig.flush();
    rig.click("maximize-button");
    assert!(rig.is_maximized());
    allowed.set(false)?;
    rig.flush();
    assert_eq!(rig.button(), ("Restore Log".to_owned(), true));
    rig.click("maximize-button");
    assert!(!rig.is_maximized());
    assert!(!rig.button().1);
    Ok(())
}

#[test]
fn a_description_keeps_it_unless_the_button_or_the_tool_window_goes() {
    let mut rig = Rig::new(offered);
    for (change, stays) in [
        (offered as fn(ToolWindow) -> ToolWindow, true),
        (|window| window, false),
        (|window| offered(window).mode(ToolWindowMode::Window), false),
    ] {
        rig.maximize();
        let layout = rig.layout(change(log_window(&rig.draft)));
        rig.describe(layout);
        assert_eq!(rig.is_maximized(), stays);
        rig.restore();
        let layout = rig.layout(offered(log_window(&rig.draft)));
        rig.describe(layout);
    }

    rig.maximize();
    let layout = ToolWindowLayout::new(Column::new([button("main")]).key("editor"));
    rig.describe(layout.window(ToolWindow::new("files", "Files", button("files-body"))));
    assert!(rig.shown("editor") && !rig.mounted("log"));
}

#[test]
fn a_workspace_leaves_it_out_and_a_restore_ends_it() -> TestResult {
    let mut rig = Rig::new(offered);
    let before = rig.ui.capture_workspace()?;
    rig.maximize();
    let saved = rig.ui.capture_workspace()?;
    assert_eq!(saved, before);
    assert!(rig.ui.restore_workspace(&saved)?.is_complete());
    rig.flush();
    assert!(!rig.is_maximized());
    assert_eq!(rig.changes(), [ended(ChangeOrigin::Restore)]);
    Ok(())
}

#[test]
fn a_held_resize_or_move_ends_without_a_trace() {
    for mode in [ToolWindowMode::Docked, ToolWindowMode::Floating] {
        let mut rig = Rig::new(|window| offered(window).mode(mode));
        let before = rig.bounds("log");
        let grab = match mode {
            ToolWindowMode::Docked => rig.bounds("divider-bottom").center(),
            _ => Point::new(before.x() + 60.0, before.y() + 10.0).unwrap(),
        };
        let (x, y) = support::xy(grab);
        let primary = PointerButton::Primary;
        support::pointer(&mut rig.ui, x, y, PointerKind::Press(primary));
        support::pointer(&mut rig.ui, x + 20.0, y - 40.0, PointerKind::Move);
        rig.flush();
        assert_ne!(rig.bounds("log"), before, "{mode:?} is held");
        rig.tools.set_maximized("log", true).unwrap();
        rig.flush();
        assert_eq!(rig.bounds("log"), whole());
        support::pointer(
            &mut rig.ui,
            x + 20.0,
            y - 40.0,
            PointerKind::Release(primary),
        );
        rig.flush();
        rig.restore();
        assert_eq!(rig.bounds("log"), before, "{mode:?}");
    }
}

#[test]
fn a_panel_in_its_own_window_has_no_button_and_is_not_behind() -> TestResult {
    let mut rig = Rig::new(offered);
    rig.tools.set_mode("log", ToolWindowMode::Window)?;
    rig.flush();
    let primary = rig.ui.primary_window();
    let mut window = None;
    for request in rig.ui.take_presentation_requests()? {
        if let PresentationAction::Detach { view, options } = request.action() {
            let prepared = rig.ui.prepare_detach(view, options.clone())?;
            let committed = rig.ui.commit_detach(prepared)?;
            request.complete(PresentationStatus::Presented(committed.clone()))?;
            window = Some(committed);
        }
    }
    let window = window.ok_or("no detach was requested")?;
    let log = rig.find("log");
    let [options, button, hide] = ["options", "maximize", "hide"].map(|key| rig.header_part(key));
    rig.ui.select_window(&window)?;
    rig.flush();
    assert!(!rig.shown("maximize-button"));
    // It leaves no gap between its neighbors.
    let left = rig.ui.bounds(&options)?.ok_or("no options")?;
    let right = rig.ui.bounds(&hide)?.ok_or("no hide button")?;
    let gap = rig
        .ui
        .theme()
        .metrics(Density::default())?
        .metric(MetricRole::IconGap);
    assert_eq!(left.x() + left.width() + gap, right.x());
    assert!(!rig.ui.can_focus(&button)?);

    // It cannot be maximized, and is not hidden behind another that is.
    rig.ui.select_window(&primary)?;
    rig.flush();
    assert!(!rig.tools.set_maximized("log", true)?);
    assert!(rig.tools.set_maximized("files", true)?);
    rig.flush();
    assert!(!rig.shown("editor"));
    assert!(rig.ui.take_presentation_requests()?.is_empty());
    rig.ui.select_window(&window)?;
    rig.flush();
    assert!(rig.shown("filter") && rig.ui.bounds(&log)?.is_some());
    Ok(())
}

/// A narrow header gives the maximize button up last, and what it gave up
/// before that does not come back.
#[test]
fn a_narrow_header_gives_up_the_button_before_the_hide_button() {
    let fixed = |window: ToolWindow| {
        let window = window.movable(false).reorderable(false).overlayable(false);
        window.floatable(false).detachable(false)
    };
    let all = ["icon options maximize", "options maximize", "maximize", ""];
    let without_menu = ["icon maximize", "maximize", ""];
    assert_eq!(narrowed(|window| window), all);
    assert_eq!(narrowed(fixed), without_menu);
}
/// What the header shows as its panel narrows.
fn narrowed(change: impl Fn(ToolWindow) -> ToolWindow) -> Vec<String> {
    let mut rig = Rig::new(|window| window);
    let mut seen = Vec::new();
    for extent in (64..200).rev().step_by(2) {
        let log = change(log_window(&rig.draft)).edge(ToolEdge::Right);
        let layout = rig.layout(offered(log).extent(Length::from(extent)));
        rig.describe(layout);
        let mut components = rig.ui.inspect().components.into_iter();
        let mut details = components.find(|c| c.key == "log").unwrap().details;
        let Some(InspectValue::Text(parts)) = details.properties.remove("header") else {
            panic!("no header parts");
        };
        let hide = rig.ui.bounds(&rig.header_part("hide")).unwrap().unwrap();
        assert!(hide.x() >= rig.bounds("log").x(), "{extent}: {parts}");
        if seen.last() != Some(&parts) {
            seen.push(parts);
        }
    }
    seen
}

/// A tool window on its way to its own native window gets there although another
/// one is maximized.
#[test]
fn maximizing_does_not_stop_another_from_getting_its_own_window() -> TestResult {
    let present = |ui: &mut Runtime| -> Result<usize, Box<dyn std::error::Error>> {
        let requests = ui.take_presentation_requests()?;
        let count = requests.len();
        for request in requests {
            if let PresentationAction::Detach { view, options } = request.action() {
                let prepared = ui.prepare_detach(view, options.clone())?;
                let committed = ui.commit_detach(prepared)?;
                request.complete(PresentationStatus::Presented(committed))?;
            }
        }
        Ok(count)
    };
    let apart = |rig: &Rig, key: &str| rig.tools.mode(key).unwrap() == ToolWindowMode::Window;

    // Asked for before the host opened the window.
    let mut rig = Rig::new(offered);
    rig.tools.set_mode("files", ToolWindowMode::Window)?;
    rig.flush();
    rig.maximize();
    assert_eq!(present(&mut rig.ui)?, 1);
    rig.flush();
    assert!(rig.is_maximized() && apart(&rig, "files"));

    // Until the window opens its frame shows over the maximized one, unless it
    // is collapsed again.
    let mut rig = Rig::new(|window| offered(window).mode(ToolWindowMode::Floating));
    rig.tools.set_mode("files", ToolWindowMode::Window)?;
    rig.flush();
    rig.click("maximize-button");
    assert!(rig.is_maximized() && rig.shown("files-body"));
    let at = rig.bounds("files-body").center();
    support::click_at(&mut rig.ui, at);
    rig.flush();
    assert_eq!(rig.focused().as_deref(), Some("files-body"));
    rig.tools.collapse("files")?;
    rig.flush();
    assert!(rig.is_maximized() && !rig.shown("files-body"));

    // Described while another one is maximized.
    let mut rig = Rig::new(offered);
    rig.maximize();
    let layout = rig.layout(offered(log_window(&rig.draft)));
    let added = ToolWindow::new("added", "Added", button("added-body"));
    rig.describe(layout.window(added.mode(ToolWindowMode::Window).expanded(true)));
    assert_eq!(present(&mut rig.ui)?, 1);
    rig.flush();
    assert!(rig.is_maximized() && apart(&rig, "added"));
    Ok(())
}

/// Live widgets behind it drain nothing and start over, as in a tool window that
/// was collapsed; inside it they go on.
#[test]
fn live_data_goes_on_inside_and_rests_behind() -> TestResult {
    let mut ui = support::noto_runtime();
    ui.set_viewport(Viewport::new(VIEW[0], VIEW[1], 1.0)?)?;
    let config = || Ok::<_, RuntimeError>(SeriesConfig::new(Capacity::new(64)?));
    let (mut behind, behind_data) = series_bridge::<f32>(config()?);
    let (mut inside, inside_data) = series_bridge::<f32>(config()?);
    let spec = ParameterSpec::new("Signal", -1.0, 1.0, 0.0)?;
    let trace = |consumer, key: &str| {
        let source = ui.series_source(consumer, Delivery::Polled);
        Trace::new(source, spec.clone()).key(key)
    };
    let tools = ToolWindowController::new();
    let log = ToolWindow::new("log", "Log", trace(inside_data, "inside"));
    let layout = ToolWindowLayout::new(trace(behind_data, "behind"))
        .window(log.edge(ToolEdge::Bottom).expanded(true))
        .controller(&tools);
    ui.mount_tree(layout.key("frame"))?;
    let mut tick = 0;
    let mut run = |ui: &mut Runtime, frames: u64| {
        for _ in 0..frames {
            tick += 1;
            for endpoint in [&mut behind, &mut inside] {
                let _ = endpoint.publish(0.5, Timestamp::new(tick));
            }
            ui.flush(Duration::from_millis(20 * tick)).unwrap();
        }
    };
    let points = |ui: &Runtime, key: &str| {
        let component = ui.inspect().components.into_iter().find(|c| c.key == key);
        match component.unwrap().details.properties.remove("points") {
            Some(InspectValue::Number(points)) => points,
            other => panic!("{key} has {other:?} points"),
        }
    };
    run(&mut ui, 20);
    let before = [points(&ui, "behind"), points(&ui, "inside")];
    tools.set_maximized("log", true)?;
    run(&mut ui, 20);
    assert_eq!(points(&ui, "behind"), before[0]);
    assert_eq!(points(&ui, "inside"), before[1] + 20.0);
    tools.set_maximized("log", false)?;
    run(&mut ui, 6);
    assert!(points(&ui, "behind") < before[0], "it starts over");
    assert_eq!(points(&ui, "inside"), before[1] + 26.0);
    Ok(())
}

/// An overlay hides when focus leaves it, but not for having been maximized: a
/// command outside the layout, where focus then is, brings it back too.
#[test]
fn an_overlay_returns_as_an_overlay_wherever_focus_is() {
    let mut rig = Rig::new(|window| offered(window).overlay(true));
    rig.ui.focus(&rig.find("filter")).unwrap();
    rig.flush();
    let before = rig.bounds("log");
    rig.click("maximize-button");
    rig.ui.clear_focus();
    rig.flush();
    assert!(rig.is_maximized());
    rig.restore();
    rig.flush();
    assert!(rig.tools.is_expanded("log").unwrap());
    assert_eq!(rig.bounds("log"), before);

    // From here on it is an overlay like any other.
    for key in ["filter", "main"] {
        rig.ui.focus(&rig.find(key)).unwrap();
        rig.flush();
    }
    assert!(!rig.tools.is_expanded("log").unwrap());
}
