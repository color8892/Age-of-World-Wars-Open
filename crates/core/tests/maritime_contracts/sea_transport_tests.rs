//! Synthetic political passage, funded overseas supply and save conservation.
use aoww_core::pdx::Script;
use aoww_core::sea_passage::Passage;
use aoww_core::sim::CountryId;
use aoww_core::sim::Division;
use aoww_core::sim::Fleet;
use aoww_core::sim::GlobalFlag;
use aoww_core::sim::NavalMission;
use aoww_core::sim::RAIL_LAND;
use aoww_core::sim::RAIL_NAVAL;
use aoww_core::sim::RAIL_NONE;
use aoww_core::sim::Sailing;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::naval_invasion::SeaShipment;
use aoww_core::sim::supply_disruption_throughput_factor;
use aoww_core::testkit::scenarios::convoy_route;
use aoww_core::testkit::scenarios::convoy_route_open;
use aoww_core::testkit::scenarios::invasion_sea_control;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::rail_capacity_to_hubs;
use aoww_core::testkit::scenarios::sea_edge_allowed;
use aoww_core::testkit::scenarios::sea_supply_deliveries;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::testkit::scenarios::supply_seeds;
use aoww_sim_land::combat::supply_need;
use aoww_sim_naval_air::sea_supply::sea_supply_convoys;

fn fixture() -> (World, u16, u16) {
    let (mut w, data) = aoww_core::testkit::coastal_world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    w.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.capital[ger as usize] = aoww_types::ProvinceId(1);
    w.pools.convoys[ger as usize] = 2;
    w.equipment.train_stockpiles[ger as usize] = 10000;
    w.buildings.local_supply.fill(0);
    w.naval.fleet_registry.fleets.clear();
    w.pools.fuel.fill(10000);
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.num_sea_zones = 2;
    st.prov_sea_zone.fill(0);
    st.sea_zone_air_zone = vec![0, 0];
    for p in 79..st.prov_sea_zone.len() {
        st.prov_sea_zone[p] = 1;
    }
    st.naval_bases.fill(0);
    st.naval_base_provinces = vec![61, 62, 63];
    for p in [61, 62, 63] {
        st.naval_bases[p] = 1;
    }
    let d = std::sync::Arc::make_mut(&mut st.defines);
    d.supply_base_mult = 0.0;
    d.capital_supply_base = 20.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.naval_base_flow = 5.0;
    d.naval_flow_per_level = 3.0;
    d.supply_convoy_factor = 0.25;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61], 1));
    (w, ger, pol)
}
fn total(w: &World) -> u32 {
    sea_supply_deliveries(w).iter().map(|x| x.2).sum()
}
fn passage(w: &mut World, a: u32, b: u32, body: &str) {
    let (block, warnings) = aoww_core::pdx::parse(body);
    assert!(warnings.is_empty());
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    std::sync::Arc::get_mut(&mut st.map)
        .unwrap()
        .sea_passages
        .insert((a.min(b), a.max(b)), Passage { name: "test".into(), rule: Some(Script::from_block(&block, &Default::default())) });
}
const POLICY: &str = "required_provinces = { 1 } friend = { army = yes trade = yes } neutral = { army = yes trade = yes } enemy = { army = no trade = no } contested = { army = no trade = no }";

#[test]
fn supply_requires_connected_source_and_shares_port_and_convoys() {
    let (mut w, ger, _) = fixture();
    prepare_sea_supply(&mut w);
    assert_eq!(w.naval.sea_supply_shipments.len(), 2);
    assert_eq!(total(&w), 800);
    assert!(w.naval.sea_supply_shipments.iter().all(|s| s.capacity100 == 400 && s.convoys == 1));
    assert_eq!(aoww_core::sim::naval_invasion::free_convoys(&w, CountryId(ger)), 0);
    w.pools.convoys[ger as usize] = 1;
    w.day += 1;
    prepare_sea_supply(&mut w);
    assert_eq!(total(&w), 400);
    assert_eq!(sea_supply_convoys(&w, CountryId(ger)), 1);
    w.pools.convoys[ger as usize] = 0;
    w.day += 1;
    prepare_sea_supply(&mut w);
    assert_eq!(total(&w), 0);
    w.pools.convoys[ger as usize] = 100;
    w.logistics.railway_conversion_cooldown[37] = 5;
    w.day += 1;
    prepare_sea_supply(&mut w);
    assert_eq!(total(&w), 0, "hulls cannot manufacture a source");
    w.logistics.railway_conversion_cooldown[37] = 0;
    w.day += 1;
    prepare_sea_supply(&mut w);
    assert_eq!(total(&w), 800);
}

