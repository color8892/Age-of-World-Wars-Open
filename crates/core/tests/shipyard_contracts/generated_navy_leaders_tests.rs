//! Explicit created admirals: no inferred Swiss name or component-stat defaults.
use aoww_core::save::Bin;
use aoww_core::sim::Army;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::create_explicit_navy_leader;
use aoww_core::testkit::scenarios::generate_scientist;
use aoww_core::testkit::scenarios::generated_navy_leaders_valid;
use aoww_core::testkit::scenarios::grant_exile_army_leader;
use aoww_core::testkit::scenarios::state_generated_navy_leaders;
use aoww_core::testkit::scenarios::tick_timed_unit_leader_traits;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::sync::Arc;

use aoww_core::testkit::strict_script as script;
fn payload() -> aoww_core::pdx::Script {
    script(
        "name = Explicit GFX = portrait_probe skill = 3 attack_skill = 2 defense_skill = 4 maneuvering_skill = 3 coordination_skill = 2 traits = { spotter bold }",
    )
}
fn fixture() -> World {
    let mut data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    // The static token intentionally collides with the next generated index.
    let next = data.characters.characters.len() + 1;
    let id = format!("__aoww_navy_{next}");
    data.characters.by_id.insert(id.clone(), (next - 1) as u32);
    data.characters.characters.push(aoww_core::characters::Character { id, name: "Static collision".into(), ..Default::default() });
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0)
}
use aoww_core::testkit::encode_world_with_header as bytes;
use aoww_core::testkit::scenarios::navy_leader_has_trait;
fn path() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "aoww-generated-navy-{}-{}.aoww",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}
fn roundtrip(source: &mut World, mut fresh: World) -> World {
    let p = path();
    aoww_core::sim::save_state::save_to(source, &p).unwrap();
    aoww_core::sim::save_state::load_from(&mut fresh, &p).unwrap();
    std::fs::remove_file(p).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(source));
    assert!(bytes(&fresh).unwrap() == bytes(source).unwrap());
    fresh
}

#[test]
fn generated_navy_explicit_fields_collision_and_repeated_names_keep_distinct_role_identity() {
    let mut w = fixture();
    let static_count = w.people.character_data.characters.len();
    let first = create_explicit_navy_leader(&mut w, CountryId(0), &payload()).unwrap();
    let second = create_explicit_navy_leader(&mut w, CountryId(0), &payload()).unwrap();
    assert_eq!(first as usize, static_count);
    assert_eq!(second, first + 1);
    let a = &w.people.character_data.characters[first as usize];
    let b = &w.people.character_data.characters[second as usize];
    assert_eq!(a.id, format!("__aoww_navy_{first}_"));
    assert_ne!(a.id, b.id);
    assert_eq!((a.name.as_str(), b.name.as_str()), ("Explicit", "Explicit"));
    assert_eq!(a.portrait.as_deref(), Some("portrait_probe"));
    assert!(a.leader.is_none() && a.scientist.is_none() && a.advisors.is_empty() && !a.country_leader);
    let navy = a.navy_leader.as_ref().unwrap();
    assert_eq!((navy.skill, navy.attack_skill, navy.defense_skill, navy.planning_skill, navy.logistics_skill), (3, 2, 4, 3, 2));
    assert_eq!(navy.traits, vec!["spotter", "bold"]);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, first), 0);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, second), 0);
    assert!(!w.people.characters[1].contains(&a.id));
    assert!(generated_navy_leaders_valid(&w));
    assert_eq!(w.naval.generated_navy_leaders.len(), 2);
    let mut ten = payload();
    for item in &mut ten.items {
        if item.key.as_deref() == Some("skill") {
            item.value = aoww_core::pdx::ScriptValue::Scalar("10".into());
        }
    }
    let ch = create_explicit_navy_leader(&mut w, CountryId(1), &ten).unwrap();
    assert_eq!(
        w.people.character_data.characters[ch as usize].navy_leader.as_ref().unwrap().skill,
        10,
        "descriptor preserves the explicit base, independently of runtime numeric policy"
    );
    assert_eq!(navy_leader_level(&w, ch), Some(aoww_core::characters::SKILL_MAX));
}

#[test]
fn generated_navy_mixed_character_order_traits_skills_flags_and_fresh_file_restore() {
    let mut w = fixture();
    let first = create_explicit_navy_leader(&mut w, CountryId(0), &payload()).unwrap();
    let scientist = generate_scientist(&mut w, 0, &aoww_core::characters::ScientistRole::default());
    let scientist_ch = w.strategic.special_projects.sp_scientists[scientist].character;
    let army = grant_exile_army_leader(&mut w, 1, 0);
    let last = create_explicit_navy_leader(&mut w, CountryId(1), &payload()).unwrap();
    assert!(first < scientist_ch && scientist_ch < army && army < last);
    let id = w.people.character_data.characters[first as usize].id.clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{id} = {{ add_unit_leader_trait = permanent_probe add_timed_unit_leader_trait = {{ trait = timed_probe days = 1 }} add_skill_level = 1 add_attack = 1 set_character_flag = created_navy_flag save_global_event_target_as = created_navy_target }}"
        )),
        0,
    );
    assert!(navy_leader_has_trait(&w, first, "permanent_probe"));
    assert!(navy_leader_has_trait(&w, first, "timed_probe"));
    assert_eq!(navy_leader_level(&w, first), Some(4));
    assert_eq!(navy_leader_stats(&w, first), Some([3, 4, 3, 2]));
    assert!(w.people.leader_progress.iter().all(|r| r.character != first));
    assert!(w.people.character_flags[first as usize].contains("created_navy_flag"));
    w.army_command.armies.push(Army { id: 1, owner: 0, general: Some(army), ..Default::default() });
    w.army_command.next_army_id = 2;
    let mut loaded = roundtrip(&mut w, fixture());
    assert_eq!(loaded.people.character_data.by_id[&id], first);
    assert_eq!(loaded.strategic.special_projects.sp_scientists[scientist].character, scientist_ch);
    assert_eq!(loaded.army_command.armies[0].general, Some(army));
    assert_eq!(loaded.people.character_data.characters[last as usize].navy_leader.as_ref().unwrap().skill, 3);
    assert_eq!(loaded.people.character_flags, w.people.character_flags);
    assert_eq!(loaded.script_vars.event_targets, w.script_vars.event_targets);
    assert!(navy_leader_has_trait(&loaded, first, "timed_probe"));
    for state in [&mut w, &mut loaded] {
        state.day = 1;
        tick_timed_unit_leader_traits(state, 24);
        assert!(!navy_leader_has_trait(state, first, "timed_probe"));
        assert!(navy_leader_has_trait(state, first, "permanent_probe"));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
}

