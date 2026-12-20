//! Real ship mapping, live role progression, per-shot effects and native data pins.
use aoww_core::naval_ship_combat::BattleContext;
use aoww_core::naval_ship_combat::BattleRules;
use aoww_core::naval_ship_combat::CombatShip;
use aoww_core::naval_ship_combat::resolve_naval_battle;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRole;
use aoww_core::naval_ship_runtime::TransferPlan;
use aoww_core::naval_ship_runtime::TransferStep;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::naval_ship_admiral_modifiers;
use aoww_core::testkit::scenarios::process_named_naval_hours;
use aoww_core::testkit::scenarios::remove_only_navy_role;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_skill;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::sync::Arc;
pub(super) fn fixture() -> World {
    let mut w = aoww_core::testkit::fleet::hourly_navy();
    let chars = Arc::make_mut(&mut w.people.character_data);
    chars.navy_skills.extend_script("leader_attack_skills = { 1 = { type = navy modifier = { naval_damage_factor = 0.13 } } 2 = { type = navy modifier = { naval_damage_factor = 0.41 } } } leader_defense_skills = { 1 = { type = navy modifier = { naval_defense_factor = 0.17 } } 2 = { type = navy modifier = { naval_defense_factor = 0.29 } } }");
    for (owner, attack, defense) in [(0, 1, 2), (0, 2, 1), (1, 1, 1)] {
        let id = format!("SKILL_ADMIRAL_{}", chars.characters.len());
        let index = chars.characters.len() as u32;
        chars.by_id.insert(id.clone(), index);
        chars.characters.push(aoww_core::characters::Character {
            id: id.clone(),
            name: id.clone(),
            leader: (owner == 0).then(|| aoww_core::characters::Leader { attack_skill: 9, defense_skill: 9, ..Default::default() }),
            navy_leader: Some(aoww_core::characters::Leader {
                rank: "navy_leader".into(),
                attack_skill: attack,
                defense_skill: defense,
                ..Default::default()
            }),
            ..Default::default()
        });
        w.people.characters[owner].insert(id);
    }
    // These are static fixture characters, not unregistered generated people.
    w.people.character_flags.resize(w.people.character_data.characters.len(), Default::default());
    Arc::make_mut(&mut w.st).character_data = w.people.character_data.clone();
    w
}
pub(super) fn admirals(w: &World) -> Vec<u32> {
    w.people
        .character_data
        .characters
        .iter()
        .enumerate()
        .filter(|(_, c)| c.id.starts_with("SKILL_ADMIRAL_"))
        .map(|(i, _)| i as u32)
        .collect()
}
pub(super) fn combat(w: &World, id: ShipId) -> CombatShip {
    let ship = w.naval.runtime.ship(id).unwrap();
    let mut result = CombatShip::from_design(
        ship,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(w, ship).unwrap(),
    );
    naval_country_modifiers(w, &mut result);
    result
}
pub(super) fn bind(w: &mut World, owner: u16, ch: u32) -> (u32, ShipId) {
    let tf = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == owner).unwrap().id;
    let ship = w.naval.runtime.active_ships().find(|s| s.fleet == Some(w.naval.fleets[&tf])).unwrap().id;
    let p = aoww_core::sim::naval_organization::create_parent_fleet(w, CountryId(owner), "Skill parent", &[tf]).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(w, CountryId(owner), p, Some(ch)).unwrap();
    (p, ship)
}
#[test]
fn ordinary_admiral_skills_follow_exact_ship_parent_and_live_navy_progress_once() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (p, id) = bind(&mut w, 0, ch[0]);
    w.countries.country_mods[0].naval_damage_factor = 0.1;
    w.countries.country_mods[0].naval_defense_factor = 0.07;
    w.naval.runtime.gain_ship_experience(id, 0.9, 1.0).unwrap();
    let s = combat(&w, id);
    assert!((s.damage_factor - (0.1 + 0.3 + 0.13)).abs() < 1e-6);
    assert!((s.defense_factor - (0.07 + 0.2 + 0.29)).abs() < 1e-6);
    assert_eq!(navy_leader_stats(&w, ch[0]), Some([1, 2, 0, 0]), "land role ratings must not bleed");
    assert!(add_navy_leader_skill(&mut w, ch[0], 0, 1));
    assert!((combat(&w, id).damage_factor - (0.1 + 0.3 + 0.41)).abs() < 1e-6);
    // Same country, independently bound physical TF: no national commander shortcut.
    let port = w.naval.runtime.ship(id).unwrap().home_port.unwrap();
    let other = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "clock_screen".into(),
            role: ShipRole::Screen,
            hull: "clock_hull".into(),
            name: "Other".into(),
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            variant: None,
            fleet: None,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[0] += 1;
    let tf = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[other.0]).unwrap();
    let q = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Independent", &[tf]).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), q, Some(ch[1])).unwrap();
    assert!((naval_ship_admiral_modifiers(&w, other.0).defense.unwrap() - 0.17).abs() < 1e-6);
    assert_eq!(aoww_core::sim::naval_admiral_skills::naval_parent_skill_modifiers(&w, CountryId(1), p), Default::default());
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), q, Some(ch[0])).unwrap();
    assert_eq!(naval_ship_admiral_modifiers(&w, id.0), Default::default());
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), q, None).unwrap();
    assert_eq!(naval_ship_admiral_modifiers(&w, other.0), Default::default());
    // Detached/reserve and foreign-owned members cannot inherit an origin guess.
    assert_eq!(naval_ship_admiral_modifiers(&w, u64::MAX), Default::default());
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), q, Some(ch[1])).unwrap();
    w.naval.runtime.apply_transfer(&TransferPlan { owner: 0, steps: vec![TransferStep::ToReserve { ship: other }] }).unwrap();
    assert_eq!(naval_ship_admiral_modifiers(&w, other.0), Default::default());
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), p, Some(ch[0])).unwrap();
    let runtime = w.naval.runtime.ship(id).unwrap().fleet.unwrap();
    assert!(w.naval.runtime.transfer_fleet_ownership(runtime, 1));
    assert_eq!(naval_ship_admiral_modifiers(&w, id.0), Default::default(), "changed physical owner cannot borrow old parent");
}
#[test]
fn ordinary_admiral_damage_and_defense_reach_actual_weapon_results_without_extra_shots() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (p, a) = bind(&mut w, 0, ch[0]);
    let (q, b) = bind(&mut w, 1, ch[2]);
    let mut attacker = combat(&w, a);
    let mut target = combat(&w, b);
    attacker.stats.lg_attack = 2.0;
    target.stats.lg_attack = 0.0;
    let rules = BattleRules {
        base_hit_chance: 1.0,
        min_hit_chance: 1.0,
        max_hit_chance: 1.0,
        damage_randomness: 0.0,
        damage_scale: 0.01,
        ..Default::default()
    };
    let ctx = BattleContext { zone: 0, first_hour: false, day: 1, seed: 7 };
    let with = resolve_naval_battle(&ctx, &[attacker.clone()], &[target.clone()], &rules, [false, false]);
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), p, None).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(1), q, None).unwrap();
    let plain_a = combat(&w, a);
    let plain_b = combat(&w, b);
    let factor =
        (1.0 + attacker.damage_factor) / (1.0 + plain_a.damage_factor) * (1.0 - target.defense_factor) / (1.0 - plain_b.defense_factor);
    attacker.damage_factor = plain_a.damage_factor;
    target.defense_factor = plain_b.defense_factor;
    let without = resolve_naval_battle(&ctx, &[attacker], &[target], &rules, [false, false]);
    assert!(!with.hits.is_empty());
    assert_eq!(with.hits.len(), without.hits.len());
    for (new, old) in with.hits.iter().zip(&without.hits) {
        assert_eq!((new.attacker, new.target, new.weapon, new.hits), (old.attacker, old.target, old.weapon, old.hits));
        assert!((new.damage - old.damage * factor).abs() < 1e-6);
    }
}
#[test]
fn ordinary_admiral_binding_survives_fresh_save_and_role_removal_clears_effects() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (p, id) = bind(&mut w, 0, ch[0]);
    assert!(add_navy_leader_skill(&mut w, ch[0], 0, 1));
    let (q, other) = bind(&mut w, 1, ch[2]);
    let path = aoww_core::testkit::TempSave::new("admiral");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(combat(&loaded, id).damage_factor, combat(&w, id).damage_factor);
    process_named_naval_hours(&mut w, 24, 24);
    process_named_naval_hours(&mut loaded, 24, 24);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert!(remove_only_navy_role(&mut loaded, ch[2]));
    assert_eq!(
        aoww_core::sim::naval_organization::naval_parent_fleets(&loaded, CountryId(1)).into_iter().find(|row| row.id == q).unwrap().admiral,
        None
    );
    assert_eq!(naval_ship_admiral_modifiers(&loaded, other.0), Default::default());
    // Generic role removal deliberately refuses ambiguous dual-role people.
    assert!(!remove_only_navy_role(&mut loaded, ch[0]));
    let name = loaded.people.character_data.characters[ch[0] as usize].id.clone();
    assert!(aoww_core::testkit::scenarios::retire_character_fully(&mut loaded, 0, &name));
    assert_eq!(
        aoww_core::sim::naval_organization::naval_parent_fleets(&loaded, CountryId(0)).into_iter().find(|row| row.id == p).unwrap().admiral,
        None
    );
    assert_eq!(naval_ship_admiral_modifiers(&loaded, id.0), Default::default());
}
#[test]
fn ordinary_admiral_missing_rows_stay_unknown_and_do_not_extrapolate() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (p, id) = bind(&mut w, 0, ch[0]);
    assert!(add_navy_leader_skill(&mut w, ch[0], 0, 5));
    assert_eq!(aoww_core::sim::naval_admiral_skills::naval_parent_skill_modifiers(&w, CountryId(0), p).damage, None);
    assert_eq!(naval_ship_admiral_modifiers(&w, id.0).defense, Some(0.29));
    w.people.characters[0].remove(&w.people.character_data.characters[ch[0] as usize].id);
    assert_eq!(naval_ship_admiral_modifiers(&w, id.0), Default::default());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native naval skill rows and OOB")]
