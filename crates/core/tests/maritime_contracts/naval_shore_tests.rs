//! Physical shore sources. Native gun percentages/cap are separate from the
//! engine's three-way-war exclusion and observed-cursor allocation policy.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ModuleDef;
use aoww_core::naval_ship_catalog::NamedVariant;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::SlotDef;
use aoww_core::naval_ship_catalog::VariantCondition;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRole;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::naval_ship_runtime::SinkRequest;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::naval_construction;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::naval_shore;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::begin_combat_repair_return;
use aoww_core::testkit::scenarios::fleet_transfer_position;
use aoww_core::testkit::scenarios::naval_country_modifiers;
use aoww_core::testkit::scenarios::set_fleet_hold;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_navy::naval_navigation;
use std::collections::BTreeMap;
use std::sync::Arc;

fn docked() -> (World, u32, [u64; 3], u32, u32) {
    let data = aoww_core::testkit::grid_data(12, 6, &["AAA", "BBB", "CCC"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.repair_returns.clear();
    w.naval.refit_voyages.clear();
    w.naval.transfer_voyages.clear();
    w.naval.fleet_repair_policies.clear();
    w.logistics.repair_ship_fuel.clear();
    w.logistics.unit_fuel_buffers.clear();
    w.naval.fuel_activity.clear();
    w.logistics.unit_fuel_last_hour = None;
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.air.fuel_carry.fill(0);
    w.pools.fuel.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0][2] = 4;
    let base = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let sea = *w.st.map.neighbors(base as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let mut catalog = ShipCatalog::default();
    for (name, kind, heavy, light) in [
        ("shore_capital", "capital_ship", 100.0, 20.0),
        ("shore_screen", "screen_ship", 0.0, 80.0),
        ("shore_sub", "submarine", 100.0, 80.0),
    ] {
        catalog.hulls.insert(
            name.into(),
            HullDef {
                name: name.into(),
                ship_kind: Some(kind.into()),
                stats: BTreeMap::from([
                    ("build_cost_ic".into(), 20.0),
                    ("max_strength".into(), 100.0),
                    ("naval_speed".into(), 10.0),
                    ("fuel_consumption".into(), 10.0),
                    ("hg_attack".into(), heavy),
                    ("lg_attack".into(), light),
                ]),
                default_modules: BTreeMap::from([("gun".into(), "shore_gun1".into())]),
                slots: Some(BTreeMap::from([(
                    "gun".into(),
                    SlotDef { categories: vec!["gun".into()], required: true, ..Default::default() },
                )])),
                ..Default::default()
            },
        );
    }
    for (name, cost) in [("shore_gun1", 1.0), ("shore_gun2", 4.0)] {
        catalog.modules.insert(
            name.into(),
            ModuleDef {
                name: name.into(),
                category: Some("gun".into()),
                add_stats: BTreeMap::from([("build_cost_ic".into(), cost)]),
                ..Default::default()
            },
        );
    }
    let tag = w.st.tags[0].clone();
    catalog.variants.insert(
        (tag.clone(), "shore_capital".into(), "Shore refit".into()),
        vec![NamedVariant {
            owner: tag,
            hull: "shore_capital".into(),
            name: "Shore refit".into(),
            modules: BTreeMap::from([("gun".into(), "shore_gun2".into())]),
            condition: VariantCondition::ALWAYS,
            ..Default::default()
        }],
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases.fill(0);
    st.naval_bases[base as usize] = 2;
    Arc::make_mut(&mut st.map).adj_len_m.fill(1_000);
    w.capital[0] = aoww_types::ProvinceId(base);
    w.pools.fuel[0] = 100_000;
    w.pools.max_fuel[0] = 200_000;
    aoww_core::testkit::scenarios::supply(&mut w);
    let mut ships = Vec::new();
    for (role, hull) in [(ShipRole::Capital, "shore_capital"), (ShipRole::Screen, "shore_screen"), (ShipRole::Submarine, "shore_sub")] {
        let id = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 0,
                class: "shore witness".into(),
                role,
                hull: hull.into(),
                variant: None,
                name: format!("Shore {}", ships.len()),
                fleet: None,
                home_port: Some(base),
                hp: 100.0,
                hp_max: 100.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap()
            .0;
        if role == ShipRole::Submarine {
            w.pools.submarines[0] += 1;
        } else {
            w.pools.ships[0] += 1;
        }
        ships.push(id);
    }
    let ships: [u64; 3] = ships.try_into().unwrap();
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), base, &ships).unwrap();
    let rules = &w.st.defines.supply_routing;
    let (flow, capacity) = (rules.navy_max_fuel_flow_mult, rules.unit_fuel_capacity_hours);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_max_fuel_flow_mult = capacity;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_max_fuel_flow_mult = flow;
    assert!(aoww_core::sim::unit_fuel::ratios::fleet_fuel_ratio(&w, fleet) > 0);
    (w, fleet, ships, base, sea)
}
fn hour(w: &mut World, hour: u64) {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(w, hour);
    advance_naval_navigation(w, hour);
}
fn depart(w: &mut World, fleet: u32, sea: u32, hour_at: u64) {
    let zone = w.st.prov_sea_zone[sea as usize];
    assert_ne!(zone, NONE);
    aoww_core::testkit::diplomacy::apply(
        w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(zone),
        }),
    );
    hour(w, hour_at);
    set_fleet_hold(w, CountryId(0), fleet, true).unwrap();
}
fn fixture() -> (World, u32, [u64; 3], u32, u32) {
    let (mut w, fleet, ships, base, sea) = docked();
    depart(&mut w, fleet, sea, 6);
    let position = fleet_transfer_position(&w, fleet).unwrap();
    assert_eq!(position.province(), Some(sea));
    assert_eq!(position.progress_mm, 0);
    assert_ne!(sea, base);
    (w, fleet, ships, base, sea)
}
fn values(snapshot: &naval_shore::NavalShoreSnapshot) -> Vec<(u64, u16, u32, u32, u32, u32, u64)> {
    snapshot
        .sources
        .iter()
        .map(|s| (s.ship, s.owner, s.fleet, s.province, s.heavy.to_bits(), s.light.to_bits(), s.power.to_bits()))
        .collect()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "actual {a}, expected {b}");
}
fn penalty(w: &World, snapshot: &naval_shore::NavalShoreSnapshot, p: u32, victim: u16, opponents: &[u16]) -> f32 {
    snapshot.penalty(&w.st.map, &w.wars, p, victim, opponents, &w.st.defines.naval_shore)
}
fn path(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "aoww-shore-{label}-{}-{}.aoww",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ))
}

