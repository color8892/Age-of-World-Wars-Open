//! Bitwise witnesses against the pre-cache batch projection and reach branches.
use crate::naval_ship_runtime::ShipId;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::AirSupportCache;
use aoww_core::sim::test_runtime::DaySupport;
use aoww_core::sim::test_runtime::NightSupport;
use aoww_core::testkit::scenarios::apply_air_navy;
use aoww_core::testkit::scenarios::cancel_raid;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::steps::assign_aircraft_models;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

fn direct(world: &World) -> (DaySupport, NightSupport) {
    // Original hours_batch construction, deliberately independent of cache inputs.
    let mut daylight = BTreeMap::new();
    let mut night = BTreeMap::new();
    let mut forward_zones = BTreeSet::new();
    for wing in &world.air.wings {
        if let Some(zone) = wing.target_zone
            && (wing.mission == AirMission::CloseAirSupport
                || aircraft_wing_batches(world, wing)
                    .iter()
                    .any(|(id, _)| id.is_some_and(|id| aircraft_design_profile(world, id).is_some())))
        {
            forward_zones.insert((zone, wing.owner));
        }
    }
    for (zone, owner) in forward_zones {
        for (p, _) in world.st.prov_air_zone.iter().enumerate().filter(|(p, z)| **z == zone && world.st.is_land(*p)) {
            let (planes, attack) = aircraft_ground_support_daylight(world, CountryId(owner), p);
            night.insert((p as u32, owner), aircraft_ground_support_night(world, CountryId(owner), p));
            let fighters = world
                .air
                .wings
                .iter()
                .filter(|w| {
                    w.owner == owner
                        && w.target_zone == Some(zone)
                        && matches!(w.mission, AirMission::AirSuperiority | AirMission::Interception)
                })
                .map(|w| aircraft_sorties_at(world, w, p) as f64)
                .sum::<f64>() as f32;
            daylight.insert((p as u32, owner), (planes, attack, fighters));
        }
    }
    (daylight, night)
}
type SupportBits<const N: usize> = Vec<((u32, u16), [u32; N])>;
fn bits(maps: (&DaySupport, &NightSupport)) -> (SupportBits<3>, SupportBits<2>) {
    (
        maps.0.iter().map(|(&key, &(a, b, c))| (key, [a.to_bits(), b.to_bits(), c.to_bits()])).collect(),
        maps.1.iter().map(|(&key, &(a, b))| (key, [a.to_bits(), b.to_bits()])).collect(),
    )
}
fn checked(cache: &mut AirSupportCache, w: &World) -> (DaySupport, NightSupport) {
    let expected = direct(w);
    let actual = cache.maps(w);
    assert_eq!(bits(actual), bits((&expected.0, &expected.1)));
    (actual.0.clone(), actual.1.clone())
}
fn legacy_world() -> World {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.air.wings.clear();
    w.air.air_service.aircraft_service = Default::default();
    for (kind, count, eff) in [(AirWingType::CAS, 101, 67), (AirWingType::Fighter, 93, 81), (AirWingType::CAS, 79, 43)] {
        let mut wing = new_wing(&mut w, CountryId(0), 0, kind, count);
        wing.target_zone = Some(0);
        wing.mission_efficiency = eff;
        w.air.wings.push(wing);
    }
    w
}
fn named_world() -> (World, u32, u32) {
    let mut w = aoww_core::testkit::scenarios::aircraft_test_world();
    let (model, _) = crate::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Cache CAS",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Cas, 17).unwrap();
    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::CAS, 17);
    wing.target_zone = Some(0);
    wing.mission_efficiency = 73;
    let id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(model), 17)]).unwrap();
    (w, id, model)
}
use crate::sim::AirNavyCommand;
use crate::sim::CountryId;
use crate::sim::EquipmentType;
use crate::sim::NavalMission;
use crate::sim::WarMode;
use crate::sim::WeatherCondition;
use crate::sim::carrier_aircraft;
use crate::sim::raids;
use crate::testkit::scenarios::advance_naval_navigation;
use crate::testkit::scenarios::air_search_hour;
use crate::testkit::script;
use aoww_core::sim::test_runtime::air_operations;
use aoww_core::sim::test_runtime::anonymous_aircraft_stat;
use aoww_core::testkit::scenarios::aircraft_base_location;
use aoww_core::testkit::scenarios::aircraft_batch_mission_supported;
use aoww_core::testkit::scenarios::aircraft_batch_property;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_design_profile;
use aoww_core::testkit::scenarios::aircraft_ground_support_daylight;
use aoww_core::testkit::scenarios::aircraft_ground_support_night;
use aoww_core::testkit::scenarios::aircraft_model_stat_for;
use aoww_core::testkit::scenarios::aircraft_sorties_at;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::gain_air_wing_xp;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::record_carrier_recovery;
use aoww_core::testkit::scenarios::schedule_nuclear_strike;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::scenarios::tick_nuclear_strikes;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_data::map::ProvKind;
use aoww_sim_naval_air::air_hour_runtime::air_hour_wing_combat_allowed;
use aoww_sim_naval_air::air_hour_runtime::air_mission_completion;

