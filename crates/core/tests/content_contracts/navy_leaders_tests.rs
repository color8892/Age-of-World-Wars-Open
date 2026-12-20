//! Script regressions for the separate navy-leader character role.
use aoww_core::characters::{Character, CharacterData, Leader};
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::contracts::reconcile_timed_unit_leader_traits;
use aoww_core::testkit::scenarios::add_timed_unit_leader_trait;
use aoww_core::testkit::scenarios::leader_level;
use aoww_core::testkit::scenarios::leader_stats;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::collections::BTreeSet;

use aoww_core::testkit::scenarios::navy_leader_has_trait;
use aoww_core::testkit::script;

struct Fixture {
    w: World,
    data: aoww_core::game_data::GameData,
    ger: u16,
    pol: u16,
    navy: u32,
    army: u32,
    dual: u32,
    unlisted: u32,
    hidden: u32,
    unknown_visible: u32,
}

fn fixture() -> Fixture {
    let (seed, mut data) = aoww_core::testkit::world(WarMode::None);
    let mut characters = CharacterData::default();
    let make = |id: &str, land: bool, sea: bool, visible: Option<&str>| Character {
        id: id.into(),
        name: id.into(),
        leader: land.then(|| Leader {
            rank: "corps_commander".into(),
            skill: 2,
            attack_skill: 1,
            defense_skill: 1,
            planning_skill: 1,
            logistics_skill: 1,
            traits: vec!["land_only_trait".into()],
            visible: None,
        }),
        navy_leader: sea.then(|| Leader {
            rank: "navy_leader".into(),
            skill: 2,
            attack_skill: 1,
            defense_skill: 1,
            planning_skill: 1,
            logistics_skill: 1,
            traits: vec!["navy_base_trait".into()],
            visible: visible.map(script),
        }),
        ..Default::default()
    };
    let rows = [
        make("FIX_NAVY", false, true, None),
        make("FIX_ARMY", true, false, None),
        make("FIX_DUAL", true, true, None),
        make("FIX_UNLISTED_NAVY", false, true, None),
        make("FIX_HIDDEN_NAVY", false, true, Some("always = no")),
        make("FIX_UNKNOWN_VIS_NAVY", false, true, Some("unknown_visibility_probe = yes")),
    ];
    for (index, row) in rows.into_iter().enumerate() {
        characters.by_id.insert(row.id.clone(), index as u32);
        characters.characters.push(row);
    }
    data.characters = characters;
    let w = aoww_core::sim::new_world(seed.st.map.clone(), &data, WarMode::None, 1.0);
    let mut f = Fixture { w, data, ger: 0, pol: 1, navy: 0, army: 1, dual: 2, unlisted: 3, hidden: 4, unknown_visible: 5 };
    f.w.people.characters[f.ger as usize] =
        BTreeSet::from(["FIX_NAVY".into(), "FIX_ARMY".into(), "FIX_DUAL".into(), "FIX_HIDDEN_NAVY".into(), "FIX_UNKNOWN_VIS_NAVY".into()]);
    f
}

fn check(w: &World, text: &str, country: u16) -> Option<bool> {
    aoww_core::script::conditions::trigger(w, &script(text), country)
}

fn char_flag(w: &World, ch: u32, flag: &str) -> bool {
    w.people.character_flags.get(ch as usize).is_some_and(|flags| flags.contains(flag))
}

fn save_roundtrip(f: &mut Fixture) -> World {
    let path = aoww_core::testkit::TempSave::new("navy-script");
    aoww_core::sim::save_state::save_to(&f.w, &path).unwrap();
    let mut loaded = aoww_core::sim::new_world(f.w.st.map.clone(), &f.data, WarMode::None, 1.0);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&f.w));
    loaded
}

