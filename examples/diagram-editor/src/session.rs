//! The deterministic headless session: drives the editor through pointer
//! and key input, the test driver's keys and shortcuts on the native command
//! path, and checks the document, the selection, the inspector and the files
//! it writes. It also starts the application with `App::headless` and checks
//! its close admission.
use crate::app::{self, DiagramApp};
use crate::editor::Tool;
use crate::model::{Diagram, NodeId};
use pert_ui::prelude::*;
use pert_ui::testing::*;
use pert_ui::{
    CommandKey, CommandKeyInput, CommandSource, DrawCommand, KeyAction, KeyCode, ViewTransform,
    Viewport,
};
use std::{collections::BTreeSet, path::PathBuf, rc::Rc, time::Duration};

type Outcome = Result<(), Box<dyn std::error::Error>>;

struct Session {
    ui: Runtime,
    app: Rc<DiagramApp>,
    origin: (f32, f32),
}

impl Session {
    /// The test driver over the session's runtime: each action settles with
    /// one flush.
    fn driver(&mut self) -> Driver<'_> {
        Driver::new(&mut self.ui)
    }
    /// One settle, a flush 16 ms later; returns how many components updated.
    fn settle(&mut self) -> Result<usize, Box<dyn std::error::Error>> {
        Ok(self.driver().settle()?.components_updated)
    }
    /// Lets more than a double-click interval pass, so the next press at a
    /// point starts a new click. The runtime's clock moves only with a flush.
    fn pause(&mut self) -> Outcome {
        self.driver().advance(Duration::from_secs(1))?;
        Ok(())
    }
    /// Flushes until `done` holds for the application, for background work.
    fn wait_for(&mut self, what: &str, mut done: impl FnMut(&DiagramApp) -> bool) -> Outcome {
        let app = self.app.clone();
        self.driver()
            .wait_until(Duration::from_secs(5), |_| Ok(done(&app)))
            .map_err(|error| format!("waiting for {what}: {error}").into())
    }
    fn doc(&self) -> Result<Rc<Diagram>, RuntimeError> {
        self.app.editor.diagram()
    }
    fn selected(&self) -> Result<BTreeSet<NodeId>, RuntimeError> {
        Ok(self.app.editor.selected_nodes()?.into_iter().collect())
    }
    /// The nodes whose label a freshly painted frame shows: a label-colored
    /// text run inside the node's own bounds.
    fn labelled(&mut self) -> Result<BTreeSet<NodeId>, Box<dyn std::error::Error>> {
        self.settle()?;
        let ink = crate::canvas::label_ink();
        let runs: Vec<Rect> = self
            .ui
            .paint()?
            .commands()
            .iter()
            .filter_map(|command| match command {
                DrawCommand::DrawMask {
                    rect,
                    paint: pert_ui::Paint::Solid(color),
                    ..
                } if *color == ink => Some(*rect),
                _ => None,
            })
            .collect();
        let mut labelled = BTreeSet::new();
        for node in &self.doc()?.nodes {
            let view = self
                .ui
                .find_descendant(&self.app.canvas, &node.id.key())?
                .ok_or("node view")?;
            let bounds = self.ui.bounds(&view)?.ok_or("node bounds")?;
            if runs.iter().any(|run| bounds.contains(run.center())) {
                labelled.insert(node.id);
            }
        }
        Ok(labelled)
    }
    fn label(&self, id: NodeId) -> Result<String, Box<dyn std::error::Error>> {
        Ok(self.doc()?.node(id).ok_or("node")?.label.clone())
    }
    /// The window point of a diagram point, through the canvas's view.
    fn at(&self, x: f32, y: f32) -> Result<Point, Box<dyn std::error::Error>> {
        let local = self.app.editor.view.get()?.apply(Point::new(x, y)?)?;
        Ok(Point::new(
            self.origin.0 + local.x(),
            self.origin.1 + local.y(),
        )?)
    }
    fn node_point(&self, id: NodeId) -> Result<Point, Box<dyn std::error::Error>> {
        let (x, y) = self.doc()?.node(id).ok_or("node")?.center();
        self.at(x, y)
    }
    fn pointer(&mut self, point: Point, kind: PointerKind) -> Outcome {
        self.driver().pointer(point, kind)?;
        Ok(())
    }
    fn click(&mut self, point: Point) -> Outcome {
        self.pause()?;
        Ok(self.driver().click_at(point)?)
    }
    fn drag(&mut self, from: Point, to: Point) -> Outcome {
        self.pause()?;
        Ok(self.driver().drag(from, to)?)
    }
    /// One key transition through the native path, which routes commands
    /// and held input, for a key held across other input.
    fn send(&mut self, code: KeyCode, action: KeyAction, base: CommandKey) -> Outcome {
        self.ui
            .command_key_input(CommandKeyInput::new(code, action, base))?;
        Ok(())
    }
    /// A shortcut with the platform's primary modifier held, and Shift too
    /// when `shift`.
    fn shortcut(&mut self, letter: char, code: KeyCode, shift: bool) -> Outcome {
        let chord = KeyChord::primary(letter);
        let chord = if shift { chord.shifted() } else { chord };
        self.driver().chord(chord, code)?;
        Ok(())
    }
    fn find(&self, key: &str) -> Result<WidgetId, Box<dyn std::error::Error>> {
        Ok(self
            .ui
            .find_descendant(&self.app.root, key)?
            .ok_or_else(|| format!("no {key}"))?)
    }
    fn assert_clean(&self, when: &str) -> Outcome {
        let issues = self.ui.validation_report().issues;
        if !issues.is_empty() {
            return Err(format!("validation issues {when}: {issues:?}").into());
        }
        Ok(())
    }
}