#[test]
fn raid_loss_is_same_day_and_idle_hulls_cannot_refill_supply() {
    let (mut w, ger, _) = fixture();
    prepare_sea_supply(&mut w);
    w.pools.convoys[ger as usize] += 100;
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 1, Some(0)), 1);
    assert_eq!(total(&w), 400);
    let book = w.naval.sea_supply_shipments.clone();
    prepare_sea_supply(&mut w);
    assert_eq!(w.naval.sea_supply_shipments, book);
    assert_eq!(total(&w), 400);
    assert_eq!(sink_convoys(&mut w, CountryId(ger), 100, Some(1)), 0, "untraversed zone leaves stock idle");
    w.day += 1;
    prepare_sea_supply(&mut w);
    assert_eq!(total(&w), 800);
}

#[test]
fn supply_revalidates_source_control_rail_and_blockade_then_recovers() {
    let (mut w, ger, pol) = fixture();
    prepare_sea_supply(&mut w);
    w.controller[37] = aoww_types::CountryId(pol);
    rail_capacity_to_hubs(&mut w);
    assert_eq!(total(&w), 0);
    w.controller[37] = aoww_types::CountryId(ger);
    rail_capacity_to_hubs(&mut w);
    assert_eq!(total(&w), 800);
    w.wars.declare(ger, pol);
    w.naval.fleet_registry.fleets.push(Fleet {
        owner: pol,
        base_prov: 67,
        target_zone: Some(0),
        mission: NavalMission::StrikeForce,
        screens: 10,
        ..Default::default()
    });
    assert_eq!(total(&w), 0);
    w.naval.fleet_registry.fleets[0].mission = NavalMission::Hold;
    assert_eq!(total(&w), 800);
    w.capital[ger as usize] = aoww_types::ProvinceId(u32::MAX);
    assert_eq!(total(&w), 0);
}

#[test]
fn port_disruption_is_applied_once_and_loss_reaches_supply_seeds() {
    let (mut w, _, _) = fixture();
    // Eliminate destination competition: one source can fund all 8 supply points.
    std::sync::Arc::get_mut(&mut w.st).unwrap().naval_bases[63] = 0;
    w.logistics.supply_disruption[62] = 5000;
    let factor = supply_disruption_throughput_factor(5000);
    prepare_sea_supply(&mut w);
    rail_capacity_to_hubs(&mut w);
    let delivery = total(&w) as i32;
    assert_eq!(delivery, (800.0 * factor).round() as i32);
    let seed = supply_seeds(&w).into_iter().find(|x| x.0 == 62).unwrap().1;
    assert_eq!(seed.cap, delivery, "funded destination already includes disruption");
}

#[test]
fn sea_fed_inland_hub_keeps_its_own_disruption_without_repeating_port_damage() {
    let (mut w, _, _) = fixture();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.naval_bases[63] = 0;
    st.hub[50] = true;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[62, 50], 1));
    w.logistics.supply_disruption[62] = 5000;
    prepare_sea_supply(&mut w);
    rail_capacity_to_hubs(&mut w);
    let delivered = total(&w) as i32;
    assert_eq!(delivered, (800.0 * supply_disruption_throughput_factor(5000)).round() as i32);
    let seed_cap = |w: &World, p| supply_seeds(w).into_iter().find(|x| x.0 == p).unwrap().1.cap;
    assert_eq!(w.logistics.rail_connected[50], RAIL_NAVAL);
    assert_eq!(seed_cap(&w, 62), delivered, "do not repeat the destination port's damage");
    assert_eq!(seed_cap(&w, 50), delivered);
    w.logistics.supply_disruption[50] = 5000;
    rail_capacity_to_hubs(&mut w);
    assert_eq!(total(&w) as i32, delivered, "inland damage does not consume more convoys");
    assert_eq!(seed_cap(&w, 62), delivered);
    assert_eq!(seed_cap(&w, 50), (delivered as f32 * supply_disruption_throughput_factor(5000)).round() as i32);
    assert!(seed_cap(&w, 50) < delivered, "bombing a sea-fed inland hub reduces its supply");
}