#[test]
fn air_support_cache_disruption_completion_invalidates_same_wing_snapshot() {
    let mut w = legacy_world();
    let mut cache = AirSupportCache::default();
    let full = checked(&mut cache, &w);
    let wing = w.air.wings.iter().find(|w| w.wing_type == AirWingType::CAS).unwrap().id;
    w.air.hour_runtime.mission_completion.insert(wing, 0.25);
    let disrupted = checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 2);
    assert!(disrupted.0.iter().any(|(key, value)| value.1 < full.0[key].1));
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 2);
}

#[test]
fn air_support_cache_batch_completion_changes_without_a_wing_summary_change() {
    let (mut w, wing, model) = named_world();
    let mut cache = AirSupportCache::default();
    w.air.hour_runtime.mission_completion.insert(wing, 0.5);
    let legacy = checked(&mut cache, &w);
    w.air.hour_runtime.batch_mission_completion.insert((wing, Some(model)), 0.25);
    let low = checked(&mut cache, &w);
    assert_eq!(air_mission_completion(&w, wing), 0.5);
    assert!(low.0.iter().any(|(key, v)| v.1 < legacy.0[key].1));
    w.air.hour_runtime.batch_mission_completion.insert((wing, Some(model)), 0.75);
    let high = checked(&mut cache, &w);
    assert!(high.0.iter().any(|(key, v)| v.1 > low.0[key].1));
    assert_eq!(cache.rebuilds, 3);
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 3);
}

#[test]
fn air_support_cache_actual_search_h7_h8_and_task_reset_invalidate_warmup_without_changing_wing() {
    let (mut w, id, _) = named_world();
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_plane = { air_range = 100 instant = yes } } }"),
        0,
    );
    w.air.wings.iter_mut().find(|a| a.id == id).unwrap().days_in_zone = 90;
    w.buildings.state_air_base.fill(10);
    w.pools.fuel.fill(100_000);
    let mut cache = AirSupportCache::default();
    for hour in 0..8 {
        w.event_queue.script_military_hour = Some(hour);
        air_search_hour(&mut w, hour);
    }
    let at_seven = w.air.wings.clone();
    assert!(!air_hour_wing_combat_allowed(&w, id));
    let closed = checked(&mut cache, &w);
    assert!(closed.0.values().all(|&(planes, attack, _)| planes == 0.0 && attack == 0.0));
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 1);
    w.event_queue.script_military_hour = Some(8);
    air_search_hour(&mut w, 8);
    assert_eq!(w.air.wings, at_seven, "only the real warmup eligibility changes at the full window");
    assert!(air_hour_wing_combat_allowed(&w, id));
    let open = checked(&mut cache, &w);
    assert!(open.0.values().any(|&(planes, attack, _)| planes > 0.0 && attack > 0.0));
    assert_eq!(cache.rebuilds, 2);
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 2);

    // Actual orders and searches reset the mission window. Keep the cache from
    // the open CAS batch until CAS resumes, so its full AirWing key is equal.
    apply_air_navy(
        &mut w,
        &AirNavyCommand::SetAirMission { owner: CountryId(0), wing_id: id, mission: AirMission::Training, target_zone: Some(0) },
    )
    .unwrap();
    w.event_queue.script_military_hour = Some(9);
    air_search_hour(&mut w, 9);
    apply_air_navy(
        &mut w,
        &AirNavyCommand::SetAirMission { owner: CountryId(0), wing_id: id, mission: AirMission::CloseAirSupport, target_zone: Some(0) },
    )
    .unwrap();
    w.event_queue.script_military_hour = Some(10);
    air_search_hour(&mut w, 10);
    assert_eq!(w.air.wings, at_seven);
    assert!(!air_hour_wing_combat_allowed(&w, id));
    let reset = checked(&mut cache, &w);
    assert_eq!(bits((&reset.0, &reset.1)), bits((&closed.0, &closed.1)));
    assert_eq!(cache.rebuilds, 3);
    for hour in 11..18 {
        w.event_queue.script_military_hour = Some(hour);
        air_search_hour(&mut w, hour);
    }
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 3, "advancing closed hours alone must remain a cache hit");
    w.event_queue.script_military_hour = Some(18);
    air_search_hour(&mut w, 18);
    let reopened = checked(&mut cache, &w);
    assert!(reopened.0.values().any(|&(planes, attack, _)| planes > 0.0 && attack > 0.0));
    assert_eq!(cache.rebuilds, 4);
}

