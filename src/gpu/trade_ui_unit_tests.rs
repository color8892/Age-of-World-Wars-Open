use super::*;

fn row(seller: u16, name: &str, offer: i32, bought: i32, convoys: f32) -> Row {
    Row { seller, name: name.into(), flag: None, offer, bought, convoys }
}

#[test]
fn sort_buttons_pick_a_column_and_flip_it() {
    assert!(matches!(click("sort_export"), Some(Action::Sort(SortKey::Offer))));
    assert!(matches!(click("sort_country"), Some(Action::Sort(SortKey::Country))));
    assert!(matches!(click("sort_request"), Some(Action::Sort(SortKey::Bought))));
    assert!(matches!(click("sort_convoys"), Some(Action::Sort(SortKey::Convoys))));
    assert!(click("trade_buy_3").is_some(), "the row click still buys");

    let mut state = TradeUi::default();
    assert_eq!((state.sort, state.ascending), (SortKey::Offer, false), "most first, as before");
    state.sort_by(SortKey::Country);
    assert_eq!((state.sort, state.ascending), (SortKey::Country, false));
    state.sort_by(SortKey::Country);
    assert!((state.sort == SortKey::Country) && state.ascending, "the same button flips the order");
    state.sort_by(SortKey::Bought);
    assert!((state.sort == SortKey::Bought) && !state.ascending, "a new column starts at most first");
}

#[test]
fn sort_rows_follows_the_chosen_column() {
    let mut rows = vec![row(3, "C", 10, 0, 0.0), row(1, "A", 30, 4, 2.0), row(2, "B", 20, 8, 1.0)];
    sort_rows(&mut rows, SortKey::Offer, false);
    assert_eq!(rows.iter().map(|r| r.seller).collect::<Vec<_>>(), vec![1, 2, 3]);
    sort_rows(&mut rows, SortKey::Offer, true);
    assert_eq!(rows.iter().map(|r| r.seller).collect::<Vec<_>>(), vec![3, 2, 1]);
    sort_rows(&mut rows, SortKey::Country, false);
    assert_eq!(rows.iter().map(|r| r.seller).collect::<Vec<_>>(), vec![3, 2, 1], "descending by name");
    sort_rows(&mut rows, SortKey::Bought, false);
    assert_eq!(rows.iter().map(|r| r.seller).collect::<Vec<_>>(), vec![2, 1, 3]);
    sort_rows(&mut rows, SortKey::Convoys, false);
    assert_eq!(rows.iter().map(|r| r.seller).collect::<Vec<_>>(), vec![1, 2, 3]);
}