#[test]
fn off_rail_domestic_demand_reserves_capital_supply_before_export() {
    let (mut w, ger, _) = fixture();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    std::sync::Arc::make_mut(&mut st.defines).capital_supply_base = 2.0;
    // Both this hub and the capital can reach province 2: reserve only once.
    st.hub[13] = true;
    prepare_sea_supply(&mut w);
    assert_eq!(total(&w), 200);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.rail_connected[2], RAIL_NONE);
    assert_eq!(w.buildings.local_supply[2], 0);
    assert!(w.supply[2] > 0, "capital-funded flow reaches this off-rail province");
    for id in 0..2 {
        let unit = Division { id, owner: aoww_types::CountryId(ger), loc: 2, strength: 1000, template_id: u8::MAX, ..Default::default() };
        assert_eq!(supply_need(&w.countries.template_combat, &unit), 100);
        w.divisions.push(unit);
    }
    assert_eq!(total(&w), 0, "new domestic demand invalidates even today's funded exports");
    w.day += 1;
    prepare_sea_supply(&mut w);
    assert!(w.naval.sea_supply_shipments.is_empty(), "domestic demand exhausted the source budget");
    w.buildings.local_supply[2] = 100;
    w.day += 1;
    prepare_sea_supply(&mut w);
    assert_eq!(total(&w), 100, "local supply is subtracted once despite overlapping land hubs");
}

#[test]
fn overseas_supply_does_not_overspend_shared_rail_bottleneck() {
    let (mut w, _, _) = fixture();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.naval_bases[64] = 1;
    st.naval_base_provinces.push(64);
    let d = std::sync::Arc::make_mut(&mut st.defines);
    d.railway_base_flow = 3.0;
    d.railway_flow_per_level = 0.0;
    d.railway_min_flow = 1.0;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[61, 62], 1));
    prepare_sea_supply(&mut w);
    assert_eq!(w.logistics.rail_connected[61], RAIL_LAND);
    assert_eq!(w.logistics.rail_connected[62], RAIL_LAND);
    assert_eq!(total(&w), 300, "two export ports share the capital rail bottleneck");
}

#[test]
fn supply_accounts_for_existing_trade_and_voyage_reservations() {
    let (mut w, ger, pol) = fixture();
    w.pools.convoys[ger as usize] = 4;
    let route = convoy_route(&w, CountryId(ger), &[61], &[62], false).unwrap();
    w.naval.sea_shipments.push(SeaShipment { owner: ger, seller: pol, res: 0, convoys: 1, route });
    w.logistics.transit.sailings.push(Sailing { division: 999, owner: ger, target: 63, arrive_day: 100, convoys: 2 });
    prepare_sea_supply(&mut w);
    assert_eq!(sea_supply_convoys(&w, CountryId(ger)), 1);
    assert_eq!(total(&w), 400);
    assert_eq!(
        sea_supply_convoys(&w, CountryId(ger)) + w.naval.sea_shipments[0].convoys as i64 + w.logistics.transit.sailings[0].convoys as i64,
        4
    );
}

#[test]
fn political_passages_revalidate_enemy_control_and_unknown_rules() {
    let (mut w, ger, pol) = fixture();
    passage(&mut w, 73, 74, POLICY);
    let route = convoy_route(&w, CountryId(ger), &[61], &[62], false).unwrap();
    prepare_sea_supply(&mut w);
    assert_eq!(total(&w), 800);
    w.wars.declare(ger, pol);
    w.controller[1] = aoww_types::CountryId(pol);
    assert!(!convoy_route_open(&w, CountryId(ger), &route, false));
    assert!(convoy_route(&w, CountryId(ger), &[61], &[62], true).is_none());
    assert_eq!(total(&w), 0);
    w.controller[1] = aoww_types::CountryId(ger);
    assert!(convoy_route_open(&w, CountryId(ger), &route, false));
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    std::sync::Arc::get_mut(&mut st.map).unwrap().sea_passages.get_mut(&(73, 74)).unwrap().rule = None;
    assert!(!sea_edge_allowed(&w, CountryId(ger), 73, 74, false));
}