pub fn run(dir: PathBuf) -> Outcome {
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let mut ui = Runtime::with_fonts(crate::noto_fonts());
    ui.set_viewport(Viewport::new(1200.0, 800.0, 1.0)?)?;
    let app = app::build(&mut ui, dir.clone())?;
    let mut s = Session {
        ui,
        app,
        origin: (0.0, 0.0),
    };
    s.settle()?;
    let [x, y, _, _] =
        s.ui.bounds(&s.app.canvas)?
            .ok_or("canvas laid out")?
            .values();
    s.origin = (x, y);
    s.assert_clean("at start")?;
    assert_eq!((s.doc()?.nodes.len(), s.doc()?.edges.len()), (3, 2));
    assert_eq!(s.settle()?, 0, "nothing updates while nothing happens");
    let (start, decide, finish) = (NodeId(1), NodeId(2), NodeId(3));

    // A click selects a node, in the shared selection the outline shows.
    s.click(s.node_point(start)?)?;
    assert_eq!(s.selected()?, BTreeSet::from([start]));
    assert!(s.app.editor.nodes.is_selected(&start.key())?);

    // Grabbing slightly inside a handle retains that offset. A resize is
    // one edit. Escape during edge scrolling stops the timer and the edit.
    let original = s.doc()?;
    let node = original.node(start).ok_or("start")?;
    for (x, y) in [
        (node.x + node.width, node.y),
        (node.x, node.y + node.height),
    ] {
        s.pointer(s.at(x, y)?, PointerKind::Move)?;
        assert_eq!(s.ui.cursor_icon(), CursorIcon::ResizeAntiDiagonal);
    }
    let corner = s
        .at(node.x + node.width, node.y + node.height)?
        .offset(-2., -2.)?;
    s.drag(corner, corner.offset(14., 8.)?)?;
    assert_eq!(
        s.doc()?.node(start).map(|n| (n.width, n.height)),
        Some((node.width + 14., node.height + 8.))
    );
    s.shortcut('z', KeyCode::KeyZ, false)?;
    assert_eq!(s.doc()?, original);
    s.pause()?;
    let view = s.app.editor.view.get()?;
    let edge = Point::new(s.origin.0 + 2., s.origin.1 + 100.)?;
    s.pointer(
        s.node_point(start)?,
        PointerKind::Press(PointerButton::Primary),
    )?;
    s.pointer(edge, PointerKind::Move)?;
    s.driver().advance(Duration::from_millis(100))?;
    let scrolled = s.app.editor.view.get()?;
    assert!(scrolled.offset().x() > view.offset().x());
    s.driver().key(KeyCode::Escape)?;
    s.pointer(edge, PointerKind::Release(PointerButton::Primary))?;
    s.driver().advance(Duration::from_millis(100))?;
    assert_eq!(s.app.editor.view.get()?, scrolled);
    assert_eq!(s.doc()?, original);
    s.app.editor.view.set(view)?;
    s.settle()?;

    // A captured pointer beyond the document cannot keep panning the view.
    s.pause()?;
    let beyond = Point::new(-2. * crate::model::MAX_COORD, edge.y())?;
    s.pointer(
        s.node_point(start)?,
        PointerKind::Press(PointerButton::Primary),
    )?;
    s.pointer(beyond, PointerKind::Move)?;
    s.driver().advance(Duration::from_millis(100))?;
    assert_eq!(s.app.editor.view.get()?, view);
    s.pointer(beyond, PointerKind::Release(PointerButton::Primary))?;
    assert_eq!(
        s.doc()?.node(start).ok_or("start")?.x,
        -crate::model::MAX_COORD
    );
    s.shortcut('z', KeyCode::KeyZ, false)?;
    assert_eq!(s.doc()?, original);

    // A selection or tool change cannot retarget an active gesture.
    for resize in [false, true] {
        s.pause()?;
        let from = if resize { corner } else { s.node_point(start)? };
        let to = from.offset(24., 14.)?;
        s.pointer(from, PointerKind::Press(PointerButton::Primary))?;
        s.pointer(to, PointerKind::Move)?;
        if resize {
            s.app.editor.tool.set(Tool::Connect)?;
        } else {
            s.app.editor.select([start, finish], [])?;
        }
        s.settle()?;
        s.pointer(to, PointerKind::Release(PointerButton::Primary))?;
        assert_eq!(s.doc()?, original);
        s.app.editor.tool.set(Tool::Select)?;
        s.app.editor.select([start], [])?;
        s.settle()?;
    }

    // A press that saves a label can immediately start another gesture.
    s.ui.focus(&s.app.canvas)?;
    s.driver().key(KeyCode::F2)?;
    s.driver().type_text("Rename before drag")?;
    let other = s.node_point(decide)?;
    s.drag(other, other.offset(10., 0.)?)?;
    assert_eq!(s.label(start)?, "Rename before drag");
    assert_eq!(s.node_point(decide)?, other.offset(10., 0.)?);
    s.shortcut('z', KeyCode::KeyZ, false)?;
    s.shortcut('z', KeyCode::KeyZ, false)?;
    s.click(s.node_point(start)?)?;

    // Alignment changes only the near axis.
    let from = s.node_point(start)?;
    let target = s.node_point(decide)?;
    s.ui.native_modifiers(Modifiers {
        alt: true,
        ..Modifiers::default()
    })?;
    s.drag(from, Point::new(target.x() - 3., from.y() + 50.)?)?;
    s.ui.native_modifiers(Modifiers::default())?;
    assert_eq!(
        s.node_point(start)?,
        Point::new(target.x(), from.y() + 50.)?
    );
    s.shortcut('z', KeyCode::KeyZ, false)?;

    // A drag moves it as one undoable step; Escape cancels another.
    let before = s.doc()?.node(start).cloned().ok_or("start")?;
    let from = s.node_point(start)?;
    s.drag(from, from.offset(40.0, 20.0)?)?;
    let moved = s.doc()?.node(start).cloned().ok_or("start")?;
    assert_eq!((moved.x - before.x, moved.y - before.y), (40.0, 20.0));
    s.pause()?;
    let from = s.node_point(start)?;
    s.pointer(from, PointerKind::Press(PointerButton::Primary))?;
    s.pointer(from.offset(100.0, 0.0)?, PointerKind::Move)?;
    s.driver().key(KeyCode::Escape)?;
    s.pointer(
        from.offset(100.0, 0.0)?,
        PointerKind::Release(PointerButton::Primary),
    )?;
    assert_eq!(s.doc()?.node(start), Some(&moved));
    s.assert_clean("after dragging")?;

    // Undo and redo through their shortcuts.
    s.shortcut('z', KeyCode::KeyZ, false)?;
    assert_eq!(s.doc()?.node(start), Some(&before));
    assert!(!s.app.editor.dirty.get()?, "back at the opened document");
    s.shortcut('z', KeyCode::KeyZ, true)?;
    assert_eq!(s.doc()?.node(start), Some(&moved));

    // Arrow keys nudge the selection.
    s.ui.focus(&s.app.canvas)?;
    s.driver().key(KeyCode::ArrowRight)?;
    assert_eq!(s.doc()?.node(start).map(|node| node.x), Some(moved.x + 1.0));

    // A rubber band around everything selects all three nodes.
    let bounds = s.doc()?.bounds().ok_or("bounds")?;
    let a = s.at(bounds.x() - 10.0, bounds.y() - 10.0)?;
    let b = s.at(
        bounds.x() + bounds.width() + 10.0,
        bounds.y() + bounds.height() + 10.0,
    )?;
    s.drag(a, b)?;
    assert_eq!(s.selected()?, BTreeSet::from([start, decide, finish]));

    s.app.editor.select([start], [])?;
    s.settle()?;
    let context = s.ui.command_context(CommandSource::Programmatic);
    assert_eq!(
        s.ui.invoke_command(&s.app.commands.align_left, context)?,
        pert_ui::CommandOutcome::Disabled
    );
    s.app.editor.select([start, finish], [])?;
    s.settle()?;
    // Alignment is one undoable command. Repeating it adds no undo step.
    let before = s.doc()?;
    for (command, left) in [
        (s.app.commands.align_left.clone(), true),
        (s.app.commands.align_top.clone(), false),
    ] {
        for _ in 0..2 {
            let context = s.ui.command_context(CommandSource::Programmatic);
            assert_eq!(
                s.ui.invoke_command(&command, context)?,
                pert_ui::CommandOutcome::Invoked
            );
            s.settle()?;
        }
        let doc = s.doc()?;
        assert_ne!(before, doc);
        for node in &doc.nodes {
            let old = before.node(node.id).ok_or("selection")?;
            if node.id == decide {
                assert_eq!(node, old);
            } else if left {
                assert_eq!((node.x, node.y), (bounds.x(), old.y));
            } else {
                assert_eq!((node.x, node.y), (old.x, bounds.y()));
            }
        }
        assert_eq!(doc.edges, before.edges);
        s.shortcut('z', KeyCode::KeyZ, false)?;
        assert_eq!(s.doc()?, before);
    }

    // Connecting adds an edge once; a box is added where clicked.
    s.app.editor.tool.set(Tool::Connect)?;
    s.drag(s.node_point(start)?, s.node_point(finish)?)?;
    s.drag(s.node_point(start)?, s.node_point(finish)?)?;
    assert_eq!(s.doc()?.edges.len(), 3, "no duplicate edge");
    s.app.editor.tool.set(Tool::Box)?;
    s.click(s.at(450.0, 450.0)?)?;
    let added = s.doc()?.nodes.last().cloned().ok_or("added")?;
    assert_eq!((added.x, added.y), (390.0, 420.0));
    assert_eq!(s.selected()?, BTreeSet::from([added.id]));
    s.app.editor.tool.set(Tool::Select)?;

    // Delete removes a node with its edges; undo brings both back.
    s.click(s.node_point(decide)?)?;
    s.ui.focus(&s.app.canvas)?;
    s.driver().key(KeyCode::Delete)?;
    assert!(s.doc()?.node(decide).is_none());
    assert_eq!(s.doc()?.edges.len(), 1);
    s.shortcut('z', KeyCode::KeyZ, false)?;
    assert_eq!(s.doc()?.edges.len(), 3);

    // The inspector: a label draft is one step on Enter, and it survives a
    // change to another node meanwhile.
    s.click(s.node_point(finish)?)?;
    let field = s.find("label-input")?;
    s.ui.focus(&field)?;
    s.driver().key(KeyCode::End)?;
    s.driver().type_text(" line")?;
    let editor = s.app.editor.clone();
    editor.commit("Move", |doc| doc.move_by(&[start], 0.0, 5.0))?;
    s.settle()?;
    assert_eq!(s.label(finish)?, "Finish", "a draft is not committed");
    s.driver().key(KeyCode::Enter)?;
    assert_eq!(
        s.label(finish)?,
        "Finish line",
        "the draft survived the move"
    );

    // A draft belongs to the node it was typed for: duplicating the node,
    // which selects the copy, discards it instead of saving it to the copy.
    s.ui.focus(&s.find("label-input")?)?;
    s.driver().key(KeyCode::End)?;
    s.driver().type_text(" draft")?;
    s.shortcut('d', KeyCode::KeyD, false)?;
    let copy = s.doc()?.nodes.last().map(|node| node.id).ok_or("copy")?;
    assert_ne!(copy, finish);
    assert_eq!(s.selected()?, BTreeSet::from([copy]));
    assert_eq!(s.label(finish)?, "Finish line");
    assert_eq!(s.label(copy)?, "Finish line");
    s.driver().key(KeyCode::Enter)?;
    assert_eq!(s.label(copy)?, "Finish line", "no draft reached the copy");
    s.shortcut('z', KeyCode::KeyZ, false)?;
    assert!(s.doc()?.node(copy).is_none());

    // The inspector counts a label's length as the file format does: 101
    // letters with combining accents are 202 characters, too many to store.
    s.click(s.node_point(finish)?)?;
    s.ui.focus(&s.find("label-input")?)?;
    s.shortcut('a', KeyCode::KeyA, false)?;
    s.driver().type_text(&"e\u{301}".repeat(101))?;
    s.driver().key(KeyCode::Enter)?;
    assert_eq!(
        s.label(finish)?,
        "Finish line",
        "refused, kept for correction"
    );
    let form = s.app.editor.inspector.form.clone();
    let kept = || form.summary().get();
    assert_eq!(kept()?.modified(), 1, "the inspector counts the kept draft");
    s.driver().key(KeyCode::Escape)?;
    assert_eq!(kept()?.modified(), 0);
    s.ui.focus(&s.app.canvas)?;

    // The outline shares the selection: a click on its first row selects
    // that node on the canvas, and the inspector follows.
    let outline = s.find("outline-list")?;
    let row =
        s.ui.find_descendant(&outline, &start.key())?
            .ok_or("outline row")?;
    s.driver().click(&row)?;
    assert_eq!(s.selected()?, BTreeSet::from([start]));
    assert!(matches!(
        s.app.editor.inspector.shown.get()?,
        crate::editor::Shown::One { node, .. } if node == start
    ));
    s.click(s.node_point(finish)?)?;

    // Renaming in place: F2 opens the editor with the label selected. The
    // renamed node leaves its label to the editor, so the two never overlap.
    let every: BTreeSet<NodeId> = s.doc()?.nodes.iter().map(|node| node.id).collect();
    let except =
        |id: NodeId| -> BTreeSet<NodeId> { every.iter().copied().filter(|&n| n != id).collect() };
    assert_eq!(s.labelled()?, every, "every node shows its label");
    s.ui.focus(&s.app.canvas)?;
    s.driver().key(KeyCode::F2)?;
    let rename =
        s.ui.find_descendant(&s.app.canvas, "rename")?
            .ok_or("rename editor")?;
    assert_eq!(s.ui.focused(), Some(rename));
    assert_eq!(
        s.labelled()?,
        except(finish),
        "only the renamed node leaves its label to the editor"
    );
    s.driver().type_text("Done")?;
    s.driver().key(KeyCode::Enter)?;
    assert_eq!(
        s.label(finish)?,
        "Done",
        "typing replaced the selected label"
    );
    assert_eq!(s.ui.focused().as_ref(), Some(&s.app.canvas));
    assert_eq!(s.labelled()?, every, "committing restores the label");
    s.driver().key(KeyCode::F2)?;
    s.driver().type_text("Discarded")?;
    s.driver().key(KeyCode::Escape)?;
    assert_eq!(s.label(finish)?, "Done");
    assert_eq!(s.labelled()?, every, "cancelling restores the label");
    // A double click on a node opens it too, here while another node is
    // renamed: the first node gets its label back.
    s.driver().key(KeyCode::F2)?;
    assert_eq!(s.labelled()?, except(finish));
    let point = s.node_point(start)?;
    s.click(point)?;
    s.pointer(point, PointerKind::Press(PointerButton::Primary))?;
    s.pointer(point, PointerKind::Release(PointerButton::Primary))?;
    assert_eq!(
        s.ui.focused(),
        s.ui.find_descendant(&s.app.canvas, "rename")?
    );
    assert_eq!(
        s.labelled()?,
        except(start),
        "renaming another node restores the first one's label"
    );
    s.driver().key(KeyCode::Escape)?;
    // The editor is named for inspection.
    s.ui.focus(&s.app.canvas)?;
    s.driver().key(KeyCode::F2)?;
    let named = s.ui.inspect().components.into_iter().any(|component| {
        component.key == "rename"
            && component
                .details
                .semantics
                .is_some_and(|semantics| semantics.name.as_deref() == Some("Node name"))
    });
    assert!(named, "the rename editor has a name");
    // A label too long for the file format is refused and stays open.
    s.driver()
        .type_text(&"x".repeat(crate::model::MAX_LABEL + 1))?;
    s.driver().key(KeyCode::Enter)?;
    assert_eq!(
        s.ui.focused(),
        s.ui.find_descendant(&s.app.canvas, "rename")?
    );
    assert!(
        s.app
            .editor
            .status
            .get()?
            .starts_with("A label has at most")
    );
    s.driver().key(KeyCode::Escape)?;
    assert_eq!(s.label(start)?, "Start");
    // Hiding the canvas ends a rename without saving it.
    s.driver().key(KeyCode::F2)?;
    s.driver().type_text("Hidden")?;
    s.ui.set_visible(&s.app.canvas, false)?;
    s.settle()?;
    s.ui.set_visible(&s.app.canvas, true)?;
    s.settle()?;
    assert_eq!(s.label(start)?, "Start");
    assert_eq!(
        s.labelled()?,
        every,
        "a rename ended by hiding restores the label"
    );
    let rename =
        s.ui.find_descendant(&s.app.canvas, "rename")?
            .ok_or("rename")?;
    assert_ne!(s.ui.focused(), Some(rename.clone()));
    // Replacing the document ends a rename: its draft never reaches the
    // new document's node of the same identity.
    s.ui.focus(&s.app.canvas)?;
    s.driver().key(KeyCode::F2)?;
    s.driver().type_text("Old document")?;
    let current = (*s.doc()?).clone();
    s.app.editor.replace(current, None)?;
    s.settle()?;
    assert_ne!(s.ui.focused(), Some(rename));
    s.driver().key(KeyCode::Enter)?;
    assert_eq!(s.label(start)?, "Start");
    s.assert_clean("after renaming")?;

    // A fill picked in the inspector's picker is one undoable step.
    s.click(s.node_point(finish)?)?;
    let fill = s.doc()?.node(finish).ok_or("finish")?.fill;
    let swatch = s.find("swatch")?;
    s.ui.focus(&swatch)?;
    s.driver().key(KeyCode::Enter)?;
    let hue = s.find("hue")?;
    s.ui.focus(&hue)?;
    s.driver().key(KeyCode::ArrowRight)?;
    let picked = s.doc()?.node(finish).ok_or("finish")?.fill;
    assert_ne!(picked, fill);
    assert_eq!(s.app.editor.inspector.fill.get()?, picked);
    s.driver().key(KeyCode::Escape)?;
    s.shortcut('z', KeyCode::KeyZ, false)?;
    assert_eq!(s.doc()?.node(finish).ok_or("finish")?.fill, fill);

    // Space pans while the canvas has focus, and only then.
    s.ui.focus(&s.app.canvas)?;
    let view = s.app.editor.view.get()?;
    s.send(
        KeyCode::Space,
        KeyAction::Press,
        CommandKey::Named(KeyCode::Space),
    )?;
    let from = s.at(500.0, 500.0)?;
    s.drag(from, from.offset(30.0, 0.0)?)?;
    s.send(
        KeyCode::Space,
        KeyAction::Release,
        CommandKey::Named(KeyCode::Space),
    )?;
    let panned = s.app.editor.view.get()?;
    let moved = panned.offset().x() - view.offset().x();
    assert!((moved - 30.0).abs() < 0.01, "{moved}");
    let fit = s.find("fit")?;
    s.ui.focus(&fit)?;
    s.send(
        KeyCode::Space,
        KeyAction::Press,
        CommandKey::Named(KeyCode::Space),
    )?;
    assert!(
        !s.app.shared.space.get(),
        "Space stays with the focused button"
    );
    s.send(
        KeyCode::Space,
        KeyAction::Release,
        CommandKey::Named(KeyCode::Space),
    )?;
    s.settle()?;

    // Space pressed the focused Fit button instead.
    assert_ne!(s.app.editor.view.get()?, panned);
    // A middle-button pan ends only with the middle button's release.
    let panned = s.app.editor.view.get()?;
    let from = s.at(500.0, 500.0)?;
    s.pause()?;
    s.pointer(from, PointerKind::Press(PointerButton::Middle))?;
    s.pointer(from.offset(10.0, 0.0)?, PointerKind::Move)?;
    s.pointer(
        from.offset(10.0, 0.0)?,
        PointerKind::Release(PointerButton::Primary),
    )?;
    s.pointer(from.offset(20.0, 0.0)?, PointerKind::Move)?;
    s.pointer(
        from.offset(20.0, 0.0)?,
        PointerKind::Release(PointerButton::Middle),
    )?;
    let moved = s.app.editor.view.get()?.offset().x() - panned.offset().x();
    assert!((moved - 20.0).abs() < 0.01, "{moved}");

    // Ctrl+wheel zooms at the pointer; zoom to fit frames everything.
    let point = s.node_point(start)?;
    let scale = s.app.editor.view.get()?.scale().get();
    // The modifier is held across other input, so it is pressed by hand and
    // reported with `native_modifiers`, as the native host does.
    let primary = KeyCode::primary();
    s.send(primary, KeyAction::Press, CommandKey::Named(primary))?;
    s.ui.native_modifiers(Modifiers::PRIMARY)?;
    s.pointer(point, PointerKind::Scroll(Point::new(0.0, -1.0)?))?;
    s.send(primary, KeyAction::Release, CommandKey::Named(primary))?;
    s.ui.native_modifiers(Modifiers::default())?;
    assert!(s.app.editor.view.get()?.scale().get() > scale);
    let after = s.node_point(start)?;
    assert!((after.x() - point.x()).abs() < 0.5 && (after.y() - point.y()).abs() < 0.5);
    let context = s.ui.command_context(CommandSource::Programmatic);
    s.ui.invoke_command(&s.app.commands.zoom_fit, context)?;
    s.settle()?;
    assert_ne!(s.app.editor.view.get()?, ViewTransform::IDENTITY);
    s.assert_clean("after panning and zooming")?;

    // Save through the dialog's own button, then open the file again.
    let context = s.ui.command_context(CommandSource::Programmatic);
    s.ui.invoke_command(&s.app.commands.save_as, context)?;
    s.settle()?;
    s.app.files.save_name.set("probe.txt".to_owned())?;
    s.settle()?;
    let content = s.find("save-content")?;
    let button =
        s.ui.find_descendant(&content, "save")?
            .ok_or("save button")?;
    s.driver().click(&button)?;
    s.wait_for("the save", |app| !app.editor.dirty.get().unwrap_or(true))?;
    let path = dir.join("probe.txt");
    let saved = s.doc()?;
    assert_eq!(Diagram::decode(&std::fs::read_to_string(&path)?)?, *saved);
    s.app.editor.replace(Diagram::default(), None)?;
    let files = s.app.files.clone();
    files.open_path(&mut s.ui, path.clone())?;
    s.wait_for("the open", |app| {
        app.editor.diagram().is_ok_and(|doc| *doc == *saved)
    })?;
    assert_eq!(s.app.editor.path.get()?, Some(path));
    // A damaged file is reported and changes nothing.
    let damaged = dir.join("damaged.txt");
    std::fs::write(&damaged, "diagram 1\nnode 1 box 0 0 1 1 #ffffff tiny\n")?;
    files.open_path(&mut s.ui, damaged)?;
    s.wait_for("the refusal", |app| {
        app.editor
            .status
            .get()
            .is_ok_and(|status| status.starts_with("Open failed"))
    })?;
    assert_eq!(*s.doc()?, *saved);
    assert!(Diagram::decode("diagram 2\n").is_err());
    assert!(Diagram::decode("diagram 1\nnode 1 box NaN 0 50 50 #ffffff x\n").is_err());
    assert!(Diagram::decode("diagram 1\nedge 1 2 3\n").is_err());
    assert!(Diagram::decode("diagram 1\nnext 18446744073709551615\n").is_err());
    // Labels round-trip whatever backslashes and line breaks they hold.
    let mut tricky = Diagram::default();
    for label in ["a\\nb", "a\nb", "\\", "\\\n\\n", "end\\"] {
        tricky.add_node(crate::model::NodeShape::Box, 0.0, 0.0, label);
    }
    assert_eq!(Diagram::decode(&tricky.encode())?, tricky);

    // An open the user overtook does not replace their work: the file is
    // read, but an edit made meanwhile wins.
    let reopened = dir.join("probe.txt");
    files.open_path(&mut s.ui, reopened)?;
    let edited = s.app.editor.clone();
    edited.commit("Move", |doc| doc.move_by(&[start], 1.0, 0.0))?;
    s.wait_for("the overtaken open", |app| {
        app.editor
            .status
            .get()
            .is_ok_and(|status| status.starts_with("Did not open"))
    })?;
    assert_ne!(*s.doc()?, *saved);
    s.shortcut('z', KeyCode::KeyZ, false)?;

    // Export renders the document by itself.
    {
        let png = app::export_png(&*s.doc()?)?;
        assert!(png.starts_with(b"\x89PNG"));
        std::fs::write(dir.join("export.png"), png)?;
    }

    // The layout round-trips.
    s.app.files.save_layout(&s.ui)?;
    files.restore_layout(&mut s.ui)?;
    assert_eq!(s.app.editor.status.get()?, "Layout restored");
    s.settle()?;

    s.assert_clean("at the end")?;
    assert_eq!(s.settle()?, 0, "nothing updates while nothing happens");
    s.ui.shutdown();
    let cleanup = s.ui.take_shutdown_errors();
    assert!(cleanup.is_empty(), "{cleanup:?}");
    close_admission(dir.join("close"))?;
    let _ = std::fs::remove_dir_all(&dir);
    println!("diagram editor: headless session passed");
    Ok(())
}

