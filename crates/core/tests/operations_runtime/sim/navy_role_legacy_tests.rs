//! CANDIDATE v189 legacy provenance. Native identities use real selected DLC instances.
use super::WarMode;
use super::World;
use crate::testkit::strict_script as script;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::sync::Arc;
fn fixture() -> World {
    fixture_legacy(None)
}
fn fixture_legacy(legacy: Option<u32>) -> World {
    let mut data = crate::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    for id in ["LEGACY_CIVILIAN", "LEGACY_FOREIGN"] {
        let at = data.characters.characters.len() as u32;
        data.characters.by_id.insert(id.into(), at);
        data.characters.characters.push(crate::characters::Character {
            id: id.into(),
            name: id.into(),
            legacy_id: if id == "LEGACY_CIVILIAN" { legacy } else { None },
            ..Default::default()
        });
        data.history[usize::from(id == "LEGACY_FOREIGN")].recruited_characters.push(id.into());
    }
    crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0)
}
fn body(extra: &str) -> crate::pdx::Script {
    script(&format!("skill=3 attack_skill=2 defense_skill=2 maneuvering_skill=2 coordination_skill=4 traits={{bold}} {extra}"))
}
use crate::sim::CountryId;
use crate::testkit::encode_world_with_header as bytes;
use aoww_sim_naval_air::navy_role_grants::add_explicit_navy_role;
use aoww_sim_naval_air::navy_role_grants::has_granted_navy_role;
use aoww_sim_naval_air::navy_role_grants::navy_role_grants_valid;
fn path() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "aoww-navy-legacy-{}-{}.aoww",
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
fn check(w: &World, id: &str, value: i64) -> Option<bool> {
    crate::script::conditions::trigger(
        w,
        &script(&format!("{id}={{has_id={value}}}")),
        aoww_core::testkit::scenarios::character_country(w, w.people.character_data.by_id[id]),
    )
}
#[test]
fn naval_legacy_reset_restores_static_id_and_preserves_foreign_positive() {
    let mut w = fixture();
    let ch = w.people.character_data.by_id["LEGACY_CIVILIAN"];
    let foreign = w.people.character_data.by_id["LEGACY_FOREIGN"];
    add_explicit_navy_role(&mut w, CountryId(0), ch, &body("legacy_id=556")).unwrap();
    add_explicit_navy_role(&mut w, CountryId(1), foreign, &body("legacy_id=777")).unwrap();
    clear_dynamic_country_state(&mut w, 0);
    assert_eq!(w.people.character_data.characters[ch as usize].legacy_id, None);
    assert!(!has_granted_navy_role(&w, ch));
    assert_eq!(check(&w, "LEGACY_FOREIGN", 777), Some(true));
    assert!(navy_role_grants_valid(&w));
}
fn native_fixture(dlcs: &[&str], tag: &str, id: &str) -> (World, crate::game_data::GameData) {
    let dir = crate::testkit::game_dir().expect("installed native characters REQUIRED");
    let mut data = crate::testkit::grid_data(12, 4, &[tag, "GER"], 1, 2);
    data.installed_dlcs = dlcs.iter().map(|s| s.to_string()).collect();
    data.characters = crate::characters::load(&dir, &data.installed_dlcs).0;
    assert!(data.characters.by_id.contains_key(id));
    data.history[0].recruited_characters.push(id.into());
    // Geography/recruitment are bounded synthetic setup; Character role/DLC instance is native.
    let w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    (w, data)
}
fn native_role_nodes(file: &str, targets: &[&str]) -> Vec<(String, crate::pdx::Script)> {
    fn walk(b: &crate::pdx::Block<'_>, targets: &[&str], out: &mut Vec<(String, crate::pdx::Script)>) {
        for i in &b.items {
            let Some(child) = i.value.as_block() else {
                continue;
            };
            if let Some(key) = i.key.filter(|k| targets.contains(k))
                && child.get_block("add_naval_commander_role").is_some()
            {
                out.push((key.into(), crate::pdx::Script::from_block(&crate::pdx::Block { items: vec![i.clone()] }, &Default::default())));
            }
            walk(child, targets, out);
        }
    }
    let dir = crate::testkit::game_dir().unwrap();
    let text = crate::pdx::read_text(&dir.join("common/national_focus").join(file)).unwrap();
    let (root, warnings) = crate::pdx::parse(&text);
    assert!(warnings.is_empty());
    let mut out = Vec::new();
    walk(&root, targets, &mut out);
    out
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual TAOG Australian roles and four native reward nodes")]
fn native_four_taog_negative_legacy_role_nodes_preserve_exact_absent_role_instances() {
    let nodes = native_role_nodes("australia_taog.txt", &["AST_john_crace", "AST_victor_crutchley"]);
    assert_eq!(nodes.len(), 4);
    for (id, node) in nodes {
        let (mut w, data) = native_fixture(&["Thunder at Our Gates"], "AST", &id);
        let ch = w.people.character_data.by_id[&id];
        let base = w.people.character_data.characters[ch as usize].clone();
        assert!(base.leader.is_none() && base.navy_leader.is_none() && base.legacy_id.is_none());
        crate::script::effect_dispatch::run_effects(&mut w, &node, 0);
        assert!(has_granted_navy_role(&w, ch));
        assert_eq!(w.naval.navy_role_grants[0].legacy_id, Some(None));
        assert_eq!(w.people.character_data.characters[ch as usize].legacy_id, None);
        assert_eq!(check(&w, &id, -1), Some(false));
        assert_eq!(
            (&w.people.character_data.characters[ch as usize].name, &w.people.character_data.characters[ch as usize].portrait),
            (&base.name, &base.portrait)
        );
        let expected = if id == "AST_john_crace" { [2, 3, 2, 6] } else { [3, 2, 4, 1] };
        assert_eq!(navy_leader_stats(&w, ch), Some(expected));
        let (level, traits) =
            if id == "AST_john_crace" { (4, vec!["lancer", "inshore_fighter"]) } else { (3, vec!["crisis_magician", "mine_craft"]) };
        assert_eq!(navy_leader_level(&w, ch), Some(level));
        assert_eq!(w.people.character_data.characters[ch as usize].navy_leader.as_ref().unwrap().traits, traits);
        let fresh = crate::sim::new_world(w.st.map.clone(), &data, WarMode::None, 1.0);
        let loaded = roundtrip(&mut w, fresh);
        assert_eq!(loaded.naval.navy_role_grants[0].legacy_id, Some(None));
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native DoD-on/GOTT-off Horthy identity")]
fn native_horthy_dod_without_gott_positive_556_reaches_has_id_and_fresh_restore() {
    let id = "HUN_miklos_horthy";
    let (mut w, data) = native_fixture(&["Death or Dishonor"], "HUN", id);
    let ch = w.people.character_data.by_id[id];
    let base = w.people.character_data.characters[ch as usize].clone();
    assert!(base.leader.is_none() && base.navy_leader.is_none() && base.legacy_id.is_none());
    assert!(base.country_leader);
    let dir = crate::testkit::game_dir().unwrap();
    let text = crate::pdx::read_text(&dir.join("common/national_focus/hungary.txt")).unwrap();
    let (root, warnings) = crate::pdx::parse(&text);
    assert!(warnings.is_empty());
    let focus = root
        .get_block("focus_tree")
        .unwrap()
        .get_all("focus")
        .filter_map(|v| v.as_block())
        .find(|b| b.get_str("id") == Some("HUN_invite_the_habsburg_prince"))
        .unwrap();
    let reward = focus.get_block("completion_reward").unwrap();
    let node = crate::pdx::Block { items: reward.items.iter().filter(|i| i.key == Some("add_naval_commander_role")).cloned().collect() };
    assert_eq!(node.items.len(), 1);
    crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&node, &Default::default()), 0);
    assert!(has_granted_navy_role(&w, ch));
    assert_eq!(w.naval.navy_role_grants[0].legacy_id, Some(Some(556)));
    assert_eq!(check(&w, id, 556), Some(true));
    assert_eq!(check(&w, id, 555), Some(false));
    assert!(w.people.character_data.characters[ch as usize].country_leader);
    assert_eq!(navy_leader_stats(&w, ch), Some([2, 2, 2, 4]));
    assert_eq!(navy_leader_level(&w, ch), Some(3));
    assert_eq!(
        w.people.character_data.characters[ch as usize].navy_leader.as_ref().unwrap().traits,
        vec!["gunnery_expert", "navy_media_personality", "superior_tactician"]
    );
    let fresh = crate::sim::new_world(w.st.map.clone(), &data, WarMode::None, 1.0);
    let loaded = roundtrip(&mut w, fresh);
    assert_eq!(check(&loaded, id, 556), Some(true));
}
