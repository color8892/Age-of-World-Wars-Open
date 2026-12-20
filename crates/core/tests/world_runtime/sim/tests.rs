//! Simulation tests. Data-dependent cases are explicitly classified through
//! real-data-tests; local verification executes them with required game data.

use crate::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::test_runtime::hours_batch;
use aoww_core::sim::world_intelligence::OperationRoll;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_coverage;
use aoww_core::testkit::scenarios::direct_state_fort_effectiveness;
use aoww_core::testkit::scenarios::step_air;
fn supply_grace_idle_world(ratio: u16, lack: u16, grace: u16) -> (World, u32) {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let d = w.divisions.iter_mut().find(|d| d.owner == 0).unwrap();
    d.loc = 1;
    d.next = NO_HOP;
    d.order = NO_HOP;
    d.front = aoww_types::CountryId(NONE);
    d.manual = true;
    d.org = FULL;
    d.supply_lack = lack;
    d.supply_grace_left = grace;
    let id = d.id;
    w.supply.fill(10);
    w.logistics.supply_ratio.fill(1000);
    w.logistics.supply_ratio[1] = ratio;
    w.combat.incoming.fill(0);
    (w, id)
}

fn supply_grace_idle_batch(w: &mut World, start: u32, count: u32, threads: usize) {
    let mut ledger = hourly::LandDayLedger {
        manpower: vec![0; w.st.n_countries],
        equipment: vec![[0.0; KINDS]; w.st.n_countries],
        ..Default::default()
    };
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        hours_batch(w, start, count, &mut ledger, &mut air_support_cache::AirSupportCache::default()).unwrap();
    });
}

pub(super) use super::Agency;
pub(super) use super::AirMission;
pub(super) use super::AirWingType;
pub(super) use super::ArmyPlan;
pub(super) use super::Command;
pub(super) use super::CommandError;
pub(super) use super::CountryId;
pub(super) use super::DISRUPTION_SCALE;
pub(super) use super::Division;
pub(super) use super::DivisionKind;
pub(super) use super::DivisionTemplate;
pub(super) use super::EquipmentType;
pub(super) use super::FULL;
pub(super) use super::GlobalFlag;
pub(super) use super::KINDS;
pub(super) use super::LAND_TERRAINS;
pub(super) use super::LineKind;
pub(super) use super::NO_HOP;
pub(super) use super::NO_SLOT;
pub(super) use super::NONE;
pub(super) use super::NavalMission;
pub(super) use super::Operative;
pub(super) use super::PlanKind;
pub(super) use super::ProductionLine;
pub(super) use super::RAIL_LAND;
pub(super) use super::RAIL_NONE;
pub(super) use super::ResearchBonus;
pub(super) use super::RunningOperation;
pub(super) use super::Sailing;
pub(super) use super::TacticalDirective;
pub(super) use super::TensionCause;
pub(super) use super::Training;
pub(super) use super::WarMode;
pub(super) use super::WeatherCondition;
pub(super) use super::World;
pub(super) use super::equipment_designs;
pub(super) use super::equipment_inventory;
pub(super) use super::intel_networks;
pub(super) use super::kit_from_basic;
pub(super) use super::supply_disruption_throughput_factor;
pub(super) use super::template_combat;
pub(super) use super::template_combat_with_mods;
pub(super) use aoww_core::game_data::GameData;
pub(super) use aoww_core::sim::test_runtime as air_support_cache;
pub(super) use aoww_core::sim::test_runtime as hourly;
pub(super) use aoww_core::sim::test_runtime::convoy_raid;
pub(super) use aoww_core::sim::test_runtime::logistics_train_disruption_factor;
pub(super) use aoww_core::sim::test_runtime::move_one;
pub(super) use aoww_core::testkit::scenarios::battle_one;
pub(super) use aoww_data::map::ProvKind;
pub(super) use aoww_save::Bin;
pub(super) use aoww_save::Header;
pub(super) use aoww_sim_land::combat;
pub(super) use aoww_sim_land::combat::BattleView;
pub(super) use aoww_sim_land::combat::CombatOut;
pub(super) use aoww_sim_land::combat::View;
pub(super) use aoww_sim_land::combat::attack_target;
pub(super) use aoww_sim_land::combat::index_divisions;
pub(super) use std::collections::BTreeMap;
pub(super) use std::collections::HashMap;
pub(super) use std::sync::Arc;
include!("direct_state_combat_tests.rs");