#[test]
fn political_neutral_trigger_is_skipped_after_two_false_overrides() {
    let (mut w, ger, _) = fixture();
    passage(
        &mut w,
        73,
        74,
        &format!("{POLICY} is_enemy = {{ always = no }} is_friend = {{ always = no }} is_neutral = {{ unsupported_policy = yes }}"),
    );
    assert!(sea_edge_allowed(&w, CountryId(ger), 73, 74, true));
    passage(&mut w, 73, 74, &format!("{POLICY} is_disabled = {{ unsupported_policy = yes }}"));
    assert!(!sea_edge_allowed(&w, CountryId(ger), 73, 74, true));
}

#[test]
fn invasion_requires_positive_majority_in_every_zone() {
    let (mut w, ger, pol) = fixture();
    let route = convoy_route(&w, CountryId(ger), &[61], &[67], true).unwrap();
    assert!(!invasion_sea_control(&w, CountryId(ger), &route));
    w.naval.fleet_registry.fleets.push(Fleet {
        owner: ger,
        base_prov: 61,
        target_zone: Some(0),
        mission: NavalMission::StrikeForce,
        screens: 10,
        ..Default::default()
    });
    assert!(!invasion_sea_control(&w, CountryId(ger), &route), "one covered zone cannot cover the other");
    w.naval.fleet_registry.fleets.push(Fleet {
        owner: ger,
        base_prov: 61,
        target_zone: Some(1),
        mission: NavalMission::StrikeForce,
        screens: 10,
        ..Default::default()
    });
    assert!(invasion_sea_control(&w, CountryId(ger), &route));
    w.wars.declare(ger, pol);
    w.naval.fleet_registry.fleets.push(Fleet {
        owner: pol,
        base_prov: 67,
        target_zone: Some(1),
        mission: NavalMission::StrikeForce,
        screens: 10,
        ..Default::default()
    });
    assert!(!invasion_sea_control(&w, CountryId(ger), &route), "equal presence is insufficient");
}

#[test]
fn route_projection_compares_shared_zones_and_rebuilds_after_orders_or_war_change() {
    let (mut w, a, b) = fixture();
    let full = convoy_route(&w, CountryId(a), &[61], &[67], true).unwrap();
    let short = convoy_route(&w, CountryId(a), &[61], &[62], true).unwrap();
    let mut malformed = full.clone();
    malformed.provinces.insert(1, u32::MAX);
    let mut empty = short.clone();
    empty.provinces.truncate(2);
    let verify = |w: &World, c| {
        let mut projected = aoww_core::testkit::scenarios::invasion_control_batch(w, CountryId(c));
        for route in [&full, &short, &malformed, &empty, &short, &full] {
            assert_eq!(projected(route), invasion_sea_control(w, CountryId(c), route));
        }
        assert!(!projected(&malformed));
        assert!(!projected(&empty));
        projected(&full)
    };
    assert!(!verify(&w, a));
    for (id, owner, zone, screens) in [(1, a, 0, 3), (2, a, 1, 4), (3, a, 1, 3), (4, b, 1, 7)] {
        w.naval.fleet_registry.fleets.push(Fleet {
            id,
            owner,
            base_prov: if owner == a { 61 } else { 67 },
            target_zone: Some(zone),
            mission: NavalMission::StrikeForce,
            screens,
            ..Default::default()
        });
    }
    assert!(verify(&w, a));
    w.wars.declare(a, b);
    assert!(!verify(&w, a));
    assert!(!verify(&w, b));
    w.naval.fleet_registry.fleets.last_mut().unwrap().mission = NavalMission::Hold;
    assert!(verify(&w, a));
}