fn native_ordinary_admiral_tables_bind_actual_oob_members_without_module_effects() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
    let table = &data.characters.navy_skills;
    for level in 1..=10 {
        assert!((table.modifier("attack", level, "naval_damage_factor").unwrap() - level as f32 * 0.05).abs() < 1e-6);
        assert!((table.modifier("defense", level, "naval_defense_factor").unwrap() - level as f32 * 0.05).abs() < 1e-6);
        assert_eq!(table.modifier("attack", level, "spotting_chance"), None);
    }
    let owner = data.tag("GER").unwrap();
    let ch = aoww_core::sim::naval_organization::naval_parent_admiral_candidates(&w, CountryId(owner))[0];
    let p = aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(owner))[0].id;
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(owner), p, Some(ch)).unwrap();
    let tf = aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(owner))[0].taskforces[0];
    let id = w.naval.runtime.active_ships().find(|s| s.fleet == Some(w.naval.fleets[&tf])).unwrap().id;
    let actual = navy_leader_stats(&w, ch).unwrap();
    let s = combat(&w, id);
    let old = aoww_core::sim::naval_admiral_skills::naval_parent_skill_modifiers(&w, CountryId(owner), p);
    assert_eq!(old.damage, table.modifier("attack", actual[0], "naval_damage_factor"));
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(owner), p, None).unwrap();
    let without = combat(&w, id);
    assert!((s.damage_factor - without.damage_factor - old.damage.unwrap_or(0.0)).abs() < 1e-6);
    assert!((s.defense_factor - without.defense_factor - old.defense.unwrap_or(0.0)).abs() < 1e-6);
    assert_eq!(s.stats.surface_detection, without.stats.surface_detection);
}

