use super::StartTables;
use aoww_country::pools::ConscriptionLaw;

#[test]
fn the_default_table_carries_the_old_hard_coded_figures() {
    let t = StartTables::builtin();
    assert_eq!(t.get("GER").and_then(|s| s.aircraft), Some((800, 400)));
    assert_eq!(t.get("USA").and_then(|s| s.fuel), Some((1_500_000, 1_500_000)));
    assert_eq!(t.get("ENG").and_then(|s| s.fleet), Some((150, 50, 1000)));
    assert_eq!(t.get("USA").and_then(|s| s.conscription), Some(ConscriptionLaw::DisarmedNation));
    assert_eq!(t.get("ENG").and_then(|s| s.conscription), Some(ConscriptionLaw::VolunteerOnly));
    assert_eq!(t.get("GER").and_then(|s| s.conscription), None);
    assert!(t.get("JAP").is_some_and(|s| s.light_recon && !s.grandfather_radio));
    assert!(t.get("USA").is_some_and(|s| s.light_recon && s.grandfather_radio));
    assert_eq!(t.get("ITA").and_then(|s| s.research_slots), Some(4));
    assert!(t.get("XXX").is_none());
}

#[test]
fn a_partial_entry_leaves_the_other_fields_to_the_rules() {
    let mut t = StartTables::default();
    t.read("AAA = { fighters = 10 cas = 5 } BBB = {}").unwrap();
    assert_eq!(t.get("AAA").and_then(|s| s.aircraft), Some((10, 5)));
    assert_eq!(t.get("AAA").and_then(|s| s.fuel), None);
    assert_eq!(t.get("BBB").and_then(|s| s.fuel), None);
}

#[test]
fn invalid_fields_report_country_and_field() {
    for (field, value) in [("research_slots", "-1"), ("research_slots", "256"), ("fighters", "2147483648 cas = 1"), ("fuel_capacity", "3")]
    {
        let mut t = StartTables::default();
        let error = t.read(&format!("AAA = {{ {field} = {value} }}")).unwrap_err();
        assert!(error.contains("AAA") && error.contains(field.split('_').next().unwrap()), "{error}");
    }
}

#[test]
fn later_files_override_values_but_keep_replay_order() {
    let mut t = StartTables::default();
    t.read("ZZZ = { light_recon = yes } AAA = { light_recon = yes }").unwrap();
    t.read("ZZZ = { light_recon = no } BBB = { light_recon = yes }").unwrap();
    assert_eq!(t.iter().map(|(tag, start)| (tag, start.light_recon)).collect::<Vec<_>>(), [("ZZZ", false), ("AAA", true), ("BBB", true)]);
}

#[test]
fn own_pack_without_tables_uses_size_rules() {
    let dir = std::env::temp_dir().join(format!("aoww-missing-start-table-{}", std::process::id()));
    assert_eq!(StartTables::load_with_fallback(&dir, false).unwrap(), StartTables::default());
    assert_eq!(StartTables::load_with_fallback(&dir, true).unwrap(), StartTables::builtin());
}
