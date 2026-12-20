//! Native trait rows through real member snapshots, weapons, AA and saved role clocks.
use crate::naval_admiral_skill_tests::admirals;
use crate::naval_admiral_skill_tests::bind;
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
use aoww_core::testkit::scenarios::add_timed_unit_leader_trait;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::naval_ship_trait_modifiers;
use aoww_core::testkit::scenarios::navy_leader_has_trait;
use aoww_core::testkit::scenarios::reassign_parent_fleet;
use aoww_core::testkit::scenarios::remove_only_navy_role;
use aoww_core::testkit::scenarios::ship_strike_profile;
use aoww_core::testkit::scenarios::tick_timed_unit_leader_traits;
use aoww_sim_naval_air::navy_character_traits::change_navy_leader_trait;
use aoww_sim_naval_air::navy_role_grants::add_explicit_navy_role;
use std::collections::BTreeMap;
use std::sync::Arc;
fn fixture() -> World {
    let mut w = crate::naval_admiral_skill_tests::fixture();
    Arc::make_mut(&mut w.people.character_data).navy_traits.extend_script("leader_traits = { bold = { type = navy modifier = { naval_damage_factor = 0.05 naval_speed_factor = 0.1 } } seawolf = { type = navy modifier = { navy_submarine_attack_factor = 0.2 } } fly_swatter = { type = navy modifier = { navy_anti_air_attack_factor = 0.1 } } spotter = { type = navy modifier = { spotting_chance = 0.1 } } timed_damage = { type = navy modifier = { naval_damage_factor = 0.3 } } generic_probe = { type = navy modifier = { naval_damage_factor = 0.9 } } probe = { type = all modifier = { naval_damage_factor = 0.03 naval_defense_factor = 0.04 navy_capital_ship_attack_factor = 0.1 navy_screen_attack_factor = 0.2 navy_submarine_attack_factor = 0.3 naval_light_gun_hit_chance_factor = 0.05 naval_heavy_gun_hit_chance_factor = 0.06 naval_torpedo_hit_chance_factor = 0.07 naval_torpedo_damage_reduction_factor = 0.08 naval_torpedo_enemy_critical_chance_factor = 0.09 naval_weather_penalty_factor = -0.2 navy_anti_air_attack_factor = 0.3 naval_speed_factor = 0.1 navy_submarine_detection_factor = 0.4 naval_detection = 0.5 } } }");
    Arc::make_mut(&mut w.st).character_data = w.people.character_data.clone();
    let hulls = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls;
    let hull = hulls.get_mut("clock_hull").unwrap();
    hull.stats.insert("anti_air_attack".into(), 5.0);
    hull.stats.insert("surface_detection".into(), 40.0);
    hull.stats.insert("sub_detection".into(), 20.0);
    hulls.insert(
        "trait_sub_hull".into(),
        aoww_core::naval_ship_catalog::HullDef {
            name: "trait_sub_hull".into(),
            ship_kind: Some("submarine".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 1000.0),
                ("torpedo_attack".into(), 10.0),
                ("sub_attack".into(), 5.0),
                ("naval_speed".into(), 30.0),
            ]),
            ..Default::default()
        },
    );
    w
}
fn combat(w: &World, id: ShipId) -> CombatShip {
    let ship = w.naval.runtime.ship(id).unwrap();
    let mut out = CombatShip::from_design(
        ship,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(w, ship).unwrap(),
    );
    if let Some(s) = w.naval.equipment_snapshots.get(&id.0) {
        out.stats.apply_equipment_bonus(&s.combined_bonus());
    }
    naval_country_modifiers(w, &mut out);
    out
}
fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}
fn sub(w: &mut World) -> (u32, ShipId) {
    let port = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().base_prov;
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "trait_sub".into(),
            hull: "trait_sub_hull".into(),
            role: ShipRole::Submarine,
            name: "Trait sub".into(),
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            fleet: None,
            variant: None,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.submarines[0] += 1;
    let tf = aoww_core::sim::naval_ships::create_named_fleet(w, CountryId(0), port, &[ship.0]).unwrap();
    (tf, ship)
}
fn path(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("aoww-navy-trait-{label}-{}.aoww", std::process::id()))
}
#[test]
fn navy_traits_combine_country_skill_ship_xp_and_fifteen_direct_keys_once() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (p, id) = bind(&mut w, 0, ch[0]);
    assert!(change_navy_leader_trait(&mut w, ch[0], "probe", true));
    assert!(change_navy_leader_trait(&mut w, ch[0], "seawolf", true));
    let m = &mut w.countries.country_mods[0];
    m.naval_damage_factor = 0.07;
    m.naval_defense_factor = 0.05;
    m.navy_screen_attack_factor = 0.1;
    m.navy_submarine_attack_factor = 0.1;
    m.navy_capital_ship_attack_factor = 0.1;
    m.navy_anti_air_attack_factor = 0.2;
    m.naval_speed_factor = 0.2;
    m.naval_detection = 0.2;
    m.navy_submarine_detection_factor = 0.1;
    m.naval_light_gun_hit_chance_factor = 0.01;
    m.naval_weather_penalty_factor = -0.1;
    let s = combat(&w, id);
    near(s.damage_factor, 0.13);
    near(s.defense_factor, 0.28);
    near(s.stats.lg_attack, 0.325);
    near(s.stats.anti_air_attack, 7.5);
    near(s.stats.naval_speed, 39.0);
    near(s.stats.surface_detection, 68.0);
    near(s.stats.sub_detection, 30.0);
    near(s.stats.naval_light_gun_hit_chance_factor, 0.06);
    near(s.stats.naval_heavy_gun_hit_chance_factor, 0.06);
    near(s.stats.naval_torpedo_hit_chance_factor, 0.07);
    near(s.stats.naval_torpedo_damage_reduction_factor, 0.08);
    near(s.stats.naval_torpedo_enemy_critical_chance_factor, 0.09);
    near(s.stats.naval_weather_penalty_factor, -0.3);
    let profile = ship_strike_profile(&w, w.naval.runtime.ship(id).unwrap());
    assert!((profile.0 - 7.5).abs() < 1e-6, "actual strike AA profile");
    // Same commander, actual submarine member: only its own class factor is selected.
    let (tf, sub) = sub(&mut w);
    reassign_parent_fleet(&mut w, CountryId(0), p, &[tf]).unwrap();
    near(combat(&w, sub).stats.torpedo_attack, 16.0);
    let instance = w.naval.runtime.ship(id).unwrap();
    let mut capital = CombatShip::from_design(
        instance,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, instance).unwrap(),
    );
    capital.role = ShipRole::Capital;
    capital.stats.lg_attack = 1.0;
    // A fresh controlled snapshot isolates class selection from the already-applied screen factor.
    capital.damage_factor = 0.0;
    capital.defense_factor = 0.0;
    naval_country_modifiers(&w, &mut capital);
    near(capital.stats.lg_attack, 1.2);
    let report = aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(0), p).unwrap();
    assert_eq!(report.modifiers.len(), 15);
    assert_eq!(report.applied_traits, vec!["probe", "seawolf"]);
}
#[test]
fn navy_traits_bold_damage_and_fly_swatter_reach_weapon_and_air_defence_consumers() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (p, a) = bind(&mut w, 0, ch[0]);
    let b = w.naval.runtime.active_ships().find(|s| s.owner == 1).unwrap().id;
    let mut before = combat(&w, a);
    before.stats.lg_attack = 2.0;
    let mut target = combat(&w, b);
    target.stats.lg_attack = 0.0;
    let aa_before = ship_strike_profile(&w, w.naval.runtime.ship(a).unwrap()).0;
    assert!(change_navy_leader_trait(&mut w, ch[0], "bold", true));
    assert!(change_navy_leader_trait(&mut w, ch[0], "fly_swatter", true));
    let mut after = combat(&w, a);
    after.stats.lg_attack = 2.0;
    let rules = BattleRules {
        base_hit_chance: 1.0,
        min_hit_chance: 1.0,
        max_hit_chance: 1.0,
        damage_randomness: 0.0,
        damage_scale: 0.01,
        ..Default::default()
    };
    let context = BattleContext { zone: 0, first_hour: false, day: 1, seed: 7 };
    let old = resolve_naval_battle(&context, &[before.clone()], &[target.clone()], &rules, [false, false]);
    let new = resolve_naval_battle(&context, &[after.clone()], &[target], &rules, [false, false]);
    let ratio = (1.0 + after.damage_factor) / (1.0 + before.damage_factor);
    assert!(!old.hits.is_empty());
    assert_eq!(old.hits.len(), new.hits.len());
    for (a, b) in old.hits.iter().zip(new.hits.iter()) {
        assert_eq!((a.weapon, a.hits), (b.weapon, b.hits));
        near(b.damage, a.damage * ratio);
    }
    let aa_after = ship_strike_profile(&w, w.naval.runtime.ship(a).unwrap()).0;
    assert!((aa_after - aa_before * 1.1).abs() < 1e-6);
    let defaults = aoww_core::defines::Defines::default();
    let d =
        aoww_core::defines::Defines { ship_anti_air_chance: 1.0, ship_anti_air_targeting: 1.0, ship_anti_air_to_amount: 0.01, ..defaults };
    let old = aoww_sim_naval_air::port_strike::naval_aa_fraction(&[(aa_before, 1.0)], 0.0, 1, 24, 0, &d);
    let new = aoww_sim_naval_air::port_strike::naval_aa_fraction(&[(aa_after, 1.0)], 0.0, 1, 24, 0, &d);
    assert!(old > 0.0);
    assert!((new - old * 1.1).abs() < 1e-6);
    assert_eq!(aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(1), p), None);
}
#[test]
fn navy_traits_ignore_army_history_keep_unknown_sources_visible_and_isolate_parent_members() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (p, id) = bind(&mut w, 0, ch[0]);
    let name = w.people.character_data.characters[ch[0] as usize].id.clone();
    w.people.traits_added.insert(name.clone(), vec!["generic_probe".into()]);
    Arc::make_mut(&mut w.people.character_data).characters[ch[0] as usize].leader.as_mut().unwrap().traits.push("probe".into());
    assert!(aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(0), p).unwrap().active.is_empty());
    assert!(change_navy_leader_trait(&mut w, ch[0], "bold", true));
    assert!(change_navy_leader_trait(&mut w, ch[0], "spotter", true));
    assert!(change_navy_leader_trait(&mut w, ch[0], "missing_probe", true));
    let r = aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(0), p).unwrap();
    assert_eq!(r.active, vec!["bold", "missing_probe", "spotter"]);
    assert_eq!(r.unknown_traits, vec!["missing_probe"]);
    assert_eq!(r.unsupported, vec!["spotter.spotting_chance"]);
    assert_eq!(r.modifiers.len(), 2);
    let (tf, other) = sub(&mut w);
    let q = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Independent", &[tf]).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), q, Some(ch[1])).unwrap();
    assert!(naval_ship_trait_modifiers(&w, other.0).is_empty());
    assert!(!naval_ship_trait_modifiers(&w, id.0).is_empty());
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), q, Some(ch[0])).unwrap();
    assert!(naval_ship_trait_modifiers(&w, id.0).is_empty());
    w.naval.runtime.apply_transfer(&TransferPlan { owner: 0, steps: vec![TransferStep::ToReserve { ship: other }] }).unwrap();
    assert!(naval_ship_trait_modifiers(&w, other.0).is_empty());
    assert!(aoww_core::testkit::scenarios::retire_character_fully(&mut w, 0, &name));
    assert_eq!(aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(0), q), None);
}
#[test]
fn navy_traits_timed_refresh_expiry_and_full_reload_consume_saved_role_clock() {
    let mut w = fixture();
    let ch = admirals(&w);
    let (p, id) = bind(&mut w, 1, ch[2]);
    assert!(add_timed_unit_leader_trait(&mut w, ch[2], "timed_damage", 1, 24));
    assert_eq!(
        aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(1), p).unwrap().modifiers["naval_damage_factor"],
        0.3
    );
    let file = path("clock");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    let mut fresh = fixture();
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    near(combat(&fresh, id).damage_factor, combat(&w, id).damage_factor);
    for world in [&mut w, &mut fresh] {
        world.event_queue.script_military_hour = Some(47);
        assert!(add_timed_unit_leader_trait(world, ch[2], "timed_damage", 2, 47));
        assert_eq!(world.people.timed_unit_leader_traits.iter().filter(|r| r.character == ch[2]).count(), 1);
        world.event_queue.script_military_hour = Some(94);
        assert!(
            aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(world, CountryId(1), p)
                .unwrap()
                .modifiers
                .contains_key("naval_damage_factor")
        );
        world.event_queue.script_military_hour = Some(95);
        assert!(aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(world, CountryId(1), p).unwrap().modifiers.is_empty());
        tick_timed_unit_leader_traits(world, 95);
        assert!(world.people.timed_unit_leader_traits.is_empty());
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
}
fn civilian(w: &mut World) -> u32 {
    let id = w.people.character_data.characters.len() as u32;
    let chars = Arc::make_mut(&mut w.people.character_data);
    chars.by_id.insert("TRAIT_CIVILIAN".into(), id);
    chars.characters.push(aoww_core::characters::Character { id: "TRAIT_CIVILIAN".into(), ..Default::default() });
    w.people.characters[0].insert("TRAIT_CIVILIAN".into());
    w.people.character_flags.resize(w.people.character_data.characters.len(), Default::default());
    Arc::make_mut(&mut w.st).character_data = w.people.character_data.clone();
    id
}
#[test]
fn navy_traits_granted_office_timers_reload_without_untyped_borrow_and_remove_immediately() {
    let mut w = fixture();
    let ch = civilian(&mut w);
    let script = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse("skill=3 attack_skill=1 defense_skill=1 maneuvering_skill=1 coordination_skill=1 traits={bold}").0,
        &Default::default(),
    );
    add_explicit_navy_role(&mut w, CountryId(0), ch, &script).unwrap();
    w.people.traits_added.insert("TRAIT_CIVILIAN".into(), vec!["generic_probe".into()]);
    let (p, id) = bind(&mut w, 0, ch);
    assert!(add_timed_unit_leader_trait(&mut w, ch, "timed_damage", 1, 24));
    assert!(w.people.timed_unit_leader_traits.is_empty());
    assert_eq!(
        aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(0), p).unwrap().active,
        vec!["bold", "timed_damage"]
    );
    let file = path("grant");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    let mut fresh = fixture();
    civilian(&mut fresh);
    assert!(fresh.people.character_data.characters[ch as usize].navy_leader.is_none());
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    near(combat(&fresh, id).damage_factor, combat(&w, id).damage_factor);
    assert!(remove_only_navy_role(&mut fresh, ch));
    assert_eq!(aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&fresh, CountryId(0), p), None);
    assert!(naval_ship_trait_modifiers(&fresh, id.0).is_empty());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native Navy traits and actual submarine")]
