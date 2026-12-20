//! CANDIDATE v188 tests; requires the documented root World/dispatch wiring.
use super::NONE;
use super::WarMode;
use super::World;
use crate::testkit::strict_script as script;
use aoww_core::sim::test_runtime::has_due_timed_unit_leader_trait;
use aoww_core::sim::test_runtime::next_timed_unit_leader_trait_expiry;
use aoww_core::sim::test_runtime::remove_timed_unit_leader_trait;
use aoww_core::testkit::scenarios::add_timed_unit_leader_trait;
use aoww_core::testkit::scenarios::generate_scientist;
use aoww_core::testkit::scenarios::grant_exile_army_leader;
use aoww_core::testkit::scenarios::tick_timed_unit_leader_traits;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::sync::Arc;
fn fixture() -> World {
    let mut data = crate::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    for (id, army) in [("ROLE_CIVILIAN", false), ("ROLE_FOREIGN", false), ("ROLE_FORMER_ARMY", true)] {
        let ch = data.characters.characters.len() as u32;
        data.characters.by_id.insert(id.into(), ch);
        data.characters.characters.push(crate::characters::Character {
            id: id.into(),
            name: format!("Name {id}"),
            portrait: Some("existing_portrait".into()),
            country_leader: true,
            leader: army.then(|| crate::characters::Leader { rank: "corps_commander".into(), skill: 2, ..Default::default() }),
            ..Default::default()
        });
        data.history[usize::from(id == "ROLE_FOREIGN")].recruited_characters.push(id.into());
    }
    crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0)
}
fn body() -> crate::pdx::Script {
    script(
        "skill=5 attack_skill=6 defense_skill=3 maneuvering_skill=3 coordination_skill=5 traits={ navy_media_personality bold blockade_runner }",
    )
}
use crate::sim::CountryId;
use crate::testkit::encode_world_with_header as bytes;
use aoww_core::testkit::scenarios::navy_leader_has_trait;
use aoww_sim_naval_air::navy_character_traits::change_navy_leader_trait;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_skill;
use aoww_sim_naval_air::navy_role_grants::add_explicit_navy_role;
use aoww_sim_naval_air::navy_role_grants::granted_navy_timed_trait_active;
use aoww_sim_naval_air::navy_role_grants::has_granted_navy_role;
use aoww_sim_naval_air::navy_role_grants::navy_role_grant_timers_valid;
use aoww_sim_naval_air::navy_role_grants::navy_role_grants_valid;
use aoww_sim_naval_air::navy_role_grants::next_granted_navy_timed_trait_hour;
fn path() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "aoww-navy-role-{}-{}.aoww",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}
fn roundtrip(source: &mut World, mut fresh: World) -> World {
    let p = path();
    crate::sim::save_state::save_to(source, &p).unwrap();
    crate::sim::save_state::load_from(&mut fresh, &p).unwrap();
    std::fs::remove_file(p).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&fresh), crate::sim::world_day::checksum(source));
    assert!(bytes(&fresh).unwrap() == bytes(source).unwrap());
    fresh
}
#[test]
fn added_navy_office_typed_timers_mixed_roster_and_fresh_file_restore_keep_role_identity() {
    let mut w = fixture();
    let ch = w.people.character_data.by_id["ROLE_CIVILIAN"];
    let scientist = generate_scientist(&mut w, 0, &Default::default());
    let scientist_ch = w.strategic.special_projects.sp_scientists[scientist].character;
    let army = grant_exile_army_leader(&mut w, 1, 0);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "ROLE_CIVILIAN={ add_naval_commander_role={ skill=5 attack_skill=6 defense_skill=3 maneuvering_skill=3 coordination_skill=5 traits={ bold } } add_attack=1 add_timed_unit_leader_trait={ trait=navy_new_timer days=1 } set_character_flag=role_seen }",
        ),
        0,
    );
    assert!(has_granted_navy_role(&w, ch));
    assert_eq!(navy_leader_stats(&w, ch), Some([7, 3, 3, 5]));
    assert!(navy_leader_has_trait(&w, ch, "navy_new_timer"));
    assert!(w.people.timed_unit_leader_traits.iter().all(|r| r.character != ch));
    assert_eq!(next_granted_navy_timed_trait_hour(&w, 0), Some(24));
    assert_eq!(next_timed_unit_leader_trait_expiry(&w, 0), Some(24));
    assert!(!has_due_timed_unit_leader_trait(&w, 23));
    assert!(has_due_timed_unit_leader_trait(&w, 24));
    assert_eq!(w.naval.navy_role_grant_timers.len(), 1);
    assert!(remove_timed_unit_leader_trait(&mut w, ch, "navy_new_timer"));
    assert!(!navy_leader_has_trait(&w, ch, "navy_new_timer"));
    assert!(add_timed_unit_leader_trait(&mut w, ch, "navy_new_timer", 1, 0));
    let mut loaded = roundtrip(&mut w, fixture());
    assert_eq!(loaded.people.character_data.by_id["ROLE_CIVILIAN"], ch);
    assert_eq!(loaded.strategic.special_projects.sp_scientists[scientist].character, scientist_ch);
    assert!(loaded.people.character_data.characters[army as usize].leader.is_some());
    assert!(loaded.people.character_flags[ch as usize].contains("role_seen"));
    assert!(granted_navy_timed_trait_active(&loaded, ch, "navy_new_timer", 23));
    for state in [&mut w, &mut loaded] {
        state.day = 1;
        tick_timed_unit_leader_traits(state, 24);
        assert!(!navy_leader_has_trait(state, ch, "navy_new_timer"));
        assert!(navy_leader_has_trait(state, ch, "bold"));
    }
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}
#[test]
fn added_navy_office_retirement_clears_only_timers_and_rerecruitment_retains_office() {
    let mut w = fixture();
    let ch = w.people.character_data.by_id["ROLE_CIVILIAN"];
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "ROLE_CIVILIAN={ add_naval_commander_role={ skill=5 attack_skill=6 defense_skill=3 maneuvering_skill=3 coordination_skill=5 traits={ bold } } add_timed_unit_leader_trait={trait=retired_timer days=1} }",
        ),
        0,
    );
    assert!(navy_leader_has_trait(&w, ch, "retired_timer"));
    assert!(add_navy_leader_skill(&mut w, ch, 0, 1));
    crate::script::effect_dispatch::run_effects(&mut w, &script("retire_character=ROLE_CIVILIAN"), 0);
    assert!(!w.people.characters[0].contains("ROLE_CIVILIAN"));
    assert!(has_granted_navy_role(&w, ch));
    assert!(w.naval.navy_role_grant_timers.is_empty());
    assert!(navy_leader_has_trait(&w, ch, "bold"));
    assert_eq!(navy_leader_stats(&w, ch), Some([7, 3, 3, 5]));
    crate::script::effect_dispatch::run_effects(&mut w, &script("recruit_character=ROLE_CIVILIAN"), 0);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), 0);
    assert_eq!(crate::script::conditions::trigger(&w, &script("ROLE_CIVILIAN={is_navy_leader=yes}"), 0), Some(true));
    assert!(!navy_leader_has_trait(&w, ch, "retired_timer"));
    roundtrip(&mut w, fixture());
}