/// Whether the editor `id` shows a draft it refuses.
fn refused(ui: &mut Runtime, id: &WidgetId) -> Result<bool, Box<dyn std::error::Error>> {
    Ok(Driver::new(ui).semantics(id)?.invalid)
}

/// Close admission, as the window runs it: the application started with
/// `App::headless` in a folder of its own, and each close request through
/// `HeadlessApp::admit_close`. Closing asks only with unsaved changes, in
/// the diagram or a draft an inspector field keeps.
fn close_admission(dir: PathBuf) -> Outcome {
    use pert_ui::windowing::WindowCloseAction;
    type Headless = HeadlessApp<Rc<DiagramApp>>;
    type Failure = Box<dyn std::error::Error>;
    let mut app = crate::application(dir)?
        .fonts(crate::noto_fonts())
        .headless()?;
    let main = app.main_window();
    let diagram = app.state().clone();
    let editor = diagram.editor.clone();
    let (start, decide) = (NodeId(1), NodeId(2));
    let label = |id: NodeId| -> Result<String, Failure> {
        Ok(editor.diagram()?.node(id).ok_or("node")?.label.clone())
    };
    let find = |ui: &Runtime, key: &str| -> Result<WidgetId, Failure> {
        Ok(ui
            .find_descendant(&diagram.root, key)?
            .ok_or_else(|| format!("no {key}"))?)
    };
    // A request the policy defers, cancelled in the dialog: the window stays.
    let cancel = |app: &mut Headless, what: &str| -> Outcome {
        let NativeCloseAction::Defer(decision) = app.admit_close(&main)? else {
            return Err(format!("closing asks with {what}").into());
        };
        let ui = app.runtime_mut();
        Driver::new(ui).settle()?;
        assert_eq!(ui.read_signal(&decision)?, None);
        app.state().files.discard_dialog.cancel()?;
        let ui = app.runtime_mut();
        Driver::new(ui).settle()?;
        assert_eq!(
            ui.read_signal(&decision)?,
            Some(WindowCloseAction::KeepOpen)
        );
        Ok(())
    };
    let closes = |app: &mut Headless| -> Result<bool, Failure> {
        Ok(matches!(app.admit_close(&main)?, NativeCloseAction::Close))
    };
    assert!(closes(&mut app)?, "a clean document closes");

    // A draft open in the inspector is saved by admission before the policy.
    editor.select([start], [])?;
    let mut driver = Driver::new(app.runtime_mut());
    driver.settle()?;
    let field = find(driver.runtime(), "label-input")?;
    driver.runtime_mut().focus(&field)?;
    driver.key(KeyCode::End)?;
    driver.type_text("!")?;
    cancel(&mut app, "a label draft")?;
    assert_eq!(label(start)?, "Start!");
    editor.undo()?;
    // So is a rename open on the canvas.
    let ui = app.runtime_mut();
    ui.focus(&diagram.canvas)?;
    let mut driver = Driver::new(ui);
    driver.key(KeyCode::F2)?;
    driver.type_text("Renamed")?;
    cancel(&mut app, "a rename")?;
    assert_eq!(label(start)?, "Renamed");
    editor.undo()?;
    assert!(!editor.dirty.get()?);

    // A draft the inspector refuses is not saved: with the document clean,
    // the inspector's form asks, and the draft stays.
    let height = |app: &mut Headless| -> Result<WidgetId, Failure> {
        let ui = app.runtime_mut();
        let field = find(ui, "height-input")?;
        let mut driver = Driver::new(ui);
        driver.replace_text(&field, "5")?;
        driver.key(KeyCode::Enter)?;
        Ok(field)
    };
    let field = height(&mut app)?;
    assert!(refused(app.runtime_mut(), &field)?);
    cancel(&mut app, "a refused height")?;
    assert!(
        refused(app.runtime_mut(), &field)?,
        "the refused draft stays"
    );
    // Leaving the node discards it, so closing no longer asks.
    editor.select([decide], [])?;
    Driver::new(app.runtime_mut()).settle()?;
    assert!(closes(&mut app)?, "the draft left with its node");

    // Returning to a node before the screen updates is a new panel too, so
    // no draft survives that the form does not count.
    editor.select([start], [])?;
    Driver::new(app.runtime_mut()).settle()?;
    let before = height(&mut app)?;
    assert!(refused(app.runtime_mut(), &before)?);
    editor.select([decide], [])?;
    editor.select([start], [])?;
    Driver::new(app.runtime_mut()).settle()?;
    let after = find(app.runtime(), "height-input")?;
    assert_ne!(after, before, "a new panel");
    assert!(!refused(app.runtime_mut(), &after)?);
    let height = f64::from(editor.diagram()?.node(start).ok_or("start")?.height);
    let shown = Driver::new(app.runtime_mut()).semantics(&after)?.value;
    assert!(
        matches!(shown, Some(SemanticValue::Number { value, .. }) if value == height),
        "{shown:?}"
    );
    assert_eq!(editor.inspector.form.summary().get()?.modified(), 0);
    assert!(closes(&mut app)?);
    app.shutdown()?;
    Ok(())
}
