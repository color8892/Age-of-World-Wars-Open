//! CANDIDATE v191 independent tests; requires shared-consumers.patch + World wiring.
use super::WarMode;
use super::World;
use crate::sim::CountryId;
use crate::testkit::strict_script as script;
use aoww_core::testkit::scenarios::add_faction_initiative;
use aoww_core::testkit::scenarios::add_timed_unit_leader_trait;
use aoww_core::testkit::scenarios::create_explicit_navy_leader;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::sync::Arc;
fn navy() -> crate::characters::Leader {
    crate::characters::Leader {
        rank: "navy_leader".into(),
        skill: 3,
        attack_skill: 2,
        defense_skill: 3,
        planning_skill: 4,
        logistics_skill: 2,
        traits: vec!["native_navy_base".into()],
        ..Default::default()
    }
}
fn fixture() -> World {
    let mut data = crate::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    for (id, army, sea, owner) in [
        ("REMOVE_NAVY", false, true, 0),
        ("REMOVE_DUAL", true, true, 0),
        ("REMOVE_CIVILIAN", false, false, 0),
        ("REMOVE_FOREIGN", false, true, 1),
        ("REMOVE_ARMY", true, false, 0),
    ] {
        let ch = data.characters.characters.len() as u32;
        data.characters.by_id.insert(id.into(), ch);
        data.characters.characters.push(crate::characters::Character {
            id: id.into(),
            name: id.into(),
            portrait: Some("preserve_portrait".into()),
            country_leader: true,
            leader: army.then(|| crate::characters::Leader { rank: "corps_commander".into(), skill: 2, ..Default::default() }),
            navy_leader: sea.then(navy),
            legacy_id: sea.then_some(111),
            ..Default::default()
        });
        data.history[owner].recruited_characters.push(id.into());
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    let st = Arc::make_mut(&mut w.st);
    st.installed_dlcs.insert("Thunder at Our Gates".into());
    st.region_ids = vec![7];
    st.prov_air_zone.fill(0);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    add_faction_initiative(&mut w, CountryId(0), 10.0).unwrap();
    w
}
use crate::testkit::encode_world_with_header as bytes;
use aoww_core::testkit::scenarios::navy_leader_has_trait;
use aoww_core::testkit::scenarios::remove_only_navy_role;
use aoww_sim_naval_air::navy_character_traits::change_navy_leader_trait;
use aoww_sim_naval_air::navy_character_traits::navy_character_traits_valid;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_skill;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_progress_valid;
use aoww_sim_naval_air::navy_role_grants::add_explicit_navy_role;
use aoww_sim_naval_air::navy_role_removals::navy_role_removals_valid;
use aoww_sim_naval_air::navy_role_removals::navy_role_removed;
fn path() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "aoww-navy-removal-{}-{}.aoww",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}
fn roundtrip(source: &mut World, mut fresh: World) -> World {
    let before = crate::sim::world_day::checksum(source);
    let body = bytes(source).unwrap();
    let p = path();
    crate::sim::save_state::save_to(source, &p).unwrap();
    assert_eq!(crate::sim::world_day::checksum(source), before, "save must not reconcile a stale removed-office timer");
    assert_eq!(bytes(source).unwrap(), body);
    crate::sim::save_state::load_from(&mut fresh, &p).unwrap();
    std::fs::remove_file(p).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&fresh), before);
    assert_eq!(bytes(&fresh).unwrap(), body);
    fresh
}
fn grant_body() -> crate::pdx::Script {
    script("skill=3 attack_skill=2 defense_skill=3 maneuvering_skill=4 coordination_skill=2 traits={grant_base}")
}

#[test]
fn navy_removed_offices_do_not_resurrect_on_recruit_or_reset_and_erased_overlay_has_no_stale_marker() {
    let mut w = fixture();
    let native = w.people.character_data.by_id["REMOVE_NAVY"];
    let overlay = w.people.character_data.by_id["REMOVE_CIVILIAN"];
    add_explicit_navy_role(&mut w, CountryId(0), overlay, &grant_body()).unwrap();
    let generated = create_explicit_navy_leader(
        &mut w,
        CountryId(0),
        &script("name=ResetRemoved skill=2 attack_skill=1 defense_skill=1 maneuvering_skill=1 coordination_skill=1 traits={}"),
    )
    .unwrap();
    for ch in [native, overlay, generated] {
        assert!(remove_only_navy_role(&mut w, ch));
    }
    crate::script::effect_dispatch::run_effects(&mut w, &script("retire_character=REMOVE_NAVY recruit_character=REMOVE_NAVY"), 0);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, native), 0);
    assert!(navy_role_removed(&w, native));
    assert_eq!(navy_leader_stats(&w, native), None);
    clear_dynamic_country_state(&mut w, 0);
    assert!(navy_role_removed(&w, native));
    assert!(navy_role_removed(&w, generated));
    assert!(!navy_role_removed(&w, overlay));
    assert!(!w.naval.navy_role_grants.iter().any(|r| r.character == overlay));
    assert!(navy_role_removals_valid(&w));
    crate::script::effect_dispatch::run_effects(&mut w, &script("recruit_character=REMOVE_NAVY"), 0);
    assert_eq!(navy_leader_stats(&w, native), None);
    let loaded = roundtrip(&mut w, fixture());
    assert!(navy_role_removed(&loaded, native));
    assert!(navy_role_removed(&loaded, generated));
    assert!(!navy_role_removed(&loaded, overlay));
}