#[test]
fn navy_role_predicates_use_recruited_role_not_army_role_or_static_catalog() {
    let mut f = fixture();
    f.w.people.characters[f.ger as usize].retain(|id| id != "FIX_HIDDEN_NAVY" && id != "FIX_UNKNOWN_VIS_NAVY");
    assert_eq!(check(&f.w, "any_navy_leader = { always = yes }", f.ger), Some(true));
    assert_eq!(check(&f.w, "all_navy_leader = { is_navy_leader = yes }", f.ger), Some(true));
    assert_eq!(check(&f.w, "FIX_NAVY = { is_navy_leader = yes }", f.ger), Some(true));
    assert_eq!(check(&f.w, "FIX_NAVY = { is_navy_leader = no }", f.ger), Some(false));
    assert_eq!(check(&f.w, "FIX_ARMY = { is_navy_leader = no }", f.ger), Some(true));
    assert_eq!(check(&f.w, "FIX_DUAL = { is_navy_leader = yes }", f.ger), Some(true));
    assert_eq!(check(&f.w, "any_navy_leader = { is_navy_leader = no }", f.ger), Some(false));
    let unlisted_id = &f.w.people.character_data.characters[f.unlisted as usize].id;
    assert_eq!(
        check(&f.w, &format!("{unlisted_id} = {{ is_navy_leader = yes }}"), f.ger),
        Some(true),
        "direct character role is data-defined even while unrecruited"
    );
    assert_eq!(
        check(&f.w, "POL = { any_navy_leader = { always = yes } }", f.ger),
        Some(false),
        "the other country has no recruited admirals"
    );
}

#[test]
fn navy_quantifiers_preserve_three_valued_and_or_and_empty_all_policy() {
    let mut f = fixture();
    assert_eq!(check(&f.w, "any_navy_leader = { unknown_navy_probe = yes }", f.ger), None);
    assert_eq!(check(&f.w, "any_navy_leader = { and = { unknown_navy_probe = yes always = no } }", f.ger), Some(false));
    assert_eq!(check(&f.w, "any_navy_leader = { or = { unknown_navy_probe = yes always = yes } }", f.ger), Some(true));
    assert_eq!(check(&f.w, "all_navy_leader = { unknown_navy_probe = yes }", f.ger), None);
    assert_eq!(check(&f.w, "all_navy_leader = { and = { unknown_navy_probe = yes always = no } }", f.ger), Some(false));
    f.w.people.characters[f.ger as usize]
        .retain(|id| id != "FIX_NAVY" && id != "FIX_DUAL" && id != "FIX_HIDDEN_NAVY" && id != "FIX_UNKNOWN_VIS_NAVY");
    assert_eq!(check(&f.w, "any_navy_leader = { always = yes }", f.ger), Some(false));
    assert_eq!(check(&f.w, "all_navy_leader = { always = yes }", f.ger), Some(true), "empty universal quantification policy");
}

#[test]
fn navy_quantifiers_apply_visibility_default_override_and_unknown() {
    let f = fixture();
    assert_eq!(check(&f.w, "any_navy_leader = { always = yes }", f.ger), Some(true));
    assert_eq!(check(&f.w, "any_navy_leader = { include_invisible = no always = yes }", f.ger), Some(true));
    assert_eq!(check(&f.w, "any_navy_leader = { include_invisible = yes is_navy_leader = yes }", f.ger), Some(true));
    let only_hidden =
        f.w.people.characters[f.ger as usize].iter().filter(|id| id.as_str() == "FIX_HIDDEN_NAVY").cloned().collect::<BTreeSet<_>>();
    let mut w = f.w.clone();
    w.people.characters[f.ger as usize] = only_hidden;
    assert_eq!(check(&w, "any_navy_leader = { always = yes }", f.ger), Some(false));
    assert_eq!(check(&w, "any_navy_leader = { include_invisible = yes always = yes }", f.ger), Some(true));
    w.people.characters[f.ger as usize].insert("FIX_UNKNOWN_VIS_NAVY".into());
    assert_eq!(
        check(&w, "any_navy_leader = { always = yes }", f.ger),
        None,
        "unresolved visibility remains unknown when invisible roles are excluded"
    );
    assert_eq!(
        check(&w, "all_navy_leader = { always = yes }", f.ger),
        Some(true),
        "an uncertain candidate cannot falsify a universally true predicate"
    );
    assert_eq!(
        check(&w, "all_navy_leader = { always = no }", f.ger),
        None,
        "an uncertain candidate can falsify a false predicate only if eligible"
    );
    assert_eq!(check(&w, "any_navy_leader = { include_invisible = yes always = yes }", f.ger), Some(true));
}