use crate::testkit::real_world as world;
use crate::testkit::scenarios::advance_naval_navigation;
use crate::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_ground_support_daylight;
use aoww_core::testkit::scenarios::aircraft_model_stat_for;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::land_air_superiority_modifiers;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::naval_effective_ship_speed;
use aoww_core::testkit::scenarios::sea_edge_allowed;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_naval_air::air_hour_runtime::air_hour_wing_combat_allowed;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;

/// Clears the map of divisions and stages a battle at `p`, at war: one
/// fresh division of `defender` (its template `def_t`) holding it, and
/// three of `attacker` (template `att_t`) attacking it from a neighbour.
fn stage_battle(w: &mut World, p: usize, attacker: u16, defender: u16, att_t: u8, def_t: u8) {
    if !w.wars.at_war(attacker, defender) {
        declare_war(w, CountryId(attacker), CountryId(defender));
    }
    let q = *w
        .st
        .map
        .neighbors(p)
        .iter()
        .find(|&&q| w.controller[q as usize] == attacker && w.st.land[q as usize])
        .expect("attacker borders p");
    let div = |w: &World, id: u32, owner: u16, loc: u32, t: u8, next: u32| Division {
        id,
        owner: aoww_types::CountryId(owner),
        loc,
        strength: FULL,
        org: FULL,
        kind: w.training_state.templates[owner as usize][t as usize].kind,
        template_id: t,
        next,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        leader_attack: 0,
        leader_defense: 0,
        ..Default::default()
    };
    // Worn down, so the attack exceeds its defence and every modifier shows.
    let mut divs = vec![Division { strength: FULL / 3, ..div(w, 90_000, defender, p as u32, def_t, NO_HOP) }];
    for k in 0..3 {
        divs.push(div(w, 90_001 + k, attacker, q, att_t, p as u32));
    }
    w.divisions = divs;
}

/// Runs `f` with a plain view of `w`: full supply, clear weather, no
/// forts, planes, ships or entrenchment.
fn with_view<R>(w: &World, f: impl FnOnce(&View) -> R) -> R {
    let n = w.st.map.num_provinces();
    let nc = w.st.n_countries;
    let (zero_n, zero_u8, zero_c) = (vec![0i32; n], vec![0u8; n], vec![0i32; nc]);
    let weather = vec![WeatherCondition::Clear; n];
    let view = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &zero_n,
        soft_attack: &w.research.tech_soft_attack,
        defense: &w.research.tech_defense,

        cas: &zero_c,

        weather: &weather,
        land_forts: &zero_u8,
        coastal_forts: &zero_u8,
        prov_entrench: &zero_u8,
        zone_air_superiority: &[],
        air_wings: &[],
    };
    f(&view)
}

/// One battle hour at `p` under `view`: the outcome, and the organisation
/// damage (millionths of FULL, summed) taken by the defenders and by the
/// attackers.
fn battle_hour(w: &World, view: &View, p: usize) -> (CombatOut, i64, i64) {
    battle_hour_with_fuel_ratios(w, view, p, &[])
}

use aoww_core::testkit::combat_fixture::seed_land_damage_template_combat;

fn battle_hour_with_fuel_ratios(w: &World, view: &View, p: usize, unit_fuel: &[(u32, u16)]) -> (CombatOut, i64, i64) {
    let (out, def_org, att_org, _, _) = battle_hour_damage_with_fuel_ratios(w, view, p, unit_fuel);
    (out, def_org, att_org)
}