fn native_navy_traits_are_loaded_on_actual_owned_submarines_and_live_removal_changes_weapons() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
    let traits = &data.characters.navy_traits.traits;
    assert_eq!(traits["seawolf"].modifiers["navy_submarine_attack_factor"], 0.2);
    assert_eq!(traits["bold"].modifiers["naval_damage_factor"], 0.05);
    assert_eq!(traits["bold"].modifiers["naval_speed_factor"], 0.1);
    assert_eq!(traits["fly_swatter"].modifiers["navy_anti_air_attack_factor"], 0.1);
    let owner = data.tag("GER").unwrap();
    let ch = aoww_core::sim::naval_organization::naval_parent_admiral_candidates(&w, CountryId(owner))
        .into_iter()
        .find(|&ch| navy_leader_has_trait(&w, ch, "seawolf"))
        .unwrap();
    let id = w
        .naval
        .runtime
        .active_ships()
        .find(|s| {
            s.owner == owner
                && s.role == ShipRole::Submarine
                && s.fleet.is_some()
                && aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, s)
                    .is_ok_and(|d| d.stats.torpedo_attack > 0.0)
        })
        .unwrap()
        .id;
    let runtime = w.naval.runtime.ship(id).unwrap().fleet.unwrap();
    let tf = *w.naval.fleets.iter().find(|(_, id)| **id == runtime).unwrap().0;
    let p = aoww_core::sim::naval_organization::naval_taskforce_parent(&w, tf).unwrap();
    // Isolate trait class scaling from the independently tested fuel gate.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_out_of_fuel_torpedo_factor = 0.0;
    let before = combat(&w, id);
    assert!(before.stats.torpedo_attack > 0.0);
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(owner), p, Some(ch)).unwrap();
    let after = combat(&w, id);
    let country = w.countries.country_mods[owner as usize].navy_submarine_attack_factor;
    near(after.stats.torpedo_attack, before.stats.torpedo_attack * (1.0 + country + 0.2) / (1.0 + country));
    assert!(change_navy_leader_trait(&mut w, ch, "seawolf", false));
    near(combat(&w, id).stats.torpedo_attack, before.stats.torpedo_attack);
    assert!(
        !aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(&w, CountryId(owner), p)
            .unwrap()
            .modifiers
            .contains_key("navy_submarine_attack_factor")
    );
}