#[test]
fn every_navy_leader_filters_unknown_limits_and_preserves_root_previous_and_metadata() {
    let mut f = fixture();
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script(
            "GER = { every_navy_leader = { tooltip = navy_loop include_invisible = yes limit = { unknown_loop_probe = yes } set_character_flag = should_not_run } }",
        ),
        f.pol,
    );
    assert!(!char_flag(&f.w, f.navy, "should_not_run"));
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script(
            "GER = { every_navy_leader = { tooltip = navy_loop include_invisible = yes limit = { is_navy_leader = yes } set_character_flag = every_seen ROOT = { set_country_flag = navy_root_scope } PREV = { set_country_flag = navy_prev_scope } } }",
        ),
        f.pol,
    );
    assert!(char_flag(&f.w, f.navy, "every_seen"));
    assert!(char_flag(&f.w, f.dual, "every_seen"));
    assert!(!char_flag(&f.w, f.army, "every_seen"));
    assert!(char_flag(&f.w, f.hidden, "every_seen"), "include_invisible yes admits hidden roles when the limit is true");
    assert!(char_flag(&f.w, f.unknown_visible, "every_seen"), "include_invisible yes bypasses unresolved visibility");
    assert!(f.w.script_vars.flags[f.pol as usize].contains("navy_root_scope"));
    assert!(f.w.script_vars.flags[f.ger as usize].contains("navy_prev_scope"));

    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script("every_unit_leader = { limit = { is_navy_leader = yes } set_character_flag = unit_loop_navy }"),
        f.ger,
    );
    assert!(char_flag(&f.w, f.navy, "unit_loop_navy"));
    assert!(char_flag(&f.w, f.dual, "unit_loop_navy"));
    assert!(!char_flag(&f.w, f.army, "unit_loop_navy"));
}

#[test]
fn every_navy_leader_random_select_amount_handles_zero_one_and_all_without_repeats() {
    let mut f = fixture();
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script(
            "every_navy_leader = { include_invisible = yes limit = { is_navy_leader = yes } random_select_amount = 0 set_character_flag = zero_count }",
        ),
        f.ger,
    );
    assert!([f.navy, f.dual, f.hidden, f.unknown_visible].iter().all(|&ch| !char_flag(&f.w, ch, "zero_count")));
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script(
            "every_navy_leader = { include_invisible = yes limit = { is_navy_leader = yes } random_select_amount = 1 set_character_flag = one_count }",
        ),
        f.ger,
    );
    assert_eq!([f.navy, f.dual, f.hidden, f.unknown_visible].iter().filter(|&&ch| char_flag(&f.w, ch, "one_count")).count(), 1);
    for ch in &mut f.w.people.character_flags {
        ch.remove("one_count");
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script(
            "every_navy_leader = { include_invisible = yes limit = { is_navy_leader = yes } random_select_amount = 2 set_character_flag = two_count }",
        ),
        f.ger,
    );
    let selected: Vec<u32> =
        [f.navy, f.dual, f.hidden, f.unknown_visible].into_iter().filter(|&ch| char_flag(&f.w, ch, "two_count")).collect();
    assert_eq!(selected.len(), 2, "random_select_amount=N selects N distinct matching leaders");
    for flags in &mut f.w.people.character_flags {
        flags.remove("two_count");
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script(
            "every_navy_leader = { include_invisible = yes limit = { is_navy_leader = yes } random_select_amount = 2 set_character_flag = two_count }",
        ),
        f.ger,
    );
    assert_eq!(
        [f.navy, f.dual, f.hidden, f.unknown_visible].into_iter().filter(|&ch| char_flag(&f.w, ch, "two_count")).collect::<Vec<_>>(),
        selected,
        "same world/day replays the same random subset"
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script(
            "every_navy_leader = { include_invisible = yes limit = { is_navy_leader = yes } random_select_amount = 4 set_character_flag = all_count }",
        ),
        f.ger,
    );
    assert!([f.navy, f.dual, f.hidden, f.unknown_visible].iter().all(|&ch| char_flag(&f.w, ch, "all_count")));
}