/// Actual battle accumulators: defending/attacking ORG, then STR.
fn battle_hour_damage_with_fuel_ratios(w: &World, view: &View, p: usize, unit_fuel: &[(u32, u16)]) -> (CombatOut, i64, i64, i64, i64) {
    let air_superiority_modifiers = land_air_superiority_modifiers(w);
    let fort_effectiveness = direct_state_fort_effectiveness(w);
    let aircraft_support: BTreeMap<_, _> = (0..w.st.n_countries as u16)
        .map(|owner| {
            let (planes, attack) = aircraft_ground_support_daylight(w, CountryId(owner), p);
            ((p as u32, owner), (planes, attack, 0.0))
        })
        .collect();
    let n = w.st.map.num_provinces();
    let mut start = vec![0u32; n + 1];
    let mut list = vec![0u32; w.divisions.len()];
    let mut fill = vec![0u32; n + 1];
    index_divisions(&w.divisions, &mut start, &mut list, &mut fill);
    let mut dmg_org = vec![0i32; w.divisions.len()];
    let mut dmg_str = vec![0i32; w.divisions.len()];
    let ratios: Vec<_> = w.divisions.iter().map(|d| unit_fuel.iter().find(|r| r.0 == d.id).map(|r| r.1)).collect();
    let out = {
        let bt = BattleView {
            peace_credit: None,
            intel_credit: None,
            targeted_combat: &[],
            extras: combat::CombatExtras {
                fort_effectiveness: &fort_effectiveness,
                air_superiority_modifiers: &air_superiority_modifiers,
                unit_fuel: &ratios,
                aircraft_support: w.event_queue.script_military_hour.map(|_| &aircraft_support),
                ..Default::default()
            },
            active_ciphers: &[],
            paradrops: &[],
            day: 0,
            landings: &[],
            hour: w.event_queue.script_military_hour.unwrap_or(0) as u32 % 24,
            divisions: &w.divisions,
            div_start: &start,
            div_list: &list,
            tc: &w.countries.template_combat,
            named_combat: &aoww_core::sim::test_runtime::named_division_combat(w),
            orders: &w.combat.order_fields,
            dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut dmg_org),
            dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut dmg_str),
            reserve: None,
        };
        battle_one(view, &bt, p, 0)
    };
    let (mut def, mut att, mut def_str, mut att_str) = (0i64, 0i64, 0i64, 0i64);
    for (i, d) in w.divisions.iter().enumerate() {
        if d.loc as usize == p {
            def += dmg_org[i] as i64;
            def_str += dmg_str[i] as i64;
        } else {
            att += dmg_org[i] as i64;
            att_str += dmg_str[i] as i64;
        }
    }
    (out, def, att, def_str, att_str)
}

