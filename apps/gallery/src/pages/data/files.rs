//! The file browser over a synthetic sample library, answered through a
//! mailbox as a host answers from a worker thread.
use crate::card::{Beside, Sheet, wide_page};
use crate::gallery::{help, label, section, stage, toggle};
use pert_ui::live::*;
use pert_ui::prelude::*;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::{
    cell::{OnceCell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

/// The library's root folder.
pub(crate) const ROOT: &str = "/Library";

/// Lists a folder of the synthetic library. Pure and `Send`, so a worker can
/// call it, as a real host would call `list_directory`.
pub(crate) fn listing(directory: &Path) -> Result<Vec<DirectoryEntry>, ListingError> {
    let at = |name: &str| directory.join(name);
    // Sizes and times are made up from the name, so they are the same on
    // every run and differ enough to sort by.
    let seed = |name: &str| {
        name.bytes().fold(7_u64, |hash, byte| {
            hash.wrapping_mul(31).wrapping_add(u64::from(byte))
        })
    };
    let modified = |name: &str| {
        // 2026-01-01 00:00 UTC, plus up to a year.
        std::time::SystemTime::UNIX_EPOCH
            + Duration::from_secs(1_767_225_600 + seed(name) % (365 * 24 * 60 * 60))
    };
    let folder = |name: &str| {
        DirectoryEntry::new(at(name), EntryKind::Directory).with_modified(modified(name))
    };
    let file = |name: &str| {
        DirectoryEntry::new(at(name), EntryKind::File)
            .with_size(seed(name) % 40_000_000)
            .with_modified(modified(name))
    };
    let numbered = |prefix: &str, count: usize| {
        (1..=count)
            .map(|index| file(&format!("{prefix}-{index:02}.wav")))
            .collect::<Vec<_>>()
    };
    let relative = directory
        .strip_prefix(ROOT)
        .map_err(|_| ListingError::new(ListingErrorKind::NotFound, "outside the sample library"))?;
    let parts: Vec<&str> = relative
        .components()
        .map(|component| match component {
            std::path::Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| ListingError::new(ListingErrorKind::NotFound, "No such folder"))?;
    Ok(match parts.as_slice() {
        [] => vec![
            folder("Drums"),
            folder("Synths"),
            folder("Projects"),
            folder("Locked"),
            // A link reports its own size and time, as `list_directory` does.
            DirectoryEntry::new(
                at("Latest project"),
                EntryKind::Symlink(LinkTarget::Directory),
            )
            .with_size(18)
            .with_modified(modified("Latest project")),
            DirectoryEntry::new(at("Old link"), EntryKind::Symlink(LinkTarget::Broken))
                .with_size(24)
                .with_modified(modified("Old link")),
            file("SID-collection.txt"),
            folder(".cache").with_hidden(true),
            file(".library-index").with_hidden(true),
            DirectoryEntry::unreadable(
                at("damaged.bin"),
                ListingError::new(ListingErrorKind::Other, "the entry could not be read"),
            ),
        ],
        ["Drums"] => vec![folder("Kicks"), folder("Snares"), file("loop-120.wav")],
        ["Drums", "Kicks"] => numbered("sid-kick", 40),
        ["Drums", "Snares"] => numbered("snare", 12),
        ["Synths"] => vec![folder("Pads"), file("bass.wav"), file("lead.wav")],
        ["Synths", "Pads"] => numbered("pad", 6),
        ["Projects"] | ["Latest project"] => {
            vec![folder("Mixes"), file("song.project"), file("notes.txt")]
        }
        ["Projects", "Mixes"] | ["Latest project", "Mixes"] => vec![],
        [".cache"] => numbered("waveform", 3),
        ["Locked"] => {
            return Err(ListingError::new(
                ListingErrorKind::PermissionDenied,
                "Permission denied",
            ));
        }
        _ => {
            // A host tells a file from a missing path, so that the path of a
            // file can be typed.
            let is_file = directory
                .parent()
                .and_then(|parent| listing(parent).ok())
                .is_some_and(|entries| entries.iter().any(|entry| entry.path() == directory));
            return Err(if is_file {
                ListingError::new(ListingErrorKind::NotADirectory, "Not a folder")
            } else {
                ListingError::new(ListingErrorKind::NotFound, "No such folder")
            });
        }
    })
}

/// Sends a response produced on the UI thread, which must not wait: when the
/// mailbox is full the response joins `backlog`, which the mailbox handler
/// delivers after the queued values. A closed mailbox means the page and its
/// browser are gone, so the response has nowhere to go and is dropped.
pub(crate) fn send_or_keep<T: Send + 'static>(
    sender: &UiSender<T>,
    backlog: &RefCell<Vec<T>>,
    response: T,
) {
    match sender.send(response) {
        Ok(()) | Err(SendError::Closed(_)) => {}
        Err(SendError::Full(refused)) => backlog.borrow_mut().push(refused),
    }
}

/// The response that arrived and, after it, those that found the mailbox full.
fn with_backlog<T>(response: T, backlog: &RefCell<Vec<T>>) -> impl Iterator<Item = T> {
    let queued = std::mem::take(&mut *backlog.borrow_mut());
    std::iter::once(response).chain(queued)
}

/// Starts the one thread that lists folders slowly, and returns its bounded
/// queue. The thread exits once the queue's sender drops or the page is gone.
#[cfg(not(target_arch = "wasm32"))]
fn slow_listing_worker(answers: UiSender<DirectoryResponse>) -> SyncSender<DirectoryRequest> {
    let (requests, queue) = sync_channel::<DirectoryRequest>(64);
    let _ = std::thread::Builder::new()
        .name("gallery-slow-listing".to_owned())
        .spawn(move || {
            for request in queue {
                std::thread::sleep(Duration::from_millis(600));
                let listing = listing(request.directory());
                let mut response = request.respond(listing);
                // A worker may wait: retry while the mailbox is full.
                while let Err(error) = answers.send(response) {
                    match error {
                        SendError::Full(refused) => response = refused,
                        // The page and its browser are gone.
                        SendError::Closed(_) => return,
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        });
    requests
}

/// Lists a folder of the library together with the folders the page created
/// in it. A created folder lists as empty, apart from what was created in it.
pub(crate) fn listing_with(
    directory: &Path,
    created: &[PathBuf],
) -> Result<Vec<DirectoryEntry>, ListingError> {
    let made = || {
        created
            .iter()
            .filter(|path| path.parent() == Some(directory))
            // The page keeps no time for a folder it made, so its time shows
            // blank, as an unknown value does.
            .map(|path| DirectoryEntry::new(path, EntryKind::Directory))
    };
    match listing(directory) {
        Ok(mut entries) => {
            entries.extend(made());
            Ok(entries)
        }
        Err(error)
            if error.kind() == ListingErrorKind::NotFound
                && created.iter().any(|path| path == directory) =>
        {
            Ok(made().collect())
        }
        Err(error) => Err(error),
    }
}

/// The page as host: creates `target` in its list of created folders, by the
/// rules a filesystem would apply. The parent must list, so a folder that
/// cannot be read is refused, and a name that is taken is refused.
pub(crate) fn create_folder(
    created: &mut Vec<PathBuf>,
    operation: &FileOperation,
) -> Result<(), FileOperationError> {
    let FileOperation::CreateFolder { parent, .. } = operation else {
        return Err(FileOperationError::new(
            FileOperationErrorKind::Other,
            "the page only creates folders",
        ));
    };
    let target = operation.target();
    let entries = listing_with(parent, created).map_err(|error| {
        let kind = match error.kind() {
            ListingErrorKind::PermissionDenied => FileOperationErrorKind::PermissionDenied,
            ListingErrorKind::NotFound => FileOperationErrorKind::NotFound,
            _ => FileOperationErrorKind::Other,
        };
        FileOperationError::new(kind, error.message())
    })?;
    if entries.iter().any(|entry| entry.path() == target) {
        return Err(FileOperationError::new(
            FileOperationErrorKind::AlreadyExists,
            "something of that name is there already",
        ));
    }
    created.push(target);
    Ok(())
}

pub(crate) fn file_browser(ui: &mut Runtime) -> Result<Element, crate::GalleryError> {
    // The mailbox stands in for the channel back from a worker thread: its
    // handler runs on the UI thread at the start of a flush and delivers.
    let slot: Rc<OnceCell<FileBrowserController>> = Rc::new(OnceCell::new());
    let deliveries = ui.signal((0_u32, 0_u32));
    // Responses produced on the UI thread while the mailbox was full. A full
    // mailbox has undelivered values, so its handler runs at the next flush
    // and delivers these after them; none is lost.
    let backlog: Rc<RefCell<Vec<DirectoryResponse>>> = Rc::default();
    let (target, counts, waiting) = (slot.clone(), deliveries.clone(), backlog.clone());
    let mailbox = ui.mailbox(Capacity::new(64)?, move |_, response: DirectoryResponse| {
        let Some(controller) = target.get() else {
            return Ok(());
        };
        for response in with_backlog(response, &waiting) {
            let (applied, stale) = counts.get()?;
            counts.set(match controller.deliver(response)? {
                ListingDelivery::Stale => (applied, stale + 1),
                _ => (applied + 1, stale),
            })?;
        }
        Ok(())
    })?;
    let slow = ui.signal(false);
    let (sender, latency) = (mailbox.sender(), slow.clone());
    // One bounded background worker serves slow-listing requests rather than
    // spawning an unbounded thread per navigation; it exits once its sender
    // drops at runtime shutdown.
    #[cfg(not(target_arch = "wasm32"))]
    let worker = OnceCell::new();
    let controller = FileBrowserController::new(
        ui,
        ListSelection::new(ui, SelectionMode::Multiple),
        [ROOT],
        move |request| {
            // The callback must not block: a slow listing waits on a worker thread.
            #[cfg(not(target_arch = "wasm32"))]
            let request = if latency.get().unwrap_or(false) {
                let worker = worker.get_or_init(|| slow_listing_worker(sender.clone()));
                match worker.try_send(request) {
                    Ok(()) => return,
                    // A worker that cannot take it leaves the listing to the page.
                    Err(TrySendError::Full(request) | TrySendError::Disconnected(request)) => {
                        request
                    }
                }
            } else {
                request
            };
            #[cfg(target_arch = "wasm32")]
            let _ = &latency;
            let listing = listing(request.directory());
            send_or_keep(&sender, &backlog, request.respond(listing));
        },
    )
    .map_err(ApplicationError::new)?;
    // `~` in a typed path; an application gives the user's home folder.
    controller.set_home(ROOT).map_err(ApplicationError::new)?;
    let _ = slot.set(controller.clone());
    let opened = ui.signal("Double-click a file or press Enter on it.".to_owned());
    let sink = opened.clone();
    // The runtime keeps the mailbox until it shuts down, as the browser
    // that answers through it lives as long as the gallery.
    ui.keep_alive(mailbox);
    controller.on_open(move |_, entry| sink.set(format!("Opened {}", entry.path().display())));
    let paths = controller.clone();
    let selected = controller.selection().selected().map(move |keys| {
        let mut names: Vec<String> = keys
            .iter()
            .filter_map(|key| paths.path_of(key))
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        names.sort();
        match names.len() {
            0 => "Selected: nothing".to_owned(),
            _ => format!("Selected: {}", names.join(", ")),
        }
    })?;
    let counted = deliveries.map(|(applied, stale)| {
        format!("Listings applied: {applied}; stale results dropped: {stale}")
    })?;
    Ok(wide_page([section(
        "browser-section",
        "Browse the sample library",
        [
            Wrap::new([toggle(
                "slow",
                if cfg!(target_arch = "wasm32") {
                    "Slow listing (desktop worker thread)"
                } else {
                    "Slow listing (600 ms)"
                },
                &slow,
            )])
            .key("browser-controls")
            .structural(),
            stage(
                "browser-stage",
                360,
                Element::new(
                    "library",
                    FileBrowser::new(&controller, 24.0)?
                        .actions(true)
                        .folder_filter(true)
                        .sizing(pert_ui::SplitSizing::ratio(0.35)?),
                ),
            ),
            Element::new("opened", Label::new(opened.read_only())),
            Element::new("selected", Label::new(selected)),
            Element::new("deliveries", Label::new(counted)),
            help(
                "browser-help",
                "Navigation and filters",
                "Double-click an entry or press Enter to open it. Backspace goes up one level. Filter entries searches the current folder. Filter folders searches only folders already listed. Drag the divider left for longer names.",
            ),
            help(
                "browser-actions",
                "Typing, hidden files and refresh",
                if cfg!(target_os = "macos") {
                    "Type the start of a name to find it in the list or the tree. Cmd+L opens a field for a path: try ~/Drums/Kicks or Drums/loop-120.wav. Cmd+Shift+. shows or leaves out hidden files. Cmd+R lists the folder again."
                } else {
                    "Type the start of a name to find it in the list or the tree. Ctrl+L opens a field for a path: try ~/Drums/Kicks or Drums/loop-120.wav. Ctrl+H shows or leaves out hidden files. F5 lists the folder again."
                },
            ),
            help(
                "browser-sort",
                "Sorting and links",
                "Click Name, Size or Modified to sort. Click again to reverse the order. Folders stay first and times use UTC. Latest project links to Projects. Locked demonstrates a listing error.",
            ),
            help(
                "browser-delay",
                "Late listings",
                if cfg!(target_arch = "wasm32") {
                    "The host supplies the entries without reading the disk. On desktop, turning on Slow listing waits 600 ms on a worker thread and discards stale replies; in the single-threaded browser demo listings deliver immediately. Open Drums and then Kicks to try scrolling."
                } else {
                    "The host supplies the entries without reading the disk. Turn on Slow listing, refresh and open another folder within 600 ms. The browser discards the late reply. Open Drums and then Kicks to try scrolling."
                },
            ),
        ],
    )]))
}

/// A still of the first multi-file request, with no second modal session.
fn picker_preview() -> Element {
    let line = |key: &str, icon: Icon, text: &str| {
        Label::new(RichText::new().icon(icon).gap().text(text.to_owned())).key(key)
    };
    let places = Column::new([
        Label::new("Places").style(TextStyle::Caption).key("title"),
        line("drums", Icon::Folder, "Drums"),
        line("projects", Icon::Folder, "Projects"),
    ])
    .key("places");
    let sample = |key: &str, name: &str, selected: bool| {
        let (icon, background, ink) = if selected {
            (
                Icon::Check,
                ColorRole::PrimaryContainer,
                ColorRole::OnPrimaryContainer,
            )
        } else {
            (Icon::File, ColorRole::Surface, ColorRole::OnSurface)
        };
        Container::new(
            Label::new(RichText::new().icon(icon).gap().text(name.to_owned()))
                .color_role(ink)
                .key("name"),
        )
        .background_role(background)
        .padding(MetricRole::ItemGap)
        .key(key)
    };
    let files = Sheet::new([
        line("path", Icon::Folder, "Library  /  Drums  /  Kicks"),
        sample("first", "sid-kick-01.wav", true),
        sample("second", "sid-kick-02.wav", false),
        sample("third", "sid-kick-03.wav", true),
    ])
    .gap(MetricRole::ItemGap)
    .key("samples");
    Container::new(
        Sheet::new([
            label("title", "Open files · Preview"),
            Beside::new(places, 156., files, 240.).key("panes"),
            Label::new("2 files selected")
                .style(TextStyle::Caption)
                .key("summary"),
        ])
        .gap(MetricRole::ItemGap)
        .key("content"),
    )
    .padding(MetricRole::GroupPadding)
    .background_role(ColorRole::SurfaceContainer)
    .border_role(ColorRole::PanelBorder)
    .shadow_role(pert_ui::Shadow::POPUP, ColorRole::Shadow)
    .key("picker-preview")
}

/// What the page says about an ended file dialog session.
fn describe(outcome: FileDialogOutcome) -> String {
    match outcome {
        FileDialogOutcome::Accepted(selection) => {
            let paths: Vec<String> = selection
                .paths()
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            match selection.filter() {
                Some(filter) => format!("Chose {} as {filter}", paths.join(", ")),
                None => format!("Chose {}", paths.join(", ")),
            }
        }
        FileDialogOutcome::Cancelled => "Cancelled".to_owned(),
        other => format!("Ended without a choice: {other:?}"),
    }
}

/// A dialog's error as a button action reports it.
fn as_runtime_error(error: FileDialogError) -> RuntimeError {
    match error {
        FileDialogError::Runtime(error) => error,
        error => ApplicationError::new(error).into(),
    }
}

/// A file dialog over the same synthetic library, one request per button.
pub(crate) fn file_dialog(ui: &mut Runtime) -> Result<Element, crate::GalleryError> {
    let slot: Rc<OnceCell<FileDialogController>> = Rc::new(OnceCell::new());
    let backlog: Rc<RefCell<Vec<DirectoryResponse>>> = Rc::default();
    let (target, waiting) = (slot.clone(), backlog.clone());
    let mailbox = ui.mailbox(Capacity::new(64)?, move |_, response: DirectoryResponse| {
        let Some(dialog) = target.get() else {
            return Ok(());
        };
        for response in with_backlog(response, &waiting) {
            dialog.deliver(response)?;
        }
        Ok(())
    })?;
    let sender = mailbox.sender();
    // The folders the dialog created: the synthetic library has no disk, so
    // the page keeps them and lists them with the library.
    let created: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
    let listed = created.clone();
    let dialog = FileDialogController::new(ui, [ROOT], move |request| {
        let listing = listing_with(request.directory(), &listed.borrow());
        send_or_keep(&sender, &backlog, request.respond(listing));
    })
    .map_err(ApplicationError::new)?;
    // The host's side of New folder: perform the operation, here against
    // the page's own list, and answer through a mailbox as a worker would.
    // The operation is done before it is answered, so an answer the mailbox
    // cannot take yet is kept and delivered later, never reported as a
    // request the host could not take.
    let (answers, kept) = (slot.clone(), Rc::new(RefCell::new(Vec::new())));
    let held = kept.clone();
    let operations = ui.mailbox(
        Capacity::new(8)?,
        move |_, response: FileOperationResponse| {
            let Some(dialog) = answers.get() else {
                return Ok(());
            };
            for response in with_backlog(response, &held) {
                dialog.deliver_operation(response)?;
            }
            Ok(())
        },
    )?;
    let answer = operations.sender();
    let dialog = dialog.on_file_operation(move |request| {
        let result = create_folder(&mut created.borrow_mut(), request.operation());
        send_or_keep(&answer, &kept, request.respond(result));
        Ok(())
    })?;
    ui.keep_alive(operations);
    // The memory is the application's: a host decodes it from its settings
    // at startup and stores `encode()` after an accepted outcome. The page
    // shows that document instead of writing a file.
    let memory = FileDialogMemory::new();
    let dialog = dialog.with_memory(&memory);
    let place = |label: &str, folder: &str| FilePlace::new(label, Path::new(ROOT).join(folder));
    dialog.places().set(vec![
        place("Drums", "Drums").map_err(ApplicationError::new)?,
        place("Projects", "Projects").map_err(ApplicationError::new)?,
    ])?;
    dialog.set_home(ROOT).map_err(ApplicationError::new)?;
    let _ = slot.set(dialog.clone());
    ui.keep_alive(mailbox);
    let report = ui.signal("Open a dialog to choose something.".to_owned());
    let stored = ui.signal(memory.encode());
    // `first` is where a purpose starts until it has a remembered folder: an
    // explicit starting folder would otherwise take precedence over it.
    let opener = |key: &str, title: &str, request: FileDialogRequest, first: Option<&[&str]>| {
        let (dialog, memory) = (dialog.clone(), memory.clone());
        let first = first.map(|parts| {
            parts
                .iter()
                .fold(PathBuf::from(ROOT), |path, segment| path.join(segment))
        });
        Element::new(
            key,
            Button::new(title, move |_| {
                let request = match &first {
                    Some(first) if memory.last_folder(request.context_key()).is_none() => request
                        .clone()
                        .start_folder(first)
                        .map_err(as_runtime_error)?,
                    _ => request.clone(),
                };
                match dialog.open(request) {
                    // A press while a session is open is ignored.
                    Ok(()) | Err(FileDialogError::Busy) => Ok(()),
                    Err(error) => Err(as_runtime_error(error)),
                }
            }),
        )
    };
    let asked = |mode: FileDialogMode, context: &str| {
        FileDialogRequest::new(mode)
            .context(context)
            .map_err(ApplicationError::new)
    };
    let wav = FileFilter::new("wav", "Samples (*.wav)", ["wav"]).map_err(ApplicationError::new)?;
    let text = FileFilter::new("text", "Notes (*.txt)", ["txt"]).map_err(ApplicationError::new)?;
    let all = FileFilter::all("all", "All files").map_err(ApplicationError::new)?;
    let buttons = Wrap::new([
        opener(
            "open-file",
            "Open file…",
            asked(FileDialogMode::OpenFile, "open-sample")?
                .filters([wav.clone(), text.clone(), all.clone()])
                .map_err(ApplicationError::new)?,
            None,
        ),
        opener(
            "open-files",
            "Open files…",
            asked(FileDialogMode::OpenFiles, "open-samples")?,
            Some(&["Drums", "Kicks"]),
        ),
        opener(
            "choose-folder",
            "Choose folder…",
            asked(FileDialogMode::ChooseFolder, "choose-folder")?,
            None,
        ),
        opener(
            "save",
            "Save as…",
            asked(FileDialogMode::SaveFile, "save-notes")?
                .title("Save notes")
                // Notes first, so the suggested name completes to notes.txt.
                .filters([text, wav, all])
                .and_then(|request| request.suggested_name("notes"))
                .map_err(ApplicationError::new)?,
            Some(&["Projects"]),
        ),
    ]);
    let anchor = Element::new(
        "dialog-anchor",
        Column::new([
            Element::new("dialog-buttons", buttons),
            Element::new("dialog-result", Label::new(report.read_only())),
            Element::new(
                "dialog-memory-title",
                Label::new("What a host stores between sessions:").style(TextStyle::Caption),
            ),
            Element::new(
                "dialog-memory",
                Label::new(stored.read_only()).style(TextStyle::MonospaceCaption),
            ),
        ])
        .gap(MetricRole::ItemGap),
    );
    Ok(section(
        "dialog-section",
        "Choose files, a folder or a save location",
        [
            picker_preview(),
            help(
                "dialog-help",
                "Places, new folders and save confirmation",
                "Each request remembers its last accepted folder and file type. Sorting and the choice to show hidden files are shared. New folders live in the sample library until you quit. Save as suggests notes.txt in Projects. Confirm to replace it or choose another type to change the extension.",
            ),
            Element::new(
                "file-dialog-panel",
                FileDialog::in_window(ui, &dialog, anchor).on_outcome(move |_, outcome| {
                    // An accepted session has written the memory: this
                    // is where a host stores the document.
                    stored.set(memory.encode())?;
                    report.set(describe(outcome))
                }),
            ),
        ],
    ))
}