#[test]
fn random_navy_leader_is_limited_single_and_replayable() {
    let mut f = fixture();
    let effect =
        script("random_navy_leader = { include_invisible = yes limit = { is_navy_leader = yes } set_character_flag = random_seen }");
    aoww_core::script::effect_dispatch::run_effects(&mut f.w, &effect, f.ger);
    let chosen: Vec<u32> =
        [f.navy, f.dual, f.hidden, f.unknown_visible].into_iter().filter(|&ch| char_flag(&f.w, ch, "random_seen")).collect();
    assert_eq!(chosen.len(), 1);
    for flags in &mut f.w.people.character_flags {
        flags.remove("random_seen");
    }
    aoww_core::script::effect_dispatch::run_effects(&mut f.w, &effect, f.ger);
    assert_eq!(
        [f.navy, f.dual, f.hidden, f.unknown_visible].into_iter().filter(|&ch| char_flag(&f.w, ch, "random_seen")).collect::<Vec<_>>(),
        chosen
    );
    for flags in &mut f.w.people.character_flags {
        flags.remove("random_seen");
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script("random_navy_leader = { limit = { unknown_random_probe = yes } set_character_flag = unknown_random }"),
        f.ger,
    );
    assert!([f.navy, f.dual, f.hidden, f.unknown_visible].iter().all(|&ch| !char_flag(&f.w, ch, "unknown_random")));
}

#[test]
fn navy_trait_and_skill_mutations_are_role_scoped_and_saved() {
    let mut f = fixture();
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "land_only_trait"));
    assert!(!navy_leader_has_trait(&f.w, f.dual, "navy_only_added"));
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script("FIX_DUAL = { add_unit_leader_trait = { trait = navy_only_added slot = navy_leader } }"),
        f.ger,
    );
    assert!(navy_leader_has_trait(&f.w, f.dual, "navy_only_added"));
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "navy_only_added"));
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "land_only_trait"));
    assert_eq!(check(&f.w, "FIX_NAVY = { has_trait = navy_base_trait }", f.ger), Some(true));
    assert_eq!(
        check(&f.w, "FIX_DUAL = { has_trait = navy_only_added }", f.ger),
        None,
        "an unqualified trait query on a dual-role character is ambiguous"
    );

    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script("FIX_NAVY = { add_skill_level = 1 add_attack = 1 add_defense = 1 add_maneuver = 1 add_coordination = 1 }"),
        f.ger,
    );
    assert_eq!(navy_leader_level(&f.w, f.navy), Some(3));
    assert_eq!(navy_leader_stats(&f.w, f.navy), Some([2, 2, 2, 2]));
    assert_eq!(check(&f.w, "FIX_NAVY = { skill > 2 }", f.ger), Some(true));
    let dual_land_level = leader_level(&f.w, f.dual);
    let dual_navy_before = navy_leader_stats(&f.w, f.dual);
    assert_eq!(check(&f.w, "FIX_DUAL = { skill > 0 }", f.ger), None, "an unqualified skill trigger on a dual-role character is ambiguous");
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script("FIX_DUAL = { add_skill_level = 1 add_attack = 1 add_defense = 1 }"),
        f.ger,
    );
    assert_eq!(leader_level(&f.w, f.dual), dual_land_level, "ambiguous generic dual-role skill mutations are refused");
    assert_eq!(navy_leader_stats(&f.w, f.dual), dual_navy_before);
    aoww_core::script::effect_dispatch::run_effects(&mut f.w, &script("FIX_DUAL = { add_maneuver = 1 add_coordination = 1 }"), f.ger);
    assert_eq!(navy_leader_stats(&f.w, f.dual), Some([1, 1, 2, 2]), "role-specific navy stats can safely change for dual-role characters");

    let expected_checksum = aoww_core::sim::world_day::checksum(&f.w);
    let loaded = save_roundtrip(&mut f);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), expected_checksum);
    assert!(navy_leader_has_trait(&loaded, f.dual, "navy_only_added"));
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&loaded, f.dual, "navy_only_added"));
    assert_eq!(navy_leader_level(&loaded, f.navy), Some(3));
    assert_eq!(navy_leader_stats(&loaded, f.navy), Some([2, 2, 2, 2]));
    assert_eq!(navy_leader_stats(&loaded, f.dual), Some([1, 1, 2, 2]));
}

