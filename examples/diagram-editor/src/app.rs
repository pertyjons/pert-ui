//! The editor window: commands, menus, tool windows, the inspector, files,
//! export and close admission, around the canvas.
//!
//! Construction order: the application state (`Editor`, `Files`) first, then
//! commands registered against it, then the tree that presents both. The
//! command ids live apart from the state, so nothing waits for a value that
//! is created later.
use crate::canvas::{Canvas, Shared};
use crate::editor::{Editor, LeadingEdge, Shown, Tool};
use crate::model::{Diagram, MAX_LABEL, MAX_SIDE, MIN_SIDE, NodeId, NodeShape};
use pert_ui::{
    Capacity, CommandId, CommandReceipt, CommandScope, CommandStatus, DataSource, DirectoryEntry,
    DirectoryResponse, HeldInputId, KeyChord, KeyCode, KeyTransition, Mailbox, MetricRole,
    Modifiers, ViewScale, ViewTransform, Workspace,
};
use pert_ui::{commands::*, component::*, prelude::*, windowing::*};
use std::{path::PathBuf, rc::Rc};

/// The document a new window starts with.
pub fn sample() -> Diagram {
    let mut doc = Diagram::default();
    let start = doc.add_node(NodeShape::Box, 40.0, 40.0, "Start");
    let decide = doc.add_node(NodeShape::Ellipse, 260.0, 60.0, "Decide");
    let finish = doc.add_node(NodeShape::Box, 260.0, 200.0, "Finish");
    // A new document has every identity left.
    if let (Some(start), Some(decide), Some(finish)) = (start, decide, finish) {
        doc.connect(start, decide);
        doc.connect(decide, finish);
    }
    doc
}

/// Files, dialogs and notifications: the application's own I/O.
pub struct Files {
    editor: Rc<Editor>,
    pub dir: PathBuf,
    pub browser: FileBrowserController,
    pub open_dialog: DialogController,
    pub save_dialog: DialogController,
    pub discard_dialog: DialogController,
    pub save_name: Signal<String>,
    pub toasts: ToastController,
    /// Delivers directory listings made on worker threads.
    _listings: Mailbox<DirectoryResponse>,
    /// Advances with every open, so only the latest one is applied.
    #[cfg(not(target_arch = "wasm32"))]
    opening: std::cell::Cell<u64>,
    /// Whether a save is running: saves run one at a time, so a file never
    /// receives an older snapshot after a newer one.
    #[cfg(not(target_arch = "wasm32"))]
    saving: std::cell::Cell<bool>,
    #[cfg(target_arch = "wasm32")]
    memory: std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<PathBuf, String>>>,
    export_fonts: Option<pert_ui::FontSource>,
}

impl Files {
    fn status(&self, text: impl Into<String>) -> Result<(), RuntimeError> {
        self.editor.status.set(text.into())
    }