#[test]
fn generated_navy_descriptor_codec_invalid_shape_preserves_previous_records() {
    let mut w = fixture();
    create_explicit_navy_leader(&mut w, CountryId(0), &payload()).unwrap();
    let before = w.naval.generated_navy_leaders.clone();
    let base = before[0].clone();
    let mut bad_rows = vec![vec![base.clone(), base.clone()]];
    for case in 0..6 {
        let mut row = base.clone();
        match case {
            0 => row.id = w.st.character_data.characters[0].id.clone(),
            1 => row.name.clear(),
            2 => row.stats[2] = 11,
            3 => row.traits.push(row.traits[0].clone()),
            4 => row.portrait = Some(String::new()),
            _ => row.id.clear(),
        }
        bad_rows.push(vec![row]);
    }
    for mut rows in bad_rows {
        let mut b = Bin::writer();
        b.header(&mut aoww_core::save::Header::default());
        b.vec(&mut rows);
        let mut b = Bin::reader(b.written().unwrap());
        b.header(&mut aoww_core::save::Header::default());
        state_generated_navy_leaders(&mut w, &mut b);
        assert!(b.is_err());
        assert_eq!(w.naval.generated_navy_leaders, before);
    }
}

fn native_creation(file: &str, focus_id: &str) -> aoww_core::pdx::Script {
    let dir = aoww_core::testkit::game_dir().expect("installed native creation payload is REQUIRED");
    let text = aoww_core::pdx::read_text(&dir.join("common/national_focus").join(file)).unwrap();
    let (root, warnings) = aoww_core::pdx::parse(&text);
    assert!(warnings.is_empty(), "{warnings:?}");
    let focus = root
        .get_block("focus_tree")
        .unwrap()
        .get_all("focus")
        .filter_map(|v| v.as_block())
        .find(|b| b.get_str("id") == Some(focus_id))
        .unwrap();
    let reward = focus.get_block("completion_reward").unwrap();
    let selected = aoww_core::pdx::Block { items: reward.items.iter().filter(|i| i.key == Some("create_navy_leader")).cloned().collect() };
    assert_eq!(selected.items.len(), 1);
    aoww_core::pdx::Script::from_block(&selected, &Default::default())
}
fn native_witness(file: &str, focus: &str, tag: &str, name: &str, stats: [u8; 4], traits: &[&str], portrait: &str) {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data REQUIRED");
    let owner = data.tag(tag).unwrap();
    let before = w.people.characters[owner as usize].len();
    let source = native_creation(file, focus);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &source, owner);
    assert_eq!(w.people.characters[owner as usize].len(), before + 1);
    let r = w.naval.generated_navy_leaders.last().unwrap();
    assert_eq!((r.name.as_str(), r.origin, r.skill, r.stats), (name, owner, 3, stats));
    assert_eq!(r.traits, traits.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(r.portrait.as_deref(), Some(portrait));
    let ch = w.people.character_data.by_id[&r.id];
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), owner);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("any_navy_leader = { skill = 3 }"), owner), Some(true));
    assert!(w.people.character_data.characters[ch as usize].leader.is_none());
    assert_eq!(navy_leader_stats(&w, ch), Some(stats));
    let fresh = aoww_core::testkit::real_world(WarMode::None).unwrap().0;
    let loaded = roundtrip(&mut w, fresh);
    assert_eq!(loaded.naval.generated_navy_leaders, w.naval.generated_navy_leaders);
    assert_eq!(navy_leader_stats(&loaded, ch), Some(stats));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed French focus payload")]
fn native_french_explicit_created_admiral_focus_subtree_reaches_roster_and_fresh_save() {
    native_witness(
        "free_france.txt",
        "FRA_the_free_french_navy",
        "FRA",
        "Emilie Muselier",
        [1, 2, 3, 4],
        &[],
        "GFX_portrait_fra_emilie_muselier",
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed Portuguese focus payload")]
fn native_portuguese_explicit_created_admiral_focus_subtree_reaches_roster_and_fresh_save() {
    native_witness(
        "portugal.txt",
        "POR_allow_free_elections",
        "POR",
        "Armando Pereira de Castro Agatão Lança",
        [2, 4, 3, 2],
        &["spotter", "bold"],
        "GFX_portrait_Armando_Pereira_de_Castro_Agatao_Lanca",
    );
}