#[test]
fn nationality_and_retirement_update_navy_roster_queries_and_survive_save() {
    let mut f = fixture();
    f.w.people.characters[f.ger as usize].retain(|id| id == "FIX_NAVY" || id == "FIX_ARMY" || id == "FIX_DUAL");
    aoww_core::script::effect_dispatch::run_effects(&mut f.w, &script("FIX_NAVY = { set_nationality = POL }"), f.ger);
    assert_eq!(check(&f.w, "any_navy_leader = { always = yes }", f.ger), Some(true), "other recruited navy leaders remain");
    assert_eq!(check(&f.w, "any_navy_leader = { always = yes }", f.pol), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut f.w, &script("retire_character = FIX_DUAL"), f.ger);
    assert!(!f.w.people.characters[f.ger as usize].contains("FIX_DUAL"));
    assert_eq!(check(&f.w, "any_navy_leader = { is_navy_leader = yes }", f.ger), Some(false));
    let loaded = save_roundtrip(&mut f);
    assert!(!loaded.people.characters[f.ger as usize].contains("FIX_DUAL"));
    assert!(loaded.people.characters[f.pol as usize].contains("FIX_NAVY"));
    assert_eq!(check(&loaded, "any_navy_leader = { always = yes }", f.pol), Some(true));
}

#[test]
fn legacy_land_trait_history_does_not_become_navy_history_after_role_removal() {
    let mut f = fixture();
    let dual_id = f.w.people.character_data.characters[f.dual as usize].id.clone();
    let navy_id = f.w.people.character_data.characters[f.navy as usize].id.clone();

    // Model historical v185 state: a dual-role person's unqualified entry was
    // the land ledger, while a navy-only person's unqualified entry was navy.
    // Keep these rows in place across the role mutation; deleting them would
    // evade the identity-transition case this test is meant to cover.
    f.w.people.traits_added.entry(dual_id.clone()).or_default().push("legacy_land_bare_trait".into());
    f.w.people.traits_added.entry(navy_id).or_default().push("legacy_navy_bare_trait".into());
    assert!(add_timed_unit_leader_trait(&mut f.w, f.dual, "legacy_land_timed", 1, 0));

    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "legacy_land_bare_trait"));
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "legacy_land_timed"));
    assert!(!navy_leader_has_trait(&f.w, f.dual, "legacy_land_bare_trait"));
    assert!(!navy_leader_has_trait(&f.w, f.dual, "legacy_land_timed"));
    assert!(navy_leader_has_trait(&f.w, f.navy, "legacy_navy_bare_trait"));

    // Exercise the real script role-removal path. Runtime data changes, while
    // the immutable native definition still records that this was dual-role.
    aoww_core::script::effect_dispatch::run_effects(&mut f.w, &script("FIX_DUAL = { remove_unit_leader_role = yes }"), f.ger);
    assert!(f.w.people.character_data.characters[f.dual as usize].leader.is_none());
    assert!(f.w.st.character_data.characters[f.dual as usize].leader.is_some());
    assert!(f.w.people.traits_added[&dual_id].contains(&"legacy_land_bare_trait".into()));
    assert!(!f.w.people.timed_unit_leader_traits.iter().any(|r| r.character == f.dual && r.name == "legacy_land_timed"));
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "legacy_land_bare_trait"));
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "legacy_land_timed"));
    assert!(!navy_leader_has_trait(&f.w, f.dual, "legacy_land_bare_trait"));
    assert!(!navy_leader_has_trait(&f.w, f.dual, "legacy_land_timed"));

    // A new explicit navy-slot change remains visible to navy queries without
    // rewriting the old bare key or leaking into the army trait view.
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script("FIX_DUAL = { add_unit_leader_trait = { trait = new_navy_slot_trait slot = navy_leader } }"),
        f.ger,
    );
    assert!(navy_leader_has_trait(&f.w, f.dual, "new_navy_slot_trait"));
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "new_navy_slot_trait"));
    assert!(f.w.people.traits_added[&dual_id].contains(&"legacy_land_bare_trait".into()));

    // Role removal now retires the old Army timer immediately. A later
    // reconciliation remains idempotent; permanent bare-key history is kept.
    reconcile_timed_unit_leader_traits(&mut f.w);
    assert!(!f.w.people.timed_unit_leader_traits.iter().any(|r| r.character == f.dual && r.name == "legacy_land_timed"));
    assert!(f.w.people.traits_added[&dual_id].contains(&"legacy_land_bare_trait".into()));

    let loaded = save_roundtrip(&mut f);
    assert!(!navy_leader_has_trait(&loaded, f.dual, "legacy_land_bare_trait"));
    assert!(!navy_leader_has_trait(&loaded, f.dual, "legacy_land_timed"));
    assert!(navy_leader_has_trait(&loaded, f.dual, "new_navy_slot_trait"));
    assert!(navy_leader_has_trait(&loaded, f.navy, "legacy_navy_bare_trait"));
    assert!(loaded.people.traits_added[&dual_id].contains(&"legacy_land_bare_trait".into()));
    assert!(!loaded.people.timed_unit_leader_traits.iter().any(|r| r.character == f.dual && r.name == "legacy_land_timed"));
}