    /// Saves on a background thread, one save at a time. The document is
    /// captured now, so edits made meanwhile leave it dirty; a save that
    /// finishes after another document was opened or created records
    /// nothing for that one.
    pub fn save_to(self: &Rc<Self>, ui: &mut Runtime, path: PathBuf) -> Result<(), RuntimeError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ui;
            let doc = self.editor.diagram()?;
            let text = doc.encode();
            self.memory.borrow_mut().insert(path.clone(), text);
            self.editor.mark_saved(doc, path.clone())?;
            self.status(format!("Saved {} (in memory)", path.display()))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.saving.replace(true) {
                return self.status("A save is still running; try again when it has finished");
            }
            let doc = self.editor.diagram()?;
            let incarnation = self.editor.incarnation()?;
            let text = doc.encode();
            let (files, target) = (self.clone(), path.clone());
            self.status(format!("Saving {}", path.display()))?;
            let started = ui.spawn(
                move || std::fs::write(&target, text),
                move |written| {
                    files.saving.set(false);
                    match written {
                        Ok(()) if files.editor.incarnation()? == incarnation => {
                            files.editor.mark_saved(doc, path.clone())?;
                            files.status(format!("Saved {}", path.display()))
                        }
                        Ok(()) => files.status(format!("Saved {}", path.display())),
                        Err(error) => {
                            // The status line keeps the message after the toast.
                            files
                                .toasts
                                .push(Toast::new(format!("Could not save: {error}")))?;
                            files.status(format!("Save failed: {error}"))
                        }
                    }
                },
            );
            if started.is_err() {
                self.saving.set(false);
            }
            started.map(|_| ())
        }
    }

    /// Reads and decodes on a background thread. Only the latest open
    /// applies, and only to the document it was started from unchanged: an
    /// edit, a new document or another open meanwhile wins over it. A
    /// damaged file is reported and leaves the document as it was.
    pub fn open_path(self: &Rc<Self>, ui: &mut Runtime, path: PathBuf) -> Result<(), RuntimeError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ui;
            let read = self
                .memory
                .borrow()
                .get(&path)
                .cloned()
                .ok_or_else(|| "file not found".to_owned())
                .and_then(|text| Diagram::decode(&text).map_err(|error| error.to_string()));
            match read {
                Ok(diagram) => {
                    self.editor.replace(diagram, Some(path.clone()))?;
                    self.status(format!("Opened {}", path.display()))
                }
                Err(error) => {
                    self.toasts
                        .push(Toast::new(format!("Could not open: {error}")))?;
                    self.status(format!("Open failed: {error}"))
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let generation = self.opening.get().wrapping_add(1);
            self.opening.set(generation);
            let (incarnation, revision) = (self.editor.incarnation()?, self.editor.doc.revision());
            let (files, source) = (self.clone(), path.clone());
            self.status(format!("Opening {}", path.display()))?;
            ui.spawn(
                move || {
                    std::fs::read_to_string(&source)
                        .map_err(|error| error.to_string())
                        .and_then(|text| Diagram::decode(&text).map_err(|error| error.to_string()))
                },
                move |read| {
                    let current = files.opening.get() == generation
                        && files.editor.incarnation()? == incarnation
                        && files.editor.doc.revision() == revision;
                    match read {
                        Ok(_) if !current => files.status(format!(
                            "Did not open {}: the diagram changed while it was loading",
                            path.display()
                        )),
                        Ok(diagram) => {
                            files.editor.replace(diagram, Some(path.clone()))?;
                            files.status(format!("Opened {}", path.display()))
                        }
                        Err(error) => {
                            files
                                .toasts
                                .push(Toast::new(format!("Could not open: {error}")))?;
                            files.status(format!("Open failed: {error}"))
                        }
                    }
                },
            )?;
            Ok(())
        }
    }

    fn layout_path(&self) -> PathBuf {
        self.dir.join("layout.workspace")
    }

    /// Saves the window's arrangement, separately from the document.
    pub fn save_layout(&self, ui: &Runtime) -> Result<(), RuntimeError> {
        let text = match ui.capture_workspace() {
            Ok(workspace) => workspace.encode(),
            Err(error) => return self.status(format!("Layout not captured: {error}")),
        };
        #[cfg(target_arch = "wasm32")]
        {
            self.memory.borrow_mut().insert(self.layout_path(), text);
            self.status("Layout saved (in memory)")
        }
        #[cfg(not(target_arch = "wasm32"))]
        match std::fs::write(self.layout_path(), text) {
            Ok(()) => self.status("Layout saved"),
            Err(error) => self.status(format!("Layout not saved: {error}")),
        }
    }

    /// Restores a saved arrangement, reporting what could not be applied.
    pub fn restore_layout(&self, ui: &mut Runtime) -> Result<(), RuntimeError> {
        #[cfg(target_arch = "wasm32")]
        let text = match self.memory.borrow().get(&self.layout_path()).cloned() {
            Some(text) => text,
            None => return Ok(()),
        };
        #[cfg(not(target_arch = "wasm32"))]
        let text = match std::fs::read_to_string(self.layout_path()) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return self.status(format!("Layout not read: {error}")),
        };
        let workspace = match Workspace::decode(&text) {
            Ok(workspace) => workspace,
            Err(error) => return self.status(format!("Layout not restored: {error}")),
        };
        match ui.restore_workspace(&workspace) {
            Ok(report) if report.is_complete() => self.status("Layout restored"),
            Ok(report) => self.status(format!("Layout partly restored: {report:?}")),
            Err(error) => self.status(format!("Layout not restored: {error}")),
        }
    }
}

pub struct Commands {
    pub new: CommandId,
    pub open: CommandId,
    pub save: CommandId,
    pub save_as: CommandId,
    pub export: CommandId,
    pub undo: CommandId,
    pub redo: CommandId,
    pub delete: CommandId,
    pub select_all: CommandId,
    pub duplicate: CommandId,
    pub front: CommandId,
    pub align_left: CommandId,
    pub align_top: CommandId,
    pub zoom_in: CommandId,
    pub zoom_out: CommandId,
    pub zoom_fit: CommandId,
    pub palette: CommandId,
    pub save_layout: CommandId,
}

#[cfg_attr(
    not(feature = "native"),
    expect(
        dead_code,
        reason = "fields are kept alive for runtime callbacks and inspected on native"
    )
)]
pub struct DiagramApp {
    pub editor: Rc<Editor>,
    pub shared: Rc<Shared>,
    pub files: Rc<Files>,
    pub commands: Commands,
    pub root: WidgetId,
    pub canvas: WidgetId,
    _space: HeldInputId,
}

