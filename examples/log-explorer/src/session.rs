//! The headless session: loads a generated log, then scrolls, sorts,
//! filters, searches, copies, follows a live tail and asks for an inspection
//! snapshot from another thread, reporting mounted counts and flush times and
//! checking that the counts stay bounded.
use crate::app::{self, Explorer, Kind};
use crate::model::{self, Level, LineId, MALFORMED_EVERY};
use pert_ui::prelude::*;
use pert_ui::testing::*;
use pert_ui::{
    Capacity, Clipboard, ClipboardError, ContentQuery, ListFollow, ProgressStatus, SortDirection,
    TableSort, TextCommand, ValidationCode,
};
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// More than a screenful of every collection, far fewer than the lines.
const BOUNDED: usize = 3_000;

#[derive(Clone, Default)]
struct Memory(Rc<RefCell<String>>);
impl Clipboard for Memory {
    fn read_text(&mut self) -> std::result::Result<String, ClipboardError> {
        Ok(self.0.borrow().clone())
    }
    fn write_text(&mut self, text: &str) -> std::result::Result<(), ClipboardError> {
        *self.0.borrow_mut() = text.to_owned();
        Ok(())
    }
}

struct Session {
    ui: Runtime,
    root: WidgetId,
    explorer: Rc<Explorer>,
}
impl Session {
    /// The test driver over the session's runtime: each action settles with
    /// one flush.
    fn driver(&mut self) -> Driver<'_> {
        Driver::new(&mut self.ui)
    }
    /// One settle, a flush 16 ms later, and how long it took.
    fn settle(&mut self) -> Result<Duration> {
        let start = Instant::now();
        self.driver().settle()?;
        Ok(start.elapsed())
    }
    fn mounted(&self) -> usize {
        self.ui.inspect().components.len()
    }
    fn bounded(&self, when: &str) -> Result {
        let mounted = self.mounted();
        println!("{when:<34} {mounted:>6} components mounted");
        if mounted > BOUNDED {
            return Err(format!("{when}: {mounted} components mounted").into());
        }
        Ok(())
    }
    fn widget(&self, key: &str) -> Result<WidgetId> {
        Ok(self
            .ui
            .find_descendant(&self.root, key)?
            .ok_or_else(|| format!("no {key}"))?)
    }
}

fn report(what: &str, took: Duration) {
    println!("{what:<34} {took:>10.2?}");
}

/// Every stored line has its own identity.
fn unique(explorer: &Explorer) -> Result {
    let store = explorer.store.borrow();
    let ids: std::collections::HashSet<_> = store.entries.iter().map(|entry| entry.id).collect();
    if ids.len() != store.entries.len() {
        return Err("two stored lines share an identity".into());
    }
    Ok(())
}