#[test]
fn naval_shore_real_nonbase_hold_uses_surface_guns_and_equipment_country_bonus_once_purely() {
    let (mut w, fleet, ships, base, sea) = fixture();
    w.naval.equipment_snapshots.insert(
        ships[0],
        naval_construction::NavalEquipmentSnapshot {
            equipment_bonus: BTreeMap::from([("hg_attack".into(), 0.5), ("lg_attack".into(), 0.25)]),
            ..Default::default()
        },
    );
    w.countries.country_mods[0].navy_capital_ship_attack_factor = 0.2;
    w.countries.country_mods[0].navy_screen_attack_factor = 0.4;
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let snapshot = aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6);
    assert_eq!(snapshot.sources.iter().map(|s| s.ship).collect::<Vec<_>>(), vec![ships[0], ships[1]]);
    let capital = &snapshot.sources[0];
    assert_eq!((capital.owner, capital.fleet, capital.province), (0, fleet, sea));
    close(capital.heavy as f64, (100.0f32 * 1.5 * 1.2) as f64);
    close(capital.light as f64, (20.0f32 * 1.25 * 1.2) as f64);
    close(capital.power, (100.0 * 1.5 * 1.2 * 0.05 + 20.0 * 1.25 * 1.2 * 0.025) / 100.0);
    close(snapshot.sources[1].light as f64, 80.0 * 1.4);
    assert!(!snapshot.sources.iter().any(|s| s.ship == ships[2]), "submarine guns are not surface bombardment sources");
    assert_eq!(w.naval.runtime.ship(ShipId(ships[0])).unwrap().home_port, Some(base));
    assert_ne!(base, sea);
    assert_eq!(values(&aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6)), values(&snapshot));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    // Anonymous aggregate estimates cannot manufacture extra local gunships.
    w.pools.ships[0] += 1_000;
    assert_eq!(values(&aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6)), values(&snapshot));
    let zone = w.st.prov_sea_zone[sea as usize];
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::NavalInvasionSupport,
            target_zone: Some(zone),
        }),
    );
    assert_eq!(
        values(&aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6)),
        values(&snapshot),
        "the supported invasion mission uses the same physical source, not a second gun budget"
    );
}