/// Renders the document by itself, sized to its content, on a second
/// runtime with a light theme and the CPU renderer, and returns PNG bytes.
pub fn export_png_with_fonts(
    diagram: &Diagram,
    fonts: pert_ui::FontSource,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use pert_ui::cpu::CpuRenderer;
    use pert_ui::{CaptureRequest, CaptureTarget, ThemeMode, Viewport};
    let bounds = diagram.bounds().ok_or("the diagram is empty")?;
    let margin = 16.0;
    let mut ui = Runtime::with_fonts(fonts);
    ui.theme().set_mode(ThemeMode::Light)?;
    ui.set_viewport(Viewport::new(
        bounds.width() + 2.0 * margin,
        bounds.height() + 2.0 * margin,
        2.0,
    )?)?;
    // The canvas reads signals of the runtime it is mounted in: give it an
    // editor of its own over a copy of the document.
    let editor = Editor::new(&ui, diagram.clone())?;
    editor.view.set(ViewTransform::new(
        ViewScale::ONE,
        Point::new(margin - bounds.x(), margin - bounds.y())?,
    ))?;
    ui.mount_tree(Element::new("export", Canvas::new(editor, Rc::default())))?;
    ui.flush(std::time::Duration::ZERO)?;
    ui.set_capture_support(true);
    let window = CaptureTarget::window(&ui.primary_window());
    let pending = ui.request_capture(CaptureRequest::new(window));
    ui.flush(std::time::Duration::ZERO)?;
    CpuRenderer::new().serve_captures(&mut ui);
    Ok(pending.wait()?.value?.image.encode_png())
}

#[cfg(feature = "native")]
pub fn export_png(diagram: &Diagram) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    export_png_with_fonts(diagram, crate::noto_fonts())
}

/// Zooms so that every node is visible in the canvas.
fn zoom_to_fit(editor: &Editor, shared: &Shared) -> Result<(), RuntimeError> {
    let Some(area) = shared.size.get() else {
        return Ok(());
    };
    let Some(content) = editor.diagram()?.bounds() else {
        return editor.view.set(ViewTransform::IDENTITY);
    };
    let margin = 24.0;
    let (width, height) = (area.width() - 2.0 * margin, area.height() - 2.0 * margin);
    let scale = (width / content.width())
        .min(height / content.height())
        .clamp(ViewScale::MIN.get(), 4.0);
    let offset = Point::new(
        margin - content.x() * scale + (width - content.width() * scale) / 2.0,
        margin - content.y() * scale + (height - content.height() * scale) / 2.0,
    )?;
    editor
        .view
        .set(ViewTransform::new(ViewScale::new(scale)?, offset))
}

fn center(shared: &Shared) -> Point {
    Rect::from_size(shared.size.get().unwrap_or(Size::ZERO)).center()
}

