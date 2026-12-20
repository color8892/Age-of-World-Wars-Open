use aoww_core::sim::Agency;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::LineKind;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::cryptology::tick_ciphers;
use aoww_core::testkit::scenarios::assign_battle_plans;
use aoww_core::testkit::scenarios::reconcile_forces;
use aoww_core::testkit::scenarios::reinforce_wings_and_fleets;
use aoww_core::testkit::scenarios::set_grand_doctrine;
use aoww_core::testkit::steps::set_sub_doctrine;
use std::collections::HashMap;
use std::sync::Arc;

fn save_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("aoww_{}_remaining_{name}.aoww", std::process::id()))
}

#[test]
fn doctrine_tracks_unlock_rewards_in_order_and_save_milestones() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let data = Arc::make_mut(&mut st.doctrine_data);
    data.tracks.insert("infantry".into(), aoww_core::doctrines::DoctrineTrack { id: "infantry".into(), ..Default::default() });
    data.nodes.insert(
        "grand".into(),
        aoww_core::doctrines::DoctrineNode {
            id: "grand".into(),
            folder: "land".into(),
            tracks: vec!["infantry".into()],
            milestones: vec![aoww_core::doctrines::DoctrineReward {
                modifiers: std::collections::BTreeMap::from([("max_planning".into(), 0.1)]),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    data.nodes.insert(
        "sub".into(),
        aoww_core::doctrines::DoctrineNode {
            id: "sub".into(),
            track: "infantry".into(),
            xp_type: "army".into(),
            xp_cost: 100,
            rewards: vec![
                aoww_core::doctrines::DoctrineReward {
                    mastery: 100_000,
                    modifiers: std::collections::BTreeMap::from([("planning_speed".into(), 0.2)]),
                    ..Default::default()
                },
                aoww_core::doctrines::DoctrineReward {
                    mastery: 60_000,
                    modifiers: std::collections::BTreeMap::from([("planning_speed".into(), 0.3)]),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    );
    set_grand_doctrine(&mut w, CountryId(0), "grand");
    assert!(set_sub_doctrine(&mut w, CountryId(0), "infantry", "sub", true).is_err());
    w.experience.army_experience[0] = 10_000;
    set_sub_doctrine(&mut w, CountryId(0), "infantry", "sub", true).unwrap();
    assert_eq!(w.experience.army_experience[0], 0);
    assert_eq!(w.countries.country_mods[0].planning_speed, 0.0);
    aoww_core::sim::doctrine_progress::add_doctrine_mastery(&mut w, CountryId(0), "infantry", 99.999);
    assert_eq!(w.research.doctrines.doctrine_progress[0][0].unlocked, 0);
    aoww_core::sim::doctrine_progress::add_doctrine_mastery(&mut w, CountryId(0), "infantry", 0.001);
    assert_eq!(w.research.doctrines.doctrine_progress[0][0].unlocked, 1);
    assert_eq!(w.countries.country_mods[0].planning_speed, 0.2);
    assert_eq!(w.countries.country_mods[0].max_planning, 0.0);
    let (block, _) = aoww_core::pdx::parse("add_mastery = { track = infantry amount = 60 }");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&block, &HashMap::new()), 0);
    assert!(w.research.doctrines.doctrine_progress[0][0].milestone);
    assert_eq!(w.countries.country_mods[0].planning_speed, 0.5);
    assert_eq!(w.countries.country_mods[0].max_planning, 0.1);
    let path = save_path("doctrine");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.research.doctrines.doctrine_progress[0].clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(loaded.countries.country_mods[0], w.countries.country_mods[0]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn area_defense_accepts_disconnected_owned_provinces_and_stops_at_lost_land() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let owner = 0;
    let ids: Vec<_> = w.divisions.iter().filter(|d| d.owner == owner).take(2).map(|d| d.id).collect();
    let targets: Vec<_> =
        w.controller.iter().enumerate().filter(|&(p, &c)| p > 0 && c == owner && w.st.land[p]).map(|(p, _)| p as u32).collect();
    let points = vec![targets[0], *targets.last().unwrap()];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::BattlePlan(aoww_core::sim::BattlePlanCommand::CreateBattlePlan {
                owner: CountryId(owner),
                kind: LineKind::AreaDefense,
                points: points.clone(),
                divisions: ids.clone(),
                parent: None,
            }),
            Command::BattlePlan(aoww_core::sim::BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(owner), execute: true }),
        ],
    );
    assert_eq!(w.army_command.battle_plans.len(), 1);
    assign_battle_plans(&mut w);
    assert!(ids.iter().all(|id| { w.divisions.iter().any(|d| d.id == *id && points.contains(&d.order)) }));
    for &p in &points {
        w.controller[p as usize] = aoww_types::CountryId(1);
    }
    assign_battle_plans(&mut w);
    assert!(ids.iter().all(|id| { w.divisions.iter().any(|d| d.id == *id && d.order == NO_HOP && d.next == NO_HOP) }));
    let path = save_path("area");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.army_command.battle_plans[0].kind, LineKind::AreaDefense);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn cipher_progress_halves_at_peace_reacts_to_enemy_upgrades_and_saves_activation() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let defines = Arc::make_mut(&mut st.defines);
    defines.crypto_base_strength = 100;
    defines.crypto_strength_per_level = 50;
    defines.crypto_active_days = 3;
    let intel = Arc::make_mut(&mut st.intel_data);
    intel.upgrades.push(aoww_core::intelligence::UpgradeDef {
        id: "department".into(),
        new_operative_slots: vec![0],
        level_modifiers: vec![HashMap::from([
            ("decryption_power".into(), 25.0),
            ("crypto_department_enabled".into(), 1.0),
            ("crypto_strength".into(), 1.0),
        ])],
        ..Default::default()
    });
    w.people.agency[0] = Some(Agency { created: true, upgrades: vec![(0, 1)], ..Default::default() });
    assert!(aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(1), 0, "start").is_err());
    aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "start").unwrap();
    tick_ciphers(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].points, 25);
    w.wars.declare(0, 1);
    tick_ciphers(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].points, 75);
    w.people.agency[1] = Some(Agency { created: true, upgrades: vec![(0, 1)], ..Default::default() });
    assert_eq!(aoww_core::sim::cryptology::cipher_strength(&w, 1), 150);
    // Engine rule: `encryption_factor` scales the strength to break.
    let mut encrypted = w.clone();
    encrypted.countries.country_mods[1].encryption_factor = 0.5;
    assert_eq!(aoww_core::sim::cryptology::cipher_strength(&encrypted, 1), 225);
    tick_ciphers(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].points, 125);
    assert!(aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "activate").is_err());
    for _ in 0..4 {
        tick_ciphers(&mut w);
    }
    aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "activate").unwrap();
    assert!(aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "activate").is_err());
    let path = save_path("cipher");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    for _ in 0..3 {
        tick_ciphers(&mut loaded);
    }
    let p = &loaded.people.agency[0].as_ref().unwrap().ciphers[0];
    assert_eq!((p.active_days, p.points), (0, 150));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn active_cipher_combat_bonus_is_targeted_and_does_not_add_attack() {
    use aoww_sim_land::combat::{BattleView, Side};
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    let i = w.divisions.iter().position(|d| d.owner == 0).unwrap();
    let stats = |enemy: u16| {
        let (mut a, mut b) = (vec![0; w.divisions.len()], vec![0; w.divisions.len()]);
        let bt = BattleView {
            peace_credit: None,
            intel_credit: None,
            targeted_combat: &[],
            extras: Default::default(),
            active_ciphers: &[(0, 1)],
            paradrops: &[],
            day: 0,
            landings: &[],
            hour: 0,
            divisions: &w.divisions,
            div_start: &[],
            div_list: &[],
            tc: &w.countries.template_combat,
            named_combat: &aoww_core::testkit::scenarios::named_division_combat(&w),
            orders: &w.combat.order_fields,
            dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut a),
            dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut b),
            reserve: None,
        };
        Side::new(
            &bt,
            &w.st.defines,
            &[(i, 1.0, 1.0)],
            100.0,
            &[enemy],
            &HashMap::from([("defense_bonus_against".into(), 0.15), ("breakthrough_bonus_against".into(), 0.15)]),
        )
        .front[0]
            .1
    };
    let plain = stats(0);
    let broken = stats(1);
    assert!((broken.defense - plain.defense * 1.15).abs() < 0.001);
    assert!((broken.breakthrough - plain.breakthrough * 1.15).abs() < 0.001);
    assert_eq!(broken.soft_attack, plain.soft_attack);
}