#[test]
fn naval_shore_entered_land_to_sea_edge_does_not_invent_next_sea_adjacency() {
    let (mut w, fleet, _, base, sea) = docked();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).adj_len_m.fill(250_000);
    depart(&mut w, fleet, sea, 6);
    let position = fleet_transfer_position(&w, fleet).unwrap();
    assert_eq!(position.province(), Some(base));
    assert!(position.progress_mm > 0);
    assert_eq!(position.route.get(position.leg as usize + 1), Some(&sea));
    assert!(aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6).sources.is_empty());
    let zone = w.st.prov_sea_zone[sea as usize];
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(zone),
        }),
    );
    hour(&mut w, 14);
    set_fleet_hold(&mut w, CountryId(0), fleet, true).unwrap();
    assert_eq!(fleet_transfer_position(&w, fleet).unwrap().province(), Some(sea));
    assert_eq!(aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 14).sources.len(), 2);
}

#[test]
fn naval_shore_requires_real_local_cursor_current_owner_and_available_work_free_hulls() {
    let (w, fleet, ships, base, _) = fixture();
    let runtime = w.naval.fleets[&fleet].0;
    for mode in 0..7 {
        let mut next = w.clone();
        match mode {
            0 => {
                next.naval.navigation_runtime.fleets.retain(|r| r.fleet != runtime);
            }
            1 => {
                let r = next.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime).unwrap();
                r.last_hour = 7;
            }
            2 => {
                let r = next.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime).unwrap();
                r.owner = 1;
            }
            3 => {
                let r = next.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime).unwrap();
                r.route = vec![base];
                r.leg = 0;
                r.progress_mm = 0;
            }
            4 => {
                next.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::Patrol;
            }
            5 | 6 => {
                let r = next.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime).unwrap();
                if mode == 5 {
                    r.progress_mm = u64::MAX;
                } else {
                    r.route.push(u32::MAX);
                }
            }
            _ => unreachable!(),
        }
        assert!(
            aoww_core::sim::naval_shore::naval_shore_snapshot(&next, 6).sources.is_empty(),
            "unproven/foreign/future/docked/non-support cursor mode {mode}"
        );
    }
    let mut busy = w.clone();
    let work = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut busy,
        CountryId(0),
        ships[0],
        "shore_capital",
        Some("Shore refit"),
        1,
    )
    .unwrap();
    assert!(busy.naval.work.iter().any(|w| w.id == work));
    assert!(busy.naval.refit_voyages.contains_key(&ships[0]));
    assert!(
        !aoww_core::sim::naval_shore::naval_shore_snapshot(&busy, 6).sources.iter().any(|s| s.ship == ships[0]),
        "Hold refit temporary fleet is not an available shore gun source"
    );
    let mut repairing = w.clone();
    assert!(begin_combat_repair_return(&mut repairing, ships[1], 6));
    assert!(!aoww_core::sim::naval_shore::naval_shore_snapshot(&repairing, 6).sources.iter().any(|s| s.ship == ships[1]));
    let mut reserve = w;
    aoww_core::sim::naval_ships::transfer_named_ships(&mut reserve, CountryId(0), &[ships[0], ships[1]], None).unwrap();
    assert!(reserve.naval.transfer_voyages.contains_key(&ships[0]));
    assert!(aoww_core::sim::naval_shore::naval_shore_snapshot(&reserve, 6).sources.is_empty());
}