fn register(
    ui: &mut Runtime,
    editor: &Rc<Editor>,
    files: &Rc<Files>,
    shared: &Rc<Shared>,
    palette: &CommandPaletteController,
) -> Result<Commands, RuntimeError> {
    let app = CommandScope::Application;
    let primary = KeyChord::primary;
    let e = editor.clone();
    let new = ui.register_command("New", app.clone(), vec![primary('n')], move |_, _| {
        e.replace(Diagram::default(), None)?;
        e.status.set("New diagram".to_owned())
    })?;
    let f = files.clone();
    let open = ui.register_command("Open…", app.clone(), vec![primary('o')], move |_, _| {
        f.browser.refresh()?;
        f.open_dialog.open()
    })?;
    let (e, f) = (editor.clone(), files.clone());
    let save = ui.register_command(
        "Save",
        app.clone(),
        vec![primary('s')],
        move |ui, _| match e.path.get()? {
            Some(path) => f.save_to(ui, path),
            None => f.save_dialog.open(),
        },
    )?;
    let f = files.clone();
    let save_as = ui.register_command(
        "Save as…",
        app.clone(),
        vec![primary('s').shifted()],
        move |_, _| f.save_dialog.open(),
    )?;
    let (e, f) = (editor.clone(), files.clone());
    let export = ui.register_command(
        "Export PNG",
        app.clone(),
        vec![primary('e')],
        move |_, _| {
            let path = f.dir.join("export.png");
            let fonts = match f.export_fonts.clone() {
                Some(fonts) => Ok(fonts),
                None => {
                    #[cfg(feature = "native")]
                    {
                        Ok(crate::noto_fonts())
                    }
                    #[cfg(not(feature = "native"))]
                    {
                        Err("no export fonts configured".to_owned())
                    }
                }
            };
            let diagram = e.diagram()?;
            let rendered = fonts.and_then(|fonts| {
                export_png_with_fonts(&diagram, fonts).map_err(|error| error.to_string())
            });
            #[cfg(target_arch = "wasm32")]
            let message = match rendered {
                Ok(png) => format!(
                    "Rendered {} ({} KiB PNG on CPU)",
                    path.display(),
                    png.len().div_ceil(1024)
                ),
                Err(error) => format!("Export failed: {error}"),
            };
            #[cfg(not(target_arch = "wasm32"))]
            let message = match rendered
                .and_then(|png| std::fs::write(&path, png).map_err(|error| error.to_string()))
            {
                Ok(()) => format!("Exported {}", path.display()),
                Err(error) => format!("Export failed: {error}"),
            };
            e.status.set(message)
        },
    )?;
    let e = editor.clone();
    let undo = ui.register_command("Undo", app.clone(), vec![primary('z')], move |_, _| {
        e.undo()
    })?;
    let e = editor.clone();
    let redo = ui.register_command(
        "Redo",
        app.clone(),
        vec![primary('z').shifted(), primary('y')],
        move |_, _| e.redo(),
    )?;
    let e = editor.clone();
    let delete = ui.register_command("Delete", app.clone(), vec![], move |_, _| {
        e.delete_selection()
    })?;
    let e = editor.clone();
    let select_all = ui.register_command(
        "Select all",
        app.clone(),
        vec![primary('a')],
        move |_, _| e.select_all(),
    )?;
    let e = editor.clone();
    let duplicate =
        ui.register_command("Duplicate", app.clone(), vec![primary('d')], move |_, _| {
            e.duplicate()
        })?;
    let e = editor.clone();
    let front = ui.register_command("Bring to front", app.clone(), vec![], move |_, _| {
        e.bring_to_front()
    })?;
    let multiple = editor.nodes.selected().map(|keys| keys.len() >= 2)?;
    let mut align = |edge: LeadingEdge| {
        let e = editor.clone();
        let id =
            ui.register_command(edge.label(), app.clone(), vec![], move |_, _| e.align(edge))?;
        ui.command_enabled_signal(&id, multiple.clone())?;
        Ok::<_, RuntimeError>(id)
    };
    let align_left = align(LeadingEdge::Left)?;
    let align_top = align(LeadingEdge::Top)?;
    let (e, s) = (editor.clone(), shared.clone());
    let zoom_in =
        ui.register_command("Zoom in", app.clone(), vec![primary('=')], move |_, _| {
            e.zoom_by(1.25, center(&s))
        })?;
    let (e, s) = (editor.clone(), shared.clone());
    let zoom_out =
        ui.register_command("Zoom out", app.clone(), vec![primary('-')], move |_, _| {
            e.zoom_by(0.8, center(&s))
        })?;
    let (e, s) = (editor.clone(), shared.clone());
    let zoom_fit = ui.register_command(
        "Zoom to fit",
        app.clone(),
        vec![primary('0')],
        move |_, _| zoom_to_fit(&e, &s),
    )?;
    let p = palette.clone();
    let palette = ui.register_command(
        "Command palette",
        app.clone(),
        vec![primary('p').shifted()],
        move |ui, context| p.open(ui, context),
    )?;
    let f = files.clone();
    let save_layout =
        ui.register_command("Save layout", app, vec![], move |ui, _| f.save_layout(ui))?;
    ui.command_enabled_signal(&undo, editor.can_undo.read_only())?;
    ui.command_enabled_signal(&redo, editor.can_redo.read_only())?;
    for command in [&delete, &duplicate, &front] {
        ui.command_enabled_signal(command, editor.has_selection()?)?;
    }
    Ok(Commands {
        new,
        open,
        save,
        save_as,
        export,
        undo,
        redo,
        delete,
        select_all,
        duplicate,
        front,
        align_left,
        align_top,
        zoom_in,
        zoom_out,
        zoom_fit,
        palette,
        save_layout,
    })
}

// Menu callbacks run before dispatch. Watch every queued invocation until
// completion and only write the status line during event delivery.
struct CommandStatusLine {
    message: Signal<String>,
    receipts: Signal<Vec<CommandReceipt>>,
}

impl CommandStatusLine {
    fn new(editor: &Editor) -> Self {
        Self {
            message: editor.status.clone(),
            receipts: editor.status.sibling(Vec::new()),
        }
    }

    fn report(
        &self,
    ) -> impl FnMut(&mut EventContext, CommandReceipt) -> Result<(), RuntimeError> + 'static {
        let receipts = self.receipts.clone();
        move |_, receipt| receipts.update(|queue| queue.push(receipt))
    }
}

impl Component for CommandStatusLine {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if cx.children().is_empty() {
            cx.request_children(vec![Element::new(
                "text",
                Label::new(self.message.read_only()).overflow(TextOverflow::Ellipsis),
            )]);
        }
        for receipt in cx.read(&self.receipts.read_only())? {
            if cx.read(&receipt.status_binding())? != CommandStatus::Pending {
                cx.notifier().request();
                break;
            }
        }
        Ok(())
    }

    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        let mut pending = Vec::new();
        for receipt in self.receipts.get()? {
            match receipt.status() {
                CommandStatus::Pending => pending.push(receipt),
                CommandStatus::Finished(Ok(CommandOutcome::Invoked)) => (),
                CommandStatus::Finished(Err(error)) => {
                    self.message.set(format!("Command failed: {error}"))?
                }
                CommandStatus::Finished(Ok(_)) => self.message.set("Command unavailable".into())?,
                CommandStatus::Cancelled => self.message.set("Command cancelled".into())?,
            }
        }
        self.receipts.set(pending)
    }
}