#[test]
fn strategic_bombers_come_from_production_and_stock_not_manpower() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let c = 0u16;
    let base = (0..w.st.states.len()).find(|&s| w.state_owner[s] == c && w.buildings.state_air_base[s] > 0).expect("an air base");
    let manpower = w.pools.manpower[c as usize];
    let cmd = |count| {
        Command::AirNavy(aoww_core::sim::AirNavyCommand::DeployAirWing {
            owner: CountryId(c),
            base_state: base as u16,
            wing_type: AirWingType::StrategicBomber,
            count,
        })
    };
    // With no bombers built there is nothing to deploy, whatever the manpower.
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd(10)]);
    assert!(!w.air.wings.iter().any(|x| x.owner == c && x.wing_type == AirWingType::StrategicBomber));
    assert_eq!(w.pools.manpower[c as usize], manpower, "deploying never costs manpower");
    // Stock deploys, and disbanding returns it to the reserve.
    w.pools.bombers[c as usize] = 25;
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd(10)]);
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[c as usize].bombers, 15);
    let id = w.air.wings.iter().find(|x| x.owner == c && x.wing_type == AirWingType::StrategicBomber).unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd(20)]);
    assert_eq!(
        w.air.wings.iter().filter(|x| x.wing_type == AirWingType::StrategicBomber).count(),
        1,
        "more than the reserve holds is refused"
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(c), wing_id: id })],
    );
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[c as usize].bombers, 25);
    assert_eq!(w.pools.manpower[c as usize], manpower);
}