#[test]
fn naval_shore_adjacent_enemy_penalty_is_symmetric_and_rejects_remote_neutral_threeway_sources() {
    let (mut w, _, _, coast, sea) = fixture();
    let snapshot = aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6);
    assert!(w.st.map.neighbors(coast as usize).contains(&sea));
    assert_eq!(penalty(&w, &snapshot, coast, 1, &[0]), 0.0, "peace has no bombardment penalty");
    w.wars.declare(0, 1);
    let forward = penalty(&w, &snapshot, coast, 1, &[0]);
    assert!(forward > 0.0);
    close(forward as f64, 0.075);
    let mut reversed = w.clone();
    reversed.wars.end(0, 1);
    reversed.wars.declare(1, 0);
    close(penalty(&reversed, &snapshot, coast, 1, &[0]) as f64, forward as f64);
    let remote =
        w.st.map.defs.iter().enumerate().find(|(p, d)| d.kind == ProvKind::Land && !w.st.map.neighbors(*p).contains(&sea)).unwrap().0
            as u32;
    assert_eq!(penalty(&w, &snapshot, remote, 1, &[0]), 0.0);
    assert_eq!(penalty(&w, &snapshot, sea, 1, &[0]), 0.0);
    assert_eq!(penalty(&w, &snapshot, coast, 1, &[]), 0.0);
    assert_eq!(penalty(&w, &snapshot, coast, 2, &[0]), 0.0);
    w.wars.declare(0, 2);
    assert_eq!(penalty(&w, &snapshot, coast, 1, &[2]), 0.0, "a navy hostile to both battle sides is excluded by stated engine policy");
}

#[test]
fn naval_shore_unclamped_ship_power_is_summed_then_battle_cap_is_applied_once() {
    let (mut w, _, ships, coast, _) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .hulls
        .get_mut("shore_capital")
        .unwrap()
        .stats
        .insert("hg_attack".into(), 1_000.0);
    let snapshot = aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6);
    let capital = snapshot.sources.iter().find(|s| s.ship == ships[0]).unwrap();
    assert!(capital.power > 0.33, "raw physical source is not clamped before battle aggregation");
    let sum = snapshot.sources.iter().map(|s| s.power).sum::<f64>();
    assert!(sum > capital.power);
    w.wars.declare(0, 1);
    close(penalty(&w, &snapshot, coast, 1, &[0]) as f64, 0.33);
    let mut rules = w.st.defines.naval_shore;
    rules.cap = 0.9;
    close(snapshot.penalty(&w.st.map, &w.wars, coast, 1, &[0], &rules) as f64, sum);
}

#[test]
fn naval_shore_next_hour_rebuild_observes_sink_and_new_bonus_without_mutating_old_snapshot() {
    let (mut w, fleet, ships, coast, _) = fixture();
    w.wars.declare(0, 1);
    let frozen = aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6);
    let old = values(&frozen);
    let before = penalty(&w, &frozen, coast, 1, &[0]);
    w.naval.equipment_snapshots.insert(
        ships[1],
        naval_construction::NavalEquipmentSnapshot { equipment_bonus: BTreeMap::from([("lg_attack".into(), 1.0)]), ..Default::default() },
    );
    let counts = named_counts(&w);
    w.naval.runtime.mark_sunk(&[SinkRequest { ship: ShipId(ships[0]), by: Some(1) }], w.day).unwrap();
    synchronize_naval_counts(&mut w, &counts);
    hour(&mut w, 7);
    let live = aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 7);
    assert_eq!(live.sources.iter().map(|s| s.ship).collect::<Vec<_>>(), vec![ships[1]]);
    close(live.sources[0].light as f64, 160.0);
    assert_eq!(values(&frozen), old);
    close(penalty(&w, &frozen, coast, 1, &[0]) as f64, before as f64);
    assert!(penalty(&w, &live, coast, 1, &[0]) < before);
    assert_eq!(w.naval.runtime.ship(ShipId(ships[1])).unwrap().fleet, w.naval.fleets.get(&fleet).copied());
}

#[test]
fn naval_shore_full_header_restore_rebuilds_identical_sources_and_threaded_day() {
    let (mut w, _, _, coast, _) = fixture();
    w.wars.declare(0, 1);
    let before = values(&aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6));
    let file = path("full");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    let (mut restored, _, _, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut restored, &file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
    assert_eq!(values(&aoww_core::sim::naval_shore::naval_shore_snapshot(&restored, 6)), before);
    close(
        penalty(&w, &aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 6), coast, 1, &[0]) as f64,
        penalty(&restored, &aoww_core::sim::naval_shore::naval_shore_snapshot(&restored, 6), coast, 1, &[0]) as f64,
    );
    let run = |mut next: World, threads| {
        next.day = 1;
        next.event_queue.script_military_hour = None;
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| aoww_core::sim::world_day::step_day(&mut next));
        (
            aoww_core::sim::world_day::checksum(&next),
            aoww_core::testkit::world_bytes(&next),
            values(&aoww_core::sim::naval_shore::naval_shore_snapshot(&next, 48)),
        )
    };
    assert_eq!(run(w, 1), run(restored, 24));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native OOB and ship gun catalog")]