/// Give a real-data battle a mature CAS wing that actually reaches the target,
/// then evaluate its fuel and regional weather through the daily air path.
fn assessed_cas_battle_world(w: &World, p: usize, owner: u16, count: u32, weather: &[WeatherCondition], fuel: &[i64]) -> World {
    let mut out = w.clone();
    let zone = w.st.prov_air_zone[p];
    // Fit an actual ground-attack model and assign exactly this physical wing.
    // Installed BBA uses modular aircraft; the legacy branch retains its
    // native CAS equipment rather than making this general test require BBA.
    out.research.researched[owner as usize].fill(true);
    out.air.experience[owner as usize] = 100_000;
    let model = if out.st.installed_dlcs.contains("By Blood Alone") {
        crate::sim::aircraft_designs::create_aircraft_design(
            &mut out,
            CountryId(owner),
            "small_plane_airframe_1",
            "CAS assessment fixture",
            &BTreeMap::from([("fixed_main_weapon_slot".into(), "bomb_locks".into())]),
        )
        .unwrap()
        .0
    } else {
        // Research also contains designer-era aliases. Their bare airframes
        // have no payload, so select an actually unlocked fixed native CAS
        // whose resolved definition already supplies ground attack.
        let equipment = out
            .st
            .tech
            .techs
            .iter()
            .enumerate()
            .filter(|(i, _)| out.research.researched[owner as usize].get(*i).copied().unwrap_or(false))
            .flat_map(|(_, tech)| tech.enables.iter())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|equipment| out.st.equipment.kind_of(equipment) == Some(EquipmentType::Cas))
            .filter_map(|equipment| {
                let plan = out.st.equipment.resolve_design(equipment, None, &Default::default(), &Default::default()).ok()?;
                let payload = plan.stats.get("air_ground_attack").copied()?;
                (payload.is_finite() && payload > 0.0).then_some((equipment, payload))
            })
            .max_by(|(a, pa), (b, pb)| pa.total_cmp(pb).then_with(|| a.cmp(b)))
            .map(|(equipment, _)| equipment.clone())
            .expect("installed researched native CAS with ground attack");
        grant_equipment_design(
            &mut out,
            CountryId(owner),
            equipment_designs::EquipmentDesign {
                name: "CAS assessment fixture".into(),
                plan: crate::equipment::DesignPlan { equipment, ..Default::default() },
                ..Default::default()
            },
            &Default::default(),
            &Default::default(),
            0,
        )
        .unwrap()
    };
    assert_eq!(
        crate::sim::equipment_designs::equipment_design(&out, aoww_types::CountryId(owner), model).unwrap().kind,
        Some(EquipmentType::Cas)
    );
    assert!(aircraft_model_stat_for(&out, CountryId(owner), model, AirMission::CloseAirSupport, "air_ground_attack").unwrap() > 0.0);
    let mut wing = new_wing(&mut out, CountryId(owner), 0, AirWingType::CAS, count);
    let base = (0..w.st.states.len())
        .filter(|&s| {
            wing.base_state = s as u16;
            is_air_base_of(&out, s, CountryId(owner)) && aircraft_batch_reaches(&out, &wing, Some(model), p)
        })
        .max_by(|&a, &b| {
            air_zone_coverage(w, AirWingType::CAS, a as u16, zone).total_cmp(&air_zone_coverage(w, AirWingType::CAS, b as u16, zone))
        })
        .expect("battle has an owned CAS base in range");
    wing.base_state = base as u16;
    wing.target_zone = Some(zone);
    out.air.air_service.aircraft_service =
        crate::aircraft_service_runtime::AircraftServiceLedger::restore(crate::aircraft_service_runtime::ServiceSnapshot {
            wings: vec![crate::aircraft_service_runtime::WingEntry {
                wing: wing.id,
                owner,
                role: crate::aircraft_service_runtime::ServiceRole::Cas,
                batches: vec![(Some(model), count)],
            }],
            ..Default::default()
        })
        .unwrap();
    out.air.wings = vec![wing];
    out.pools.cas[owner as usize] = count as i32;
    out.state_grid.weather = weather.to_vec();
    out.pools.fuel = fuel.to_vec();
    crate::testkit::fuel_fixture_airports(&mut out);
    for offset in 0..=8 {
        let hour = out.day as u64 * 24 + offset;
        out.event_queue.script_military_hour = Some(hour);
        air_search_hour(&mut out, hour);
    }
    step_air(&mut out);
    assert!(out.air.wings[0].mission_efficiency > 0, "fixture has effective CAS sorties");
    assert!(air_hour_wing_combat_allowed(&out, out.air.wings[0].id), "fixture has completed its real mission window");
    let support = aircraft_ground_support_daylight(&out, CountryId(owner), p);
    if fuel[owner as usize] > 0 {
        assert!(support.0 > 0.0 && support.1 > 0.0, "actual paid CAS window supplies physical sorties and ground payload");
    }
    out
}

/// Land fuel can be held constant to isolate the already-assessed CAS effect.
fn assessed_cas_battle_damage(w: &World, p: usize, prov_def: &[i32]) -> i64 {
    let view = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def,
        soft_attack: &w.research.tech_soft_attack,
        defense: &w.research.tech_defense,
        cas: &w.pools.cas,
        weather: &w.state_grid.weather,
        land_forts: &w.buildings.land_forts,
        coastal_forts: &w.buildings.coastal_forts,
        prov_entrench: &w.combat.prov_entrench,
        zone_air_superiority: &w.war.zones.air_superiority,
        air_wings: &w.air.wings,
    };
    battle_hour(w, &view, p).1
}

/// A province `hops` steps away from `from` inside `owner`'s land.
fn province_away(w: &World, from: u32, owner: u16, hops: usize) -> u32 {
    let mut dist = vec![usize::MAX; w.controller.len()];
    let mut queue = vec![from];
    dist[from as usize] = 0;
    let mut head = 0;
    while head < queue.len() {
        let p = queue[head] as usize;
        head += 1;
        if dist[p] == hops {
            return p as u32;
        }
        for &q in w.st.map.neighbors(p) {
            if dist[q as usize] == usize::MAX && w.controller[q as usize] == owner && w.st.land[q as usize] {
                dist[q as usize] = dist[p] + 1;
                queue.push(q);
            }
        }
    }
    panic!("no province {hops} hops away");
}

