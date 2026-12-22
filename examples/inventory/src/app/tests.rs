use super::*;

#[test]
fn sorting_equal_quantities_keeps_store_order_in_both_directions() {
    let ui = Runtime::with_fonts(
        pert_ui::FontSource::fixed(
            pert_ui::FontData::from_static(pert_ui_noto::SANS),
            pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    );
    let mut store = Store::generated(3);
    store.items.reverse();
    for (item, quantity) in store.items.iter_mut().zip([2, 1, 2]) {
        item.quantity = quantity;
    }
    let ids = store.items.iter().map(|item| item.id).collect::<Vec<_>>();
    let inventory = Inventory::new(&ui, store).unwrap();
    for (direction, expected) in [
        (SortDirection::Ascending, [ids[1], ids[0], ids[2]]),
        (SortDirection::Descending, [ids[0], ids[2], ids[1]]),
    ] {
        inventory
            .sort(Some(TableSort {
                column: "quantity".into(),
                direction,
            }))
            .unwrap();
        assert_eq!(inventory.order.borrow().as_ref(), expected);
    }
}