#[test]
fn air_support_cache_legacy_oracle_hits_and_preserves_wing_order_and_stored_efficiency() {
    let mut w = legacy_world();
    let mut cache = AirSupportCache::default();
    let before = checked(&mut cache, &w);
    assert!(!before.0.is_empty());
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 1);
    // Current projection reads stored efficiency, not readiness or paid fuel.
    w.pools.fuel.fill(0);
    w.buildings.state_air_base.fill(0);
    w.state_grid.weather.fill(WeatherCondition::DeepSnow);
    assert_eq!(bits((&before.0, &before.1)), bits(cache.maps(&w)));
    assert_eq!(cache.rebuilds, 1);
    assert_eq!(w.air.wings[0].mission_efficiency, 67);
    w.air.wings.reverse();
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 2);
    w.air.wings[0].mission_efficiency = 29;
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 3);
}

#[test]
fn air_support_cache_cas_experience_and_pilot_controller_changes_refresh_night() {
    let mut w = legacy_world();
    let id = w.air.wings[0].id;
    // Configure a witness with an explicit XP level crossing; Static stays fixed
    // once the cache is created, as it does throughout one hours() call.
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_cas_night_factor = 0.5;
    d.air_wing_xp_levels = [100.0, 300.0, 700.0, 900.0];
    let mut cache = AirSupportCache::default();
    let before = checked(&mut cache, &w);
    gain_air_wing_xp(&mut w, id, 350.0, 1000.0);
    let after = checked(&mut cache, &w);
    assert_ne!(bits((&before.0, &before.1)).1, bits((&after.0, &after.1)).1);
    // Dead pilots' XP loss is reduced over friendly territory. Changing the
    // controller must be consumed without changing wing count or flight data.
    let count = w.air.wings[0].count;
    w.air.wing_flights.iter_mut().find(|r| r.wing == id).unwrap().pilot_count = count * 2;
    w.air.wing_experience.iter_mut().find(|r| r.wing == id).unwrap().xp = 4_800;
    w.controller.fill(aoww_types::CountryId(0));
    let friendly = checked(&mut cache, &w);
    w.controller.fill(aoww_types::CountryId(1));
    let hostile = checked(&mut cache, &w);
    assert_ne!(bits((&friendly.0, &friendly.1)).1, bits((&hostile.0, &hostile.1)).1);
}

#[test]
fn air_support_cache_named_payload_range_and_instant_reward_match_oracle() {
    let (mut w, _, model) = named_world();
    let mut cache = AirSupportCache::default();
    let before = checked(&mut cache, &w);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_plane = { air_ground_attack = 0.5 instant = yes } } }"),
        0,
    );
    let reward = checked(&mut cache, &w);
    assert_ne!(bits((&before.0, &before.1)).0, bits((&reward.0, &reward.1)).0);
    w.equipment.equipment_designs[0]
        .iter_mut()
        .find(|d| d.id == model)
        .unwrap()
        .mio_equipment_bonus
        .insert("air_ground_attack".into(), 0.25);
    let mio = checked(&mut cache, &w);
    assert_ne!(bits((&reward.0, &reward.1)).0, bits((&mio.0, &mio.1)).0);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_plane = { air_range = -1 instant = yes } } }"),
        0,
    );
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 4);
    let rebuilds = cache.rebuilds;
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, rebuilds);
}

#[test]
fn air_support_cache_nuclear_grounded_wing_loss_matches_next_batch_oracle() {
    let (mut w, id, _) = named_world();
    let mut cache = AirSupportCache::default();
    checked(&mut cache, &w);
    let base = w.air.wings.iter().find(|a| a.id == id).unwrap().base_state as usize;
    let target = crate::sim::raids::setup::air_base_location(&w, base).unwrap().province;
    schedule_nuclear_strike(&mut w, 0, target, 0, false).unwrap();
    tick_nuclear_strikes(&mut w, 2);
    assert!(w.air.wings.iter().find(|a| a.id == id).is_none_or(|a| a.count == 0));
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 2);
}

#[test]
fn air_support_cache_carrier_position_sinking_and_recovery_match_next_batch_oracle() {
    let (mut w, id, model, ship) = carrier_aircraft::carrier_test_world();
    crate::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    w.air.wings.iter_mut().find(|a| a.id == id).unwrap().mission_efficiency = 100;
    let mut cache = AirSupportCache::default();
    checked(&mut cache, &w);
    let port = w.naval.runtime.ship(ShipId(ship)).unwrap().home_port.unwrap();
    let fleet = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(0);
    f.mission_efficiency = 100;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 2);
    record_carrier_recovery(&mut w, id, ship, 0, vec![(model, 7)]);
    assert_eq!(crate::sim::carrier_recovery::carrier_airborne_planes(&w, id), 7);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), 0.0)], 0).unwrap();
    reconcile_carrier_air_wings(&mut w);
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 3);
    tick_carrier_recoveries(&mut w, 3);
    assert!(crate::sim::carrier_aircraft::carrier_air_wing_ship(&w, id).is_none());
    checked(&mut cache, &w);
    assert_eq!(cache.rebuilds, 4);
}

