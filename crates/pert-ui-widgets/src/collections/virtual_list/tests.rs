use super::{VirtualList, controller::ListController};
use crate::Component;
use crate::collections::list_source::{ListItems, ListSource};
use crate::{RevealAlignment, RowItem, SemanticRole};

struct Empty;
impl ListItems for Empty {
    fn len(&self) -> usize {
        0
    }
    fn key(&self, _: usize) -> Option<String> {
        None
    }
    fn build(&self, _: usize) -> Option<RowItem> {
        None
    }
}

#[test]
fn reveal_request_equality_includes_alignment() {
    let ui = crate::noto_runtime();
    let controller = ListController::new(&ui);
    let _receipt = controller.reveal("item").unwrap();
    let request = controller.reveal.get().unwrap().unwrap();
    let mut other = request.clone();
    assert!(request == other);
    other.alignment = RevealAlignment::Center;
    assert!(request != other);
}

#[test]
fn an_owner_that_adopts_the_callbacks_still_follows_the_item_report() {
    let ui = crate::noto_runtime();
    let items = ui.signal(ListSource::new(Empty));
    let list = |role: Option<SemanticRole>| {
        let list = VirtualList::new(items.read_only(), 10.0)
            .unwrap()
            .owned_callbacks();
        match role {
            Some(role) => list.report_items(role),
            None => list,
        }
    };
    let mut mounted = list(Some(SemanticRole::ListBox));
    assert_eq!(mounted.reconcile(list(None)), None, "no update needed");
    assert_eq!(mounted.report, None, "removed");
    assert_eq!(mounted.reconcile(list(Some(SemanticRole::Menu))), None);
    assert_eq!(mounted.report, Some(SemanticRole::Menu), "set again");
    assert_eq!(
        mounted.inspect().semantics.map(|semantics| semantics.role),
        Some(SemanticRole::Menu)
    );
}
