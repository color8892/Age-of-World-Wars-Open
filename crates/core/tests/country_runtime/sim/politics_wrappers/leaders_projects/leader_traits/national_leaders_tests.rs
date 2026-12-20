//! Documented country and character forms, against the actual character catalog.
use crate::game_data::RosterLeader;
use crate::sim::WarMode;
use crate::testkit::script;
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::add_leader_role;
fn fixture(multiple: bool) -> (World, u16, String, Vec<RosterLeader>) {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("real data required");
    let c = data.tag("GER").unwrap();
    let (id, roles) = w
        .st
        .character_roles
        .iter()
        .filter(|(id, roles)| w.people.character_data.by_id.contains_key(*id) && if multiple { roles.len() > 1 } else { roles.len() == 1 })
        .min_by_key(|(id, _)| *id)
        .map(|(id, roles)| (id.clone(), roles.clone()))
        .expect("real leader roles");
    for set in &mut w.people.characters {
        set.remove(&id);
    }
    w.people.characters[c as usize].insert(id.clone());
    w.people.leader_roster[c as usize].retain(|r| r.leader.character != id);
    for role in &roles {
        add_leader_role(&mut w, c, &role.group, &role.ideology, role.leader.clone(), false);
    }
    w.politics.ideology[c as usize] = crate::country_ai::Ideology::parse(Some(&roles[0].group));
    (w, c, id, roles)
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn documented_scalar_and_character_scope_promotion_forms_reach_the_ruling_party() {
    let (w, c, id, roles) = fixture(false);
    for text in [
        format!("promote_character = {id}"),
        format!("{id} = {{ promote_character = yes }}"),
        format!("{id} = {{ promote_character = {} }}", roles[0].ideology),
        format!("{id} = {{ promote_character = {{ ideology = {} }} }}", roles[0].ideology),
    ] {
        let mut w = w.clone();
        aoww_core::sim::test_runtime::sync_leader(&mut w, c);
        crate::script::effect_dispatch::run_effects(&mut w, &script(&text), c);
        assert_eq!(w.people.country_leaders[c as usize].as_ref().unwrap().character, id, "{text}");
        assert_eq!(w.people.leader_roster[c as usize].iter().find(|r| r.group == roles[0].group).unwrap().ideology, roles[0].ideology);
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn multiple_real_roles_require_an_explicit_ideology_and_keep_exact_role_traits() {
    let (mut w, c, id, roles) = fixture(true);
    let before = w.people.leader_roster.clone();
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("promote_character = {id}")), c);
    assert_eq!(w.people.leader_roster, before);
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ promote_character = yes }}")), c);
    assert_eq!(w.people.leader_roster, before);
    for role in roles {
        w.politics.ideology[c as usize] = crate::country_ai::Ideology::parse(Some(&role.group));
        crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ promote_character = {} }}", role.ideology)), c);
        let leader = w.people.country_leaders[c as usize].as_ref().unwrap();
        assert_eq!(leader.character, id);
        assert_eq!(leader.traits, role.leader.traits);
        let current = w.people.leader_roster[c as usize].iter().find(|r| r.group == role.group).unwrap();
        assert_eq!(current.ideology, role.ideology);
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn adding_a_character_scoped_role_and_promotion_update_country_modifiers() {
    let (mut w, c, id, _) = fixture(false);
    w.politics.ideology[c as usize] = crate::country_ai::Ideology::Fascism;
    aoww_core::sim::test_runtime::sync_leader(&mut w, c);
    let before = w.countries.country_mods[c as usize].stability;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{id} = {{ add_country_leader_role = {{ promote_leader = yes country_leader = {{ ideology = nazism traits = {{ popular_figurehead }} }} }} }}"
        )),
        c,
    );
    let leader = w.people.country_leaders[c as usize].as_ref().unwrap();
    assert_eq!(leader.character, id);
    assert_eq!(leader.traits, vec!["popular_figurehead"]);
    assert!(w.countries.country_mods[c as usize].stability >= before);
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_leader_with_trait = popular_figurehead"), c), Some(true));
    let before = w.people.leader_roster.clone();
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{id} = {{ add_country_leader_role = {{ character = wrong_character country_leader = {{ ideology = nazism }} }} }}"
        )),
        c,
    );
    assert_eq!(w.people.leader_roster, before);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn retired_or_unowned_character_cannot_return_through_implicit_static_promotion() {
    let (mut w, c, id, _) = fixture(false);
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("retire_character = {id}")), c);
    let before = w.people.leader_roster.clone();
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("promote_character = {id}")), c);
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ promote_character = yes }}")), c);
    assert_eq!(w.people.leader_roster, before);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exact_role_identity_survives_v111_round_trip() {
    let (mut w, c, id, roles) = fixture(true);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("promote_character = {{ character = {id} ideology = {} }}", roles[1].ideology)),
        c,
    );
    let path = crate::testkit::TempSave::new("leader-subrole");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.people.leader_roster[c as usize].clear();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.people.leader_roster, w.people.leader_roster);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}