#[test]
fn explicit_navy_iteration_selects_dual_role_navy_state_without_leaking_to_army() {
    let mut f = fixture();
    f.w.people.characters[f.ger as usize].retain(|id| id == "FIX_DUAL" || id == "FIX_ARMY");
    let land_level_before = leader_level(&f.w, f.dual);
    let land_stats_before = leader_stats(&f.w, f.dual);
    let navy_level_before = navy_leader_level(&f.w, f.dual);
    let navy_stats_before = navy_leader_stats(&f.w, f.dual).unwrap();

    assert_eq!(
        check(&f.w, "any_navy_leader = { skill = 2 has_trait = navy_base_trait }", f.ger,),
        Some(true),
        "the explicit navy predicate evaluates the dual character's navy role"
    );
    assert_eq!(check(&f.w, "all_navy_leader = { skill = 2 has_trait = navy_base_trait }", f.ger,), Some(true));

    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &script(
            "every_navy_leader = { limit = { skill = 2 has_trait = navy_base_trait } set_character_flag = dual_navy_limit_passed add_skill_level = 1 add_attack = 1 add_unit_leader_trait = loop_navy_permanent }",
        ),
        f.ger,
    );

    assert!(char_flag(&f.w, f.dual, "dual_navy_limit_passed"));
    assert!(!char_flag(&f.w, f.army, "dual_navy_limit_passed"));
    assert_eq!(navy_leader_level(&f.w, f.dual), Some(navy_level_before.unwrap() + 1));
    assert_eq!(
        navy_leader_stats(&f.w, f.dual),
        Some([navy_stats_before[0] + 1, navy_stats_before[1], navy_stats_before[2], navy_stats_before[3],])
    );
    assert_eq!(leader_level(&f.w, f.dual), land_level_before);
    assert_eq!(leader_stats(&f.w, f.dual), land_stats_before);
    assert!(navy_leader_has_trait(&f.w, f.dual, "loop_navy_permanent"));
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, f.dual, "loop_navy_permanent"));

    assert_eq!(check(&f.w, "FIX_DUAL = { skill > 0 }", f.ger), None, "the navy role context ends when evaluation leaves the explicit loop");
    assert_eq!(check(&f.w, "FIX_DUAL = { has_trait = navy_base_trait }", f.ger,), None);
    assert_eq!(check(&f.w, "FIX_DUAL = { has_trait = loop_navy_permanent }", f.ger,), None);
}