#[test]
fn queued_failure_reaches_the_status_line() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(crate::noto_fonts());
    let command = ui.register_command("Fail", CommandScope::Application, vec![], |_, _| {
        Err(RuntimeError::Exhausted)
    })?;
    let editor = Editor::new(&ui, sample())?;
    let line = CommandStatusLine::new(&editor);
    let receipts = line.receipts.clone();
    let mut report = line.report();
    let button = ui.mount_tree(Element::new("target", Button::new("Target", |_| Ok(()))))?;
    ui.mount_tree(Element::new("line", line))?;
    ui.flush(std::time::Duration::ZERO)?;
    ui.event(&button, |cx| {
        let receipt = cx.invoke_command(&command, cx.command_context(CommandSource::Menu))?;
        assert_eq!(receipt.status(), CommandStatus::Pending);
        report(cx, receipt)
    })??;
    ui.flush(std::time::Duration::ZERO)?;
    assert!(receipts.get()?.is_empty());
    let label = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "text")
        .unwrap();
    assert_eq!(
        label.details.properties.get("text"),
        Some(&pert_ui::InspectValue::Text(format!(
            "Command failed: {}",
            RuntimeError::Exhausted
        )))
    );
    Ok(())
}

/// The inspector: its structure follows what is selected, its fields stay
/// bound to the editor's view model, and each save is one undoable step.
fn inspector(editor: &Rc<Editor>) -> Element {
    let editor = editor.clone();
    Dynamic::new(
        editor.inspector.shown.read_only(),
        move |_, shown| match *shown {
            Shown::Nothing => Label::new("Nothing selected").key("nothing"),
            Shown::Many(count) => Label::new(format!("{count} items selected")).key("many"),
            // Keyed by the node and the incarnation: another node's fields
            // are new components, so a draft never outlives the node it was
            // typed for, nor a return to that node.
            Shown::One { node, incarnation } => node_inspector(&editor, node, incarnation),
        },
    )
    .key("inspector")
}

fn node_inspector(editor: &Rc<Editor>, id: NodeId, incarnation: u64) -> Element {
    let inspector = &editor.inspector;
    let e = editor.clone();
    // The fields that can keep a draft report it to the inspector's form,
    // so close admission counts a draft a field refuses.
    let mark = |field: &FieldHandle| {
        let field = field.clone();
        move |_: &mut EventContext, modified: bool| field.set_modified(modified).map(|_| ())
    };
    // A normalizer makes a draft that saves on Enter or focus loss. It
    // checks the length the way the file format does, in characters
    // (`max_length` would count graphemes, which can hold several).
    let label = TextField::new(&inspector.label)
        .normalize(|text| {
            if text.chars().count() <= MAX_LABEL {
                Ok(text)
            } else {
                Err(InputRejection::new(format!(
                    "A label has at most {MAX_LABEL} characters"
                )))
            }
        })
        .on_save(move |_, text| {
            let text = text.to_owned();
            e.edit_node(id, "Rename", |node| node.label = text)
        })
        .on_modified(mark(&inspector.label_field));
    let size =
        |signal: &Signal<f64>, field: &FieldHandle, key: &str, horizontal: bool| -> Element {
            let e = editor.clone();
            let input = DecimalInput::new(signal).normalize(|value| {
                if (f64::from(MIN_SIDE)..=f64::from(MAX_SIDE)).contains(&value) {
                    Ok(value.round())
                } else {
                    Err(InputRejection::new(format!(
                        "Enter {MIN_SIDE} to {MAX_SIDE}"
                    )))
                }
            });
            match input {
                Ok(input) => input
                    .on_save(move |_, value| {
                        // The normalizer admitted only values in range.
                        let value = value as f32;
                        e.edit_node(id, "Resize", |node| {
                            if horizontal {
                                node.width = value;
                            } else {
                                node.height = value;
                            }
                        })
                    })
                    .on_modified(mark(field))
                    .key(key),
                Err(error) => Label::new(error.to_string()).key(format!("{key}-error")),
            }
        };
    let e = editor.clone();
    let shape = match SegmentedControl::new(
        &inspector.shape,
        [
            Choice::new(NodeShape::Box, "Box"),
            Choice::new(NodeShape::Ellipse, "Ellipse"),
        ],
    ) {
        Ok(control) => control
            .on_change(move |_, shape| {
                let shape = *shape;
                e.edit_node(id, "Change shape", |node| node.shape = shape)
            })
            .key("shape"),
        Err(error) => Label::new(error.to_string()).key("shape-error"),
    };
    let e = editor.clone();
    let fill = ColorPicker::new(&inspector.fill)
        .name("Fill")
        .on_change(move |_, color| e.edit_node(id, "Change fill", |node| node.fill = color))
        .into_popover();
    PropertyGrid::new([
        Property::new("label", "Label", label.key("label-input")),
        Property::new("shape", "Shape", shape),
        Property::new(
            "width",
            "Width",
            size(
                &inspector.width,
                &inspector.width_field,
                "width-input",
                true,
            ),
        ),
        Property::new(
            "height",
            "Height",
            size(
                &inspector.height,
                &inspector.height_field,
                "height-input",
                false,
            ),
        ),
        Property::new("fill", "Fill", fill.key("fill")),
    ])
    // One grid per node: its resized label column is not worth a workspace
    // entry per node.
    .persist(false)
    .key(format!("{}-{incarnation}", id.key()))
}