/// The first `naval_range` in a hull file: the base hull's.
fn hull_naval_range(dir: &std::path::Path, file: &str) -> f32 {
    let text = std::fs::read_to_string(dir.join("common/units/equipment").join(file)).unwrap();
    let at = text.find("naval_range").expect("the hull defines a range");
    text[at..].split('=').nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap()
}

/// The `modifier` numbers of level 1 of a stat file for corps commanders, and the cost table.
fn skill_file_value(dir: &std::path::Path, file: &str, key: &str) -> f32 {
    let text = std::fs::read_to_string(dir.join("common/unit_leader").join(file)).unwrap();
    let at = text.find("type = corps_commander").expect("a corps commander level");
    let rest = &text[at..];
    let k = rest.find(key).unwrap_or_else(|| panic!("{key} in {file}"));
    rest[k..].split('=').nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap()
}

// Provision actual boats from installed designs, fund their real buffers and
// advance only the navigation component to its calculated arrival. No world
// days are simulated here; the callers then exercise one 24-hour raid window.
fn actual_convoy_defence_fleets(w: &mut World, specs: &[(u16, u16, NavalMission, u32)]) -> (Vec<u32>, u64) {
    use crate::naval_ship_catalog::ShipRole;
    use crate::naval_ship_runtime::ShipDraft;
    use crate::naval_ship_runtime::ShipStatus;
    for f in &mut w.naval.fleet_registry.fleets {
        f.mission = NavalMission::Hold;
        f.target_zone = None;
    }
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(1_000_000);
    w.supply.fill(1000);
    w.logistics.supply_ratio.fill(1000);
    let reachable = crate::sim::airport_fuel::airport_fuel_reach(w);
    let mut fleets = Vec::new();
    let mut distances = Vec::new();
    for &(owner, zone, mission, count) in specs {
        // This is a convoy-defence component test. Disable ordinary weapon
        // damage, not escort defence or detection, so its separate naval battle
        // cannot change the 24h convoy formula's participating boat count.
        w.countries.country_mods[owner as usize].naval_damage_factor = -1.0;
        let role = if mission == NavalMission::ConvoyRaiding { ShipRole::Submarine } else { ShipRole::Screen };
        let prototype = w
            .naval
            .runtime
            .active_ships()
            .find(|s| {
                s.owner == owner
                    && s.role == role
                    && s.status == ShipStatus::Available
                    && crate::sim::naval_construction::designs::resolve_naval_service_design(w, s).is_ok_and(|d| {
                        let c = crate::naval_ship_combat::CombatShip::from_design(s, &w.st.naval_catalog, d);
                        c.stats.naval_speed > 0.0 && (role == ShipRole::Submarine || c.stats.sub_detection > 0.0)
                    })
            })
            .expect("installed native submarine/detecting destroyer design")
            .clone();
        let targets =
            w.st.prov_sea_zone
                .iter()
                .enumerate()
                .filter(|&(p, &z)| z == zone && w.st.map.defs[p].kind == ProvKind::Sea)
                .map(|(p, _)| p as u32)
                .collect::<Vec<_>>();
        let (port, route) =
            w.st.naval_base_provinces
                .iter()
                .copied()
                .filter(|&p| crate::sim::air_navy::is_port_of(w, p as usize, CountryId(owner)) && reachable[p as usize])
                .filter_map(|p| {
                    crate::sea_route::find_navigation(&w.st.map, p, &targets, |a, b| sea_edge_allowed(w, CountryId(owner), a, b, true))
                        .map(|r| (p, r))
                })
                .min_by_key(|(p, r)| (r.distance_m, *p))
                .expect("owned fuel-connected port and legal sea route");
        let mut ships = Vec::new();
        for i in 0..count {
            let id = w
                .naval
                .runtime
                .register(ShipDraft {
                    owner,
                    class: prototype.class.clone(),
                    role,
                    hull: prototype.hull.clone(),
                    variant: prototype.variant.clone(),
                    name: format!("Convoy fixture {owner}-{zone}-{i}"),
                    fleet: None,
                    home_port: Some(port),
                    hp: prototype.hp_max,
                    hp_max: prototype.hp_max,
                    experience: 0.0,
                    pride: false,
                })
                .unwrap();
            ships.push(id.0);
        }
        if role == ShipRole::Submarine {
            w.pools.submarines[owner as usize] += count as i32;
        } else {
            w.pools.ships[owner as usize] += count as i32;
        }
        let id = crate::sim::naval_ships::create_named_fleet(w, CountryId(owner), port, &ships).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == id).unwrap();
        f.mission = mission;
        f.target_zone = Some(zone);
        fleets.push(id);
        distances.push((port, route.distance_m, ships));
    }
    let departure = w.day as u64 * 24;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(w, departure);
    advance_naval_navigation(w, departure);
    for (_, _, ships) in &distances {
        for &id in ships {
            let s = w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(id)).unwrap();
            let mut combat = crate::naval_ship_combat::CombatShip::from_design(
                s,
                &w.st.naval_catalog,
                crate::sim::naval_construction::designs::resolve_naval_service_design(w, s).unwrap(),
            );
            naval_country_modifiers(w, &mut combat);
            let damage = (1.0 + combat.damage_factor).max(0.0);
            assert_eq!((combat.stats.lg_attack + combat.stats.hg_attack + combat.stats.torpedo_attack) * damage, 0.0);
            assert!(combat.stats.naval_speed > 0.0);
            if s.role == ShipRole::Screen {
                assert!(combat.stats.sub_detection > 0.0);
            }
        }
    }
    let travel = distances
        .iter()
        .map(|(port, distance, ships)| {
            let speed = ships.iter().map(|&s| naval_effective_ship_speed(w, s, *port)).fold(f64::INFINITY, f64::min);
            assert!(speed > 0.0 && speed.is_finite(), "real paid fleet must have a finite positive speed");
            (*distance as f64 / (speed * 1852.0)).ceil() as u64
        })
        .max()
        .unwrap()
        .max(1);
    let arrival = departure + travel;
    w.day = (arrival / 24) as u32;
    advance_naval_navigation(w, arrival);
    for (&id, &(_, zone, _, _)) in fleets.iter().zip(specs) {
        let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == id).unwrap();
        assert_eq!(naval_order_zone(w, f), Some(zone), "navigation really reached its ordered sea zone");
        let runtime = w.naval.fleets[&id];
        let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime.0).unwrap();
        assert_eq!(row.leg as usize + 1, row.route.len(), "actual route is complete");
    }
    // Isolate deterministic contact from its random roll, while still requiring
    // actual detecting ships, physical positions and individual submarine IDs.
    let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_search;
    rules.base = 10_000.0;
    rules.sub_initial_base = 100.0;
    let start = arrival + 1;
    w.day = (start / 24) as u32;
    (fleets, start)
}

