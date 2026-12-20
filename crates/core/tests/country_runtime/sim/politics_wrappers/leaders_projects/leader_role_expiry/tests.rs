use crate::country_ai::Ideology;
use crate::sim::WarMode;
use aoww_core::sim::test_runtime::add_leader_role;
use aoww_core::sim::test_runtime::has_due_leader_role_expiry;
use aoww_core::sim::test_runtime::leader_role_expiries_valid;
use aoww_core::sim::test_runtime::next_leader_role_expiry;
use aoww_core::sim::test_runtime::tick_leader_role_expiries;
fn role(character: &str) -> crate::game_data::LeaderInfo {
    crate::game_data::LeaderInfo { character: character.into(), name: character.into(), id: -1, traits: Vec::new() }
}
#[test]
fn expiry_removes_only_the_role_at_the_exact_hour_and_preserves_other_offices() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.people.leader_roster[0].clear();
    w.people.characters[0].insert("person".into());
    w.politics.ideology[0] = Ideology::Democratic;
    assert!(aoww_core::sim::test_runtime::add_leader_role_timed(&mut w, 0, "democratic", "democratic", role("person"), true, Some(27)));
    assert!(add_leader_role(&mut w, 0, "fascism", "fascism", role("person"), false));
    assert!(add_leader_role(&mut w, 0, "democratic", "democratic", role("successor"), false));
    assert_eq!(next_leader_role_expiry(&w, 0), Some(27));
    tick_leader_role_expiries(&mut w, 26);
    assert_eq!(w.people.country_leaders[0].as_ref().unwrap().character, "person");
    tick_leader_role_expiries(&mut w, 27);
    assert_eq!(w.people.country_leaders[0].as_ref().unwrap().character, "successor");
    assert!(w.people.characters[0].contains("person"));
    assert!(w.people.leader_roster[0].iter().any(|r| r.leader.character == "person" && r.ideology == "fascism"));
    assert!(!has_due_leader_role_expiry(&w, 27));
    assert!(leader_role_expiries_valid(&w));
}