#[test]
fn supply_save_roundtrip_and_future_one_eight_threads_match() {
    let (mut w, _, _) = fixture();
    prepare_sea_supply(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    let path = aoww_core::testkit::TempSave::new("sea-supply");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(w.naval.sea_supply_shipments, loaded.naval.sea_supply_shipments);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    let run = |mut world: World, n| {
        rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap().install(|| {
            for _ in 0..8 {
                aoww_core::sim::world_day::step_day(&mut world);
            }
            aoww_core::sim::world_day::checksum(&world)
        })
    };
    assert_eq!(run(w, 1), run(loaded, 8));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn installed_passages_and_supply_factor_are_resolved_from_legal_data() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let policies = aoww_core::sea_passage::load(&dir).unwrap();
    for (a, b, name) in [(5388, 803, "SUEZ_CANAL"), (8857, 2284, "PANAMA_CANAL"), (2729, 2408, "KIEL_CANAL")] {
        let p = policies.get(&(a.min(b), a.max(b))).unwrap();
        assert_eq!(p.name, name);
        assert!(p.rule.is_some());
    }
    assert_eq!(aoww_core::defines::load(&dir.join("common/defines")).unwrap().supply_convoy_factor, 0.25);
}

#[test]
fn a_country_without_hulls_cannot_reserve_an_allied_export_railway() {
    let (mut w, ger, pol) = fixture();
    w.diplomacy.factions.leader[ger as usize] = Some(ger);
    w.diplomacy.factions.leader[pol as usize] = Some(ger);
    w.controller[2] = aoww_types::CountryId(pol);
    w.controller[62] = aoww_types::CountryId(pol);
    w.controller[64] = aoww_types::CountryId(pol);
    w.capital[pol as usize] = aoww_types::ProvinceId(2);
    w.pools.convoys[ger as usize] = 0;
    w.pools.convoys[pol as usize] = 10;
    w.equipment.train_stockpiles[pol as usize] = 10000;
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.naval_bases[64] = 1;
    st.naval_base_provinces.push(64);
    let d = std::sync::Arc::make_mut(&mut st.defines);
    d.railway_base_flow = 3.0;
    d.railway_flow_per_level = 0.0;
    d.railway_min_flow = 1.0;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[2, 14, 13], 1));
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[49, 50, 62], 1));
    prepare_sea_supply(&mut w);
    assert_eq!(sea_supply_convoys(&w, CountryId(ger)), 0);
    assert_eq!(total(&w), 300);
    assert_eq!(w.naval.sea_supply_shipments.len(), 1);
    assert_eq!(w.naval.sea_supply_shipments[0].owner, pol);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn installed_canal_policies_enforce_control_trade_and_blocked_flags() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let eng = data.tag("ENG").unwrap();
    let canals: Vec<_> = ["SUEZ_CANAL", "KIEL_CANAL", "PANAMA_CANAL"]
        .into_iter()
        .map(|name| {
            let (&edge, passage) = w.st.map.sea_passages.iter().find(|(_, p)| p.name == name).unwrap();
            let required: Vec<usize> = passage
                .rule
                .as_ref()
                .unwrap()
                .get("required_provinces")
                .unwrap()
                .as_block()
                .unwrap()
                .values()
                .map(|p| p.as_str().unwrap().parse().unwrap())
                .collect();
            (name, edge, required)
        })
        .collect();
    w.wars.declare(ger, pol);
    for (name, (a, b), required) in canals {
        for &p in &required {
            w.controller[p] = aoww_types::CountryId(ger);
        }
        assert!(sea_edge_allowed(&w, CountryId(ger), a, b, true), "friendly {name}");
        assert!(sea_edge_allowed(&w, CountryId(ger), a, b, false), "friendly trade {name}");
        for &p in &required {
            w.controller[p] = aoww_types::CountryId(eng);
        }
        assert!(sea_edge_allowed(&w, CountryId(ger), a, b, false), "neutral trade {name}");
        assert_eq!(sea_edge_allowed(&w, CountryId(ger), a, b, true), name == "SUEZ_CANAL", "neutral army {name}");
        for &p in &required {
            w.controller[p] = aoww_types::CountryId(pol);
        }
        assert!(!sea_edge_allowed(&w, CountryId(ger), a, b, true), "enemy {name}");
        assert!(!sea_edge_allowed(&w, CountryId(ger), a, b, false), "enemy trade {name}");
        for &p in &required {
            w.controller[p] = aoww_types::CountryId(ger);
        }
        w.controller[required[0]] = aoww_types::CountryId(pol);
        assert!(!sea_edge_allowed(&w, CountryId(ger), a, b, false), "contested {name}");
        if name == "SUEZ_CANAL" {
            for &p in &required {
                w.controller[p] = aoww_types::CountryId(ger);
            }
            w.script_vars.global_flags.insert("SUEZ_CANAL_BLOCKED".into(), GlobalFlag::default());
            assert!(!sea_edge_allowed(&w, CountryId(ger), a, b, false));
            w.script_vars.global_flags.remove("SUEZ_CANAL_BLOCKED");
            assert!(sea_edge_allowed(&w, CountryId(ger), a, b, false));
        }
    }
}