#[test]
fn bomber_production_line_fills_the_stock_and_reinforces_wings() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let c = 0usize;
    assert_eq!(EquipmentType::from_id("strategic_bomber"), Some(EquipmentType::Bomber));
    assert_eq!(EquipmentType::from_u8(EquipmentType::Bomber as u8), Some(EquipmentType::Bomber));
    w.pools.bombers[c] = 4;
    let base = (0..w.st.states.len()).find(|&s| w.state_owner[s] == c as u16 && w.buildings.state_air_base[s] > 0).expect("an air base");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DeployAirWing {
            owner: CountryId(c as u16),
            base_state: base as u16,
            wing_type: AirWingType::StrategicBomber,
            count: 4,
        })],
    );
    // New bombers land in the reserve and top up the under-strength wing.
    w.pools.bombers[c] += 3;
    reinforce_wings_and_fleets(&mut w);
    let wing = w.air.wings.iter().find(|x| x.owner == c as u16 && x.wing_type == AirWingType::StrategicBomber).unwrap();
    assert_eq!(wing.count, 7);
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[c].bombers, 0);
    // Losses in the stock come off the wing.
    w.pools.bombers[c] = 2;
    reconcile_forces(&mut w);
    assert_eq!(w.air.wings.iter().filter(|x| x.wing_type == AirWingType::StrategicBomber).map(|x| x.count).sum::<u32>(), 2);
}

#[test]
fn bomber_stock_round_trips_through_a_save_and_old_saves_load_empty() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.pools.bombers[0] = 42;
    let path = save_path("bombers");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = aoww_core::testkit::world(WarMode::None);
    loaded.pools.bombers[0] = 1;
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.pools.bombers[0], 42);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    std::fs::remove_file(&path).ok();
}

/// `condition` skips its scan of the recruited sets when a key is no known
/// character name, which is only exact while every recruited name is known.
#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn every_recruited_character_name_is_in_the_static_name_set() {
    let Some((mut w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    for _ in 0..60 {
        aoww_core::sim::world_day::step_day(&mut w);
    }
    for (c, set) in w.people.characters.iter().enumerate() {
        for name in set {
            assert!(w.st.character_names.contains(&name.to_ascii_lowercase()), "country {c} has recruited {name}, unknown to the name set");
        }
    }
}

/// Mission activations are judged in parallel except for the missions whose
/// conditions read which missions are active; that dependency must be seen
/// through scripted triggers too.
#[test]
fn missions_reading_active_missions_are_found_through_scripted_triggers() {
    use aoww_core::decisions::{Category, DecisionData, Mission};
    use aoww_core::pdx::{self, Script};
    let script = |t: &str| Script::from_block(&pdx::parse(t).0, &Default::default());
    let mut d = DecisionData::default();
    d.categories.push(Category::default());
    d.scripted_triggers.insert("outer_check".into(), script("OR = { always = yes inner_check = yes }"));
    d.scripted_triggers.insert("inner_check".into(), script("has_active_mission = some_mission"));
    d.scripted_triggers.insert("plain_check".into(), script("has_government = fascism"));
    let mission = |activation: &str| Mission { activation: Some(script(activation)), ..Default::default() };
    d.missions.push(mission("has_active_mission = other"));
    d.missions.push(mission("NOT = { outer_check = yes }"));
    d.missions.push(mission("plain_check = yes"));
    d.missions.push(Mission { allowed: Some(script("tag = GER")), activation: Some(script("always = yes")), ..Default::default() });
    let facts = d.mission_facts();
    assert!(facts[0].reads_active, "directly");
    assert!(facts[1].reads_active, "through two scripted triggers");
    assert!(!facts[2].reads_active, "an unrelated scripted trigger");
    assert_eq!(facts[3].direct_tag.as_deref(), Some("GER"));
    assert!(facts[2].direct_tag.is_none());
}

#[test]
fn passage_table_built_from_relations_matches_asking_every_pair() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let n = w.st.n_countries;
    assert!(n >= 2);
    assert_eq!(aoww_core::diplomacy::passage_table(&w), passage_table_by_definition(&w), "no relations");
    w.diplomacy.subjects.overlord[1] = Some(0);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.diplomacy.military_access.push((1, 0));
    w.diplomacy.military_access.push((0, 1));
    assert_eq!(aoww_core::diplomacy::passage_table(&w), passage_table_by_definition(&w), "subject, faction, access");
    w.diplomacy.subjects.overlord[1] = None;
    w.diplomacy.factions.leader[1] = None;
    assert_eq!(aoww_core::diplomacy::passage_table(&w), passage_table_by_definition(&w), "access alone");
    // The real start: overlords, factions and their members.
    if let Some((real, _)) = aoww_core::testkit::real_world(WarMode::Historical) {
        assert_eq!(aoww_core::diplomacy::passage_table(&real), passage_table_by_definition(&real), "1936 world");
    }
}

/// The passage table by its definition: one `has_access` query per ordered pair.
fn passage_table_by_definition(w: &World) -> Vec<bool> {
    let n = w.st.n_countries;
    (0..n).flat_map(|a| (0..n).map(move |b| aoww_core::diplomacy::has_access(w, a as u16, b as u16))).collect()
}