#[test]
fn air_support_cache_raid_cancel_restores_real_wing_mission_and_projection() {
    let (mut w, id, _) = named_world();
    Arc::make_mut(&mut w.st).raids = Arc::new(
        crate::raids::RaidData::from_texts(
            &["air_category = { intel_source = air }"],
            &[r#"
        air_test = { category=air_category command_power=0 days_to_prepare=1
            target_type={province=any} starting_point={building_types={air_base}}
            unit_requirements={equipment={type=test_plane amount={min=1}}} }
    "#],
        )
        .unwrap(),
    );
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_plane = { air_range = 100 instant = yes } } }"),
        0,
    );
    let base = w.air.wings.iter().find(|a| a.id == id).unwrap().base_state as usize;
    w.buildings.state_air_base[base] = 10;
    let mut cache = AirSupportCache::default();
    let original = checked(&mut cache, &w);
    let source = crate::sim::raids::setup::air_base_location(&w, base).unwrap().province;
    let target = w.capital[1];
    let raid =
        crate::sim::raids::setup::create_raid(&mut w, 0, 0, target.raw(), source, raids::RaidUnit { kind: raids::RaidUnit::WING, id }, 0)
            .unwrap();
    assert_eq!(w.air.wings.iter().find(|a| a.id == id).unwrap().mission, AirMission::None);
    checked(&mut cache, &w);
    cancel_raid(&mut w, 0, raid).unwrap();
    let restored = checked(&mut cache, &w);
    assert_eq!(bits((&original.0, &original.1)), bits((&restored.0, &restored.1)));
    assert_eq!(cache.rebuilds, 3);
}

fn original_reaches(w: &World, wing: &AirWing, id: Option<u32>, province: usize) -> bool {
    // Literal pre-refactor reach branches, including both float widths.
    if wing.mission == AirMission::NavalPatrol && w.st.map.defs.get(province).is_none_or(|p| p.kind != ProvKind::Sea) {
        return false;
    }
    let (Some(base), Some(&(x, y))) = (aircraft_base_location(w, wing), w.st.map.centroid.get(province)) else {
        return false;
    };
    let (bx, by) = base.position;
    let width = w.st.map.width.max(1) as f64;
    let dx = (x as f64 - bx as f64).abs().rem_euclid(width).min(width - (x as f64 - bx as f64).abs().rem_euclid(width));
    let distance2 = dx * dx + (y as f64 - by as f64).powi(2);
    let factor = (1.0 + w.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.air_range_factor) as f64).max(0.0);
    match id {
        Some(id) => {
            (wing.mission == AirMission::None || aircraft_batch_mission_supported(w, wing, Some(id)))
                && aircraft_model_stat_for(w, CountryId(wing.owner), id, wing.mission, "air_range").map_or_else(
                    || {
                        !crate::sim::carrier_aircraft::is_carrier_air_wing(w, wing.id)
                            && !matches!(wing.wing_type, AirWingType::Scout | AirWingType::Transport)
                            && aircraft_design_profile(w, id).is_none()
                            && air_operations::reaches_with(&w.st, wing.wing_type, wing.base_state, province, factor as f32)
                    },
                    |range| {
                        range.is_finite()
                            && range >= 0.0
                            && distance2 <= (range * factor * w.st.defines.naval_range_to_ingame_distance as f64).powi(2)
                    },
                )
        }
        None => {
            if matches!(wing.wing_type, AirWingType::Scout | AirWingType::Transport) {
                return (wing.mission == AirMission::None
                    || aoww_sim_naval_air::air_operations::air_mission_allowed(wing.wing_type, wing.mission))
                    && aircraft_batch_property(w, wing, None, "air_range")
                        .or_else(|| (wing.wing_type == AirWingType::Transport && w.st.equipment.is_empty()).then_some(1000.0))
                        .is_some_and(|range| {
                            range.is_finite()
                                && range >= 0.0
                                && distance2 <= (range * factor * w.st.defines.naval_range_to_ingame_distance as f64).powi(2)
                        });
            }
            let reward = anonymous_aircraft_stat(w, CountryId(wing.owner), wing.wing_type, "air_range", 1.0);
            (wing.mission == AirMission::None || aoww_sim_naval_air::air_operations::air_mission_allowed(wing.wing_type, wing.mission))
                && air_operations::reaches_with(&w.st, wing.wing_type, wing.base_state, province, (factor * reward) as f32)
        }
    }
}

