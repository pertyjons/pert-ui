//! Single-document editor using only the public facade and optional controls.
mod files;
#[cfg(feature = "native")]
mod session;

use files::{Job, JobSender, Reply};
use pert_ui::*;
use pert_ui_extras::document::{
    Document, DocumentController, DocumentRevision, TextDocument, word_completions,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    path::PathBuf,
    rc::Rc,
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
    line_numbers: Signal<bool>,
    navigator: DocumentController,
    // Where the next search starts.
    search_from: Rc<Cell<usize>>,
    finding: Signal<bool>,
    query: Signal<String>,
    match_case: Signal<bool>,
    whole_words: Signal<bool>,
    line: Signal<String>,
    font: Signal<TextStyle>,
    position: Signal<String>,
    message: Signal<String>,
    root: OnceCell<WidgetId>,
    editor: OnceCell<WidgetId>,
    selected: Signal<bool>,
    has_text: Signal<bool>,
    file_command: Signal<Option<CommandReceipt>>,
    picker: FileDialogController,
    mode: Cell<FileDialogMode>,
    confirm: DialogController,
    pending: RefCell<Option<Incoming>>,
    jobs: JobSender,
    busy: Signal<bool>,
}

// Menu actions are queued. Observe completion even if the menu has closed.
struct FileMessage {
    command: Signal<Option<CommandReceipt>>,
    message: Signal<String>,
}

impl Component for FileMessage {
    fn update(&mut self, cx: &mut UpdateContext) -> Result {
        if cx.children().is_empty() {
            cx.request_children(vec![Element::new(
                "text",
                Label::new(self.message.read_only())
                    .style(TextStyle::Caption)
                    .color_role(ColorRole::Muted)
                    .overflow(TextOverflow::Ellipsis),
            )]);
        }
        if let Some(receipt) = cx.read(&self.command.read_only())?
            && cx.read(&receipt.status_binding())? != CommandStatus::Pending
        {
            cx.notifier().request();
        }
        Ok(())
    }

    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result {
        let Some(receipt) = self.command.get()? else {
            return Ok(());
        };
        let problem = match receipt.status() {
            CommandStatus::Pending => return Ok(()),
            CommandStatus::Finished(Ok(CommandOutcome::Invoked)) => None,
            CommandStatus::Finished(Err(e)) => Some(format!("Command failed: {e}")),
            CommandStatus::Finished(Ok(_)) => Some("File command unavailable".to_owned()),
            CommandStatus::Cancelled => Some("File command cancelled".to_owned()),
        };
        self.command.set(None)?;
        if let Some(problem) = problem {
            self.message.set(problem)?;
        }
        Ok(())
    }
}

fn error(message: &str) -> RuntimeError {
    ApplicationError::new(std::io::Error::other(message.to_owned())).into()
}

// Keep byte positions in the original document. Lowercasing the entire
// string first could change offsets (for example, Kelvin sign versus k).
fn find_match(text: &str, query: &str, match_case: bool) -> Option<(usize, usize)> {
    if query.is_empty() {
        return None;
    }
    if match_case {
        return text.find(query).map(|at| (at, query.len()));
    }
    text.char_indices().find_map(|(at, _)| {
        let mut rest = text[at..].chars();
        for expected in query.chars() {
            if !rest.next()?.to_lowercase().eq(expected.to_lowercase()) {
                return None;
            }
        }
        Some((at, text.len() - at - rest.as_str().len()))
    })
}

/// Whether `range` neither starts nor ends inside a word.
fn is_whole_word(text: &str, range: std::ops::Range<usize>) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let splits = |at: usize| {
        text[..at].chars().next_back().is_some_and(word)
            && text[at..].chars().next().is_some_and(word)
    };
    !splits(range.start) && !splits(range.end)
}

// Limit the synchronous search to nearby text even for large files.
fn nearby_words(doc: &TextDocument, at: usize, prefix: &str) -> Vec<String> {
    let Some((line, _)) = doc.paragraph_at(at) else {
        return Vec::new();
    };
    let mut matches = Vec::new();
    for index in (line.saturating_sub(32)..=line).rev() {
        let Some(text) = doc.paragraph(index) else {
            break;
        };
        for word in text.unicode_words().take(256) {
            if word.len() > prefix.len()
                && word.starts_with(prefix)
                && !matches.iter().any(|known| known == word)
            {
                matches.push(word.to_owned());
                if matches.len() == 8 {
                    return matches;
                }
            }
        }
    }
    matches
}