fn files(
    ui: &mut Runtime,
    editor: &Rc<Editor>,
    dir: PathBuf,
    export_fonts: Option<pert_ui::FontSource>,
) -> Result<Rc<Files>, Box<dyn std::error::Error>> {
    // Listings run on worker threads and come back through a mailbox. The
    // browser's request callback must not block or perform I/O itself.
    let browser_slot: Rc<std::cell::RefCell<Option<FileBrowserController>>> = Rc::default();
    let deliver = browser_slot.clone();
    let listings =
        ui.mailbox(
            Capacity::new(16)?,
            move |_, response: DirectoryResponse| match deliver.borrow().as_ref() {
                Some(browser) => browser.deliver(response).map(|_| ()),
                None => Ok(()),
            },
        )?;
    let sender = listings.sender();
    #[cfg(target_arch = "wasm32")]
    let memory = {
        let mut initial = std::collections::BTreeMap::new();
        initial.insert(dir.join("sample.txt"), sample().encode());
        std::rc::Rc::new(std::cell::RefCell::new(initial))
    };
    #[cfg(target_arch = "wasm32")]
    let listing_memory = memory.clone();
    let browser = FileBrowserController::new(
        ui,
        ListSelection::new(ui, SelectionMode::Single),
        [dir.clone()],
        move |request| {
            #[cfg(target_arch = "wasm32")]
            {
                let target_dir = request.directory().to_path_buf();
                let entries: Vec<DirectoryEntry> = listing_memory
                    .borrow()
                    .iter()
                    .filter(|(path, _)| path.parent() == Some(target_dir.as_path()))
                    .map(|(path, body)| {
                        DirectoryEntry::new(path.clone(), pert_ui::EntryKind::File)
                            .with_size(body.len() as u64)
                    })
                    .collect();
                let _ = sender.send(request.respond(Ok(entries)));
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let sender = sender.clone();
                std::thread::spawn(move || {
                    let listing = pert_ui::list_directory(request.directory());
                    // A full mailbox drains as the window runs: try again, so the
                    // folder does not stay loading. A closed one means the window
                    // is gone and nobody waits for the listing.
                    let mut sent = sender.send(request.respond(listing));
                    while let Err(pert_ui::SendError::Full(response)) = sent {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        sent = sender.send(response);
                    }
                });
            }
        },
    )?;
    // The mailbox exists before the browser it delivers to.
    *browser_slot.borrow_mut() = Some(browser.clone());
    Ok(Rc::new(Files {
        editor: editor.clone(),
        dir,
        browser,
        open_dialog: DialogController::new(ui),
        save_dialog: DialogController::new(ui),
        discard_dialog: DialogController::new(ui),
        save_name: ui.signal("diagram.txt".to_owned()),
        toasts: ToastController::new(ui),
        _listings: listings,
        #[cfg(not(target_arch = "wasm32"))]
        opening: std::cell::Cell::new(0),
        #[cfg(not(target_arch = "wasm32"))]
        saving: std::cell::Cell::new(false),
        #[cfg(target_arch = "wasm32")]
        memory,
        export_fonts,
    }))
}

pub fn build_with_fonts(
    ui: &mut Runtime,
    dir: PathBuf,
    export_fonts: Option<pert_ui::FontSource>,
) -> Result<Rc<DiagramApp>, Box<dyn std::error::Error>> {
    let editor = Editor::new(ui, sample())?;
    let shared: Rc<Shared> = Rc::default();
    let files = files(ui, &editor, dir, export_fonts)?;
    let palette = CommandPaletteController::new(ui);
    let commands = register(ui, &editor, &files, &shared, &palette)?;

    let opening = files.clone();
    files.browser.on_open(move |cx, entry: &DirectoryEntry| {
        let (files, path) = (opening.clone(), entry.path().to_owned());
        files.open_dialog.accept()?;
        // The dialog closes with this action; the queued work runs after it
        // has closed and reports its own outcome in the status.
        cx.defer(move |ui| files.open_path(ui, path))?;
        Ok(())
    });

    let root = mount(ui, &editor, &files, &shared, &commands, &palette)?;
    let canvas = ui
        .find(
            &root,
            &[
                "dialogs",
                "save",
                "open",
                "palette",
                "toasts",
                "menus",
                "body",
                "tools",
                "canvas-menu",
                "canvas",
            ],
        )?
        .ok_or("the canvas is mounted")?;

    // Space pans while held, but only when the canvas has focus: a held-input
    // registration is offered keys before the focused control, so taking
    // Space everywhere would stop it from pressing buttons.
    let (holding, cancelling) = (shared.clone(), shared.clone());
    let space = ui.register_held_input(
        &canvas,
        vec![KeyCode::Space],
        Modifiers::default(),
        move |_, transition, _| {
            Ok(match transition {
                KeyTransition::Pressed if !holding.focused.get() => InputOutcome::Ignored,
                KeyTransition::Released | KeyTransition::UnmatchedRelease => {
                    holding.space.set(false);
                    InputOutcome::Handled
                }
                _ => {
                    holding.space.set(true);
                    InputOutcome::Handled
                }
            })
        },
        move |_, _| cancelling.space.set(false),
    )?;

    files.restore_layout(ui)?;
    Ok(Rc::new(DiagramApp {
        editor,
        shared,
        files,
        commands,
        root,
        canvas,
        _space: space,
    }))
}

