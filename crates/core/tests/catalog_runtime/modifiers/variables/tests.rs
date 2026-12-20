use aoww_data::modifiers::ordinary_constant_raw;
use aoww_world::variable_store::VariableStore;

#[test]
fn script_variable_literals_use_the_one_script_number_parser() {
    // Five decimal places; further digits are dropped (truncation toward zero).
    for (text, raw) in [
        ("50", 5_000_000),
        ("0.123456", 12_345),
        ("-0.123456", -12_345),
        ("0.000019", 1),
        ("1.5", 150000),
        ("-1.5", -150000),
        ("+0.1", 10000),
        ("0", 0),
        ("-0.00001", -1),
        ("0.922337204", 92_233),
    ] {
        assert_eq!(ordinary_constant_raw(text), Some(raw), "{text}");
    }
    for text in ["", "01", ".1", "1e2", "NaN", "92233720368548"] {
        assert_eq!(ordinary_constant_raw(text), None, "{text}");
    }
}

#[test]
fn all_mutable_float_views_invalidate_even_same_value_writes() {
    let mut store = VariableStore::default();
    store.set_proven("Count".into(), 5_000_000);
    assert_eq!(store.known_raw("COUNT"), Some(5_000_000));
    let independent = store.clone();
    store.insert("Count".into(), 50.0);
    assert_eq!(store.known_raw("count"), None);
    assert_eq!(independent.known_raw("count"), Some(5_000_000));
    store = independent.clone();
    *store.entry("Count".into()).or_default() = 50.0;
    assert_eq!(store.known_raw("count"), None);
    store = independent.clone();
    *store.get_mut("Count").unwrap() = 50.0;
    assert_eq!(store.known_raw("count"), None);
    store = independent.clone();
    for (_, value) in store.iter_mut() {
        *value = 50.0;
    }
    assert_eq!(store.known_raw("count"), None);
    store = independent.clone();
    store.remove("Count");
    assert_eq!(store.known_raw("count"), None);
    store = independent;
    store.clear();
    assert!(store.raw.is_empty());
    assert!(store.is_empty());
}

#[test]
fn proved_clear_erases_aliases_but_retains_known_absence() {
    let mut store = VariableStore::default();
    store.insert("COUNT".into(), 7.0);
    store.insert("count".into(), 8.0);
    store.set_proven("Count".into(), 900000);
    assert_eq!(store.len(), 1);
    store.clear_proven("cOuNt");
    assert!(store.is_empty());
    assert_eq!(store.known_raw("COUNT"), Some(0));
    assert_eq!(store.known_raw("unclassified_builtin"), None);
    store.insert("COUNT".into(), 0.0);
    assert_eq!(store.known_raw("count"), None);
}
