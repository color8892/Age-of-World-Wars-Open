//! Native roster and effect-AST witnesses. These exercise script state, not
//! admiral combat modifiers, fleet assignment, or an inferred dual-role choice.
use crate::sim::WarMode;
use aoww_core::pdx::Script;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::leader_stats;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::collections::BTreeMap;

use crate::testkit::strict_script as script;
use aoww_core::testkit::scenarios::navy_leader_has_trait;
fn check(w: &World, text: &str, country: u16) -> Option<bool> {
    crate::script::conditions::trigger(w, &script(text), country)
}
fn world() -> (World, &'static crate::game_data::GameData) {
    crate::testkit::real_world(WarMode::None).expect("real-data-tests/AOWW_REQUIRE_DATA requires native data")
}
fn roster(w: &World, country: u16) -> Vec<u32> {
    w.people.characters[country as usize]
        .iter()
        .filter_map(|id| w.people.character_data.by_id.get(id).copied())
        .filter(|&ch| w.people.character_data.characters[ch as usize].navy_leader.is_some())
        .collect()
}
fn navy_state(w: &World, country: u16) -> Vec<(String, Option<u8>, Option<[u8; 4]>)> {
    let mut rows = roster(w, country)
        .into_iter()
        .map(|ch| (w.people.character_data.characters[ch as usize].id.clone(), navy_leader_level(w, ch), navy_leader_stats(w, ch)))
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}
fn non_navy_trait_rows(w: &World) -> BTreeMap<String, Vec<String>> {
    w.people
        .traits_added
        .iter()
        .filter(|(key, _)| !key.ends_with("@navy_leader"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}
fn focus_payload(file: &str, id: &str, key: &str) -> Script {
    let dir = crate::testkit::game_dir().expect("native focus source required");
    let text = crate::pdx::read_text(&dir.join("common/national_focus").join(file)).unwrap();
    let (root, warnings) = crate::pdx::parse(&text);
    assert!(warnings.is_empty());
    let tree = root.get_block("focus_tree").expect("actual native focus tree");
    let focus = tree.get_all("focus").filter_map(|v| v.as_block()).find(|b| b.get_str("id") == Some(id)).expect("exact installed focus ID");
    let reward = focus.get_block("completion_reward").unwrap();
    let body = reward.get_block(key).expect("actual native iteration subtree");
    assert_eq!(body.get_i64("random_select_amount"), Some(3));
    if key == "every_navy_leader" {
        assert_eq!(body.get_block("limit").unwrap().get_block("NOT").unwrap().get_str("has_trait"), Some("old_guard_navy"));
        let traits = body
            .get_all("add_trait")
            .map(|v| {
                let b = v.as_block().unwrap();
                assert_eq!(b.get_str("character"), Some("THIS"));
                assert_eq!(b.get_str("slot"), Some("navy_leader"));
                b.get_str("trait").unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(traits, vec!["green_water_expert", "inshore_fighter"]);
    } else {
        assert_eq!(body.get_block("limit").unwrap().get_str("is_navy_leader"), Some("yes"));
        for effect in ["add_skill_level", "add_attack", "add_defense", "add_maneuver", "add_coordination"] {
            assert_eq!(body.get_i64(effect), Some(1));
        }
    }
    // Preserve the exact original scope node and payload. Other technology,
    // doctrine and XP rewards of this focus are outside this bounded witness.
    let selected = crate::pdx::Block { items: reward.items.iter().filter(|i| i.key == Some(key)).cloned().collect() };
    Script::from_block(&selected, &Default::default())
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed recruited native admirals")]
fn native_navy_roster_scope_trait_and_skill_read_actual_recruited_base_role() {
    let (mut w, data) = world();
    let swe = data.tag("SWE").unwrap();
    let ger = data.tag("GER").unwrap();
    let id = "SWE_claes_lindstrom";
    let ch = w.people.character_data.by_id[id];
    assert!(w.people.characters[swe as usize].iter().any(|s| s == id));
    let role = w.people.character_data.characters[ch as usize].navy_leader.as_ref().unwrap();
    assert!(w.people.character_data.characters[ch as usize].leader.is_none());
    assert_eq!((role.skill, role.attack_skill, role.defense_skill, role.planning_skill, role.logistics_skill), (4, 3, 4, 3, 3));
    assert!(role.traits.iter().any(|s| s == "battleship_adherent"));
    assert_eq!(navy_leader_level(&w, ch), Some(4));
    assert_eq!(navy_leader_stats(&w, ch), Some([3, 4, 3, 3]));
    assert_eq!(leader_stats(&w, ch), None);
    assert!(navy_leader_has_trait(&w, ch, "battleship_adherent"));
    assert_eq!(check(&w, &format!("{id}={{is_navy_leader=yes has_trait=battleship_adherent skill=4}}"), swe), Some(true));
    assert_eq!(check(&w, &format!("{id}={{skill>4}}"), swe), Some(false));
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id}={{set_character_flag=native_navy_roster_marker}}")), swe);
    let query = "any_navy_leader={is_navy_leader=yes has_character_flag=native_navy_roster_marker has_trait=battleship_adherent skill=4}";
    let before = crate::sim::world_day::checksum(&w);
    assert_eq!(check(&w, query, swe), Some(true));
    assert_eq!(check(&w, query, ger), Some(false));
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    // Retirement exercises the real roster consumer; static character metadata
    // alone must not leave the person in any_navy_leader's live population.
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("retire_character={id}")), swe);
    assert!(!w.people.characters[swe as usize].iter().any(|s| s == id));
    assert_eq!(check(&w, query, swe), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed Sweden naval focus and native roster")]
fn native_sweden_navy_focus_exact_ast_selects_three_eligible_admirals_in_explicit_slot() {
    let (mut w, data) = world();
    let swe = data.tag("SWE").unwrap();
    let actors = roster(&w, swe);
    assert!(actors.len() >= 4, "native Swedish history recruits enough admirals to test the limit");
    for &ch in &actors {
        assert!(!navy_leader_has_trait(&w, ch, "green_water_expert"));
        assert!(!navy_leader_has_trait(&w, ch, "inshore_fighter"));
    }
    let excluded = actors.iter().copied().find(|&ch| !navy_leader_has_trait(&w, ch, "old_guard_navy")).unwrap();
    let id = w.people.character_data.characters[excluded as usize].id.clone();
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("add_trait={{character={id} slot=navy_leader trait=old_guard_navy}}")),
        swe,
    );
    assert!(navy_leader_has_trait(&w, excluded, "old_guard_navy"));
    assert!(
        !aoww_core::testkit::scenarios::unit_leader_has_trait(&w, excluded, "old_guard_navy"),
        "explicit navy role does not leak into the army's string key"
    );
    let eligible = actors.iter().filter(|&&ch| !navy_leader_has_trait(&w, ch, "old_guard_navy")).count();
    assert!(eligible >= 3);
    // Native history recruits the available Swedish admirals; it does not
    // promise an extra unused navy role in the loaded catalog. Establish the
    // negative population through the real retirement effect when there are
    // enough candidates, retaining the separate recruited old-guard negative.
    let outside_roster = if eligible > 3 {
        let ch = actors.iter().copied().find(|&ch| ch != excluded && !navy_leader_has_trait(&w, ch, "old_guard_navy")).unwrap();
        let id = w.people.character_data.characters[ch as usize].id.clone();
        crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("retire_character={id}")), swe);
        assert!(!w.people.characters[swe as usize].contains(&id));
        assert!(
            w.people.character_data.characters[ch as usize].navy_leader.is_some(),
            "retirement removes the live roster entry, not the native role metadata"
        );
        ch
    } else {
        // A smaller installed roster must keep its three positive candidates.
        // Use an actual foreign native admiral rather than inventing a person.
        roster(&w, data.tag("GER").unwrap())
            .into_iter()
            .find(|&ch| !navy_leader_has_trait(&w, ch, "green_water_expert") && !navy_leader_has_trait(&w, ch, "inshore_fighter"))
            .expect("native German roster contains an untouched admiral")
    };
    assert!(!roster(&w, swe).contains(&outside_roster));
    assert!(roster(&w, swe).into_iter().filter(|&ch| !navy_leader_has_trait(&w, ch, "old_guard_navy")).count() >= 3);
    assert!(roster(&w, swe).contains(&excluded), "old-guard exclusion is still tested on a recruited admiral");
    let land = non_navy_trait_rows(&w);
    let foreign_before = navy_state(&w, data.tag("GER").unwrap());
    let payload = focus_payload("sweden.txt", "SWE_archapeligo_harrasment", "every_navy_leader");
    crate::script::effect_dispatch::run_effects(&mut w, &payload, swe);
    let granted = actors.iter().copied().filter(|&ch| navy_leader_has_trait(&w, ch, "green_water_expert")).collect::<Vec<_>>();
    assert_eq!(granted.len(), 3);
    assert!(!granted.contains(&excluded));
    for &ch in &actors {
        assert_eq!(navy_leader_has_trait(&w, ch, "green_water_expert"), navy_leader_has_trait(&w, ch, "inshore_fighter"));
        assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&w, ch, "green_water_expert"));
        assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&w, ch, "inshore_fighter"));
        if granted.contains(&ch) {
            let id = &w.people.character_data.characters[ch as usize].id;
            let changes = w.people.traits_added.get(&format!("{id}@navy_leader")).expect("explicit saved navy slot identity");
            assert!(changes.iter().any(|s| s == "green_water_expert"));
            assert!(changes.iter().any(|s| s == "inshore_fighter"));
        }
    }
    assert!(!navy_leader_has_trait(&w, outside_roster, "green_water_expert"));
    assert!(!navy_leader_has_trait(&w, outside_roster, "inshore_fighter"));
    assert_eq!(non_navy_trait_rows(&w), land);
    assert_eq!(navy_state(&w, data.tag("GER").unwrap()), foreign_before);
    assert_eq!(check(&w, "any_navy_leader={has_trait=green_water_expert has_trait=inshore_fighter}", swe), Some(true));
}