fn mount(
    ui: &mut Runtime,
    editor: &Rc<Editor>,
    files: &Rc<Files>,
    shared: &Rc<Shared>,
    c: &Commands,
    palette: &CommandPaletteController,
) -> Result<WidgetId, Box<dyn std::error::Error>> {
    let line = CommandStatusLine::new(editor);
    let item = |key: &str, id: &CommandId| MenuItem::command(ui, key, id, line.report());
    let tools = |tool: &Signal<Tool>| {
        vec![
            MenuItem::radio("select", tool, Tool::Select, "Select"),
            MenuItem::radio("box", tool, Tool::Box, "Box"),
            MenuItem::radio("ellipse", tool, Tool::Ellipse, "Ellipse"),
            MenuItem::radio("connect", tool, Tool::Connect, "Connect"),
        ]
    };
    let menus = vec![
        MenuItem::submenu(
            "file",
            "File",
            vec![
                item("new", &c.new)?,
                item("open", &c.open)?,
                item("save", &c.save)?,
                item("save-as", &c.save_as)?,
                MenuItem::separator(),
                item("export", &c.export)?,
                item("save-layout", &c.save_layout)?,
            ],
        ),
        MenuItem::submenu(
            "edit",
            "Edit",
            vec![
                item("undo", &c.undo)?,
                item("redo", &c.redo)?,
                MenuItem::separator(),
                item("duplicate", &c.duplicate)?,
                item("delete", &c.delete)?,
                item("select-all", &c.select_all)?,
                MenuItem::separator(),
                item("align-left", &c.align_left)?,
                item("align-top", &c.align_top)?,
            ],
        ),
        MenuItem::submenu(
            "view",
            "View",
            vec![
                item("zoom-in", &c.zoom_in)?,
                item("zoom-out", &c.zoom_out)?,
                item("zoom-fit", &c.zoom_fit)?,
                MenuItem::separator(),
                item("palette", &c.palette)?,
            ],
        ),
        MenuItem::submenu("tools", "Tools", tools(&editor.tool)),
        MenuItem::submenu("arrange", "Arrange", vec![item("front", &c.front)?]),
    ];

    let toolbar = Row::new([
        Element::new(
            "tool",
            SegmentedControl::new(
                &editor.tool,
                [
                    Choice::new(Tool::Select, "Select"),
                    Choice::new(Tool::Box, "Box"),
                    Choice::new(Tool::Ellipse, "Ellipse"),
                    Choice::new(Tool::Connect, "Connect"),
                ],
            )?,
        ),
        Element::new("undo", Button::command(ui, &c.undo, line.report())?),
        Element::new("redo", Button::command(ui, &c.redo, line.report())?),
        Element::new("delete", Button::command(ui, &c.delete, line.report())?),
        Element::new("fit", Button::command(ui, &c.zoom_fit, line.report())?),
    ]);

    let canvas = ContextMenu::new(
        ui,
        Element::new("canvas", Canvas::new(editor.clone(), shared.clone())),
        vec![
            MenuItem::command(ui, "duplicate", &c.duplicate, line.report())?,
            MenuItem::command(ui, "front", &c.front, line.report())?,
            MenuItem::command(ui, "delete", &c.delete, line.report())?,
        ],
    )?;

    let rows = editor.doc.map(|doc| {
        // Share both the document and the canvas's node identities.
        DataSource::from_owner(doc.clone(), |doc| &doc.nodes)
            .search_text(|node| node.label.clone())
            .list_rows(
                |node| node.id.key(),
                |node| Label::new(node.label.as_str()).overflow(TextOverflow::Ellipsis),
            )
    })?;
    let syncing = editor.clone();
    let outline = VirtualList::new(&rows, 24.0)?
        .selection(editor.nodes.clone())
        .on_selection_change(move |_, _| {
            // The list wrote the shared selection; the inspector follows.
            syncing.sync()
        });

    let tool_windows = ToolWindowLayout::new(Element::new("canvas-menu", canvas))
        .center_min_width(Length::from(320))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .edge(ToolEdge::Right, EdgeMode::Stripe)
        .window(
            ToolWindow::new("outline", "Outline", Element::new("outline-list", outline))
                .edge(ToolEdge::Left)
                .extent(Length::from(200))
                .expanded(true),
        )
        .window(
            ToolWindow::new("properties", "Properties", inspector(editor))
                .edge(ToolEdge::Right)
                .extent(Length::from(240))
                .expanded(true),
        );

    let zoom = editor
        .view
        .map(|view| format!("{:.0} %", view.scale().get() * 100.0))?;
    let title = ReadSignal::combine((&editor.path, &editor.dirty), |(path, dirty)| {
        let name = path
            .as_ref()
            .and_then(|path| path.file_name())
            .map_or("Untitled".into(), |name| {
                name.to_string_lossy().into_owned()
            });
        format!("{name}{}", if *dirty { " •" } else { "" })
    })?;
    let status = Row::new([
        Element::new("file", Label::new(title)),
        Element::new("message", line).with_grow(1),
        Element::new("zoom", Label::new(zoom)),
    ]);
    let body = Column::new([
        Element::new("toolbar", toolbar),
        Element::new("tools", tool_windows).with_grow(1),
        Element::new("status", status),
    ])
    .align(Align::Stretch);
    let menus = MenuBar::new(ui, menus)?.content(Element::new("body", body));

    // Open: the file browser in a dialog.
    let (cancel, opening) = (files.clone(), files.clone());
    let open_content = Column::new([
        Element::new("browser", FileBrowser::new(&files.browser, 24.0)?).with_grow(1),
        Element::new(
            "actions",
            Row::new([
                Element::new(
                    "cancel",
                    Button::new("Cancel", move |_| cancel.open_dialog.cancel().map(|_| ())),
                ),
                Element::new(
                    "open",
                    Button::new("Open", move |cx| {
                        let Some(path) = opening.browser.selected_paths()?.into_iter().next()
                        else {
                            return opening.status("Choose a file to open");
                        };
                        opening.open_dialog.accept()?;
                        let files = opening.clone();
                        // Reports its own outcome in the status line.
                        cx.defer(move |ui| files.open_path(ui, path))?;
                        Ok(())
                    }),
                ),
            ]),
        ),
    ]);
    let (cancel, saving) = (files.clone(), files.clone());
    let save_content = Column::new([
        Element::new(
            "name",
            Field::new(TextField::new(&files.save_name).key("input")).label("File name"),
        ),
        Element::new(
            "actions",
            Row::new([
                Element::new(
                    "cancel",
                    Button::new("Cancel", move |_| cancel.save_dialog.cancel().map(|_| ())),
                ),
                Element::new(
                    "save",
                    Button::new("Save", move |cx| {
                        let name = saving.save_name.get()?;
                        let name = name.trim();
                        if name.is_empty() || name.contains(['/', '\\']) {
                            return saving.status("Enter a file name without a folder");
                        }
                        let path = saving.dir.join(name);
                        saving.save_dialog.accept()?;
                        let files = saving.clone();
                        cx.defer(move |ui| files.save_to(ui, path))?;
                        Ok(())
                    }),
                ),
            ]),
        ),
    ]);

    let content = ToastHost::new(files.toasts.clone(), Element::new("menus", menus));
    let content = CommandPalette::new(palette.clone(), Element::new("toasts", content));
    let content = Dialog::new(
        files.open_dialog.clone(),
        Element::new("palette", content),
        Element::new("open-content", open_content),
    );
    let content = Dialog::new(
        files.save_dialog.clone(),
        Element::new("open", content),
        Element::new("save-content", save_content),
    );
    let content = AlertDialog::new(
        files.discard_dialog.clone(),
        Element::new("save", content),
        "Discard changes?",
        "The diagram or the inspector has unsaved changes.",
        "Discard",
    );
    Ok(ui.mount_tree(
        Container::new(Element::new("dialogs", content))
            .padding(MetricRole::ContentMargin)
            .key("app"),
    )?)
}