#[test]
fn added_navy_office_dynamic_reset_removes_local_office_progress_and_typed_traits_only() {
    let mut w = fixture();
    let ch = w.people.character_data.by_id["ROLE_CIVILIAN"];
    let foreign = w.people.character_data.by_id["ROLE_FOREIGN"];
    for (owner, id) in [(0, ch), (1, foreign)] {
        add_explicit_navy_role(&mut w, CountryId(owner), id, &body()).unwrap();
        assert!(add_navy_leader_skill(&mut w, id, 0, 1));
        assert!(change_navy_leader_trait(&mut w, id, "permanent_reset_probe", true));
        assert!(add_timed_unit_leader_trait(&mut w, id, "timer_reset_probe", 1, 0));
    }
    clear_dynamic_country_state(&mut w, 0);
    assert!(!has_granted_navy_role(&w, ch));
    assert!(w.people.character_data.characters[ch as usize].navy_leader.is_none());
    assert!(w.naval.navy_leader_progress.iter().all(|r| r.character != ch));
    assert!(w.naval.navy_role_grant_timers.iter().all(|r| r.character != ch));
    assert!(!w.people.traits_added.contains_key("ROLE_CIVILIAN@navy_leader"));
    assert!(has_granted_navy_role(&w, foreign));
    assert_eq!(navy_leader_stats(&w, foreign), Some([7, 3, 3, 5]));
    assert!(navy_leader_has_trait(&w, foreign, "permanent_reset_probe"));
    assert!(navy_leader_has_trait(&w, foreign, "timer_reset_probe"));
    assert!(navy_role_grants_valid(&w) && navy_role_grant_timers_valid(&w));
}
fn native_subtree(file: &str, focus: &str, character_scope: Option<&str>) -> crate::pdx::Script {
    let dir = crate::testkit::game_dir().expect("installed naval role AST REQUIRED");
    let text = crate::pdx::read_text(&dir.join("common/national_focus").join(file)).unwrap();
    let (root, warnings) = crate::pdx::parse(&text);
    assert!(warnings.is_empty(), "{warnings:?}");
    let focus = root
        .get_block("focus_tree")
        .unwrap()
        .get_all("focus")
        .filter_map(|v| v.as_block())
        .find(|b| b.get_str("id") == Some(focus))
        .unwrap();
    let reward = focus.get_block("completion_reward").unwrap();
    let key = character_scope.unwrap_or("add_naval_commander_role");
    let selected = crate::pdx::Block { items: reward.items.iter().filter(|i| i.key == Some(key)).cloned().collect() };
    assert_eq!(selected.items.len(), 1);
    crate::pdx::Script::from_block(&selected, &Default::default())
}
#[allow(clippy::too_many_arguments)]
fn native_witness(file: &str, focus: &str, tag: &str, id: &str, scoped: bool, skill: u8, stats: [u8; 4], traits: &[&str]) {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("native role data REQUIRED");
    let owner = data.tag(tag).unwrap();
    let ch = w.people.character_data.by_id[id];
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), owner);
    let before = w.people.character_data.characters[ch as usize].clone();
    assert!(before.leader.is_none() && before.navy_leader.is_none());
    let n = w.people.character_data.characters.len();
    crate::script::effect_dispatch::run_effects(&mut w, &native_subtree(file, focus, scoped.then_some(id)), owner);
    assert_eq!(w.people.character_data.characters.len(), n);
    assert_eq!(w.people.character_data.by_id[id], ch);
    assert!(has_granted_navy_role(&w, ch));
    let c = &w.people.character_data.characters[ch as usize];
    assert_eq!((&c.id, &c.name, &c.portrait, c.country_leader), (&before.id, &before.name, &before.portrait, before.country_leader));
    assert_eq!(format!("{:?}", c.advisors), format!("{:?}", before.advisors));
    assert_eq!(navy_leader_level(&w, ch), Some(skill));
    assert_eq!(navy_leader_stats(&w, ch), Some(stats));
    assert_eq!(c.navy_leader.as_ref().unwrap().traits, traits.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(crate::script::conditions::trigger(&w, &script(&format!("{id}={{is_navy_leader=yes}}")), owner), Some(true));
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("retire_character={id}")), owner);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), NONE);
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("recruit_character={id}")), owner);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), owner);
    assert_eq!(navy_leader_stats(&w, ch), Some(stats));
    let fresh = crate::testkit::real_world(WarMode::None).unwrap().0;
    let loaded = roundtrip(&mut w, fresh);
    assert!(has_granted_navy_role(&loaded, ch));
    assert_eq!(navy_leader_stats(&loaded, ch), Some(stats));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native Norway role AST")]
fn native_olav_explicit_country_target_role_ast_reaches_roster_and_full_save() {
    native_witness(
        "norway.txt",
        "NOR_prince_olav_to_navy_staff",
        "NOR",
        "NOR_prince_olav",
        false,
        5,
        [6, 3, 3, 5],
        &["navy_media_personality", "bold", "blockade_runner"],
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native Indonesia role AST")]
fn native_mas_pardi_explicit_character_role_ast_preserves_advisors_and_full_save() {
    native_witness("indonesia.txt", "INS_admiral_mas_pardi", "INS", "INS_mas_pardi", true, 2, [2, 2, 2, 1], &["INS_loyalty_to_indonesia"]);
}