impl Editor {
    fn document(&self) -> Result<Element> {
        let (position, saved, dirty, message) = (
            self.position.clone(),
            self.saved.clone(),
            self.dirty.clone(),
            self.message.clone(),
        );
        let selected = self.selected.clone();
        let has_text = self.has_text.clone();
        let search_from = self.search_from.clone();
        let editor = Document::edit(self.text.borrow().clone())
            .style(self.font.get()?)
            .wrap(self.wrap.get()?)
            .line_numbers(self.line_numbers.get()?)
            .highlight_caret_line(true)
            .completion_provider("", word_completions(nearby_words))
            .controller(&self.navigator)
            .on_change(move |_, doc| {
                dirty.set(doc.revision() != saved.get()?)?;
                message.set(String::new())
            })
            .on_selection_change(move |selection, doc, _| {
                selected.set(!selection.range().is_empty())?;
                has_text.set(!doc.is_empty())?;
                search_from.set(selection.range().end);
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

    /// Selects the next match after the selection, continuing from the top.
    fn find_next(&self) -> Result {
        let query = self.query.get()?;
        if query.is_empty() {
            return Ok(());
        }
        let match_case = self.match_case.get()?;
        let whole_words = self.whole_words.get()?;
        let doc = self.text.borrow().get()?;
        let text = doc.to_string();
        let from = self.search_from.get().min(text.len());
        for (start, wrapped) in [(from, false), (0, true)] {
            let mut start = start;
            while let Some((offset, len)) = find_match(&text[start..], &query, match_case) {
                let at = start + offset;
                if wrapped && at >= from {
                    break;
                }
                let end = at + len;
                start = at + text[at..].chars().next().map_or(1, char::len_utf8);
                if whole_words && !is_whole_word(&text, at..end) {
                    continue;
                }
                match self.navigator.select(&doc.revision(), at, end) {
                    Ok(true) => return self.message.set(String::new()),
                    Ok(false) => return self.message.set("The document changed".into()),
                    // Part of a grapheme, such as a letter without its accent.
                    Err(RuntimeError::TextEdit(_)) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        self.message.set(format!("No match for “{query}”"))
    }

    /// Moves the caret to the start of a line and the keyboard to the text.
    fn go_to_line(&self, cx: &mut EventContext) -> Result {
        let entered = self.line.get()?;
        let doc = self.text.borrow().get()?;
        let start = entered
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| doc.paragraph_start(n));
        let Some(at) = start else {
            return self
                .message
                .set(format!("Enter a line from 1 to {}", doc.paragraph_count()));
        };
        if !self.navigator.select(&doc.revision(), at, at)? {
            return self.message.set("The document changed".into());
        }
        self.message.set(String::new())?;
        let id = self.editor.get().ok_or_else(|| error("Missing editor"))?;
        let id = id.clone();
        cx.defer(move |ui| ui.focus(&id))?;
        Ok(())
    }

    fn show_find(&self, ui: &mut Runtime, field: &str) -> Result {
        self.finding.set(true)?;
        ui.flush(ui.now())?;
        let root = self
            .root
            .get()
            .ok_or_else(|| error("Editor is not mounted"))?;
        let id = ui
            .find_descendant(root, field)?
            .ok_or_else(|| error("Missing find bar"))?;
        ui.focus(&id)?;
        ui.text_command(&id, TextCommand::SelectAll)?;
        Ok(())
    }

    fn is_find_field(&self, ui: &Runtime, id: &WidgetId) -> Result<bool> {
        let Some(root) = self.root.get() else {
            return Ok(false);
        };
        Ok(ui.find_descendant(root, "query")?.as_ref() == Some(id)
            || ui.find_descendant(root, "line")?.as_ref() == Some(id))
    }

    fn find_bar(self: &Rc<Self>) -> Show {
        let app = self.clone();
        Show::new(&self.finding, move |_| {
            let (enter, next, line, close) = (app.clone(), app.clone(), app.clone(), app.clone());
            let bar = Row::new([
                Element::new(
                    "query",
                    SearchField::new(app.query.clone())
                        .placeholder("Find")
                        .on_key(move |_, key| match key {
                            SearchKey::Submit => enter.find_next(),
                            _ => Ok(()),
                        }),
                )
                .with_label("Find")
                .with_grow(1),
                // An inline toggle shows its name as help by itself.
                Element::new(
                    "match-case",
                    InlineToggle::new(app.match_case.clone(), "Match case").icon(Icon::MatchCase),
                ),
                Element::new(
                    "whole-words",
                    InlineToggle::new(app.whole_words.clone(), "Match whole words")
                        .icon(Icon::WholeWord),
                ),
                Element::new(
                    "next-help",
                    Tooltip::new(
                        Button::icon(Icon::ChevronDown, "Find next", move |_| next.find_next())
                            .key("next"),
                        "Find next (Enter)",
                    ),
                ),
                Element::new(
                    "line",
                    TextField::new(app.line.clone())
                        .placeholder("Go to line")
                        .on_submit(move |cx, _| line.go_to_line(cx)),
                )
                .with_label("Go to line"),
                Element::new(
                    "close-help",
                    Tooltip::new(
                        Button::icon(Icon::Close, "Close find", move |cx| {
                            close.finding.set(false)?;
                            let id = close.editor.get().ok_or_else(|| error("Missing editor"))?;
                            let id = id.clone();
                            cx.defer(move |ui| ui.focus(&id))?;
                            Ok(())
                        })
                        .key("close-find"),
                        "Close find",
                    ),
                ),
            ])
            .align(Align::Center);
            Element::new(
                "find-bar",
                Container::new(Element::new("find-row", bar))
                    .background_role(ColorRole::Surface)
                    .padding(MetricRole::ControlPaddingY),
            )
        })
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
        // A same-key redescription keeps the mounted editor.
        let id = self.editor.get().ok_or_else(|| error("Missing editor"))?;
        // An accepting modal still owns focus until its next update.
        if ui.can_focus(id)? {
            ui.focus(id)?;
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

    #[cfg(feature = "native")]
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

    fn menu_bar(self: &Rc<Self>, ui: &mut Runtime, content: Element) -> Result<MenuBar> {
        let available = self.busy.map(|busy| !busy)?;
        let mut file_items = Vec::new();
        for (key, title, icon, chord) in [
            ("new", "New", Icon::File, KeyChord::primary('n')),
            ("open", "Open…", Icon::Folder, KeyChord::primary('o')),
            ("save", "Save", Icon::Save, KeyChord::primary('s')),
            (
                "save-as",
                "Save as…",
                Icon::Download,
                KeyChord::primary('s').shifted(),
            ),
        ] {
            if key == "save" {
                file_items.push(MenuItem::separator());
            }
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
            let command = self.file_command.clone();
            file_items.push(
                MenuItem::command(ui, key, &id, move |_, receipt| command.set(Some(receipt)))?
                    .leading_icon(icon),
            );
        }

        let mut text_action = |key: &str,
                               label: &'static str,
                               command: TextCommand,
                               chord: KeyChord,
                               icon: Option<Icon>|
         -> Result<MenuItem> {
            let app = self.clone();
            // The fields handle the chord themselves. The command's context
            // keeps the focus from before the menu opened.
            let id = ui.register_command(
                label,
                CommandScope::Application,
                vec![],
                move |ui, context| {
                    let editor = app.editor.get().ok_or_else(|| error("Missing editor"))?;
                    let target = match &context.focused {
                        Some(focused) if app.is_find_field(ui, focused)? => focused,
                        _ => editor,
                    };
                    if ui.text_command(target, command)? != TextCommandOutcome::Handled {
                        app.message.set(format!("{label} unavailable"))?;
                    }
                    Ok(())
                },
            )?;
            let receipts = self.file_command.clone();
            let mut item =
                MenuItem::command(ui, key, &id, move |_, receipt| receipts.set(Some(receipt)))?
                    .shortcut(chord);
            item = match command {
                TextCommand::Cut | TextCommand::Copy => item.enabled(self.selected.read_only()),
                TextCommand::SelectAll => item.enabled(self.has_text.read_only()),
                _ => item,
            };
            if let Some(icon) = icon {
                item = item.leading_icon(icon);
            }
            Ok(item)
        };
        let mut edit_items = vec![
            text_action(
                "cut",
                "Cut",
                TextCommand::Cut,
                KeyChord::primary('x'),
                Some(Icon::Cut),
            )?,
            text_action(
                "copy",
                "Copy",
                TextCommand::Copy,
                KeyChord::primary('c'),
                Some(Icon::Copy),
            )?,
            text_action(
                "paste",
                "Paste",
                TextCommand::Paste,
                KeyChord::primary('v'),
                Some(Icon::Paste),
            )?,
            MenuItem::separator(),
            text_action(
                "select-all",
                "Select all",
                TextCommand::SelectAll,
                KeyChord::primary('a'),
                None,
            )?,
            MenuItem::separator(),
        ];
        for (key, title, field, letter) in [
            ("find", "Find…", "query", 'f'),
            ("go-to-line", "Go to line…", "line", 'g'),
        ] {
            let app = self.clone();
            let id = ui.register_command(
                title,
                CommandScope::Application,
                vec![KeyChord::primary(letter)],
                move |ui, _| app.show_find(ui, field),
            )?;
            let command = self.file_command.clone();
            edit_items.push(MenuItem::command(ui, key, &id, move |_, receipt| {
                command.set(Some(receipt))
            })?);
        }

        let refresh_on_change = || {
            let app = self.clone();
            move |cx: &mut EventContext, _| {
                let app = app.clone();
                cx.defer(move |ui| app.refresh(ui))?;
                Ok(())
            }
        };
        let font_items = vec![
            MenuItem::radio("monospace", &self.font, TextStyle::Monospace, "Monospace")
                .on_change(refresh_on_change()),
            MenuItem::radio("proportional", &self.font, TextStyle::Body, "Proportional")
                .on_change(refresh_on_change()),
        ];

        let theme = ui.theme();
        let mode = theme.mode_binding()?;
        let mut theme_items = Vec::new();
        for (key, label, choice) in [
            ("dark", "Dark", ThemeMode::Dark),
            ("light", "Light", ThemeMode::Light),
        ] {
            let theme = theme.clone();
            theme_items.push(
                MenuItem::new(key, label, move |_| theme.set_mode(choice).map(|_| ()))
                    .selected_signal(mode.map(move |current| *current == choice)?),
            );
        }

        let view_items = vec![
            MenuItem::toggle("wrap", &self.wrap, "Word wrap").on_change(refresh_on_change()),
            MenuItem::toggle("line-numbers", &self.line_numbers, "Line numbers")
                .on_change(refresh_on_change()),
            MenuItem::separator(),
            MenuItem::submenu("font", "Font", font_items),
            MenuItem::submenu("theme", "Theme", theme_items),
        ];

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
        let title_badge = Container::new(Element::new(
            "name",
            Label::new(name)
                .style(TextStyle::Caption)
                .overflow(TextOverflow::Ellipsis),
        ))
        .padding(MetricRole::ControlPaddingY)
        .size_limits(SizeLimits::new(
            Size::from([0, 0]),
            Constraints::new(Some(320.0), None)?,
        )?);

        Ok(MenuBar::new(
            ui,
            vec![
                MenuItem::submenu("file", "File", file_items),
                MenuItem::submenu("edit", "Edit", edit_items),
                MenuItem::submenu("view", "View", view_items),
            ],
        )?
        .trailing(Element::new("title", title_badge))
        .content(content))
    }

    fn mount(self: &Rc<Self>, ui: &mut Runtime) -> Result {
        let page = Column::new([self.document()?]).align(Align::Stretch);
        let paper = Container::new(Element::new("page", page))
            .background_role(ColorRole::Background)
            .padding(MetricRole::ContentMargin);
        let wrap_status = self
            .wrap
            .map(|wrapped| if *wrapped { "Wrap" } else { "No wrap" }.to_owned())?;
        let status = Container::new(Element::new(
            "status-row",
            Row::new([
                Element::new(
                    "message",
                    FileMessage {
                        command: self.file_command.clone(),
                        message: self.message.clone(),
                    },
                )
                .with_grow(1),
                Element::new(
                    "wrap-status",
                    Label::new(wrap_status)
                        .style(TextStyle::MonospaceCaption)
                        .color_role(ColorRole::Muted),
                ),
                Element::new(
                    "position",
                    Label::new(self.position.read_only())
                        .style(TextStyle::MonospaceCaption)
                        .color_role(ColorRole::Muted),
                ),
            ])
            .align(Align::Center)
            .gap(MetricRole::SectionGap),
        ))
        .background_role(ColorRole::Surface)
        .padding(MetricRole::ControlPaddingY);
        let workspace = Column::new([
            Element::new("find", self.find_bar()),
            Element::new("paper", paper).with_grow(1),
            Element::new("status-divider", Divider::new().spacing(0)),
            Element::new("status", status),
        ])
        .align(Align::Stretch)
        .gap(0);
        let chrome = self.menu_bar(ui, Element::new("workspace", workspace))?;
        let app = self.clone();
        let files = FileDialog::in_window(ui, &self.picker, Element::new("chrome", chrome))
            .on_outcome(move |_, outcome| match outcome {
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
            });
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
                ])
                .justify(Justify::End),
            ),
        ])
        .align(Align::Stretch);
        let dialogs = Dialog::new(
            self.confirm.clone(),
            Element::new("files", files),
            Element::new("prompt", prompt),
        );
        let root = ui.mount_tree(Element::new("app", dialogs))?;
        ui.flush(ui.now())?;
        let page = ui
            .find_descendant(&root, "page")?
            .ok_or_else(|| error("Missing document page"))?;
        let id = ui
            .find_descendant(&page, "editor")?
            .ok_or_else(|| error("Missing document editor"))?;
        self.editor
            .set(id.clone())
            .map_err(|_| error("Editor already mounted"))?;
        self.root
            .set(root)
            .map_err(|_| error("Editor already mounted"))?;
        ui.focus(&id)
    }
}

fn build(ui: &mut Runtime, folder: PathBuf) -> Result<Rc<Editor>> {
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
        line_numbers: ui.signal(true),
        navigator: DocumentController::new(ui),
        search_from: Rc::default(),
        finding: ui.signal(false),
        query: ui.signal(String::new()),
        match_case: ui.signal(true),
        whole_words: ui.signal(false),
        line: ui.signal(String::new()),
        font: ui.signal(TextStyle::Monospace),
        message: ui.signal(String::new()),
        position: ui.signal(String::new()),
        root: OnceCell::new(),
        editor: OnceCell::new(),
        selected: ui.signal(false),
        has_text: ui.signal(false),
        file_command: ui.signal(None),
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

/// Mounted text editor state kept alive for the lifetime of a host runtime.
pub struct MountedTextEditor {
    _editor: Rc<Editor>,
}

impl std::fmt::Debug for MountedTextEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountedTextEditor").finish_non_exhaustive()
    }
}

/// Mounts the text editor into `ui`.
///
/// On WebAssembly targets the editor starts in an in-memory `/workspace`
/// directory and opens `/workspace/welcome.txt`.
///
/// # Errors
/// Returns a [`RuntimeError`] if creating the file worker, dialogs or widget
/// tree fails.
pub fn mount(ui: &mut Runtime) -> Result<MountedTextEditor> {
    let folder = if cfg!(target_arch = "wasm32") {
        PathBuf::from("/workspace")
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    };
    let editor = build(ui, folder)?;
    #[cfg(target_arch = "wasm32")]
    {
        let _ = editor.start(Job::Open(PathBuf::from("/workspace/welcome.txt")));
    }
    Ok(MountedTextEditor { _editor: editor })
}

#[cfg(feature = "native")]
fn application(folder: PathBuf) -> Result<App<Rc<Editor>>> {
    Ok(App::new("Text editor", move |ui| Ok(build(ui, folder)?))
        .size(Size::from([920, 640]))?
        .min_size(Size::from([640, 400]))?
        .on_close(|_, app, _| app.close())
        .on_error(|_, app, e| match app.message.set(format!("Error: {e}")) {
            Ok(()) => ErrorAction::Retry,
            Err(_) => ErrorAction::Exit,
        }))
}

/// Runs the native CLI entry point (`--headless` or desktop window).
///
/// # Errors
/// Returns an error if arguments are invalid or running the editor fails.
#[cfg(feature = "native")]
pub fn run_cli() -> std::result::Result<(), Box<dyn std::error::Error>> {
    match std::env::args_os().nth(1) {
        Some(flag) if flag == "--headless" => session::run(),
        None => Ok(application(std::env::current_dir()?)?.run()?),
        _ => Err("Usage: pert-ui-example-text-editor [--headless]".into()),
    }
}