/// Close admission. `App` has resolved open drafts before this runs, as a
/// click elsewhere would resolve them: releasing focus saved the inspector
/// field and the in-place rename being typed. A draft an inspector field
/// refuses stays unsaved, and the inspector's form counts it. The layout is
/// saved, and with unsaved changes, in the diagram or a draft the inspector
/// keeps, the user is asked before they are discarded.
#[cfg(feature = "native")]
pub fn build(ui: &mut Runtime, dir: PathBuf) -> Result<Rc<DiagramApp>, Box<dyn std::error::Error>> {
    build_with_fonts(ui, dir, None)
}

#[cfg(feature = "native")]
pub fn close_requested(
    app: &DiagramApp,
    ui: &mut Runtime,
) -> Result<Option<ReadSignal<Option<WindowCloseAction>>>, RuntimeError> {
    app.files.save_layout(ui)?;
    let kept = app.editor.inspector.form.summary().get()?.modified();
    if !app.editor.dirty.get()? && kept == 0 {
        return Ok(None);
    }
    // An earlier close the user cancelled left its outcome; take it, or the
    // controller refuses to open again.
    let _earlier = app.files.discard_dialog.take_outcome()?;
    app.files.discard_dialog.open()?;
    let decision = app
        .files
        .discard_dialog
        .status()
        .map(|status| match status {
            DialogStatus::Finished(DialogOutcome::Accepted) => Some(WindowCloseAction::Close),
            DialogStatus::Finished(_) => Some(WindowCloseAction::KeepOpen),
            _ => None,
        })?;
    Ok(Some(decision))
}
