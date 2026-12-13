//! Single-document editor using only the public facade and optional controls.
mod files;
mod session;

use files::{Job, Reply};
use pert_ui::*;
use pert_ui_extras::document::{Document, DocumentRevision, TextDocument};
use std::{
    cell::{Cell, OnceCell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::mpsc::Sender,
};
use unicode_segmentation::UnicodeSegmentation;

type Result<T = ()> = std::result::Result<T, RuntimeError>;
type Incoming = (Option<PathBuf>, TextDocument);

struct Editor {
    text: RefCell<Signal<TextDocument>>,
    saved: Signal<DocumentRevision>,
    path: Signal<Option<PathBuf>>,
    dirty: Signal<bool>,
    wrap: Signal<bool>,
    position: Signal<String>,
    message: Signal<String>,
    root: OnceCell<WidgetId>,
    picker: FileDialogController,
    mode: Cell<FileDialogMode>,
    confirm: DialogController,
    pending: RefCell<Option<Incoming>>,
    jobs: Sender<Job>,
    busy: Signal<bool>,
}

fn error(message: &str) -> RuntimeError {
    ApplicationError::new(std::io::Error::other(message.to_owned())).into()
}

impl Editor {
    fn document(&self) -> Result<Element> {
        let (position, saved, dirty, message) = (
            self.position.clone(),
            self.saved.clone(),
            self.dirty.clone(),
            self.message.clone(),
        );
        let editor = Document::edit(self.text.borrow().clone())
            .wrap(self.wrap.get()?)
            .on_change(move |_, doc| {
                dirty.set(doc.revision() != saved.get()?)?;
                message.set(String::new())
            })
            .on_selection_change(move |selection, doc, _| {
                let (line, byte) = doc
                    .paragraph_at(selection.focus_byte())
                    .ok_or_else(|| error("Invalid caret position"))?;
                let row = doc
                    .paragraph(line)
                    .ok_or_else(|| error("Missing paragraph"))?;
                let col = row[..byte].graphemes(true).count();
                position.set(format!(
                    "Ln {}, Col {}    {} bytes    UTF-8",
                    line + 1,
                    col + 1,
                    doc.len()
                ))
            });
        Ok(Element::new("editor", editor)
            .with_label("Document")
            .with_grow(1))
    }

    fn refresh(&self, ui: &mut Runtime) -> Result {
        let root = self
            .root
            .get()
            .ok_or_else(|| error("Editor is not mounted"))?;
        let page = ui
            .find_descendant(root, "page")?
            .ok_or_else(|| error("Missing document page"))?;
        ui.reconcile_children(&page, vec![self.document()?])?;
        let id = ui
            .find_descendant(&page, "editor")?
            .ok_or_else(|| error("Missing editor"))?;
        // An accepting modal still owns focus until its next update.
        if ui.can_focus(&id)? {
            ui.focus(&id)?;
        }
        Ok(())
    }

    fn replace(&self, ui: &mut Runtime, (path, text): Incoming) -> Result {
        // A fresh signal starts a new undo history even for equal contents.
        self.saved.set(text.revision())?;
        self.text.replace(ui.signal(text));
        self.path.set(path)?;
        self.dirty.set(false)?;
        self.message.set(String::new())?;
        self.refresh(ui)
    }

    fn ask(&self, next: Option<Incoming>) -> Result {
        self.confirm.take_outcome()?;
        self.pending.replace(next);
        self.confirm.open()
    }

    fn incoming(&self, ui: &mut Runtime, next: Incoming) -> Result {
        if self.dirty.get()? {
            self.ask(Some(next))
        } else {
            self.replace(ui, next)
        }
    }

    fn close(&self) -> Result<NativeCloseAction> {
        if self.busy.get()?
            || self.confirm.status().get()? == DialogStatus::Open
            || self.picker.status().get()? == FileDialogStatus::Open
        {
            return Ok(NativeCloseAction::KeepOpen);
        }
        if !self.dirty.get()? {
            return Ok(NativeCloseAction::Close);
        }
        self.ask(None)?;
        Ok(NativeCloseAction::Defer(self.confirm.status().map(
            |status| match status {
                DialogStatus::Finished(DialogOutcome::Accepted) => Some(WindowCloseAction::Close),
                DialogStatus::Finished(_) => Some(WindowCloseAction::KeepOpen),
                _ => None,
            },
        )?))
    }

    fn choose(&self, mode: FileDialogMode) -> Result {
        let mut request = FileDialogRequest::new(mode);
        if mode == FileDialogMode::SaveFile {
            let path = self.path.get()?;
            let name = path
                .as_deref()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled.txt");
            request = request
                .suggested_name(name)
                .map_err(ApplicationError::new)?;
        }
        self.picker.open(request).map_err(ApplicationError::new)?;
        self.mode.set(mode);
        Ok(())
    }

    fn start(&self, job: Job) -> Result {
        if self.busy.get()? {
            return self
                .message
                .set("Wait for the current file operation".into());
        }
        let status = if matches!(job, Job::Open(_)) {
            "Opening…"
        } else {
            "Saving…"
        };
        self.jobs
            .send(job)
            .map_err(|_| error("File worker stopped"))?;
        self.busy.set(true)?;
        self.message.set(status.into())
    }

    fn finished(&self, ui: &mut Runtime, reply: Reply) -> Result {
        if !matches!(reply, Reply::Listed(_)) {
            self.busy.set(false)?;
        }
        match reply {
            Reply::Opened(path, Ok(text)) => self.incoming(ui, (Some(path), text)),
            Reply::Saved(path, version, Ok(())) => {
                self.path.set(Some(path))?;
                self.saved.set(version.revision())?;
                self.dirty
                    .set(self.text.borrow().get()?.revision() != version.revision())?;
                self.message.set("Saved".into())
            }
            Reply::Opened(_, Err(e)) | Reply::Saved(_, _, Err(e)) => {
                self.message.set(format!("File error: {e}"))
            }
            Reply::Listed(listing) => self.picker.deliver(listing).map(|_| ()),
        }
    }

    fn toolbar(self: &Rc<Self>, ui: &mut Runtime) -> Result<Row> {
        let available = self.busy.map(|busy| !busy)?;
        let mut controls = Vec::new();
        for (key, title, chord) in [
            ("new", "New", KeyChord::primary('n')),
            ("open", "Open…", KeyChord::primary('o')),
            ("save", "Save", KeyChord::primary('s')),
            ("save-as", "Save as…", KeyChord::primary('s').shifted()),
        ] {
            let app = self.clone();
            let id = ui.register_command(
                title,
                CommandScope::Application,
                vec![chord],
                move |ui, _| match key {
                    "new" => app.incoming(
                        ui,
                        (None, TextDocument::new("").map_err(ApplicationError::new)?),
                    ),
                    "open" => app.choose(FileDialogMode::OpenFile),
                    "save" if let Some(path) = app.path.get()? => {
                        app.start(Job::Save(path, app.text.borrow().get()?))
                    }
                    _ => app.choose(FileDialogMode::SaveFile),
                },
            )?;
            ui.command_enabled_signal(&id, available.clone())?;
            let message = self.message.clone();
            controls.push(Element::new(
                key,
                Button::command(ui, &id, move |_, receipt| {
                    if let CommandStatus::Finished(Err(e)) = receipt.status() {
                        message.set(format!("Command failed: {e}"))?;
                    }
                    Ok(())
                })?,
            ));
        }
        let name = ReadSignal::combine((&self.path, &self.dirty), |(path, dirty)| {
            let name = path
                .as_deref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Untitled");
            if *dirty {
                format!("●  {name}")
            } else {
                name.to_owned()
            }
        })?;
        controls.push(
            Element::new("name", Label::new(name).overflow(TextOverflow::Ellipsis)).with_grow(1),
        );
        let app = self.clone();
        controls.push(Element::new(
            "wrap",
            Checkbox::new(&self.wrap, "Word wrap").on_change(move |cx, _| {
                let app = app.clone();
                cx.defer(move |ui| app.refresh(ui))?;
                Ok(())
            }),
        ));
        Ok(Row::new(controls).align(Align::Center))
    }

    fn mount(self: &Rc<Self>, ui: &mut Runtime) -> Result {
        let bar = self.toolbar(ui)?;
        let page = Column::new([self.document()?]).align(Align::Stretch);
        let paper = Container::new(Element::new("page", page))
            .background_role(ColorRole::Surface)
            .padding(MetricRole::ContentMargin);
        let status = Row::new([
            Element::new(
                "message",
                Label::new(self.message.read_only()).overflow(TextOverflow::Ellipsis),
            )
            .with_grow(1),
            Element::new(
                "position",
                Label::new(self.position.read_only()).style(TextStyle::MonospaceCaption),
            ),
        ]);
        let body = Column::new([
            Element::new("toolbar", bar),
            Element::new("paper", paper).with_grow(1),
            Element::new("status", status),
        ])
        .align(Align::Stretch);
        let app = self.clone();
        let files = FileDialog::in_window(ui, &self.picker, Element::new("body", body)).on_outcome(
            move |_, outcome| match outcome {
                FileDialogOutcome::Accepted(selection) => {
                    let path = selection.paths()[0].clone();
                    let job = if app.mode.get() == FileDialogMode::OpenFile {
                        Job::Open(path)
                    } else {
                        Job::Save(path, app.text.borrow().get()?)
                    };
                    app.start(job)
                }
                FileDialogOutcome::Cancelled => Ok(()),
                other => app.message.set(format!("File dialog ended: {other:?}")),
            },
        );
        let (cancel, app) = (self.clone(), self.clone());
        let prompt = Column::new([
            Element::new(
                "question",
                Label::new("Discard unsaved changes?").style(TextStyle::Heading),
            ),
            Element::new(
                "warning",
                Label::new("This will lose your changes. Cancel to save them first."),
            ),
            Element::new(
                "choices",
                Row::new([
                    Element::new(
                        "cancel",
                        Button::new("Cancel", move |_| cancel.confirm.cancel().map(|_| ())),
                    ),
                    Element::new(
                        "discard",
                        Button::new("Discard", move |cx| {
                            if app.confirm.accept()?
                                && let Some(next) = app.pending.take()
                            {
                                let app = app.clone();
                                cx.defer(move |ui| app.replace(ui, next))?;
                            }
                            Ok(())
                        }),
                    ),
                ]),
            ),
        ]);
        let dialogs = Dialog::new(
            self.confirm.clone(),
            Element::new("files", files),
            Element::new("prompt", prompt),
        );
        let root = ui.mount_tree(
            Container::new(Element::new("confirm", dialogs))
                .padding(MetricRole::ContentMargin)
                .key("app"),
        )?;
        ui.flush(ui.now())?;
        let page = ui
            .find_descendant(&root, "page")?
            .ok_or_else(|| error("Missing document page"))?;
        let id = ui
            .find_descendant(&page, "editor")?
            .ok_or_else(|| error("Missing document editor"))?;
        self.root
            .set(root)
            .map_err(|_| error("Editor already mounted"))?;
        ui.focus(&id)
    }
}

fn build(ui: &mut Runtime, folder: PathBuf) -> std::result::Result<Rc<Editor>, AppError> {
    let owner = Rc::new(OnceCell::<Rc<Editor>>::new());
    let target = owner.clone();
    let replies = ui.mailbox(Capacity::new(16)?, move |ui, reply| {
        target
            .get()
            .ok_or_else(|| error("Missing editor"))?
            .finished(ui, reply)
    })?;
    let jobs = files::worker(replies.sender()).map_err(ApplicationError::new)?;
    ui.keep_alive(replies);
    let list = jobs.clone();
    let picker = FileDialogController::new(ui, [folder], move |request| {
        if list.send(Job::List(request)).is_err() {
            eprintln!("File worker stopped while listing a folder");
        }
    })
    .map_err(ApplicationError::new)?;
    let initial = TextDocument::new("").map_err(ApplicationError::new)?;
    let app = Rc::new(Editor {
        saved: ui.signal(initial.revision()),
        text: RefCell::new(ui.signal(initial)),
        path: ui.signal(None),
        dirty: ui.signal(false),
        wrap: ui.signal(true),
        message: ui.signal(String::new()),
        position: ui.signal(String::new()),
        root: OnceCell::new(),
        picker,
        mode: Cell::new(FileDialogMode::OpenFile),
        confirm: DialogController::new(ui),
        pending: RefCell::new(None),
        jobs,
        busy: ui.signal(false),
    });
    owner
        .set(app.clone())
        .map_err(|_| error("Editor already initialized"))?;
    app.mount(ui)?;
    Ok(app)
}

fn application(folder: PathBuf) -> Result<App<Rc<Editor>>> {
    Ok(App::new("Text editor", move |ui| build(ui, folder))
        .size(Size::from([920, 640]))?
        .min_size(Size::from([640, 400]))?
        .on_close(|_, app, _| app.close())
        .on_error(|_, app, e| match app.message.set(format!("Error: {e}")) {
            Ok(()) => ErrorAction::Retry,
            Err(_) => ErrorAction::Exit,
        }))
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    match std::env::args_os().nth(1) {
        Some(flag) if flag == "--headless" => session::run(),
        None => Ok(application(std::env::current_dir()?)?.run()?),
        _ => Err("Usage: pert-ui-example-text-editor [--headless]".into()),
    }
}
