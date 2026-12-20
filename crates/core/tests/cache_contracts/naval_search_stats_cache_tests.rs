//! Exact-input cache and tick-local fuel sharing compared with uncached queries.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::{ShipRole, ShipStats};
use aoww_core::naval_ship_combat::CombatShip;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipInstance;
use aoww_core::sim::World;
use aoww_core::sim::naval_air_rules;
use aoww_core::sim::{CountryId, Wars, WeatherCondition};
use aoww_core::testkit::scenarios::NavalSearchStatsCacheExt;
use aoww_core::testkit::scenarios::add_timed_unit_leader_trait;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::record_carrier_recovery;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_save::Bin;
use aoww_sim_naval_air::naval_search_stats_cache::NavalSearchStatsCache;
use aoww_sim_naval_air::naval_ships::apply_naval_weather;
use aoww_sim_naval_air::naval_ships::naval_weather_modifiers;
use aoww_sim_naval_air::repair_ship_fuel::{NavalFuelRatioMemo, naval_ship_fuel_ratio};
use std::collections::BTreeMap;
use std::sync::Arc;
fn fixture() -> (World, u64) {
    let (w, id, _) = aoww_core::testkit::observation::navy();
    (w, id)
}
fn stat_bits(s: &ShipStats) -> Vec<u32> {
    let ShipStats {
        lg_attack,
        hg_attack,
        lg_armor_piercing,
        hg_armor_piercing,
        torpedo_attack,
        sub_attack,
        anti_air_attack,
        mines_planting,
        mines_sweeping,
        carrier_size,
        submarine_carrier_size,
        carrier_surface_detection,
        carrier_sub_detection,
        armor_value,
        naval_speed,
        surface_detection,
        sub_detection,
        sub_visibility,
        surface_visibility,
        naval_range,
        max_strength,
        reliability,
        build_cost_ic,
        fuel_consumption,
        manpower,
        naval_dominance_factor,
        evasion,
        naval_light_gun_hit_chance_factor,
        naval_heavy_gun_hit_chance_factor,
        naval_torpedo_hit_chance_factor,
        naval_torpedo_damage_reduction_factor,
        naval_torpedo_enemy_critical_chance_factor,
        naval_weather_penalty_factor,
        naval_general_support,
        naval_repair_support,
        naval_critical_effect_factor,
        critical_receive_chance,
    } = s;
    vec![
        lg_attack.to_bits(),
        hg_attack.to_bits(),
        lg_armor_piercing.to_bits(),
        hg_armor_piercing.to_bits(),
        torpedo_attack.to_bits(),
        sub_attack.to_bits(),
        anti_air_attack.to_bits(),
        mines_planting.to_bits(),
        mines_sweeping.to_bits(),
        carrier_size.to_bits(),
        submarine_carrier_size.to_bits(),
        carrier_surface_detection.to_bits(),
        carrier_sub_detection.to_bits(),
        armor_value.to_bits(),
        naval_speed.to_bits(),
        surface_detection.to_bits(),
        sub_detection.to_bits(),
        sub_visibility.to_bits(),
        surface_visibility.to_bits(),
        naval_range.to_bits(),
        max_strength.to_bits(),
        reliability.to_bits(),
        build_cost_ic.to_bits(),
        fuel_consumption.to_bits(),
        manpower.to_bits(),
        naval_dominance_factor.to_bits(),
        evasion.to_bits(),
        naval_light_gun_hit_chance_factor.to_bits(),
        naval_heavy_gun_hit_chance_factor.to_bits(),
        naval_torpedo_hit_chance_factor.to_bits(),
        naval_torpedo_damage_reduction_factor.to_bits(),
        naval_torpedo_enemy_critical_chance_factor.to_bits(),
        naval_weather_penalty_factor.to_bits(),
        naval_general_support.to_bits(),
        naval_repair_support.to_bits(),
        naval_critical_effect_factor.to_bits(),
        critical_receive_chance.to_bits(),
    ]
}
fn assert_ship(a: &CombatShip, b: &CombatShip) {
    assert_eq!((a.id, a.owner, a.role, a.carrier_planes, a.is_carrier), (b.id, b.owner, b.role, b.carrier_planes, b.is_carrier));
    assert_eq!(stat_bits(&a.stats), stat_bits(&b.stats));
    assert_eq!(
        [
            a.hp.to_bits(),
            a.hit_profile_mult.to_bits(),
            a.weather_hit_chance_factor.to_bits(),
            a.damage_factor.to_bits(),
            a.defense_factor.to_bits()
        ],
        [
            b.hp.to_bits(),
            b.hit_profile_mult.to_bits(),
            b.weather_hit_chance_factor.to_bits(),
            b.damage_factor.to_bits(),
            b.defense_factor.to_bits()
        ]
    );
}
fn assert_result(a: Result<CombatShip, String>, b: Result<CombatShip, String>) {
    match (a, b) {
        (Ok(a), Ok(b)) => assert_ship(&a, &b),
        (Err(a), Err(b)) => assert_eq!(a, b),
        _ => panic!("cache and uncached disagree on fit validity"),
    }
}
fn assert_refused(a: Result<CombatShip, String>, b: Result<CombatShip, String>) {
    assert!(a.is_err());
    assert!(b.is_err());
    assert_result(a, b);
}
fn uncached(w: &World, s: &ShipInstance, weather: Option<aoww_core::defines::NavalWeatherModifiers>) -> Result<CombatShip, String> {
    let mut c = CombatShip::from_design(
        s,
        &w.st.naval_catalog,
        aoww_sim_naval_air::naval_construction::designs::resolve_naval_service_design_with_host(w, naval_air_rules(), s)
            .map_err(aoww_core::sim::CommandError::from)?,
    );
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&s.id.0) {
        c.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    }
    naval_country_modifiers(w, &mut c);
    if let Some(weather) = weather {
        apply_naval_weather(&mut c, weather);
    }
    Ok(c)
}
fn check(
    cache: &mut NavalSearchStatsCache,
    w: &World,
    id: u64,
    zone: u16,
    weather: Option<aoww_core::defines::NavalWeatherModifiers>,
) -> CombatShip {
    let s = w.naval.runtime.ship(ShipId(id)).unwrap();
    let expected = uncached(w, s, weather).unwrap();
    let actual = cache.ship(w, s, zone, weather).unwrap();
    assert_ship(&actual, &expected);
    actual
}
#[test]
fn cross_hour_stats_warm_hits_and_live_health_never_write_world() {
    let (mut w, id) = fixture();
    let mut cache = NavalSearchStatsCache::default();
    let before = aoww_core::testkit::world_bytes(&w);
    check(&mut cache, &w, id, 0, None);
    check(&mut cache, &w, id, 0, None);
    assert_eq!((cache.counts.lookups, cache.counts.base_misses, cache.counts.country_misses, cache.counts.final_misses), (2, 1, 1, 1));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    w.event_queue.script_military_hour = Some(w.day as u64 * 24 + 1);
    check(&mut cache, &w, id, 0, None);
    assert_eq!(cache.counts.base_misses, 1);
    let old_hp = w.naval.runtime.ship(ShipId(id)).unwrap().hp;
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(id), old_hp / 2.0)], w.day).unwrap();
    let current = check(&mut cache, &w, id, 0, None);
    assert_ne!(current.hp.to_bits(), old_hp.to_bits());
    assert_eq!(cache.counts.base_misses, 1);
    let s = w.naval.runtime.ship(ShipId(id)).unwrap().clone();
    let mut changed = s.clone();
    changed.id = ShipId(id + 10000);
    changed.owner = 1;
    changed.role = ShipRole::Other;
    changed.class = "missing class".into();
    assert_ship(&cache.ship(&w, &changed, 0, None).unwrap(), &uncached(&w, &changed, None).unwrap());
    cache.prune(&std::collections::HashMap::new());
    assert_eq!(cache.len(), 0);
}
#[test]
fn cross_hour_stats_catalog_equipment_bits_and_failed_fits_invalidate() {
    let (mut w, id) = fixture();
    let mut cache = NavalSearchStatsCache::default();
    check(&mut cache, &w, id, 0, None);
    let hull = w.naval.runtime.ship(ShipId(id)).unwrap().hull.clone();
    // Arc::make_mut can mutate in-place: a pointer-only cache would be stale.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut(&hull).unwrap().stats.insert("surface_detection".into(), 17.0);
    check(&mut cache, &w, id, 0, None);
    assert_eq!(cache.counts.base_misses, 2);
    let snapshot = w.naval.equipment_snapshots.entry(id).or_default();
    snapshot.equipment_bonus.insert("surface_detection".into(), 0.1);
    snapshot.rewards.grants.insert(41, BTreeMap::from([("surface_detection".into(), 1e-12)]));
    snapshot.rewards.grants.insert(42, BTreeMap::from([("surface_detection".into(), 0.2)]));
    check(&mut cache, &w, id, 0, None);
    let misses = cache.counts.base_misses;
    w.naval.equipment_snapshots.get_mut(&id).unwrap().rewards.grants.get_mut(&42).unwrap().insert("surface_detection".into(), -0.0);
    check(&mut cache, &w, id, 0, None);
    assert_eq!(cache.counts.base_misses, misses + 1);
    w.naval.equipment_snapshots.get_mut(&id).unwrap().rewards.grants.get_mut(&42).unwrap().insert("surface_detection".into(), 0.0);
    check(&mut cache, &w, id, 0, None);
    assert_eq!(cache.counts.base_misses, misses + 2, "signed zero compares by bits");
    w.naval.equipment_snapshots.remove(&id);
    check(&mut cache, &w, id, 0, None);
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    catalog.modules.insert(
        "cache_gun".into(),
        aoww_core::naval_ship_catalog::ModuleDef { add_stats: BTreeMap::from([("lg_attack".into(), 2.0)]), ..Default::default() },
    );
    catalog.hulls.get_mut(&hull).unwrap().default_modules.insert("guns".into(), "cache_gun".into());
    check(&mut cache, &w, id, 0, None);
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    catalog.modules.get_mut("cache_gun").unwrap().multiply_stats.insert("lg_attack".into(), 0.5);
    check(&mut cache, &w, id, 0, None);
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    catalog.modules.get_mut("cache_gun").unwrap().add_average_stats.insert("lg_armor_piercing".into(), 4.0);
    check(&mut cache, &w, id, 0, None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).modules.remove("cache_gun");
    let ship = w.naval.runtime.ship(ShipId(id)).unwrap();
    assert_refused(cache.ship(&w, ship, 0, None), uncached(&w, ship, None));
}
#[test]
fn cross_hour_stats_selected_recipe_tracks_player_history_native_dlc_and_strict() {
    let (mut w, id) = fixture();
    let mut cache = NavalSearchStatsCache::default();
    let mut ship = w.naval.runtime.ship(ShipId(id)).unwrap().clone();
    let source = w.st.tags[ship.owner as usize].clone();
    ship.variant = Some((source.clone(), "cache version".into()));
    let native = aoww_core::naval_ship_catalog::NamedVariant {
        owner: source.clone(),
        hull: ship.hull.clone(),
        name: "cache version".into(),
        ..Default::default()
    };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .variants
        .insert((source.clone(), ship.hull.clone(), "cache version".into()), vec![native]);
    assert_ship(&cache.ship(&w, &ship, 0, None).unwrap(), &uncached(&w, &ship, None).unwrap());
    // Current player recipe supersedes native, including strict invalid fits.
    w.naval.designs[ship.owner as usize].push(aoww_core::sim::naval_construction::NavalDesign {
        hull: ship.hull.clone(),
        name: "cache version".into(),
        ..Default::default()
    });
    assert_ship(&cache.ship(&w, &ship, 0, None).unwrap(), &uncached(&w, &ship, None).unwrap());
    w.naval.designs[ship.owner as usize].last_mut().unwrap().modules.insert("missing_slot".into(), "missing_module".into());
    assert_refused(cache.ship(&w, &ship, 0, None), uncached(&w, &ship, None));
    w.naval.designs[ship.owner as usize].clear();
    w.naval.history_start_day = Some(w.day);
    w.naval.historical_designs[ship.owner as usize].push(aoww_core::sim::naval_construction::NavalHistoricalDesign {
        hull: ship.hull.clone(),
        name: "cache version".into(),
        pending: false,
        ..Default::default()
    });
    assert_ship(&cache.ship(&w, &ship, 0, None).unwrap(), &uncached(&w, &ship, None).unwrap());
    w.naval.historical_designs[ship.owner as usize].last_mut().unwrap().pending = true;
    assert_result(cache.ship(&w, &ship, 0, None), uncached(&w, &ship, None));
    w.naval.history_start_day = None;
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    let v = catalog.variants.get_mut(&(source, ship.hull.clone(), "cache version".into())).unwrap().last_mut().unwrap();
    v.condition.dlc = Some(vec![("cache_test_dlc".into(), false)]);
    assert_refused(cache.ship(&w, &ship, 0, None), uncached(&w, &ship, None));
    Arc::make_mut(&mut w.st).installed_dlcs.insert("cache_test_dlc".into());
    assert_ship(&cache.ship(&w, &ship, 0, None).unwrap(), &uncached(&w, &ship, None).unwrap());
}
#[test]
fn cross_hour_stats_all_country_scalars_missing_rows_and_xp_refresh_same_day() {
    let (mut w, id) = fixture();
    let mut cache = NavalSearchStatsCache::default();
    check(&mut cache, &w, id, 0, None);
    macro_rules! change {
        ($field:ident) => {{
            let n = cache.counts.country_misses;
            w.countries.country_mods[0].$field += 0.125;
            check(&mut cache, &w, id, 0, None);
            assert_eq!(cache.counts.country_misses, n + 1, stringify!($field));
        }};
    }
    change!(naval_damage_factor);
    change!(naval_defense_factor);
    change!(navy_capital_ship_attack_factor);
    change!(navy_screen_attack_factor);
    change!(navy_submarine_attack_factor);
    change!(naval_light_gun_hit_chance_factor);
    change!(naval_heavy_gun_hit_chance_factor);
    change!(naval_torpedo_hit_chance_factor);
    change!(naval_torpedo_damage_reduction_factor);
    change!(naval_torpedo_enemy_critical_chance_factor);
    change!(naval_weather_penalty_factor);
    change!(navy_anti_air_attack_factor);
    change!(naval_speed_factor);
    change!(navy_submarine_detection_factor);
    change!(naval_detection);
    let mods = std::mem::take(&mut w.countries.country_mods);
    check(&mut cache, &w, id, 0, None);
    w.countries.country_mods = mods;
    check(&mut cache, &w, id, 0, None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).navy_ship_experience.damage = [-0.2, 0.6];
    check(&mut cache, &w, id, 0, None);
    w.naval.runtime.gain_ship_experience(ShipId(id), 1.0, 1.0).unwrap();
    check(&mut cache, &w, id, 0, None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).navy_ship_experience.damage = [-0.4, 0.9];
    check(&mut cache, &w, id, 0, None);
    assert_eq!(cache.counts.base_misses, 1, "country and experience do not recompose physical equipment");
}
#[test]
fn cross_hour_stats_live_fuel_weather_and_zone_only_invalidate_final_layer() {
    let (mut w, id) = fixture();
    let mut cache = NavalSearchStatsCache::default();
    let hull = w.naval.runtime.ship(ShipId(id)).unwrap().hull.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut(&hull).unwrap().stats.insert("fuel_consumption".into(), 1.0);
    let hour = w.day as u64 * 24;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, hour);
    check(&mut cache, &w, id, 0, None);
    let base = cache.counts.base_misses;
    let country = cache.counts.country_misses;
    for b in &mut w.logistics.unit_fuel_buffers {
        b.stored_micro = 0;
    }
    check(&mut cache, &w, id, 0, None);
    for b in &mut w.logistics.unit_fuel_buffers {
        b.stored_micro = b.capacity_micro;
    }
    check(&mut cache, &w, id, 0, None);
    let missing = std::mem::take(&mut w.logistics.unit_fuel_buffers);
    check(&mut cache, &w, id, 0, None);
    w.logistics.unit_fuel_buffers = missing;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_out_of_fuel_speed_factor = -0.75;
    check(&mut cache, &w, id, 0, None);
    let rain = aoww_core::defines::NavalWeatherModifiers { hit_chance: -0.2, speed: -0.3, detection: -0.4 };
    check(&mut cache, &w, id, 0, Some(rain));
    check(&mut cache, &w, id, 1, Some(rain));
    check(&mut cache, &w, id, 1, Some(aoww_core::defines::NavalWeatherModifiers { hit_chance: 0.1, speed: 0.2, detection: 0.3 }));
    // Aggregate weather remains live, including same-zone province changes.
    if let Some(p) = w.st.map.defs.iter().position(|d| d.kind == ProvKind::Sea) {
        w.state_grid.weather[p] = WeatherCondition::MonsoonRain;
    }
    let weather = naval_weather_modifiers(&w);
    check(&mut cache, &w, id, 0, weather.first().copied());
    assert_eq!((cache.counts.base_misses, cache.counts.country_misses), (base, country));
}
#[test]
fn cross_hour_stats_live_carrier_counts_and_recovery_are_never_cached() {
    let (mut w, wing, model, id) = aoww_core::testkit::carrier::fixture();
    aoww_sim_naval_air::carrier_aircraft::embark_air_wing(&mut w, naval_air_rules(), CountryId(0), wing, id).unwrap();
    let mut cache = NavalSearchStatsCache::default();
    let before = check(&mut cache, &w, id, 0, None);
    assert!(before.carrier_planes > 0);
    record_carrier_recovery(&mut w, wing, id, 0, vec![(model, 1)]);
    let busy = check(&mut cache, &w, id, 0, None);
    assert_eq!(busy.carrier_planes, 0);
    tick_carrier_recoveries(&mut w, 3);
    let recovered = check(&mut cache, &w, id, 0, None);
    assert!(recovered.carrier_planes > 0);
    w.air.wings.iter_mut().find(|a| a.id == wing).unwrap().count = 1;
    assert_eq!(check(&mut cache, &w, id, 0, None).carrier_planes, 1);
    assert_eq!(cache.counts.base_misses, 1, "deck changes do not recompose the ship");
}
#[test]
fn cross_hour_stats_admiral_parent_traits_timer_and_ownership_stay_live() {
    let (mut w, id) = fixture();
    let mut cache = NavalSearchStatsCache::default();
    check(&mut cache, &w, id, 0, None);
    let ch = w.people.character_data.characters.len() as u32;
    let c = aoww_core::characters::Character {
        id: "CACHE_ADMIRAL".into(),
        navy_leader: Some(aoww_core::characters::Leader {
            rank: "navy_leader".into(),
            skill: 1,
            attack_skill: 1,
            defense_skill: 1,
            ..Default::default()
        }),
        ..Default::default()
    };
    let data = Arc::make_mut(&mut w.people.character_data);
    data.by_id.insert(c.id.clone(), ch);
    data.characters.push(c.clone());
    data.navy_skills.extend_script(
        "leader_attack_skills={ 1={type=navy modifier={naval_damage_factor=0.1}} 2={type=navy modifier={naval_damage_factor=0.3}} }",
    );
    data.navy_traits.extend_script("leader_traits={ cache_trait={type=navy modifier={naval_detection=0.2}} cache_timed={type=navy modifier={naval_speed_factor=0.25}} }");
    let base = Arc::make_mut(&mut Arc::make_mut(&mut w.st).character_data);
    base.by_id.insert(c.id.clone(), ch);
    base.characters.push(c);
    w.people.characters[0].insert("CACHE_ADMIRAL".into());
    let runtime = w.naval.runtime.ship(ShipId(id)).unwrap().fleet.unwrap();
    let tf = w.naval.fleet_registry.fleets.iter().find(|f| w.naval.fleets.get(&f.id) == Some(&runtime)).unwrap().id;
    let parent = aoww_sim_naval_air::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Cache parent", &[tf]).unwrap();
    aoww_sim_naval_air::naval_organization::set_parent_fleet_admiral(&mut w, naval_air_rules(), CountryId(0), parent, Some(ch)).unwrap();
    check(&mut cache, &w, id, 0, None);
    w.naval.navy_leader_progress.push(aoww_world::state::navy_leader_progress::NavyLeaderProgress {
        character: ch,
        stat_delta: [1, 0, 0, 0],
        ..Default::default()
    });
    w.naval.navy_leader_progress.sort_by_key(|r| r.character);
    check(&mut cache, &w, id, 0, None);
    w.people.traits_added.insert("CACHE_ADMIRAL@navy_leader".into(), vec!["cache_trait".into()]);
    check(&mut cache, &w, id, 0, None);
    w.people.traits_removed.insert("CACHE_ADMIRAL@navy_leader".into(), vec!["cache_trait".into()]);
    check(&mut cache, &w, id, 0, None);
    assert!(add_timed_unit_leader_trait(&mut w, ch, "cache_timed", 1, 7));
    w.event_queue.script_military_hour = Some(30);
    check(&mut cache, &w, id, 0, None);
    let n = cache.counts.country_misses;
    w.event_queue.script_military_hour = Some(31);
    check(&mut cache, &w, id, 0, None);
    assert_eq!(cache.counts.country_misses, n + 1, "same-day expiry cannot reuse stale modifier");
    w.people.characters[1].insert("CACHE_ADMIRAL".into());
    check(&mut cache, &w, id, 0, None);
    w.people.characters[1].remove("CACHE_ADMIRAL");
    aoww_sim_naval_air::naval_organization::set_parent_fleet_admiral(&mut w, naval_air_rules(), CountryId(0), parent, None).unwrap();
    check(&mut cache, &w, id, 0, None);
    assert_eq!(cache.counts.base_misses, 1);
}
fn warm_world(w: &mut World, id: u64) {
    let mut cache = std::mem::take(&mut w.naval.naval_search_stats_cache);
    check(&mut cache, w, id, 0, None);
    w.naval.naval_search_stats_cache = cache;
}
#[test]
fn cross_hour_stats_clone_save_complete_load_and_direct_reader_are_cold() {
    let (mut w, id) = fixture();
    w.day = 2;
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    warm_world(&mut w, id);
    assert_eq!(w.naval.naval_search_stats_cache.len(), 1);
    assert_eq!(w.clone().naval.naval_search_stats_cache.len(), 0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    let path = aoww_core::testkit::TempSave::new("stats-cache");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let complete = aoww_core::save::read(&path).unwrap();
    // Invalid fresh input leaves the original warmed world untouched.
    assert!(aoww_core::testkit::load_complete(&mut w, Vec::new()).is_err());
    assert_eq!(w.naval.naval_search_stats_cache.len(), 1);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    aoww_core::testkit::load_complete(&mut w, complete).unwrap();
    assert_eq!(w.naval.naval_search_stats_cache.len(), 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    warm_world(&mut w, id);
    let mut reader = Bin::reader(before.clone());
    aoww_core::testkit::steps::state_all(&mut w, &mut reader);
    reader.done().unwrap();
    assert_eq!(w.naval.naval_search_stats_cache.len(), 0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}
#[test]
fn cross_hour_stats_tick_cold_and_warm_contacts_match_across_diplomacy_change() {
    let (mut cached, _) = fixture();
    let mut cold = cached.clone();
    for hour in [32, 33, 34] {
        if hour == 33 {
            cached.wars = Wars::new(cached.st.n_countries);
            cold.wars = Wars::new(cold.st.n_countries);
        }
        if hour == 34 {
            cached.wars.declare(0, 1);
            cold.wars.declare(0, 1);
        }
        cold.naval.naval_search_stats_cache = Default::default();
        tick_naval_search(&mut cached, hour);
        tick_naval_search(&mut cold, hour);
        assert_eq!(cached.naval.search_runtime, cold.naval.search_runtime);
        assert_eq!(aoww_core::sim::world_day::checksum(&cached), aoww_core::sim::world_day::checksum(&cold));
    }
}

#[test]
fn cross_hour_stats_strict_slots_upgrades_parent_chain_and_class_are_projected() {
    use aoww_core::naval_ship_catalog::{HullDef, ModuleDef, NavalUpgradeDef, ShipClass, SlotDef};
    let (mut w, id) = fixture();
    let mut ship = w.naval.runtime.ship(ShipId(id)).unwrap().clone();
    ship.variant = Some((w.st.tags[0].clone(), "strict cache".into()));
    let mut cache = NavalSearchStatsCache::default();
    let cat = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    cat.hulls.insert(
        "cache_parent".into(),
        HullDef { name: "cache_parent".into(), stats: BTreeMap::from([("evasion".into(), 0.5)]), ..Default::default() },
    );
    let hull = cat.hulls.get_mut(&ship.hull).unwrap();
    hull.parent = Some("cache_parent".into());
    hull.slots = Some(BTreeMap::from([("slot".into(), SlotDef { categories: vec!["gun".into()], required: true, ..Default::default() })]));
    hull.upgrades = vec!["cache_upgrade".into()];
    cat.modules.insert(
        "cache_gun".into(),
        ModuleDef { category: Some("gun".into()), add_stats: BTreeMap::from([("lg_attack".into(), 2.0)]), ..Default::default() },
    );
    cat.upgrades.insert(
        "cache_upgrade".into(),
        NavalUpgradeDef { max_level: 2, deltas: BTreeMap::from([("lg_attack".into(), 0.1)]), ..Default::default() },
    );
    cat.classes.insert(ship.class.clone(), ShipClass { name: ship.class.clone(), hit_profile_mult: 1.25, ..Default::default() });
    w.naval.designs[0].push(aoww_core::sim::naval_construction::NavalDesign {
        hull: ship.hull.clone(),
        name: "strict cache".into(),
        modules: BTreeMap::from([("slot".into(), "cache_gun".into())]),
        upgrades: BTreeMap::from([("cache_upgrade".into(), 1)]),
        ..Default::default()
    });
    macro_rules! compare {
        () => {
            assert_ship(&cache.ship(&w, &ship, 0, None).unwrap(), &uncached(&w, &ship, None).unwrap())
        };
    }
    compare!();
    compare!();
    let before = cache.counts.base_misses;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut("cache_parent").unwrap().stats.insert("evasion".into(), 0.7);
    compare!();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .upgrades
        .get_mut("cache_upgrade")
        .unwrap()
        .deltas
        .insert("lg_attack".into(), 0.2);
    compare!();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).classes.get_mut(&ship.class).unwrap().hit_profile_mult = 0.75;
    compare!();
    assert_eq!(cache.counts.base_misses, before + 3);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).upgrades.get_mut("cache_upgrade").unwrap().max_level = 0;
    assert_refused(cache.ship(&w, &ship, 0, None), uncached(&w, &ship, None));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).upgrades.get_mut("cache_upgrade").unwrap().max_level = 2;
    compare!();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .hulls
        .get_mut(&ship.hull)
        .unwrap()
        .slots
        .as_mut()
        .unwrap()
        .get_mut("slot")
        .unwrap()
        .categories = vec!["torpedo".into()];
    assert_refused(cache.ship(&w, &ship, 0, None), uncached(&w, &ship, None));
}
#[test]
fn cross_hour_stats_new_preferred_family_variant_and_exact_key_are_reselected() {
    use aoww_core::naval_ship_catalog::{HullDef, ModuleDef, NamedVariant};
    let (mut w, id) = fixture();
    let mut cache = NavalSearchStatsCache::default();
    let mut ship = w.naval.runtime.ship(ShipId(id)).unwrap().clone();
    let tag = w.st.tags[0].clone();
    ship.variant = Some((tag.clone(), "family cache".into()));
    let cat = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    cat.hulls.insert("cache_family".into(), HullDef { name: "cache_family".into(), ..Default::default() });
    cat.hulls.get_mut(&ship.hull).unwrap().parent = Some("cache_family".into());
    cat.hulls
        .insert("cache_sister".into(), HullDef { name: "cache_sister".into(), parent: Some("cache_family".into()), ..Default::default() });
    cat.modules.insert("family_gun".into(), ModuleDef { add_stats: BTreeMap::from([("lg_attack".into(), 3.0)]), ..Default::default() });
    let named = NamedVariant {
        owner: tag.clone(),
        hull: "cache_sister".into(),
        name: "family cache".into(),
        modules: BTreeMap::from([("gun".into(), "family_gun".into())]),
        ..Default::default()
    };
    cat.variants.insert((tag.clone(), "cache_sister".into(), "family cache".into()), vec![named]);
    assert_ship(&cache.ship(&w, &ship, 0, None).unwrap(), &uncached(&w, &ship, None).unwrap());
    let exact = NamedVariant { owner: tag.clone(), hull: ship.hull.clone(), name: "family cache".into(), ..Default::default() };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .variants
        .insert((tag, ship.hull.clone(), "family cache".into()), vec![exact]);
    assert_ship(&cache.ship(&w, &ship, 0, None).unwrap(), &uncached(&w, &ship, None).unwrap());
    assert_eq!(cache.counts.base_misses, 2);
}

