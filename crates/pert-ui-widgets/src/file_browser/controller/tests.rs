use super::*;
use crate::{EntryKind, FileBrowser, Runtime, WidgetId};

type Requests = Rc<RefCell<Vec<DirectoryRequest>>>;

fn mounted() -> (Runtime, FileBrowserController, Requests, WidgetId) {
    let mut ui = crate::noto_runtime();
    // The tree lists expanded folders, and so records them as wanted,
    // only while it has room to show them.
    ui.set_viewport(crate::Viewport::new(800.0, 600.0, 1.0).unwrap())
        .unwrap();
    let requests: Requests = Rc::default();
    let queue = requests.clone();
    let controller = FileBrowserController::new(
        &ui,
        ListSelection::new(&ui, SelectionMode::Single),
        ["/r"],
        move |request| queue.borrow_mut().push(request),
    )
    .unwrap();
    let root = ui
        .mount_tree(crate::Element::new(
            "browser",
            FileBrowser::new(&controller, 24.0).unwrap(),
        ))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let request = requests.borrow_mut().remove(0);
    let listing = vec![
        DirectoryEntry::new("/r/a", EntryKind::Directory),
        DirectoryEntry::new("/r/b", EntryKind::Directory),
    ];
    controller.deliver(request.respond(Ok(listing))).unwrap();
    ui.flush(ui.now()).unwrap();
    (ui, controller, requests, root)
}

#[test]
fn another_folder_response_preserves_current_entry_source_and_row_revision() {
    use crate::Component;
    let (mut ui, controller, requests, _root) = mounted();
    controller
        .tree()
        .set_expanded(&controller.key_of(Path::new("/r")), true)
        .unwrap();
    controller
        .tree()
        .set_expanded(&controller.key_of(Path::new("/r/a")), true)
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let index = requests
        .borrow()
        .iter()
        .position(|request| request.directory() == Path::new("/r/a"))
        .unwrap();
    let request = requests.borrow_mut().remove(index);
    let before = controller.entries().get().unwrap();
    let shown = controller.shown_entries().get().unwrap();
    let listing = controller.listing().get().unwrap();
    assert_eq!(shown.len(), 2);
    let offered = crate::VirtualList::new(controller.entries(), 24.0).unwrap();
    let revision = offered.try_content_rows().unwrap().unwrap().revision();
    controller
        .deliver(request.respond(Ok(vec![DirectoryEntry::new("/r/a/file", EntryKind::File)])))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    assert_eq!(controller.entries().get().unwrap(), before);
    assert_eq!(controller.shown_entries().get().unwrap(), shown);
    assert_eq!(controller.listing().get().unwrap(), listing);
    assert_eq!(
        offered.try_content_rows().unwrap().unwrap().revision(),
        revision
    );
    controller.filter().set("a".to_owned()).unwrap();
    ui.flush(ui.now()).unwrap();
    assert_ne!(controller.entries().get().unwrap(), before);
}

#[test]
fn exhausted_generations_fail_the_update_after_handing_out_the_made_requests() {
    let (mut ui, controller, requests, _root) = mounted();
    // One generation is left: the first folder gets it, the second cannot.
    controller.0.requests.advance_generation(u64::MAX - 1);
    let (root, a, b) = (
        controller.key_of(Path::new("/r")),
        controller.key_of(Path::new("/r/a")),
        controller.key_of(Path::new("/r/b")),
    );
    controller.tree().set_expanded(&root, true).unwrap();
    controller.tree().set_expanded(&a, true).unwrap();
    controller.tree().set_expanded(&b, true).unwrap();
    assert_eq!(ui.flush(ui.now()), Err(RuntimeError::Exhausted));
    // The request that was made reached the host despite the failure.
    let handed: Vec<_> = requests
        .borrow()
        .iter()
        .map(|request| (request.directory().to_owned(), request.generation()))
        .collect();
    assert_eq!(handed, [(PathBuf::from("/r/a"), u64::MAX)]);
    // Methods that request report it as well.
    assert_eq!(controller.refresh(), Err(RuntimeError::Exhausted));
}

#[test]
fn exhausted_navigation_leaves_the_browser_where_it_was() {
    let (mut ui, controller, requests, _root) = mounted();
    requests.borrow_mut().clear();
    controller.filter().set("a".into()).unwrap();
    ui.flush(ui.now()).unwrap();
    controller.0.requests.advance_generation(u64::MAX);
    assert_eq!(controller.navigate("/r/b"), Err(RuntimeError::Exhausted));
    // Nothing moved: no folder waits for a request that was never made.
    assert_eq!(controller.current().get().unwrap(), PathBuf::from("/r"));
    assert_eq!(controller.filter().get().unwrap(), "a");
    assert!(requests.borrow().is_empty());
    ui.flush(ui.now()).unwrap();
}

#[test]
fn a_refused_read_fails_dispatch_instead_of_requesting_nothing() {
    let (mut ui, controller, requests, _root) = mounted();
    requests.borrow_mut().clear();
    ui.shutdown();
    assert_eq!(controller.dispatch(), Err(RuntimeError::Closed));
    assert!(requests.borrow().is_empty());
}
