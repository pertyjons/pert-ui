use super::*;

#[test]
fn duplicate_inserts_reject_the_whole_group_without_changing_history() {
    let mut store = Store::generated(1);
    let mut item = store.items[0].clone();
    assert!(matches!(
        store.edit(vec![Op::Insert(vec![(1, item.clone())])]),
        Err(EditError::Invalid(_))
    ));
    item.id = store.allocate();
    let insert = Op::Insert(vec![(1, item)]);
    assert!(matches!(
        store.edit(vec![insert.clone(), insert]),
        Err(EditError::Invalid(_))
    ));
    assert_eq!(store.items.len(), 1);
    assert!(!store.can_undo());
}

#[test]
fn an_identity_can_be_reinserted_after_removal_and_undone() {
    let mut store = Store::generated(1);
    let mut item = store.items[0].clone();
    let original = item.name.clone();
    item.name = "Replacement".into();
    store
        .edit(vec![Op::Remove(vec![item.id]), Op::Insert(vec![(0, item)])])
        .unwrap();
    assert!(store.step(false).unwrap());
    assert_eq!(store.items[0].name, original);
    assert!(store.step(true).unwrap());
    assert_eq!(store.items[0].name, "Replacement");
}