// The tests below run on the synthetic world of `crate::testkit`, so they
// need no game install.

/// GER on the synthetic map with every state at full efficiency and one
/// infantry-equipment line of `factories` at `efficiency`.
fn synthetic_producer(factories: u32, efficiency: u16) -> (World, usize) {
    let (mut w, data) = crate::testkit::production_world(WarMode::None);
    let ger = data.tag("GER").unwrap() as usize;
    w.state_grid.state_eff.fill(FULL);
    w.production.production_lines[ger] = if factories == 0 {
        Vec::new()
    } else {
        vec![ProductionLine {
            id: 1,
            equipment_type: EquipmentType::InfantryWeapons,
            factories,
            efficiency,
            progress: 0,
            penalty: 0,
            design_id: 0,
            remaining: None,
        }]
    };
    (w, ger)
}

fn mil_factories(w: &World, c: usize) -> i32 {
    (0..w.st.states.len()).filter(|&i| w.state_owner[i] == c as u16).map(|i| w.buildings.state_mil[i]).sum()
}

/// A closure yielding `Some(day)` when the operation is not blown that day.
fn clean_day_for<'a>(intel: &'a crate::intelligence::IntelData, op: usize, target: u16, owner: u16) -> impl Fn(u32) -> Option<u32> + 'a {
    move |d| {
        (aoww_core::sim::world_intelligence::operation_roll(d, OperationRoll::Risk, op as u16, target, CountryId(owner))
            >= intel.operations[op].risk_chance as f64)
            .then_some(d)
    }
}

