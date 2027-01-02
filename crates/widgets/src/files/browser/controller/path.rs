//! Going to a folder or a file by typing its path.
//!
//! The browser moves only once the host has listed the folder, so a path that
//! leads nowhere changes nothing.
use super::{FileBrowserController, Listing};
use crate::{
    Icon, PickChoice, PickItem, PickPending, PickStatus, QuickPickController, RuntimeError, Signal,
    StateOwner, StringRole,
    files::browser::{
        DirectoryEntry, FileBrowserError, ListingErrorKind, named, path_is_valid_folder,
        paths_equivalent, view::visible_name,
    },
};
use std::{
    cell::RefCell,
    path::{Component, MAIN_SEPARATOR, Path, PathBuf, is_separator},
};

/// The key of the path as it is typed, before the folders it may continue
/// with. Their keys are the browser's row keys, which start with `p`.
const TYPED: &str = "typed";

/// Where a typed path that was chosen leads, once the host has answered.
#[derive(Clone, PartialEq)]
struct Going {
    /// Which choice this is the outcome of.
    choice: u64,
    /// `None` while the host has not answered.
    outcome: Option<Result<(), String>>,
}
/// The listing a chosen path waits for.
struct Wait {
    folder: PathBuf,
    /// The file to make active in it, when the path is not a folder itself.
    file: Option<PathBuf>,
}

pub(super) struct PathEntry {
    picker: QuickPickController,
    home: RefCell<Option<PathBuf>>,
    /// The text the suggestions were made for.
    text: RefCell<String>,
    /// The folder whose folders are suggested.
    suggesting: RefCell<Option<PathBuf>>,
    going: Signal<Going>,
    wait: RefCell<Option<Wait>>,
}
impl PathEntry {
    pub(super) fn new(ui: &impl StateOwner) -> Self {
        Self {
            picker: QuickPickController::new(ui),
            home: RefCell::default(),
            text: RefCell::default(),
            suggesting: RefCell::default(),
            going: ui.signal(Going {
                choice: 0,
                outcome: None,
            }),
            wait: RefCell::default(),
        }
    }
    /// Whether an answer for `folder` is waited for here.
    pub(super) fn wants(&self, folder: &Path) -> bool {
        let wait = self.wait.borrow();
        let mut suggesting = self.suggesting.borrow_mut();
        // Kept while a choice is pending: the picker comes back if it fails.
        if matches!(self.picker.status(), Ok(PickStatus::Closed) | Err(_)) {
            suggesting.take();
        }
        [wait.as_ref().map(|wait| &wait.folder), suggesting.as_ref()]
            .into_iter()
            .flatten()
            .any(|wanted| paths_equivalent(wanted, folder))
    }
}

/// The path `text` names, seen from `current`. `.` and `..` are resolved in
/// the text, as the parent folder is everywhere in the browser; what is above
/// the start of a relative path stays `..`.
///
/// Empty for a Windows network path that has no share yet, which the platform
/// would read as a folder of the current drive.
fn resolve(text: &str, current: &Path, home: Option<&Path>) -> PathBuf {
    let network = cfg!(windows) && text.chars().take_while(|at| is_separator(*at)).count() > 1;
    if network
        && !matches!(
            Path::new(text).components().next(),
            Some(Component::Prefix(_))
        )
    {
        return PathBuf::new();
    }
    let from_home = home.zip(text.strip_prefix('~')).and_then(|(home, rest)| {
        let below = rest
            .strip_prefix(is_separator)
            .or(rest.is_empty().then_some(""))?;
        Some(home.join(below.trim_start_matches(is_separator)))
    });
    let path = from_home.unwrap_or_else(|| current.join(text));
    let mut resolved = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match resolved.components().next_back() {
                Some(Component::Normal(_)) => {
                    resolved.pop();
                }
                None | Some(Component::ParentDir) => resolved.push(component),
                Some(_) => {}
            },
            component => resolved.push(component),
        }
    }
    if resolved.as_os_str().is_empty() {
        resolved.push(Component::CurDir);
    }
    resolved
}