fn native_removals() -> (Vec<(String, crate::pdx::Script)>, crate::pdx::Script) {
    let dir = crate::testkit::game_dir().expect("installed navy-only removal sources REQUIRED");
    let text = crate::pdx::read_text(&dir.join("events/WUW_Germany.txt")).unwrap();
    let (root, warnings) = crate::pdx::parse(&text);
    assert!(warnings.is_empty());
    let event =
        root.get_all("country_event").filter_map(|v| v.as_block()).find(|b| b.get_str("id") == Some("wuw_GER_civil_war.8")).unwrap();
    let option = event.get_all("option").filter_map(|v| v.as_block()).find(|b| b.get_str("name") == Some("wuw_GER_civil_war.8.a")).unwrap();
    let mut removals = Vec::new();
    for id in ["GER_karl_donitz", "GER_erich_raeder", "GER_gunther_lutjens"] {
        let body = option.get_block(id).unwrap();
        let selected =
            crate::pdx::Block { items: body.items.iter().filter(|i| i.key == Some("remove_unit_leader_role")).cloned().collect() };
        assert_eq!(selected.items.len(), 1);
        // Exact original effect item and its original character scope. Other
        // advisor-removal effects in this event are intentionally separate.
        removals.push((
            id.into(),
            crate::pdx::Script {
                items: vec![crate::pdx::ScriptItem {
                    key: Some(id.into()),
                    op: crate::pdx::Op::Eq,
                    value: crate::pdx::ScriptValue::Block(crate::pdx::Script::from_block(&selected, &Default::default())),
                }],
            },
        ));
    }
    let text = crate::pdx::read_text(&dir.join("events/BFTB_Turkey.txt")).unwrap();
    let (root, warnings) = crate::pdx::parse(&text);
    assert!(warnings.is_empty());
    let event = root.get_all("country_event").filter_map(|v| v.as_block()).find(|b| b.get_str("id") == Some("bftb_turkey.95")).unwrap();
    let option = event.get_all("option").filter_map(|v| v.as_block()).find(|b| b.get_str("name") == Some("bftb_turkey.95.a")).unwrap();
    let item = option
        .get_block("hidden_effect")
        .expect("original Ottoman option encloses these removals in hidden_effect")
        .items
        .iter()
        .find(|i| i.key == Some("if") && i.value.as_block().and_then(|b| b.get_block("TUR_sukru_okan")).is_some())
        .unwrap();
    let original = crate::pdx::Script::from_block(&crate::pdx::Block { items: vec![item.clone()] }, &Default::default());
    assert_eq!(
        original
            .get("if")
            .and_then(|v| v.as_block())
            .unwrap()
            .get("limit")
            .and_then(|v| v.as_block())
            .unwrap()
            .get("TUR_sukru_okan")
            .and_then(|v| v.as_block())
            .unwrap()
            .get_str("is_unit_leader"),
        Some("yes")
    );
    (removals, original)
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires all four native navy-only removal targets and real event AST")]
fn native_four_navy_only_event_removals_are_real_roster_changes_and_survive_fresh_file_restore() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("native roster REQUIRED");
    let ger = data.tag("GER").unwrap();
    let tur = data.tag("TUR").unwrap();
    let (german, turkish) = native_removals();
    let mut targets = Vec::new();
    for (id, effect) in german.into_iter().chain(std::iter::once(("TUR_sukru_okan".into(), turkish))) {
        let owner = if id.starts_with("GER_") { ger } else { tur };
        let ch = w.people.character_data.by_id[&id];
        let base = w.people.character_data.characters[ch as usize].clone();
        assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), owner);
        assert!(base.leader.is_none() && base.navy_leader.is_some());
        assert!(add_navy_leader_skill(&mut w, ch, 0, 1));
        assert!(change_navy_leader_trait(&mut w, ch, "native_dormant_probe", true));
        assert!(add_timed_unit_leader_trait(&mut w, ch, "native_removed_timer", 1, 0));
        let n = w.people.character_data.characters.len();
        let roster = w.people.characters.clone();
        crate::script::effect_dispatch::run_effects(&mut w, &effect, owner);
        let c = &w.people.character_data.characters[ch as usize];
        assert!(navy_role_removed(&w, ch));
        assert!(c.navy_leader.is_none());
        assert_eq!((&c.id, &c.name, &c.portrait, c.legacy_id), (&base.id, &base.name, &base.portrait, base.legacy_id));
        assert_eq!(format!("{:?}", c.advisors), format!("{:?}", base.advisors));
        assert_eq!(w.people.characters, roster);
        assert_eq!(w.people.character_data.characters.len(), n);
        assert_eq!(crate::script::conditions::trigger(&w, &script(&format!("{id}={{is_unit_leader=yes}}")), owner), Some(false));
        assert_eq!(crate::script::conditions::trigger(&w, &script(&format!("{id}={{is_navy_leader=yes}}")), owner), Some(false));
        assert_eq!(navy_leader_stats(&w, ch), None);
        assert!(!navy_leader_has_trait(&w, ch, "native_dormant_probe"));
        assert!(w.people.timed_unit_leader_traits.iter().all(|r| r.character != ch));
        targets.push(ch);
    }
    let fresh = crate::testkit::real_world(WarMode::None).unwrap().0;
    let loaded = roundtrip(&mut w, fresh);
    for ch in targets {
        assert!(navy_role_removed(&loaded, ch));
        assert!(loaded.people.character_data.characters[ch as usize].navy_leader.is_none());
        assert_eq!(navy_leader_stats(&loaded, ch), None);
    }
    assert!(navy_leader_progress_valid(&loaded) && navy_character_traits_valid(&loaded));
}