// Deliberately component-level: the extra registered hulls do not update every
// aggregate World ledger, so this witness does not claim save validity.
#[test]
fn search_tick_fuel_accessor_preserves_combat_bits_and_component_branches() {
    use aoww_core::naval_ship_runtime::{ShipDraft, TransferPlan, TransferStep};
    let (mut w, id) = fixture();
    let original = w.naval.runtime.ship(ShipId(id)).unwrap().clone();
    let register = |w: &mut World, fleet| {
        w.naval
            .runtime
            .register(ShipDraft {
                owner: original.owner,
                class: original.class.clone(),
                role: original.role,
                hull: original.hull.clone(),
                variant: original.variant.clone(),
                name: "fuel memo component".into(),
                fleet,
                home_port: original.home_port,
                hp: original.hp,
                hp_max: original.hp_max,
                experience: original.experience,
                pride: false,
            })
            .unwrap()
            .0
    };
    let mixed = register(&mut w, original.fleet);
    let detached = register(&mut w, None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .hulls
        .get_mut(&original.hull)
        .unwrap()
        .stats
        .insert("fuel_consumption".into(), 2.0);
    w.naval.equipment_snapshots.entry(mixed).or_default().equipment_bonus.insert("fuel_consumption".into(), -1.0);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 24);
    for b in &mut w.logistics.unit_fuel_buffers {
        b.stored_micro = b.capacity_micro;
    }
    assert!(w.logistics.unit_fuel_buffers.iter().any(|b| b.stored_micro > 0));
    assert_eq!(naval_ship_fuel_ratio(&w, naval_air_rules(), id), Some(1000));
    assert_eq!(naval_ship_fuel_ratio(&w, naval_air_rules(), mixed), Some(1000));
    assert_eq!(naval_ship_fuel_ratio(&w, naval_air_rules(), detached), Some(0), "preparation creates an empty detached tank");
    let mut detached_fuel = NavalFuelRatioMemo::new(naval_air_rules());
    assert_eq!(detached_fuel.ship(&w, naval_air_rules(), detached), Some(0));
    w.logistics.repair_ship_fuel.retain(|b| b.ship != detached);
    assert_eq!(naval_ship_fuel_ratio(&w, naval_air_rules(), detached), None);
    assert_eq!(detached_fuel.ship(&w, naval_air_rules(), detached), None, "detached results are never fleet-memoized");
    let mut cache = NavalSearchStatsCache::default();
    for stage in 0..6 {
        match stage {
            1 => {
                for b in &mut w.logistics.unit_fuel_buffers {
                    b.stored_micro = 0;
                }
                assert_eq!(naval_ship_fuel_ratio(&w, naval_air_rules(), id), Some(0));
            }
            2 => {
                Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
                    .hulls
                    .get_mut(&original.hull)
                    .unwrap()
                    .stats
                    .insert("fuel_consumption".into(), 0.0);
            }
            3 => {
                Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
                    .hulls
                    .get_mut(&original.hull)
                    .unwrap()
                    .stats
                    .insert("fuel_consumption".into(), 3.0);
                w.naval.equipment_snapshots.entry(id).or_default().equipment_bonus.insert("fuel_consumption".into(), -1.0);
            }
            4 => {
                w.naval
                    .runtime
                    .apply_transfer(&TransferPlan { owner: original.owner, steps: vec![TransferStep::ToReserve { ship: ShipId(id) }] })
                    .unwrap();
            }
            5 => {
                w.naval.equipment_snapshots.clear();
                w.naval.fleets.clear();
                assert_eq!(naval_ship_fuel_ratio(&w, naval_air_rules(), mixed), None);
            }
            _ => {}
        }
        // Each invocation starts cold for fleet ratios, even with warm templates.
        let mut fuel = NavalFuelRatioMemo::new(naval_air_rules());
        for ship in [mixed, id, detached, mixed, id] {
            let s = w.naval.runtime.ship(ShipId(ship)).unwrap();
            let expected = uncached(&w, s, None);
            let actual = cache.ship_with_fuel(&w, s, 0, None, |w, id| fuel.ship(w, naval_air_rules(), id));
            assert_result(actual, expected);
        }
    }
    let s = w.naval.runtime.ship(ShipId(mixed)).unwrap().clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.remove(&s.hull);
    let mut queried = false;
    assert!(
        cache
            .ship_with_fuel(&w, &s, 0, None, |_, _| {
                queried = true;
                None
            })
            .is_err()
    );
    assert!(!queried, "a refused design must not eagerly query fuel");
}