#[test]
fn ordinary_admiral_tenth_subskill_reaches_actual_named_damage_and_current_save() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (_, id) = bind(&mut w, 0, ch[0]);
    Arc::make_mut(&mut w.people.character_data).navy_skills.extend_script("leader_attack_skills = { 10 = { type = navy modifier = { naval_damage_factor = 0.50 } } } leader_defense_skills = { 10 = { type = navy modifier = { naval_defense_factor = 0.50 } } }");
    Arc::make_mut(&mut w.st).character_data = w.people.character_data.clone();
    assert!(add_navy_leader_skill(&mut w, ch[0], 0, 9));
    assert!(add_navy_leader_skill(&mut w, ch[0], 1, 8));
    let ship = combat(&w, id);
    assert!((ship.damage_factor - 0.4).abs() < 1e-6);
    assert!((ship.defense_factor - 0.4).abs() < 1e-6);
    let p = aoww_core::testkit::TempSave::new("ten-ship");
    aoww_core::sim::save_state::save_to(&w, &p).unwrap();
    let mut fresh = fixture();
    Arc::make_mut(&mut fresh.people.character_data).navy_skills = w.people.character_data.navy_skills.clone();
    Arc::make_mut(&mut fresh.st).character_data = fresh.people.character_data.clone();
    aoww_core::sim::save_state::load_from(&mut fresh, &p).unwrap();
    assert_eq!(navy_leader_stats(&fresh, ch[0]).unwrap()[0..2], [10, 10]);
    assert_eq!(combat(&fresh, id).damage_factor, ship.damage_factor);
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
}
