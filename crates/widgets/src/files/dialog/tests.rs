use super::*;
use crate::ListingError;

type Requests = Rc<RefCell<Vec<DirectoryRequest>>>;

/// A controller over `/r`, and the listings it has asked for.
fn controller(ui: &crate::Runtime) -> (FileDialogController, Requests) {
    let requests = Requests::default();
    let queue = requests.clone();
    let request = move |request| queue.borrow_mut().push(request);
    let dialog = FileDialogController::new(ui, ["/r"], request).unwrap();
    (dialog, requests)
}

/// The dialog offers no refresh of its own, so the browser is refreshed
/// directly, as a host-side change of the folder would arrive.
#[test]
fn a_copied_names_origin_does_not_return_with_its_file() {
    let ui = crate::noto_runtime();
    let (dialog, requests) = controller(&ui);
    let answer = |entries: Vec<DirectoryEntry>| {
        let request = requests.borrow_mut().pop().unwrap();
        assert_eq!(
            dialog.deliver(request.respond(Ok(entries))).unwrap(),
            ListingDelivery::Applied
        );
    };
    let entry = DirectoryEntry::new("/r/a.txt", EntryKind::File);
    dialog
        .open(FileDialogRequest::new(FileDialogMode::SaveFile))
        .unwrap();
    answer(vec![entry.clone()]);
    dialog.name_from(&entry).unwrap();
    assert!(dialog.0.session.borrow().origin.is_some());

    dialog.0.browser.refresh().unwrap();
    answer(Vec::new());
    assert!(
        dialog.0.session.borrow().origin.is_none(),
        "the file is gone"
    );
    dialog.0.browser.refresh().unwrap();
    answer(vec![entry]);
    assert!(
        dialog.0.session.borrow().origin.is_none(),
        "and stays untied"
    );
}

/// Activating the shown folder in the browser's tree requests it again
/// without changing it; that request is the user's, not the search's.
#[test]
fn a_request_the_user_made_for_the_sought_folder_ends_the_search() {
    let ui = crate::noto_runtime();
    let memory = FileDialogMemory::new();
    assert!(memory.record(None, Path::new("/r/a/b"), None, Default::default()));
    let (dialog, requests) = controller(&ui);
    let dialog = dialog.with_memory(&memory);
    dialog
        .open(FileDialogRequest::new(FileDialogMode::ChooseFolder))
        .unwrap();
    dialog.0.browser.navigate("/r/a/b").unwrap();
    let missing = || Err(ListingError::new(ListingErrorKind::NotFound, "gone"));
    let mut asked: Vec<DirectoryRequest> = requests
        .borrow_mut()
        .drain(..)
        .filter(|request| request.directory() == Path::new("/r/a/b"))
        .collect();
    assert_eq!(asked.len(), 2);
    let (users, searchs) = (asked.remove(1), asked.remove(0));
    assert_eq!(
        dialog.deliver(searchs.respond(missing())).unwrap(),
        ListingDelivery::Stale
    );
    assert_eq!(
        dialog.deliver(users.respond(missing())).unwrap(),
        ListingDelivery::Applied
    );
    assert_eq!(
        dialog.current().get().unwrap(),
        PathBuf::from("/r/a/b"),
        "shown as failed, where the user asked to be"
    );
}