impl FileBrowserController {
    /// Gives the browser the user's home folder, which a typed path reaches as
    /// `~`. The library does not look it up; without this, `~` is an ordinary
    /// name. A later call replaces it.
    ///
    /// # Errors
    /// [`FileBrowserError::InvalidHome`] for a path that is empty (or on
    /// Windows a drive without its separator, such as `C:`); the earlier home
    /// folder then stays.
    ///
    /// ```
    /// use pert_ui_widgets::{FileBrowserController, ListSelection, Runtime, SelectionMode};
    /// let ui = Runtime::with_fonts(pert_ui_widgets::FontSource::none());
    /// let selection = ListSelection::new(&ui, SelectionMode::Single);
    /// let files = FileBrowserController::new(&ui, selection, ["/"], |_| {})?;
    /// files.set_home("/home/ada")?;
    /// assert!(files.set_home("").is_err());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn set_home(&self, home: impl Into<PathBuf>) -> Result<(), FileBrowserError> {
        let home = home.into();
        if !path_is_valid_folder(&home) {
            return Err(FileBrowserError::InvalidHome(home));
        }
        self.0.path.home.replace(Some(home));
        Ok(())
    }

    /// The picker a path is typed in.
    pub(in crate::files::browser) fn path_picker(&self) -> QuickPickController {
        self.0.path.picker.clone()
    }
    /// Opens the picker on the current folder, unless it is open.
    pub(in crate::files::browser) fn type_path(&self) -> Result<(), RuntimeError> {
        let path = &self.0.path;
        if path.picker.status()? == PickStatus::Open {
            return Ok(());
        }
        self.stop_going()?;
        // A name that is not UTF-8 cannot be edited as text, and a relative
        // path would be read from the current folder.
        let current = self.0.current.get()?;
        let absolute = current.to_str().filter(|_| current.has_root());
        let mut text = absolute.unwrap_or_default().to_owned();
        if !text.is_empty() && !text.ends_with(is_separator) {
            text.push(MAIN_SEPARATOR);
        }
        let items = self.suggest(&text)?;
        path.picker.open_with(text, items)?;
        self.dispatch()
    }
    /// Follows the text typed in the picker.
    pub(in crate::files::browser) fn path_typed(&self) -> Result<(), RuntimeError> {
        let path = &self.0.path;
        let text = path.picker.query().get()?;
        if path.picker.status()? != PickStatus::Open || *path.text.borrow() == text {
            return Ok(());
        }
        let items = self.suggest(&text)?;
        path.picker.set_items(items)?;
        path.picker.clear_message()?;
        self.dispatch()
    }
    /// Suggests again after a listing or the choice of hidden folders changed.
    pub(super) fn suggest_again(&self) -> Result<(), RuntimeError> {
        let path = &self.0.path;
        if path.picker.status()? != PickStatus::Open {
            return Ok(());
        }
        let text = path.text.borrow().clone();
        path.picker.set_items(self.suggest(&text)?)
    }
    /// The path `text` names, then the folders it may continue with, as far as
    /// their folder is listed. Asks for its listing when there is none.
    fn suggest(&self, text: &str) -> Result<Vec<PickItem>, RuntimeError> {
        let path = &self.0.path;
        let current = self.0.current.get()?;
        let home = path.home.borrow();
        let resolve = |text| resolve(text, &current, home.as_deref());
        let typed = (!text.trim().is_empty())
            .then(|| resolve(text))
            .filter(|typed| path_is_valid_folder(typed));
        let (above, name) = text.split_at(text.rfind(is_separator).map_or(0, |at| at + 1));
        let folder = resolve(above);
        path.text.replace(text.to_owned());

        let listings = self.0.listings.get()?;
        let listing = listings.0.get(&folder);
        if listing.is_none()
            && path_is_valid_folder(&folder)
            && !self.0.requests.is_pending(&folder)
        {
            let _ = self.request(folder.clone())?;
        }
        path.suggesting.replace(Some(folder));

        let hidden = self.0.show_hidden.get()? || name.starts_with('.');
        let name = name.to_lowercase();
        let continues = |entry: &&DirectoryEntry| {
            entry.opens_as_directory()
                && (hidden || !entry.is_hidden())
                && !typed
                    .as_deref()
                    .is_some_and(|typed| paths_equivalent(typed, entry.path()))
                && entry
                    .name()
                    .to_string_lossy()
                    .to_lowercase()
                    .starts_with(&name)
        };
        let entries = match listing {
            Some(Listing::Loaded { entries, .. }) => &**entries,
            Some(Listing::Failed(_)) | None => &[],
        };
        let folders = entries.iter().filter(continues).map(|entry| {
            let label = visible_name(&entry.name().to_string_lossy());
            PickItem::new(self.key_of(entry.path()), label).icon(Icon::Folder)
        });
        let typed = typed.as_deref().map(|typed| {
            PickItem::new(TYPED, visible_name(&typed.to_string_lossy())).icon(Icon::ChevronRight)
        });
        Ok(typed.into_iter().chain(folders).collect())
    }

    /// Goes to the chosen path: the picker closes, and comes back with a
    /// message if it leads nowhere.
    pub(in crate::files::browser) fn go_to_path(
        &self,
        item: &PickItem,
    ) -> Result<PickChoice, RuntimeError> {
        let path = &self.0.path;
        let folder = if item.key == TYPED {
            let text = path.picker.query().get()?;
            resolve(&text, &self.0.current.get()?, path.home.borrow().as_deref())
        } else {
            match self.path_of(&item.key) {
                Some(folder) => folder,
                None => return Ok(PickChoice::Done),
            }
        };
        if !path_is_valid_folder(&folder) {
            let message = self.message(StringRole::FileBrowserPathMissing)?;
            return Ok(PickChoice::Refused(message));
        }
        self.stop_going()?;
        let _ = self.request(folder.clone())?;
        let choice = path.going.get()?.choice.wrapping_add(1);
        path.going.set(Going {
            choice,
            outcome: None,
        })?;
        path.wait.replace(Some(Wait { folder, file: None }));
        self.dispatch()?;
        let pending = PickPending::new(path.going.read_only(), move |going| {
            if going.choice == choice {
                going.outcome.clone()
            } else {
                Some(Ok(()))
            }
        });
        Ok(PickChoice::Pending(pending))
    }
    /// Closes the picker and gives up what it was about to do.
    pub(in crate::files::browser) fn stop_typing(&self) -> Result<(), RuntimeError> {
        self.stop_going()?;
        self.0.path.picker.close()?;
        self.dispatch()
    }
    /// Gives up a chosen path that has not been answered: the user or the
    /// application went on without it.
    pub(in crate::files) fn stop_going(&self) -> Result<(), RuntimeError> {
        if self.0.path.wait.take().is_some() {
            self.gone(Ok(()))?;
        }
        Ok(())
    }
    fn gone(&self, outcome: Result<(), String>) -> Result<(), RuntimeError> {
        let going = &self.0.path.going;
        let choice = going.get()?.choice;
        going.set(Going {
            choice,
            outcome: Some(outcome),
        })
    }
    fn message(&self, role: StringRole) -> Result<String, RuntimeError> {
        Ok(self.0.parts.settings.strings()?.text(role).to_owned())
    }
    /// Goes on with what waited for the listing of `folder`, which is stored.
    pub(super) fn listed(&self, folder: &Path) -> Result<(), RuntimeError> {
        let path = &self.0.path;
        if path.suggesting.borrow().as_deref() == Some(folder) {
            self.suggest_again()?;
        }
        let wait = path.wait.borrow_mut().take_if(|wait| wait.folder == folder);
        let (Some(wait), Some(listing)) = (wait, self.0.listings.get()?.0.get(folder).cloned())
        else {
            return Ok(());
        };
        let outcome = match listing {
            Listing::Loaded { entries, .. } => match wait.file {
                Some(file) => self.enter_at(&file, folder, &entries)?,
                None => {
                    self.enter(folder)?;
                    Ok(())
                }
            },
            Listing::Failed(error) => {
                // The path of a file: it is found in the folder that holds it.
                if error.kind() == ListingErrorKind::NotADirectory
                    && wait.file.is_none()
                    && let Some(parent) = folder.parent()
                {
                    // A relative path of one name lies in the folder `.`.
                    let parent = if parent.as_os_str().is_empty() {
                        Path::new(".")
                    } else {
                        parent
                    };
                    let _ = self.request(parent.to_owned())?;
                    path.wait.replace(Some(Wait {
                        folder: parent.to_owned(),
                        file: Some(folder.to_owned()),
                    }));
                    return Ok(());
                }
                Err(error.message().to_owned())
            }
        };
        self.gone(outcome)
    }
    /// Makes `file` active in `folder`, which holds `entries`. The inner error
    /// says why the file cannot be gone to; the browser then stays.
    fn enter_at(
        &self,
        file: &Path,
        folder: &Path,
        entries: &[DirectoryEntry],
    ) -> Result<Result<(), String>, RuntimeError> {
        let named = file.file_name().map(|name| named(entries, name));
        let Some(&[entry]) = named.as_deref() else {
            return Ok(Err(self.message(StringRole::FileBrowserPathMissing)?));
        };
        if let Some(error) = entry.error() {
            return Ok(Err(error.message().to_owned()));
        }
        let predicate = self.0.parts.predicate.borrow().clone();
        if predicate.is_some_and(|passes| !passes(entry)) {
            return Ok(Err(self.message(StringRole::FileBrowserPathLeftOut)?));
        }
        self.enter(folder)?;
        self.0.filter.set(String::new())?;
        if entry.is_hidden() {
            self.set_show_hidden(true)?;
        }
        self.select_entry(entry.path())?;
        Ok(Ok(()))
    }
}

#[cfg(test)]
mod tests;
