//! The application's file format and worker. Never do disk I/O in a widget.
use pert_ui::{DirectoryRequest, DirectoryResponse, SendError, UiSender, list_directory};
use pert_ui_extras::document::TextDocument;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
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

pub(super) fn worker(ui: UiSender<Reply>) -> io::Result<mpsc::Sender<Job>> {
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
    Ok(send)
}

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