/// A scratch path for one save file; tests remove what they write. Under
/// `target/`, which is always writable, unlike the system's temp dir.
fn save_path(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new("target/test_saves");
    let _ = std::fs::create_dir_all(dir);
    dir.join(format!("aoww_{name}_{}.aoww", std::process::id()))
}

/// A researched concrete artillery model costing one tungsten, so a line's
/// resource demand comes from producible equipment (not a resource-only archetype).
fn concrete_artillery(data: &mut GameData, owner: u16) {
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("aoww-trade-artillery-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("equipment.txt"),
        r#"equipments = {
        artillery_equipment = { is_archetype = yes build_cost_ic = 1.0 resources = { tungsten = 1 } }
        artillery_equipment_1 = { archetype = artillery_equipment year = 1936 }
    }"#,
    )
    .unwrap();
    data.equipment = crate::equipment::load(&root).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    data.tech.id_to_index.insert("fixture_trade_artillery".into(), data.tech.techs.len() as u16);
    data.tech.techs.push(crate::tech::Technology {
        id: "fixture_trade_artillery".into(),
        enables: vec!["artillery_equipment_1".into()],
        ..Default::default()
    });
    data.history[owner as usize].technologies.push("fixture_trade_artillery".into());
}

/// `attack_target` for the first attacker of `stage_battle` with the given defence strengths, forts and manual flag.
fn staged_attack_target(w: &mut World, p: usize, q_def: i32, p_def: i32, fort: u8, manual: bool, ratio: i32) -> u32 {
    std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().defines).ai_attack_min_ratio = ratio;
    let n = w.st.map.num_provinces();
    let nc = w.st.n_countries;
    let q = w.divisions[1].loc as usize;
    w.divisions[1].next = NO_HOP;
    w.divisions[1].manual = manual;
    w.divisions[1].front = if manual { aoww_types::CountryId(0) } else { aoww_types::CountryId(NONE) };
    let mut prov_def = vec![0i32; n];
    prov_def[q] = q_def;
    prov_def[p] = p_def;
    let mut forts = vec![0u8; n];
    forts[p] = fort;
    let (zero_u8, zero_c) = (vec![0u8; n], vec![0i32; nc]);
    let weather = vec![WeatherCondition::Clear; n];
    let view = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &prov_def,
        soft_attack: &w.research.tech_soft_attack,
        defense: &w.research.tech_defense,
        cas: &zero_c,
        weather: &weather,
        land_forts: &forts,
        coastal_forts: &zero_u8,
        prov_entrench: &zero_u8,
        zone_air_superiority: &[],
        air_wings: &[],
    };
    let mut start = vec![0u32; n + 1];
    let mut list = vec![0u32; w.divisions.len()];
    let mut fill = vec![0u32; n + 1];
    index_divisions(&w.divisions, &mut start, &mut list, &mut fill);
    let (mut dmg_org, mut dmg_str) = (vec![0i32; w.divisions.len()], vec![0i32; w.divisions.len()]);
    let named = aoww_core::sim::test_runtime::named_division_combat(w);
    let bt = BattleView {
        peace_credit: None,
        intel_credit: None,
        targeted_combat: &[],
        extras: Default::default(),
        active_ciphers: &[],
        paradrops: &[],
        day: 0,
        landings: &[],
        hour: 0,
        divisions: &w.divisions,
        div_start: &start,
        div_list: &list,
        tc: &w.countries.template_combat,
        named_combat: &named,
        orders: &w.combat.order_fields,
        dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut dmg_org),
        dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut dmg_str),
        reserve: None,
    };
    attack_target(&view, &bt, &w.divisions[1], q)
}

#[path = "tests_air_navy.rs"]
mod air_navy;
#[path = "tests_country.rs"]
mod country;
#[path = "tests_economy.rs"]
mod economy;
#[path = "tests_land/mod.rs"]
mod land;
#[path = "tests_occupation.rs"]
mod occupation;