#[test]
fn air_support_cache_reach_leaf_refactor_preserves_original_physical_and_fallback_branches() {
    let (mut w, id, model) = named_world();
    let original = *w.air.wings.iter().find(|a| a.id == id).unwrap();
    for factor in [-1.0, 0.0, 0.12345679, 2.0] {
        w.countries.country_mods[0].air_range_factor = factor;
        for range in [Some(200.0), Some(0.0), Some(-1.0), Some(f64::NAN), None] {
            let profile = w.air.air_service.aircraft_design_profiles.iter_mut().find(|p| p.design == model).unwrap();
            if let Some(value) = range {
                profile.missions.get_mut("cas").unwrap().insert("air_range".into(), value);
            } else {
                profile.missions.get_mut("cas").unwrap().remove("air_range");
            }
            let design = w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap();
            if let Some(value) = range {
                design.plan.stats.insert("air_range".into(), value);
            } else {
                design.plan.stats.remove("air_range");
            }
            for kind in [AirWingType::CAS, AirWingType::Fighter, AirWingType::Scout, AirWingType::Transport] {
                for mission in [AirMission::CloseAirSupport, AirMission::None, AirMission::NavalPatrol] {
                    let wing = AirWing { wing_type: kind, mission, ..original };
                    for batch in [None, Some(model)] {
                        for p in 0..=w.st.map.num_provinces() {
                            assert_eq!(
                                aircraft_batch_reaches(&w, &wing, batch, p),
                                original_reaches(&w, &wing, batch, p),
                                "{kind:?} {mission:?} {batch:?} p={p} range={range:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    w.air.air_service.aircraft_design_profiles.clear();
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.remove("air_range");
    for p in 0..=w.st.map.num_provinces() {
        assert_eq!(aircraft_batch_reaches(&w, &original, Some(model), p), original_reaches(&w, &original, Some(model), p));
    }
}

#[test]
fn air_support_cache_nonempty_hourly_fuel_thread_bytes_and_saved_continuation_agree() {
    let (mut seed, wing, _) = named_world();
    crate::script::effect_dispatch::run_effects(
        &mut seed,
        &script("add_equipment_bonus = { bonus = { test_plane = { air_range = 100 instant = yes } } }"),
        0,
    );
    seed.air.wings.iter_mut().find(|a| a.id == wing).unwrap().days_in_zone = 90;
    let loc = seed.capital[0];
    let target = seed.st.map.neighbors(loc.index())[0];
    let mut armor = aoww_core::testkit::equipment::new_division(&mut seed, CountryId(0), loc.raw(), DivisionKind::Armor, 2);
    armor.manual = true;
    armor.order = target;
    armor.next = target;
    let army = armor.id;
    seed.divisions.push(armor);
    seed.pools.fuel.fill(100_000);
    seed.equipment.train_stockpiles.fill(10_000);
    // A real deadline splits the production hours() driver even if this small
    // scene has no front battle. It is away from the active CAS airport.
    let hoisted = seed.capital[1].raw();
    schedule_nuclear_strike(&mut seed, 0, hoisted, 0, false).unwrap();
    step_air(&mut seed);
    aoww_core::testkit::scenarios::supply(&mut seed);
    aoww_core::testkit::steps::rebuild_front(&mut seed);
    let projected = direct(&seed);
    assert!(
        projected.0.values().any(|&(planes, attack, _)| planes > 0.0 && attack > 0.0),
        "the hourly cache must carry actual CAS payload"
    );
    assert!(
        seed.air.wing_flights.iter().any(|f| f.wing == wing && f.sorties > 0),
        "the CAS sortie is funded through the real daily flight path"
    );
    assert!(crate::sim::unit_fuel::base_fuel::division_base_fuel_hour(&seed, seed.divisions.iter().find(|d| d.id == army).unwrap()) > 0.0);
    let one_pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight_pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut one = seed.clone();
    let mut eight = seed;
    one_pool.install(|| aoww_core::testkit::steps::hours(&mut one));
    eight_pool.install(|| aoww_core::testkit::steps::hours(&mut eight));
    assert_eq!(one.strategic.nuclear_history.len(), 1, "the military deadline actually ran between batches");
    assert!(
        one.logistics.unit_fuel_buffers.iter().any(|r| r.branch == 0 && r.id == army && r.consumed_micro > 0),
        "the armor actually consumed hourly fuel"
    );
    // hours() ends at the next day boundary; production saves are validated
    // after step_day advances day. A strike due at hour 2 is not history at h0.
    one.day += 1;
    one.event_queue.script_military_hour = None;
    eight.day += 1;
    eight.event_queue.script_military_hour = None;
    assert_eq!(crate::sim::world_day::checksum(&one), crate::sim::world_day::checksum(&eight));
    assert_eq!(crate::testkit::world_bytes(&one), crate::testkit::world_bytes(&eight));
    // Match the normal completed-day boundary, then use the complete production
    // save/load API. The local projection cache cannot be carried through a save.
    let path = crate::testkit::TempSave::new("air-support-hourly");
    crate::sim::save_state::save_to(&one, &path).unwrap();
    let mut resumed = one.clone();
    crate::sim::save_state::load_from(&mut resumed, &path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&one), crate::sim::world_day::checksum(&resumed));
    assert_eq!(crate::testkit::world_bytes(&one), crate::testkit::world_bytes(&resumed));
    let advance = |w: &mut World| {
        step_air(w);
        aoww_core::testkit::scenarios::supply(w);
        aoww_core::testkit::steps::rebuild_front(w);
        aoww_core::testkit::steps::hours(w);
        w.day += 1;
        w.event_queue.script_military_hour = None;
    };
    one_pool.install(|| advance(&mut one));
    eight_pool.install(|| advance(&mut resumed));
    assert_eq!(crate::sim::world_day::checksum(&one), crate::sim::world_day::checksum(&resumed));
    assert_eq!(crate::testkit::world_bytes(&one), crate::testkit::world_bytes(&resumed));
}

#[test]
fn batch_cache_rejects_equal_length_edits() {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    let combat = aoww_core::sim::test_runtime::NamedDivisionCombatCache::build(&w);
    w.countries.template_combat.push(vec![None]);
    assert!(!combat.matches(&w));
    w.countries.template_combat.pop();
    let original = aoww_core::sim::test_runtime::NamedDivisionCombatCache::build(&w);
    assert!(original.matches(&w));
    w.countries.country_mods[0].land_reinforce_rate += 0.25;
    assert!(!original.matches(&w));
    let previous = aoww_core::sim::test_runtime::LandReinforceCache::build(&w);
    assert!(previous.matches(&w));
    w.people.characters[0].insert("old".into());
    let old = aoww_core::sim::test_runtime::LandReinforceCache::build(&w);
    w.people.characters[0].remove("old");
    w.people.characters[0].insert("new".into());
    assert!(!old.matches(&w));
    w.people.characters[0].remove("new");
    w.people.traits_removed.insert("changed".into(), vec!["x".into()]);
    assert!(!previous.matches(&w));
}

#[test]
fn hourly_reach_matches_fresh_cache_after_logistics_damage() {
    use aoww_core::sim::test_runtime::FuelReachCache;
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    let mut cached = FuelReachCache::default();
    cached.reach(&w);
    for edit in 0..4 {
        match edit {
            0 => w.equipment.train_stockpiles[0] += 10,
            1 => w.buildings.state_civ[0] += 1,
            2 => w.buildings.state_mil[0] += 1,
            _ => w.buildings.state_dock[0] += 1,
        }
        assert!(!cached.inputs_match(&w));
        assert_eq!(cached.reach(&w), FuelReachCache::default().reach(&w), "edit {edit}");
        assert!(cached.inputs_match(&w));
    }
}

#[test]
fn division_override_cache_preserves_prior_views_and_tracks_roster_changes() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.divisions.clear();
    aoww_core::testkit::combat_fixture::seed_land_damage_template_combat(&mut w);
    w.countries.template_combat[1][0].as_mut().unwrap().attack += 7;
    for i in 0..401 {
        let owner = CountryId(i % 2);
        let p = w.capital[owner.index()].raw();
        let d = aoww_core::testkit::equipment::new_division(&mut w, owner, p, DivisionKind::Infantry, 0);
        let row = w.equipment.named_inventory.divisions.entry(d.id).or_default();
        row.division = d.id;
        row.strength = d.strength;
        w.divisions.push(d);
    }
    let pools: Vec<_> = [1, 8].into_iter().map(|n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap()).collect();
    let mut caches: Vec<_> = pools.iter().map(|_| AirSupportCache::default()).collect();
    let mut previous = None;
    for phase in 0..6 {
        match phase {
            1 => {
                w.divisions[2].template_id = u8::MAX;
                w.divisions[3].owner = CountryId(0);
                w.divisions[200].strength /= 3;
            }
            2 => {
                for d in &mut w.divisions {
                    d.strength /= 2;
                }
            }
            3 => w.divisions.swap(7, 128),
            4 => {
                w.divisions.remove(10);
            }
            5 => {
                w.equipment.named_inventory.divisions.remove(&w.divisions[37].id);
            }
            _ => {}
        }
        let fresh = pools[0].install(|| aoww_core::sim::test_runtime::named_division_combat(&w));
        if phase == 0 {
            assert_eq!(fresh.len(), 401);
        } else if phase == 1 {
            assert!(!fresh.contains_key(&w.divisions[2].id));
            assert_eq!(fresh[&w.divisions[3].id].attack, 100);
        }
        for (cache, pool) in caches.iter_mut().zip(&pools) {
            let result = pool.install(|| cache.named_division_combat(&w));
            assert_eq!(*result, fresh, "phase {phase}");
            if phase == 0 {
                previous = Some((Arc::clone(&result), fresh.clone()));
            }
        }
    }
    let (held, expected) = previous.unwrap();
    assert_eq!(*held, expected);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "needs real issued models")]
fn issued_combat_tracks_live_rewards() {
    use aoww_core::testkit::combat_fixture::issue;
    use aoww_core::testkit::combat_fixture::setup;
    let (mut w, owner, model, id) = setup().expect("issued equipment fixture");
    let design = w.equipment.equipment_designs[owner as usize].iter_mut().find(|d| d.id == model).unwrap();
    design.plan.stats.insert("air_attack".into(), 40.0);
    issue(&mut w, CountryId(owner), model, id, 4);
    w.countries.equipment_rewards.push(aoww_economy::equipment_rewards::EquipmentReward {
        id: 123456,
        country: owner,
        selector: "light_tank_chassis_1".into(),
        instant: true,
        ..Default::default()
    });
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut cache = AirSupportCache::default();
    let mut prev = None;
    for bonus in [0.25, 0.5, 0.0] {
        w.countries.equipment_rewards.last_mut().unwrap().bonus.insert("air_attack".into(), bonus);
        let full = one.install(|| aoww_core::sim::test_runtime::named_division_combat(&w));
        assert_ne!(prev, Some(full[&id].anti_air_attack));
        prev = Some(full[&id].anti_air_attack);
        let actual = eight.install(|| cache.named_division_combat(&w));
        assert_eq!(actual[&id].anti_air_attack, full[&id].anti_air_attack);
        assert_eq!(*actual, full);
    }
}

#[test]
fn issued_combat_detects_equal_length_doctrine_edit() {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    w.research.doctrines.grand_doctrines[0] = vec!["first".into()];
    w.research.doctrines.doctrine_progress[0].push(Default::default());
    let cache = aoww_core::sim::test_runtime::NamedDivisionCombatCache::build(&w);
    assert!(cache.matches(&w));
    w.research.doctrines.grand_doctrines[0][0] = "other".into();
    assert!(!cache.matches(&w));
    w.research.doctrines.grand_doctrines[0][0] = "first".into();
    w.research.doctrines.doctrine_progress[0][0].unlocked += 1;
    assert!(!cache.matches(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "needs real issued models")]
fn issued_division_changes_match_a_full_single_worker_rebuild() {
    use aoww_core::testkit::combat_fixture::issue;
    use aoww_core::testkit::combat_fixture::setup;
    let (mut w, owner, model, original) = setup().expect("issued equipment fixture");
    let seed = *w.divisions.iter().find(|d| d.id == original).unwrap();
    let mut ids = Vec::new();
    for i in 0..301 {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), seed.loc, DivisionKind::Armor, 2);
        d.strength -= i % 30;
        ids.push(d.id);
        w.divisions.push(d);
        issue(&mut w, CountryId(owner), model, d.id, i64::from(1 + i % 4));
    }
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut cache = AirSupportCache::default();
    for stage in 0..4 {
        if stage != 0 {
            for d in w.divisions.iter_mut().filter(|d| ids.contains(&d.id)).step_by(stage) {
                d.strength /= 2;
            }
            if stage == 3 {
                w.divisions.iter_mut().find(|d| d.id == ids[0]).unwrap().template_id = u8::MAX;
            }
        }
        let full = one.install(|| aoww_core::sim::test_runtime::named_division_combat(&w));
        let actual = eight.install(|| cache.named_division_combat(&w));
        assert_eq!(actual.contains_key(&ids[0]), stage != 3);
        assert_eq!(*actual, full, "stage {stage}");
    }
}

#[test]
fn hourly_reinforce_rate_follows_script_values_inside_the_same_batch_cache() {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    w.divisions.clear();
    let loc = w.capital[0].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), loc, DivisionKind::Infantry, 0);
    let id = d.id;
    w.divisions.push(d);
    let script = |source: &str| crate::pdx::Script::from_block(&crate::pdx::parse(source).0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("reserve_modifier".into(), script("land_reinforce_rate = reserve_signal"));
    w.countries.country_dynamic_mods[0].insert("reserve_modifier".into());
    let read = |cache: &mut AirSupportCache, w: &World| {
        let (rows, _) = cache.land_combat_inputs(w, true, &Default::default(), &Default::default());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, id);
        rows[0].1
    };
    let mut warm = AirSupportCache::default();
    let mut previous = None;
    for (i, amount) in [0.25, 0.5, -0.125, 0.0].into_iter().enumerate() {
        let change = script(&format!("set_variable = {{ reserve_signal = {amount} }}"));
        crate::script::effect_dispatch::run_effects(&mut w, &change, 0);
        let actual = read(&mut warm, &w);
        let cold = read(&mut AirSupportCache::default(), &w);
        assert!(cold.is_some());
        assert_ne!(cold, previous, "the live operand must change the rate");
        assert_eq!(actual, cold, "stale national rate at edit {i}");
        previous = cold;
    }
}

#[test]
fn deadline_refreezes_only_event_changes_in_the_issued_ledger() {
    use aoww_sim_economy::issued_ledger::{DailyIssues, land_issued_equipment};
    let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    let mut ledger = DailyIssues::default();
    let initial = land_issued_equipment(&w, &mut ledger);
    w.divisions[0].strength /= 2;
    let check = DailyIssues::watch_event(&w);
    w.divisions[1].strength /= 2;
    check(&w, &mut ledger);
    let updated = land_issued_equipment(&w, &mut ledger);
    assert_eq!(updated[0], initial[0]);
    assert_ne!(updated[1], initial[1]);
    assert_eq!(updated[1], land_issued_equipment(&w, &mut DailyIssues::default())[1]);
}

#[test]
fn deadline_refreezes_aid_origins_without_strength_or_model_changes() {
    use aoww_core::sim::{EquipmentType, WarMode, equipment_designs::EquipmentDesign};
    use aoww_sim_economy::equipment_inventory::{AssignedEquipment, BatchModel, EquipmentBatchKey};
    use aoww_sim_economy::issued_ledger::{DailyIssues, land_issued_equipment};

    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let d = &w.divisions[0];
    let id = d.id;
    let sender = if d.owner == 0 { 1 } else { 0 };
    let slot = land_issued_equipment(&w, &mut DailyIssues::default())[0].1.iter().position(|&n| n >= 2).unwrap();
    let kind = EquipmentType::LAND[slot];
    w.equipment.equipment_designs[0].push(EquipmentDesign { id: 777, kind: Some(kind), ..Default::default() });
    let mut assignment = AssignedEquipment { division: id, strength: d.strength, ..Default::default() };
    assignment.lots.0.insert(777, 1);
    w.equipment.named_inventory.divisions.insert(id, assignment);
    let mut ledger = DailyIssues::default();
    let initial = land_issued_equipment(&w, &mut ledger);
    for named in [true, false] {
        let check = DailyIssues::watch_event(&w);
        let lots = &mut w.equipment.named_inventory.divisions.get_mut(&id).unwrap().lots;
        if named {
            lots.1.insert((777, sender), 1);
        } else {
            lots.2.insert(EquipmentBatchKey { model: BatchModel::Anonymous(slot as u8), origin: Some(sender), ..Default::default() }, 1);
        }
        check(&w, &mut ledger);
        let mut fresh = DailyIssues::default();
        let actual = land_issued_equipment(&w, &mut ledger);
        assert_eq!(actual, land_issued_equipment(&w, &mut fresh));
        assert_eq!(actual == initial, named);
        let mut expected = BTreeMap::new();
        let mut exposure = BTreeMap::new();
        fresh.record_exposure(&[1.0], &mut expected);
        ledger.record_exposure(&[1.0], &mut exposure);
        assert_eq!(expected[&(sender, kind as u8)], if named { 1.0 } else { 2.0 });
        assert_eq!(exposure, expected);
    }
}

#[test]
fn simultaneous_crew_and_mine_settlement_matches_serial_removals() {
    use aoww_core::sim::test_runtime::settle_air_naval_losses;
    use aoww_navy::naval_mines::MineCarry;
    use aoww_world::state::exile_air::ExileAirWing;
    let mut seed = legacy_world();
    let base = seed.air.wings[0];
    seed.air.wings.clear();
    seed.people.exile.air_wings.clear();
    seed.naval.mine_runtime.carries.clear();
    for id in 1..=128 {
        let mut wing = base;
        wing.id = id;
        seed.air.wings.push(wing);
        let actor = if id % 2 == 0 { id } else { id + 128 };
        seed.people.exile.air_wings.push(ExileAirWing { wing: actor, owner: base.owner, ..Default::default() });
        seed.naval.mine_runtime.carries.push(MineCarry { kind: 1, actor: u64::from(actor), owner: base.owner, ..Default::default() });
    }
    let run = |threads| {
        let mut w = seed.clone();
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| settle_air_naval_losses(&mut w));
        let crews = w.people.exile.air_wings.iter().map(|row| row.wing).collect::<Vec<_>>();
        assert_eq!(crews, (2..=128).step_by(2).collect::<Vec<_>>());
        assert_eq!(w.naval.mine_runtime.carries.len(), crews.len());
        (crews, w.naval.mine_runtime)
    };
    assert_eq!(run(1), run(8));
}
