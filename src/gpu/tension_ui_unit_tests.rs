use super::*;

fn row(name: &str, value: i32) -> Row {
    Row { name: name.into(), flag: None, date: String::new(), value, reason: String::new() }
}

#[test]
fn the_sort_buttons_pick_a_column_and_flip_it() {
    assert!(matches!(click("sort_date_button"), Some(Action::Sort(Sort::Date))));
    assert!(matches!(click("sort_country_button"), Some(Action::Sort(Sort::Country))));
    assert!(matches!(click("sort_value_button"), Some(Action::Sort(Sort::Value))));
    assert!(matches!(click("show_wars_button"), Some(Action::ShowWars)));
    assert!(click("close_button").is_none(), "the window's close stays with the panel");

    let mut state = TensionUi::default();
    assert_eq!((state.sort, state.ascending), (Sort::Date, false), "newest first");
    state.sort_by(Sort::Value);
    assert_eq!((state.sort, state.ascending), (Sort::Value, false));
    state.sort_by(Sort::Value);
    assert!(state.ascending, "the same button flips the order");
    state.sort_by(Sort::Country);
    assert!(!state.ascending, "a new column starts at its default");
}

#[test]
fn sorting_keeps_the_chronological_order_on_ties() {
    let mut rows = vec![row("B", 5), row("A", 9), row("C", 5)];
    sort_rows(&mut rows, Sort::Value, false);
    assert_eq!(rows.iter().map(|r| r.value).collect::<Vec<_>>(), vec![9, 5, 5]);
    assert_eq!(rows[1].name, "B", "equal values keep their order");
    sort_rows(&mut rows, Sort::Country, true);
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["A", "B", "C"]);
    sort_rows(&mut rows, Sort::Date, false);
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["A", "B", "C"], "date keeps the log order");
}