fn native_naval_shore_oob_ship_resolves_actual_guns_and_frozen_bonus_once() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("installed native data is required");
    // This is a native catalog/OOB witness at an explicitly observed, valid
    // native coastal route vertex. It is not a native executable sailing test.
    let selected = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.hp > 0.0 && s.status == aoww_core::naval_ship_runtime::ShipStatus::Available && s.role == ShipRole::Capital)
        .find_map(|ship| {
            let runtime = ship.fleet?;
            let fleet =
                w.naval.fleet_registry.fleets.iter().find(|f| f.owner == ship.owner && w.naval.fleets.get(&f.id) == Some(&runtime))?;
            let sea = *w.st.map.neighbors(fleet.base_prov as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea)?;
            let design = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, ship).ok()?;
            (design.stats.hg_attack > 0.0).then_some((ship.id.0, ship.owner, fleet.id, runtime.0, fleet.base_prov, sea))
        })
        .expect("native OOB has an actual capital gunship based at a coastal port");
    let (ship, owner, fleet, runtime, port, sea) = selected;
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::Hold;
    w.naval.navigation_runtime.fleets.retain(|r| r.fleet != runtime);
    w.naval.navigation_runtime.fleets.push(naval_navigation::FleetNavigation {
        fleet: runtime,
        owner,
        last_hour: 0,
        route: vec![port, sea],
        leg: 1,
        progress_mm: 0,
        destination_zone: None,
    });
    w.naval.navigation_runtime.fleets.sort_by_key(|r| r.fleet);
    let instance = w.naval.runtime.ship(ShipId(ship)).unwrap();
    let design = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, instance).unwrap();
    assert!(design.stats.hg_attack > 0.0);
    let mut expected = aoww_core::naval_ship_combat::CombatShip::from_design(instance, &w.st.naval_catalog, design);
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&ship) {
        expected.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    }
    naval_country_modifiers(&w, &mut expected);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let snapshot = aoww_core::sim::naval_shore::naval_shore_snapshot(&w, 0);
    let actual = snapshot.sources.iter().find(|s| s.ship == ship).expect("actual native capital is admitted at its observed sea vertex");
    assert_eq!((actual.owner, actual.fleet, actual.province), (owner, fleet, sea));
    close(actual.heavy as f64, expected.stats.hg_attack as f64);
    close(actual.light as f64, expected.stats.lg_attack as f64);
    close(actual.power, (expected.stats.hg_attack as f64 * 0.05 + expected.stats.lg_attack as f64 * 0.025) / 100.0);
    assert!(actual.power > 0.0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}

/// The snapshot builds every hull through one per-call live stats index and
/// fuel memo; each source must equal its own unindexed build bit for bit
/// (several hulls of one fleet, one with a fitted equipment bonus).
#[test]
fn naval_shore_indexed_sources_match_each_unindexed_hull_bit_for_bit() {
    let (mut w, _, ships, _, _) = fixture();
    w.naval.equipment_snapshots.insert(
        ships[0],
        naval_construction::NavalEquipmentSnapshot {
            equipment_bonus: BTreeMap::from([("hg_attack".into(), 0.5), ("lg_attack".into(), 0.25)]),
            ..Default::default()
        },
    );
    let snapshot = naval_shore::naval_shore_snapshot(&w, 6);
    assert!(snapshot.sources.len() >= 2, "several hulls of one fleet");
    for source in &snapshot.sources {
        let ship = w.naval.runtime.ship(ShipId(source.ship)).unwrap();
        let design = naval_construction::designs::resolve_naval_service_design(&w, ship).unwrap();
        let mut combat = aoww_core::naval_ship_combat::CombatShip::from_design(ship, &w.st.naval_catalog, design);
        if let Some(equipment) = w.naval.equipment_snapshots.get(&source.ship) {
            combat.stats.apply_equipment_bonus(&equipment.combined_bonus());
        }
        naval_country_modifiers(&w, &mut combat);
        assert_eq!(
            (source.heavy.to_bits(), source.light.to_bits()),
            (combat.stats.hg_attack.to_bits(), combat.stats.lg_attack.to_bits()),
            "ship {}",
            source.ship
        );
    }
}