pub fn run(path: PathBuf, lines: u64) -> Result {
    // Malformed timestamps are skipped, not stored.
    for line in [
        "abcdefghijT99:99:99.999 INFO db message",
        "2026-02-30T12:00:00.000 INFO db message",
        "2026-10-19T24:00:00.000 INFO db message",
        "2026-10-19T12:60:00.000 INFO db message",
        "2026-10-19T12:00:00.00x INFO db message",
    ] {
        if model::parse(LineId(0), line).is_some() {
            return Err(format!("{line:?} was accepted").into());
        }
    }
    if model::parse(LineId(0), "2024-02-29T23:59:59.999 INFO db leap day").is_none() {
        return Err("a valid timestamp was refused".into());
    }
    let mut ui = Runtime::with_fonts(
        pert_ui::FontSource::fixed(
            pert_ui::FontData::from_static(pert_ui_noto::SANS),
            pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    );
    ui.set_viewport(Viewport::new(1400.0, 900.0, 1.0)?)?;
    let clipboard = Memory::default();
    ui.set_clipboard(clipboard.clone())?;
    let (explorer, root) = app::build(&mut ui, path.clone())?;
    let mut s = Session {
        ui,
        root,
        explorer: explorer.clone(),
    };

    // Loading: flush until the worker reports the end.
    let start = Instant::now();
    let (mut flushes, mut worst) = (0, Duration::ZERO);
    while s.explorer.progress.get()? != ProgressStatus::Succeeded {
        if matches!(s.explorer.progress.get()?, ProgressStatus::Failed(_)) {
            return Err(s.explorer.status.get()?.into());
        }
        worst = worst.max(s.settle()?);
        flushes += 1;
        if start.elapsed() > Duration::from_secs(300) {
            return Err("loading timed out".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let stored = explorer.store.borrow().entries.len() as u64;
    println!(
        "loaded {stored} lines ({} malformed skipped) in {:.2?}, {flushes} flushes, worst {worst:.2?}",
        explorer.skipped.get(),
        start.elapsed()
    );
    if stored + explorer.skipped.get() != lines || explorer.skipped.get() != lines / MALFORMED_EVERY
    {
        return Err("every line is either stored or counted as skipped".into());
    }
    s.settle()?;
    s.bounded("after loading")?;

    // Scrolling the main table with the wheel.
    let table = s.widget("table")?;
    let bounds = s.ui.bounds(&table)?.ok_or("table laid out")?;
    let over = bounds.center();
    let start = Instant::now();
    for _ in 0..100 {
        let wheel = PointerKind::Scroll(Point::new(0.0, 120.0)?);
        s.driver().pointer(over, wheel)?;
    }
    report("100 wheel steps, each", start.elapsed() / 100);
    s.bounded("while scrolled")?;

    // Sorting one table leaves the other alone.
    let errors_first = explorer.errors.last_key(&explorer.store.borrow());
    let start = Instant::now();
    explorer.sort(
        Kind::All,
        Some(TableSort {
            column: "message".into(),
            direction: SortDirection::Ascending,
        }),
    )?;
    s.settle()?;
    report("sort by message", start.elapsed());
    if explorer.errors.last_key(&explorer.store.borrow()) != errors_first {
        return Err("sorting the main table reordered Errors".into());
    }

    // The filter field, debounced.
    explorer.query.set("timeout retry".to_owned())?;
    let start = Instant::now();
    for _ in 0..20 {
        s.settle()?;
    }
    let counts = explorer.all.controller.filter_counts().get()?;
    report("filter 'timeout retry' (20 flushes)", start.elapsed());
    println!("  {counts:?}");
    explorer.query.set(String::new())?;
    s.settle()?;
    for _ in 0..20 {
        s.settle()?;
    }

    // The level filter.
    let start = Instant::now();
    explorer.levels.set(vec![Level::Error])?;
    explorer.publish()?;
    s.settle()?;
    report("errors-only level filter", start.elapsed());
    if explorer.all.shown() != explorer.errors.shown() {
        return Err("errors only shows the Errors view's lines".into());
    }
    explorer.levels.set(Level::ALL.to_vec())?;
    explorer.publish()?;
    s.settle()?;

    // A click on a row selects it and shows it in the detail pane; Copy
    // lines copies the focused table's selection.
    let row = Point::new(bounds.x() + 200.0, bounds.y() + 22.0 + 2.5 * 22.0)?;
    s.driver().click_at(row)?;
    s.driver().chord(KeyChord::primary('c'), KeyCode::KeyC)?;
    let copied = clipboard.0.borrow().clone();
    if copied.lines().count() != 1 || !explorer.status.get()?.starts_with("Copied 1") {
        return Err(format!("copy lines copied {copied:?}").into());
    }
    println!("copy lines: {copied:?}");

    // The detail pane shows the clicked line, and its text can be copied.
    let detail = s.widget("detail")?;
    let detail =
        s.ui.find_descendant(&detail, "text")?
            .ok_or("no detail text")?;
    s.ui.text_command(&detail, TextCommand::SelectAll)?;
    s.ui.text_command(&detail, TextCommand::Copy)?;
    let described = clipboard.0.borrow().clone();
    if !described.starts_with("Line ") || !copied.ends_with(described.lines().last().unwrap_or("-"))
    {
        return Err(format!("the detail pane shows the clicked line: {described:?}").into());
    }

    // The tree: select a source, which filters the main table.
    let sources = s.widget("sources")?;
    s.ui.focus(&sources)?;
    s.settle()?;
    let start = Instant::now();
    for code in [KeyCode::ArrowDown, KeyCode::ArrowRight] {
        s.driver().key(code)?;
    }
    report("tree: select and expand a source", start.elapsed());
    let source = explorer.source.get()?.ok_or("a source is selected")?;
    println!("  source {source}: {}", explorer.shown.get()?);
    s.bounded("with an expanded source")?;

    // Content search, stepped within its budget.
    let start = Instant::now();
    let mut search = s.ui.content_search(ContentQuery::new("timeout")?);
    let (mut steps, mut hits) = (0, 0);
    loop {
        let step = search.step(&s.ui)?;
        steps += 1;
        hits += step.hits.len();
        if step.done {
            break;
        }
    }
    report("content search 'timeout'", start.elapsed());
    println!("  {steps} steps, {hits} hits");
    if hits == 0 {
        return Err("content search finds lines".into());
    }

    // Follow the filtered table as the live tail grows.
    explorer.tail_interval.set(None);
    explorer.query.set("timeout".to_owned())?;
    for _ in 0..20 {
        s.settle()?;
    }
    explorer.follow.set(true)?;
    explorer.all.controller.set_follow_end(true)?;
    explorer.set_tail(true)?;
    let before = explorer.store.borrow().entries.len();
    let start = Instant::now();
    let mut worst = Duration::ZERO;
    while start.elapsed() < Duration::from_secs(2) {
        worst = worst.max(s.settle()?);
        let grew = explorer.store.borrow().entries.len() > before;
        let mounted = explorer
            .all
            .controller
            .scroll_position()
            .get()?
            .is_some_and(|p| p.at_end() && p.follow == ListFollow::Following);
        if grew && mounted {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    explorer.set_tail(false)?;
    s.settle()?;
    let after = explorer.store.borrow().entries.len();
    let followed = explorer.all.controller.scroll_position().get()?;
    println!(
        "tail: {} lines in {:.2?}, worst flush {worst:.2?}, follow {followed:?}",
        after - before,
        start.elapsed(),
    );
    if after == before || !followed.is_some_and(|p| p.at_end() && p.follow == ListFollow::Following)
    {
        return Err("following reveals the last matching row".into());
    }
    explorer.query.set(String::new())?;
    for _ in 0..20 {
        s.settle()?;
    }
    s.bounded("after following")?;
    let position = explorer.all.controller.scroll_position();
    if position.get()?.is_some_and(|p| p.maximum > 0.) {
        s.driver()
            .pointer(over, PointerKind::Scroll(Point::new(0., -120.)?))?;
        s.settle()?;
        if !position
            .get()?
            .is_some_and(|p| p.follow == ListFollow::Paused)
        {
            return Err("scrolling up pauses the view".into());
        }
        // The worker keeps delivering even while the sorted view is paused.
        let before = explorer.store.borrow().entries.len();
        explorer.set_tail(true)?;
        let start = Instant::now();
        while explorer.store.borrow().entries.len() == before
            && start.elapsed() < Duration::from_secs(2)
        {
            s.settle()?;
            std::thread::sleep(Duration::from_millis(5));
        }
        explorer.set_tail(false)?;
        s.settle()?;
        if explorer.store.borrow().entries.len() == before
            || !position
                .get()?
                .is_some_and(|p| p.follow == ListFollow::Paused && !p.at_end())
        {
            return Err("new lines arrive without resuming the paused table".into());
        }
        let resume = s.widget("resume")?;
        let point = s.ui.bounds(&resume)?.ok_or("resume laid out")?.center();
        s.driver().click_at(point)?;
        s.settle()?;
        if !position
            .get()?
            .is_some_and(|p| p.at_end() && p.follow == ListFollow::Following)
        {
            return Err("Resume returns to the displayed end".into());
        }
    }

    // A tail the UI does not drain fills the mailbox: the lines it could not
    // deliver, and those still queued when it stops, are reported as lost.
    explorer.tail_interval.set(Some(Duration::from_millis(10)));
    let lost_before = explorer.lost.load(std::sync::atomic::Ordering::Acquire);
    explorer.set_tail(true)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5)
        && explorer.lost.load(std::sync::atomic::Ordering::Acquire) == lost_before
    {
        std::thread::sleep(Duration::from_millis(5));
    }
    explorer.set_tail(false)?;
    s.settle()?;
    let lost = explorer.lost.load(std::sync::atomic::Ordering::Acquire);
    println!(
        "undrained tail: {lost} lines lost; {}",
        explorer.status.get()?
    );
    if lost == lost_before || !explorer.status.get()?.contains("lost") {
        return Err("a full mailbox loses lines and says so".into());
    }
    unique(&explorer)?;

    // Follow turned on while a file loads starts the tail only after it.
    explorer.tail_interval.set(None);
    explorer.load(path.clone())?;
    explorer.follow.set(true)?;
    explorer.all.controller.set_follow_end(true)?;
    explorer.set_tail(true)?;
    let start = Instant::now();
    while s.explorer.progress.get()? != ProgressStatus::Succeeded {
        s.settle()?;
        if start.elapsed() > Duration::from_secs(300) {
            return Err("reloading timed out".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // The single tail batch may arrive in the same flush as Loaded.
    // Compare with the file alone, as measured on the first load.
    let loaded = stored as usize;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2)
        && explorer.store.borrow().entries.len() <= loaded
    {
        s.settle()?;
        std::thread::sleep(Duration::from_millis(5));
    }
    explorer.set_tail(false)?;
    s.settle()?;
    if explorer.store.borrow().entries.len() <= loaded {
        return Err("the tail starts once loading ends".into());
    }
    unique(&explorer)?;
    explorer.follow.set(false)?;
    explorer.all.controller.set_follow_end(false)?;

    // An inspection snapshot asked for from another thread.
    let service = s.ui.inspection_service(Capacity::new(4)?)?;
    let client = service.client();
    let asked = std::thread::spawn(move || -> std::result::Result<usize, String> {
        let pending = client.snapshot().map_err(|error| error.to_string())?;
        let snapshot = pending
            .wait_timeout(Duration::from_secs(10))
            .map_err(|error| error.to_string())?;
        Ok(snapshot.value.components.len())
    });
    let start = Instant::now();
    while !asked.is_finished() && start.elapsed() < Duration::from_secs(10) {
        s.settle()?;
        std::thread::sleep(Duration::from_millis(1));
    }
    // Joined only once it has returned, so a stalled thread fails the session
    // instead of hanging it.
    if !asked.is_finished() {
        return Err("the inspection snapshot timed out".into());
    }
    let components = asked
        .join()
        .map_err(|_| "the inspection thread panicked")??;
    report("inspection snapshot from a thread", start.elapsed());
    println!("  {components} components");

    let unbounded =
        s.ui.validation_report()
            .issues
            .into_iter()
            .filter(|issue| issue.code == ValidationCode::UnboundedCollection)
            .count();
    if unbounded > 0 {
        return Err(format!("{unbounded} unbounded collections reported").into());
    }
    s.ui.shutdown();
    println!("log explorer: headless session passed");
    Ok(())
}
