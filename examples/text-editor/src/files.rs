//! The application's file format and worker. Never do disk I/O in a widget.
use pert_ui::{DirectoryRequest, DirectoryResponse, UiSender};
use pert_ui_extras::document::TextDocument;
use std::{io, path::PathBuf};

#[cfg(not(target_arch = "wasm32"))]
use pert_ui::{SendError, list_directory};
#[cfg(target_arch = "wasm32")]
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
#[cfg(not(target_arch = "wasm32"))]
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    sync::mpsc,
    thread,
    time::Duration,
};

pub(super) enum Job {
    List(DirectoryRequest),
    Open(PathBuf),
    Save(PathBuf, TextDocument),
}
pub(super) enum Reply {
    Listed(DirectoryResponse),
    Opened(PathBuf, io::Result<TextDocument>),
    Saved(PathBuf, TextDocument, io::Result<()>),
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(super) struct JobSender(mpsc::Sender<Job>);

#[cfg(not(target_arch = "wasm32"))]
impl JobSender {
    pub(super) fn send(&self, job: Job) -> Result<(), ()> {
        self.0.send(job).map_err(|_| ())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn worker(ui: UiSender<Reply>) -> io::Result<JobSender> {
    let (send, receive) = mpsc::channel();
    thread::Builder::new()
        .name("editor-files".into())
        .spawn(move || {
            for job in receive {
                let mut answer = match job {
                    Job::List(req) => {
                        let entries = list_directory(req.directory());
                        Reply::Listed(req.respond(entries))
                    }
                    Job::Open(path) => {
                        let result = read(&path);
                        Reply::Opened(path, result)
                    }
                    Job::Save(path, doc) => {
                        let result = save(&path, &doc);
                        Reply::Saved(path, doc, result)
                    }
                };
                loop {
                    match ui.send(answer) {
                        Ok(()) => break,
                        Err(SendError::Closed(_)) => return,
                        Err(SendError::Full(value)) => {
                            answer = value;
                            thread::sleep(Duration::from_millis(10));
                        }
                    }
                }
            }
        })?;
    Ok(JobSender(send))
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone)]
pub(super) struct JobSender {
    ui: UiSender<Reply>,
    files: Rc<RefCell<BTreeMap<PathBuf, String>>>,
}

#[cfg(target_arch = "wasm32")]
impl JobSender {
    pub(super) fn send(&self, job: Job) -> Result<(), ()> {
        let reply = match job {
            Job::List(req) => {
                let dir = req.directory().to_path_buf();
                let entries: Vec<pert_ui::DirectoryEntry> = self
                    .files
                    .borrow()
                    .iter()
                    .filter(|(path, _)| path.parent() == Some(dir.as_path()))
                    .map(|(path, body)| {
                        pert_ui::DirectoryEntry::new(path.clone(), pert_ui::EntryKind::File)
                            .with_size(body.len() as u64)
                    })
                    .collect();
                Reply::Listed(req.respond(Ok(entries)))
            }
            Job::Open(path) => {
                let result = self
                    .files
                    .borrow()
                    .get(&path)
                    .cloned()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "File not found"))
                    .and_then(|text| {
                        TextDocument::new(&text)
                            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
                    });
                Reply::Opened(path, result)
            }
            Job::Save(path, doc) => {
                self.files
                    .borrow_mut()
                    .insert(path.clone(), doc.to_string());
                Reply::Saved(path, doc, Ok(()))
            }
        };
        self.ui.send(reply).map_err(|_| ())
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn worker(ui: UiSender<Reply>) -> io::Result<JobSender> {
    let mut files = BTreeMap::new();
    files.insert(
        PathBuf::from("/workspace/welcome.txt"),
        concat!(
            "Welcome to the pert-ui text editor (WebAssembly preview)\n",
            "\n",
            "Try editing text, using Find (Ctrl/Cmd+F), Go to line (Ctrl/Cmd+G),\n",
            "word completions (Ctrl+Space), or opening another sample file from\n",
            "File -> Open.\n",
            "\n",
            "Files in this browser preview live in an in-memory /workspace folder.\n",
            "Saving updates the in-memory copy and clears the dirty indicator.\n",
        )
        .to_owned(),
    );
    files.insert(
        PathBuf::from("/workspace/notes.md"),
        concat!(
            "# Project Notes\n",
            "\n",
            "- Retained layout and text shaping via Parley\n",
            "- WebGPU rendering with automatic CPU fallback\n",
            "- In-window FileDialog backed by virtual files on wasm32\n",
        )
        .to_owned(),
    );
    files.insert(
        PathBuf::from("/workspace/example.rs"),
        concat!(
            "fn fibonacci(n: u32) -> u64 {\n",
            "    let (mut a, mut b) = (0, 1);\n",
            "    for _ in 0..n {\n",
            "        (a, b) = (b, a + b);\n",
            "    }\n",
            "    a\n",
            "}\n",
        )
        .to_owned(),
    );
    Ok(JobSender {
        ui,
        files: Rc::new(RefCell::new(files)),
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn read(path: &Path) -> io::Result<TextDocument> {
    if !path.metadata()?.is_file() {
        return Err(io::Error::other("Choose a regular file"));
    }
    let mut text = String::new();
    let limit = TextDocument::MAX_BYTES + TextDocument::MAX_PARAGRAPHS;
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_string(&mut text)?;
    if text.len() > limit {
        return Err(io::Error::other("File is too large"));
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    TextDocument::new(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

// Finish the entire write before replacing a previous file. A name collision
// refuses the save and never opens or removes someone else's temporary file.
#[cfg(not(target_arch = "wasm32"))]
fn save(path: &Path, doc: &TextDocument) -> io::Result<()> {
    let permissions = match path.symlink_metadata() {
        Ok(meta) if !meta.is_file() || meta.permissions().readonly() => {
            return Err(io::Error::other("Choose a writable regular file"));
        }
        Ok(meta) => Some(meta.permissions()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let temp = path.with_file_name(format!(".pert-editor-{}.tmp", std::process::id()));
    if temp == path {
        return Err(io::Error::other("Reserved temporary file name"));
    }
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.write(true).create_new(true).open(&temp)?;
    let result = (|| {
        file.write_all(doc.to_string().as_bytes())?;
        if let Some(p) = permissions {
            file.set_permissions(p)?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if let Err(error) = result {
        if let Err(cleanup) = fs::remove_file(&temp) {
            return Err(io::Error::other(format!(
                "{error}. Temporary file cleanup failed: {cleanup}"
            )));
        }
        return Err(error);
    }
    Ok(())
}
