use super::super::Agency;
use super::super::Arc;
use super::super::Command;
use super::super::CountryId;
use super::super::Division;
use super::super::DivisionTemplate;
use super::super::FULL;
use super::super::GlobalFlag;
use super::super::NO_HOP;
use super::super::NO_SLOT;
use super::super::NONE;
use super::super::Operative;
use super::super::RAIL_LAND;
use super::super::RAIL_NONE;
use super::super::ResearchBonus;
use super::super::RunningOperation;
use super::super::TensionCause;
use super::super::WarMode;
use super::super::WeatherCondition;
use super::super::World;
use super::super::clean_day_for;
use super::super::intel_networks;
use super::super::move_one;
use super::super::save_path;
use super::super::stage_battle;
use super::super::staged_attack_target;
use super::super::world;
use crate::country_ai::Event;
use aoww_core::sim::test_runtime::add_tension;
use aoww_core::sim::test_runtime::declare_script_civil_war;
#[cfg(test)]
use aoww_core::sim::test_runtime::set_ai_legacy;
use aoww_core::testkit::scenarios::rail_capacity_to_hubs;
use aoww_core::testkit::scenarios::tick_railway_conversion_cooldowns;
use aoww_core::testkit::steps::country_collaboration_raw;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::fire_state_control_changed;

/// T10 acceptance: the zones are the game's own strategic regions, not the
/// engine's grid cells, and the real map's numbers come out right.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn zones_are_the_games_strategic_regions() {
    let Some((w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let st = &w.st;
    assert_eq!(st.num_air_zones, data.regions.regions.len(), "one air zone per strategic region");
    assert_eq!(st.num_sea_zones, data.regions.sea_regions.len(), "one sea zone per sea region");
    assert_eq!(st.num_air_zones, 304, "the game ships 304 regions");
    assert_eq!(st.num_sea_zones, 98, "98 of them hold sea");
    // A state's air zone is its capital's region; every province of the
    // state shares it.
    let (s_idx, state) = st.states.iter().enumerate().find(|(_, s)| st.land[s.capital as usize]).unwrap();
    assert_eq!(st.state_air_zone[s_idx], data.regions.of_province[state.capital as usize]);
    for &p in &state.provinces {
        assert_eq!(st.prov_air_zone[p as usize], st.state_air_zone[s_idx], "province {} of the state", p);
    }
    // A sea province's zone is the region it belongs to, and the air zone
    // above that sea zone is the same region (vanilla uses one space).
    let sea = (0..w.controller.len()).find(|&p| st.map.defs[p].kind == crate::map::ProvKind::Sea).unwrap();
    let region = data.regions.of_province[sea] as usize;
    assert!(data.regions.regions[region].has_sea, "a sea province sits in a sea region");
    let zone = st.prov_sea_zone[sea] as usize;
    assert_eq!(st.sea_zone_air_zone[zone] as usize, region, "the air zone above a sea zone is its region");
    // Every zone index in play is inside its table.
    assert!(st.prov_air_zone.iter().all(|&z| (z as usize) < st.num_air_zones || z == u16::MAX));
    assert!(st.prov_sea_zone.iter().all(|&z| (z as usize) < st.num_sea_zones || z == u16::MAX));
    assert!(
        w.air.wings.iter().all(|g| g.target_zone.is_none_or(|z| (z as usize) < st.num_air_zones)),
        "starting wings name real air zones"
    );
    assert!(
        w.naval.fleet_registry.fleets.iter().all(|f| f.target_zone.is_none_or(|z| (z as usize) < st.num_sea_zones)),
        "starting fleets name real sea zones"
    );
}

#[test]
fn day_of_inverts_date_of() {
    for day in [0u32, 1, 364, 365, 366, 800, 1500] {
        assert_eq!(crate::sim::world_day::day_of(crate::sim::world_day::date_of(day)), day);
    }
    assert_eq!(crate::sim::world_day::date_of(crate::sim::world_day::day_of((1937, 3, 5))), (1937, 3, 5));
}

#[test]
fn the_player_adopts_a_grand_doctrine() {
    // The synthetic world has no doctrine data of its own; give it two land
    // doctrines and one naval one, as `common/doctrines` would.
    let (cols, rows) = (12, 6);
    let mut data = crate::testkit::grid_data(cols, rows, &["GER", "POL"], 2, 2);
    for (id, folder) in [("test_land_a", "land"), ("test_land_b", "land"), ("test_naval_a", "naval")] {
        data.doctrine_data.nodes.insert(
            id.into(),
            crate::doctrines::DoctrineNode { id: id.into(), folder: folder.into(), name_key: format!("{id}_NAME"), ..Default::default() },
        );
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(cols, rows, 0)), &data, WarMode::None, 1.0);
    let ger = data.tag("GER").unwrap();
    let before = w.research.doctrines.grand_doctrines[ger as usize].len();
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "test_land_a".into() }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "test_land_a".into() })],
    );
    assert!(w.research.doctrines.grand_doctrines[ger as usize].iter().any(|d| d == "test_land_a"));

    // One doctrine per folder: the second land doctrine replaces the first.
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "test_land_b".into() }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "test_land_b".into() })],
    );
    let held = w.research.doctrines.grand_doctrines[ger as usize].clone();
    assert!(held.iter().any(|d| d == "test_land_b") && !held.iter().any(|d| d == "test_land_a"), "{held:?}");
    assert_eq!(held.len(), before + 1, "the land folder still holds one");

    // Another folder is kept alongside, and unknown ids change nothing.
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "test_naval_a".into() }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "test_naval_a".into() })],
    );
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "not_a_doctrine".into() }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(ger), doctrine: "not_a_doctrine".into() })],
    );
    let held = &w.research.doctrines.grand_doctrines[ger as usize];
    assert!(held.iter().any(|d| d == "test_land_b") && held.iter().any(|d| d == "test_naval_a"));
    assert_eq!(held.len(), before + 2);
}

#[test]
fn tension_changes_are_logged_and_saved() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    assert!(w.statecraft.world_tension.tension_log.is_empty(), "nothing moves the tension on day 0");

    declare_war(&mut w, CountryId(ger), CountryId(pol));
    let last = w.statecraft.world_tension.tension_log.last().expect("declaring war is a tension source").clone();
    assert_eq!(last.cause, TensionCause::DeclareWar);
    assert_eq!((last.a, last.b), (ger, pol));
    assert!(last.delta > 0);
    assert_eq!(
        w.statecraft.world_tension.tension,
        w.statecraft.world_tension.tension_log.iter().map(|e| e.delta).sum::<i32>(),
        "the log adds up to the tension"
    );

    // A script's `add_threat` is logged as well, decreases included.
    let before = w.statecraft.world_tension.tension;
    add_tension(&mut w, -5, TensionCause::Script, pol, NONE);
    assert_eq!(w.statecraft.world_tension.tension, before - 5);
    let last = w.statecraft.world_tension.tension_log.last().unwrap().clone();
    assert_eq!((last.delta, last.cause, last.b), (-5, TensionCause::Script, NONE));

    // The history travels with the save.
    let path = save_path("tension_log");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = crate::testkit::world(WarMode::None);
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.statecraft.world_tension.tension, w.statecraft.world_tension.tension);
    assert_eq!(loaded.statecraft.world_tension.tension_log, w.statecraft.world_tension.tension_log);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_saved_world_loads_back_identical() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.script_vars.global_flags.insert("test_world_flag".into(), GlobalFlag { set_day: 3, expires: Some(30), value: 2.0 });
    w.state_grid.state_demilitarized[0] = true;
    w.occupation.state_compliance[0] = 1_234;
    w.occupation.state_compliance_growth_remainder[0] = 654_321;
    w.state_grid.state_claims[0].push(ger);
    w.occupation.occupation_policies.push((ger, pol, 0));
    if !w.statecraft.missions.mission_activation_seen[ger as usize].is_empty() {
        w.statecraft.missions.mission_activation_seen[ger as usize][0] = true;
        w.statecraft.missions.mission_ever_activated[ger as usize][0] = true;
    }
    w.research.research_bonuses[ger as usize].push(ResearchBonus {
        bonus: 1.0,
        uses: 2,
        technologies: vec!["synthetic_tech".into()],
        categories: vec!["infantry_weapons".into(), "artillery".into()],
    });
    // The division designer's own template fields (`priority`, the
    // foreign-equipment checkbox) the checksum does not cover.
    if let Some(t) = w.training_state.templates[ger as usize].first_mut() {
        t.priority = DivisionTemplate::PRIORITY_HIGH;
        t.foreign_equipment = true;
    }
    // One event of every field layout: two u16s + day, two u16s + u16 + day,
    // and u16 + u32 + u16 + day.
    w.event_queue.events.push(Event::War { attacker: ger, defender: pol, day: 40 });
    w.event_queue.events.push(Event::Guarantee { guarantor: ger, attacker: pol, defender: ger, day: 42 });
    w.event_queue.events.push(Event::CallToArms { caller: pol, ally: ger, enemy: pol, day: 43 });
    w.event_queue.events.push(Event::EventAnswered { country: ger, event: 7, option: 1, day: 44 });
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    let path = save_path("round_trip");
    crate::sim::save_state::save_to(&w, &path).unwrap();

    let (mut loaded, _) = crate::testkit::world(WarMode::None);
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.script_vars.global_flags, w.script_vars.global_flags);
    assert_eq!(loaded.state_grid.state_demilitarized, w.state_grid.state_demilitarized);
    assert_eq!(loaded.occupation.state_compliance, w.occupation.state_compliance);
    assert_eq!(loaded.occupation.state_compliance_growth_remainder, w.occupation.state_compliance_growth_remainder);
    assert_eq!(loaded.state_grid.state_claims, w.state_grid.state_claims);
    assert_eq!(loaded.occupation.default_occupation_law, w.occupation.default_occupation_law);
    assert_eq!(loaded.occupation.occupation_policies, w.occupation.occupation_policies);
    assert_eq!(loaded.statecraft.missions.mission_activation_seen, w.statecraft.missions.mission_activation_seen);
    assert_eq!(loaded.statecraft.missions.mission_ever_activated, w.statecraft.missions.mission_ever_activated);
    assert_eq!(loaded.research.research_bonuses[ger as usize][0].uses, 2);
    assert_eq!(loaded.research.research_bonuses[ger as usize][0].categories, w.research.research_bonuses[ger as usize][0].categories);
    assert_eq!(loaded.training_state.templates, w.training_state.templates, "templates, including the designer's fields");
    assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&loaded), "a loaded world matches the saved one");
    assert_eq!(format!("{:?}", loaded.event_queue.events), format!("{:?}", w.event_queue.events), "events survive the round trip");

    // The fields that only differ after a day of simulation would show up here.
    crate::sim::world_day::step_day(&mut w);
    crate::sim::world_day::step_day(&mut loaded);
    assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&loaded), "and simulates identically from there");
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_damaged_wars_table_is_rejected() {
    let (w, _) = crate::testkit::world(WarMode::None);
    let path = save_path("damaged_wars");
    crate::sim::save_state::save_to(&w, &path).unwrap();

    // The war table is the file's only copy of `n`: `n`, one byte per pair
    // (all false with no wars yet), then the per-country war counts.
    let nc = w.st.n_countries;
    let mut needle = (nc as u32).to_le_bytes().to_vec();
    needle.extend_from_slice(&((nc * nc) as u32).to_le_bytes());
    needle.extend_from_slice(&vec![0u8; nc * nc]);
    needle.extend_from_slice(&(nc as u32).to_le_bytes());
    needle.extend_from_slice(&vec![0u8; nc * 2]);
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.windows(needle.len()).position(|w| w == needle).expect("the war table is in the file");
    bytes[at..at + 4].copy_from_slice(&1000u32.to_le_bytes());
    std::fs::write(&path, crate::save::reseal(bytes)).unwrap();

    let (mut damaged, _) = crate::testkit::world(WarMode::None);
    // Whichever reader check catches the shifted layout first, the file is refused.
    crate::sim::save_state::load_from(&mut damaged, &path).expect_err("a damaged war table must not load");
    std::fs::remove_file(&path).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn home_armies_start_supplied() {
    let Some((mut w, data)) = world(WarMode::Historical) else { return };
    for _ in 0..2 {
        crate::sim::world_day::step_day(&mut w);
    }
    for tag in ["GER", "FRA", "ENG", "SOV", "ITA", "JAP", "USA", "CHI"] {
        let c = data.tag(tag).unwrap();
        let home: Vec<&Division> = w.divisions.iter().filter(|d| d.owner == c && w.st.orig_owner[d.loc as usize] == c).collect();
        let ok = home.iter().filter(|d| d.supply_lack <= 100).count();
        assert!(ok * 100 >= home.len() * 95, "{tag}: only {ok} of {} home divisions are supplied", home.len());
    }
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn supply_thins_out_deep_in_ethiopia() {
    let Some((mut w, data)) = world(WarMode::Historical) else { return };
    let (ita, eth) = (data.tag("ITA").unwrap(), data.tag("ETH").unwrap());
    assert!(w.wars.at_war(ita, eth), "the 1936 history must start the war");
    let home = w.capital[ita as usize].index();
    let inland =
        w.st.map
            .neighbors(w.capital[eth as usize].index())
            .iter()
            .copied()
            .map(|p| p as usize)
            .find(|&p| w.st.land[p] && w.st.orig_owner[p] == eth && !w.st.hub[p])
            .expect("inland province near the Ethiopian capital");
    for _ in 0..40 {
        crate::sim::world_day::try_step_day(&mut w).unwrap();
    }
    // Compare the same detachment on both networks. The campaign AI does not
    // necessarily reach the interior by day 40. Hold the front and weather fixed
    // while the normal hourly shortage calculation runs through supply grace.
    let troops: Vec<_> = w
        .divisions
        .iter()
        .copied()
        .filter(|d| d.owner == ita && d.strength > 0 && w.st.orig_owner[d.loc as usize] == ita)
        .take(12)
        .collect();
    assert_eq!(troops.len(), 12);
    let zeros = vec![0; w.st.map.num_provinces()];
    let weather = vec![WeatherCondition::Clear; zeros.len()];
    let shortage = |p: usize| {
        let mut probe = w.clone();
        probe.controller[p] = CountryId(ita);
        probe.divisions = troops.clone();
        for d in &mut probe.divisions {
            d.loc = aoww_types::cast::to_u32(p);
            d.manual = true;
            d.front = CountryId(NONE);
            d.order = NO_HOP;
            d.order_slot = NO_SLOT;
            d.next = NO_HOP;
            d.supply_lack = 0;
            d.supply_grace_left = w.st.defines.supply_grace;
        }
        aoww_core::testkit::scenarios::supply(&mut probe);
        assert!(probe.logistics.supply_demand[p] > 0);
        for d in &mut probe.divisions {
            for _ in 0..u32::from(w.st.defines.supply_grace) + 24 {
                move_one(
                    &probe.st,
                    &probe.buildings.infra_eff,
                    &probe.controller,
                    &probe.supply,
                    &zeros,
                    &probe.logistics.supply_ratio,
                    &[],
                    &[],
                    &[],
                    &probe.wars,
                    &[],
                    &[],
                    &weather,
                    &probe.training_state.templates,
                    (0, 0),
                    false,
                    d,
                );
            }
            assert_eq!(d.loc as usize, p);
        }
        probe.divisions.iter().map(|d| u64::from(d.supply_lack)).sum::<u64>() / troops.len() as u64
    };
    let (inside, domestic) = (shortage(inland), shortage(home));
    assert!(inside > domestic + 200, "Italians in Ethiopia short {inside}, at home {domestic}");
}

#[test]
fn an_encircled_pocket_runs_out_of_supply() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    // A German province without a hub, surrounded by Polish land.
    let p = (0..w.controller.len())
        .find(|&p| w.controller[p] == ger && w.st.land[p] && !w.st.hub[p] && w.capital[ger as usize] != p as u32)
        .unwrap();
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    for &q in w.st.map.neighbors(p) {
        if w.st.land[q as usize] {
            w.controller[q as usize] = aoww_types::CountryId(pol);
        }
    }
    let mut d = Division {
        id: 77_000,
        owner: aoww_types::CountryId(ger),
        loc: p as u32,
        strength: FULL,
        org: FULL,
        next: NO_HOP,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        ..Default::default()
    };
    w.divisions = vec![d];
    aoww_core::testkit::scenarios::supply(&mut w);
    assert!(w.logistics.supply_ratio[p] < 300, "a pocket keeps only its local supply: ratio {}", w.logistics.supply_ratio[p]);
    let n = w.st.map.num_provinces();
    let (zeros, weather) = (vec![0i32; n], vec![WeatherCondition::Clear; n]);
    let (fighters, fuel) = (vec![0i32; w.st.n_countries], vec![1_000_000i64; w.st.n_countries]);
    for _ in 0..12 {
        move_one(
            &w.st,
            &w.buildings.infra_eff,
            &w.controller,
            &w.supply,
            &zeros,
            &w.logistics.supply_ratio,
            &[],
            &[],
            &[],
            &w.wars,
            &fighters,
            &fuel,
            &weather,
            &w.training_state.templates,
            (0, 0),
            false,
            &mut d,
        );
    }
    assert!(d.supply_lack >= 700, "shortage builds up: {}", d.supply_lack);
    assert!(d.org < FULL / 2, "and its organisation is capped: {}", d.org);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn supply_data_from_installed_game() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let map = crate::map::load(&dir).expect("map load");
    assert!(map.supply_nodes.len() > 700, "expected >700 supply nodes, found {}", map.supply_nodes.len());
    assert!(!map.rail_level.is_empty(), "rail graph should not be empty");
    for &lvl in &map.rail_level {
        assert!((1..=5).contains(&lvl), "rail level {lvl} outside 1..=5");
    }
    let data = crate::game_data::load(&dir).expect("game data load");
    let total_naval_bases: usize = data.states.iter().map(|s| s.naval_bases.len()).sum();
    assert!(total_naval_bases > 100, "expected >100 naval bases in states, found {total_naval_bases}");

    let d = &data.defines;
    assert_eq!(d.railway_base_flow, 10.0);
    assert_eq!(d.railway_flow_per_level, 5.0);
    assert_eq!(d.railway_conversion_cooldown, 10);
    assert_eq!(d.railway_conversion_cooldown_core, 5);
    assert_eq!(d.railway_conversion_cooldown_civilwar, 0);
    assert_eq!(d.max_railway_level, 5);
    assert_eq!(d.capital_supply_base, 5.0);
    assert_eq!(d.node_initial_supply_flow, 2.8);
    assert_eq!(d.naval_base_initial_supply_flow, 3.3);
    assert_eq!(d.combat_supply_lack_attacker_attack, -0.25);

    let (w, _) = crate::testkit::real_world(WarMode::None).expect("real world");
    assert!(!w.st.rail_level.is_empty());
    assert!(w.st.naval_bases.iter().any(|&b| b > 0));
}

#[test]
fn cutting_rail_to_hub_drops_capacity() {
    let (cols, rows) = (6, 4);
    let mut map = crate::testkit::grid_map(cols, rows, 0);
    let cap = 1;
    let mid = 2;
    let hub_p = 3;
    // Level 2 railway: capacity 10 + 5*(2-1) = 15.0
    map.railways = vec![crate::map::Railway { level: 2, provinces: vec![cap, mid, hub_p] }];
    map.supply_nodes = vec![(1, hub_p)];
    let (rail_start, rail_adj, rail_level) = crate::map::build_rail_graph(&map.railways, map.num_provinces());
    map.rail_start = vec![0; map.num_provinces() + 1];
    map.rail_adj.clear();
    map.rail_level.clear();
    let rebuilt = aoww_world_init::geography::rail_graph(&map);
    assert!(!rebuilt.1.is_empty());
    assert_eq!(&rebuilt, &(rail_start.clone(), rail_adj.clone(), rail_level.clone()));
    map.rail_start = rail_start;
    map.rail_adj = rail_adj;
    map.rail_level = rail_level;

    let mut data = crate::testkit::grid_data(cols, rows, &["GER", "POL"], 2, 2);
    // Capital output also caps every node (NSupply); keep the railway the bottleneck.
    data.defines.capital_supply_base = 20.0;
    let mut w = crate::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();

    // GER controls cap, mid, hub_p
    w.controller[cap as usize] = aoww_types::CountryId(ger);
    w.controller[mid as usize] = aoww_types::CountryId(ger);
    w.controller[hub_p as usize] = aoww_types::CountryId(ger);
    w.capital[ger as usize] = aoww_types::ProvinceId(cap);

    rail_capacity_to_hubs(&mut w);
    assert_eq!(w.logistics.hub_supply[hub_p as usize], 15.0, "hub should receive full railway capacity (15.0)");
    assert_eq!(w.logistics.rail_connected[hub_p as usize], RAIL_LAND);

    // Enemy POL captures mid province, cutting the railway
    w.controller[mid as usize] = aoww_types::CountryId(pol);
    rail_capacity_to_hubs(&mut w);
    assert_eq!(w.logistics.hub_supply[hub_p as usize], 0.0, "cut-off hub should receive 0 capacity");
    assert_eq!(w.logistics.rail_connected[hub_p as usize], RAIL_NONE);
}

#[test]
fn captured_railway_uses_core_cooldown_and_survives_save() {
    let (cols, rows) = (6, 4);
    let mut map = crate::testkit::grid_map(cols, rows, 0);
    let (cap, mid, hub_p) = (1, 2, 3);
    map.railways = vec![crate::map::Railway { level: 2, provinces: vec![cap, mid, hub_p] }];
    map.supply_nodes = vec![(1, hub_p)];
    (map.rail_start, map.rail_adj, map.rail_level) = crate::map::build_rail_graph(&map.railways, map.num_provinces());
    let map = Arc::new(map);
    let data = crate::testkit::grid_data(cols, rows, &["GER", "POL"], 2, 2);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let mut w = crate::sim::new_world(map.clone(), &data, WarMode::None, 1.0);
    w.capital[pol as usize] = aoww_types::ProvinceId(cap);
    w.controller[cap as usize] = aoww_types::CountryId(pol);
    w.controller[mid as usize] = aoww_types::CountryId(ger);
    w.controller[hub_p as usize] = aoww_types::CountryId(pol);
    w.logistics.railway_controller_snapshot = w.controller.iter().map(|c| c.raw()).collect();
    w.wars.declare(ger, pol);

    // A province which is a core of its captor uses the shorter vanilla cooldown.
    let state = w.st.state_for_province[mid as usize].index();
    aoww_core::testkit::scenarios::set_state_core(&mut w, state, CountryId(pol), true);
    w.controller[mid as usize] = aoww_types::CountryId(pol);
    tick_railway_conversion_cooldowns(&mut w);
    assert_eq!(w.logistics.railway_conversion_cooldown[mid as usize], w.st.defines.railway_conversion_cooldown_core);
    rail_capacity_to_hubs(&mut w);
    assert_eq!(w.logistics.rail_connected[hub_p as usize], RAIL_NONE, "captured rail is unavailable during conversion");

    let path = save_path("railway_conversion_cooldown");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = crate::sim::new_world(map, &data, WarMode::None, 1.0);
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.logistics.railway_conversion_cooldown[mid as usize], 5);
    assert_eq!(loaded.logistics.railway_controller_snapshot[mid as usize], pol);

    for _ in 0..4 {
        tick_railway_conversion_cooldowns(&mut loaded);
    }
    assert_eq!(loaded.logistics.railway_conversion_cooldown[mid as usize], 1);
    rail_capacity_to_hubs(&mut loaded);
    assert_eq!(loaded.logistics.rail_connected[hub_p as usize], RAIL_NONE);
    tick_railway_conversion_cooldowns(&mut loaded);
    rail_capacity_to_hubs(&mut loaded);
    assert_eq!(loaded.logistics.railway_conversion_cooldown[mid as usize], 0);
    assert_eq!(loaded.logistics.rail_connected[hub_p as usize], RAIL_LAND);

    // A non-core capture uses the longer general cooldown.
    aoww_core::testkit::scenarios::set_state_core(&mut loaded, state, CountryId(ger), false);
    loaded.controller[mid as usize] = aoww_types::CountryId(ger);
    tick_railway_conversion_cooldowns(&mut loaded);
    assert_eq!(loaded.logistics.railway_conversion_cooldown[mid as usize], loaded.st.defines.railway_conversion_cooldown);
}

/// Officer-corps acceptance: candidates belong to their country,
/// appointments pay political power and change the country's modifiers,
/// seats replace one chair each, and everything survives a save.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn advisors_are_scoped_and_appointments_stick() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let ch = &w.people.character_data;
    // Germany's chief is not Poland's option, and vice versa: every
    // candidate must be allowed for the country it is offered to.
    for (owner, other) in [(ger, "GER"), (pol, "POL")] {
        for (s, _, cands) in aoww_core::sim::world_country::advisor_slots(&w, CountryId(owner)) {
            for &(ci, ai) in &cands {
                let c = &ch.characters[ci as usize];
                let a = &c.advisors[ai as usize];
                assert_eq!(a.slot, s);
                if let Some(sc) = &a.allowed {
                    assert_eq!(
                        crate::script::conditions::trigger(&w, sc, owner),
                        Some(true),
                        "{} candidate {} is not allowed",
                        other,
                        c.id
                    );
                }
            }
        }
    }
    // The 1936 start leaves every office empty: Beck is offered, not
    // seated, and Poland never sees a German-only chief.
    let ger_chief = |w: &World| {
        aoww_core::sim::world_country::advisor_slots(w, CountryId(ger)).into_iter().find(|(s, _, _)| *s == "army_chief").unwrap()
    };
    let ludwig = ch.by_id["GER_ludwig_beck"];
    assert_eq!(ger_chief(&w).1, Vec::<u32>::new(), "no one starts appointed");
    assert!(ger_chief(&w).2.iter().any(|&(ci, _)| ci == ludwig), "Beck is a candidate");
    assert!(
        !aoww_core::sim::world_country::advisor_slots(&w, CountryId(pol))
            .into_iter()
            .find(|(s, _, _)| *s == "army_chief")
            .unwrap()
            .2
            .iter()
            .any(|&(ci, _)| ci == ludwig),
        "Beck is not Poland's candidate"
    );

    // Halder needs a focus; without it the appointment is refused and
    // nothing changes.
    let halder = ch.by_id["GER_franz_halder"];
    let halder_advisor = ch.characters[halder as usize].advisors.iter().position(|a| a.slot == "army_chief").unwrap() as u32;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetAdvisor {
            owner: CountryId(ger),
            character: halder,
            advisor: halder_advisor,
            seat: 0,
        })],
    );
    assert_eq!(ger_chief(&w).1, Vec::<u32>::new(), "the focus gate keeps Halder out");
    let tree = w.st.focus_tree[ger as usize].unwrap();
    let focus = w.st.focus.trees[tree].focuses.iter().position(|f| f.id == "GER_instill_auftragstaktik").unwrap();
    w.focus.done[ger as usize].resize(w.st.focus.trees[tree].focuses.len(), false);
    w.focus.done[ger as usize][focus] = true;

    // A direct command must not bypass the country's recruitment list.
    w.politics.political_power[ger as usize] = 100_000;
    w.people.characters[ger as usize].remove("GER_franz_halder");
    let before = w.politics.political_power[ger as usize];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetAdvisor {
            owner: CountryId(ger),
            character: halder,
            advisor: halder_advisor,
            seat: 0,
        })],
    );
    assert_eq!(w.politics.political_power[ger as usize], before);
    assert!(ger_chief(&w).1.is_empty());
    w.people.characters[ger as usize].insert("GER_franz_halder".into());

    // Now the appointment goes through: the trait's +10% army attack is
    // in the country's modifiers, the political power is paid, and
    // Ludwig Beck is out.
    w.politics.political_power[ger as usize] = 100_000;
    let (attack0, pp0) = (w.countries.country_mods[ger as usize].army_attack, w.politics.political_power[ger as usize]);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetAdvisor {
            owner: CountryId(ger),
            character: halder,
            advisor: halder_advisor,
            seat: 0,
        })],
    );
    let chief = ger_chief(&w);
    assert_eq!(chief.1, vec![halder], "the new chief replaces the old");
    assert!(!w.politics.ideas[ger as usize].contains(&"ludwig_beck".to_owned()));
    let mods = &w.st.idea_data.ideas["franz_halder"].modifiers;
    assert_eq!(mods.get("army_attack_factor"), Some(&0.1), "the trait table feeds the advisor's idea");
    assert!((w.countries.country_mods[ger as usize].army_attack - attack0 - 0.1).abs() < 1e-4, "the trait's attack bonus applies");
    assert_eq!(w.politics.political_power[ger as usize], pp0 - 10_000);

    // High command has three chairs: filling them adds holders; a
    // fourth appointment replaces the chair it is given, not the row.
    let hc = aoww_core::sim::world_country::advisor_slots(&w, CountryId(ger)).into_iter().find(|(s, _, _)| *s == "high_command").unwrap();
    let cands = hc.2.clone();
    assert!(cands.len() + hc.1.len() >= 3, "enough high command candidates: {} + {}", cands.len(), hc.1.len());
    let mut take = cands.into_iter();
    while aoww_core::sim::world_country::advisor_slots(&w, CountryId(ger))
        .into_iter()
        .find(|(s, _, _)| *s == "high_command")
        .unwrap()
        .1
        .len()
        < 3
    {
        let Some((ci, ai)) = take.next() else { break };
        let _ = crate::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Country(crate::sim::CountryCommand::SetAdvisor { owner: CountryId(ger), character: ci, advisor: ai, seat: 2 })],
        );
    }
    w.politics.political_power[ger as usize] = 100_000;
    let (fourth, fourth_advisor) = take.next().expect("a fourth high command candidate");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetAdvisor {
            owner: CountryId(ger),
            character: fourth,
            advisor: fourth_advisor,
            seat: 2,
        })],
    );
    let hc = aoww_core::sim::world_country::advisor_slots(&w, CountryId(ger)).into_iter().find(|(s, _, _)| *s == "high_command").unwrap();
    assert_eq!(hc.1.len(), 3, "three chairs stay three");
    assert!(hc.1.contains(&fourth), "the new man holds the chair he was given");

    // The politics panel's three advisor chairs use the same checked
    // appointment command, with the precise character role and price.
    let pa =
        aoww_core::sim::world_country::advisor_slots(&w, CountryId(ger)).into_iter().find(|(s, _, _)| *s == "political_advisor").unwrap();
    assert!(pa.2.len() >= 2, "Germany has political advisor candidates");
    let (first, role) = pa.2[0];
    let political_role = &w.people.character_data.characters[first as usize].advisors[role as usize];
    let (token, cost) = (political_role.token.clone(), political_role.cost);
    w.politics.political_power[ger as usize] = 100_000;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetAdvisor { owner: CountryId(ger), character: first, advisor: role, seat: 0 })],
    );
    assert!(w.politics.ideas[ger as usize].contains(&token));
    assert_eq!(w.politics.political_power[ger as usize], 100_000 - cost * 100);
    let pa =
        aoww_core::sim::world_country::advisor_slots(&w, CountryId(ger)).into_iter().find(|(s, _, _)| *s == "political_advisor").unwrap();
    assert_eq!(pa.1, vec![first]);
    let (second, second_role) = pa.2.iter().copied().find(|&(ci, _)| ci != first).unwrap();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetAdvisor {
            owner: CountryId(ger),
            character: second,
            advisor: second_role,
            seat: 1,
        })],
    );
    assert_eq!(
        aoww_core::sim::world_country::advisor_slots(&w, CountryId(ger))
            .into_iter()
            .find(|(s, _, _)| *s == "political_advisor")
            .unwrap()
            .1
            .len(),
        2
    );

    // It all survives a save.
    let path = save_path("advisors");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.politics.ideas[ger as usize], w.politics.ideas[ger as usize], "the advisors come back");
    assert_eq!(loaded.politics.political_power[ger as usize], w.politics.political_power[ger as usize]);
    assert!((loaded.countries.country_mods[ger as usize].army_attack - w.countries.country_mods[ger as usize].army_attack).abs() < 1e-6);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn collaboration_ciphers_and_the_coordinated_strike() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    // This operation fixture explicitly exercises the enabled native feature.
    Arc::make_mut(&mut w.st).installed_dlcs.insert("La Resistance".into());
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let intel = std::sync::Arc::clone(&w.st.intel_data);
    let run = |w: &mut World, id: &str, n: u8| {
        let op = intel.operation_index[id];
        w.day = (0..4000u32).find_map(clean_day_for(&intel, op, pol, ger)).unwrap();
        let mut a =
            w.people.agency[ger as usize].take().unwrap_or(Agency { created: true, networks: vec![(pol, 100)], ..Default::default() });
        a.operatives = (0..n).map(|slot| Operative { slot, days_left: 0, ready: true, ..Default::default() }).collect();
        a.operations = vec![RunningOperation {
            def: op as u16,
            target: pol,
            days_left: 1,
            operatives: (0..intel.operations[op].operatives).collect(),
        }];
        w.people.agency[ger as usize] = Some(a);
        intel_networks::completed_network_fixture(w, CountryId(ger), pol, &[]);
        aoww_core::testkit::steps::tick_intel(w);
    };
    run(&mut w, "operation_collaboration_government", 3);
    let collaboration = country_collaboration_raw(&w, ger, pol).unwrap();
    assert!([30_000, 45_000].contains(&collaboration), "30 points, 45 on the bonus: {collaboration}");
    run(&mut w, "operation_capture_cipher", 3);
    let broken = w.people.agency[ger as usize].as_ref().unwrap().decryption[0].1;
    assert!(broken == 300 || broken == 500, "{broken}");
    // The strike is refused without a war goal, and declares the war with one.
    let strike = intel.operation_index["operation_coordinated_strike"];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(ger),
            operation: strike,
            target: pol,
            operatives: vec![0, 1],
        })],
    );
    assert!(w.people.agency[ger as usize].as_ref().unwrap().operations.is_empty(), "no war goal, no strike");
    w.statecraft.war_goals.wargoals[ger as usize].push(pol);
    assert!(
        crate::country_ai::diplomacy_war::diplo_status(&w, CountryId(ger), pol) & crate::sim::diplo::CAN_DECLARE != 0,
        "Germany may declare on Poland with a war goal"
    );
    run(&mut w, "operation_coordinated_strike", 3);
    assert!(w.wars.at_war(ger, pol), "the strike opened the war");
    // Collaboration saves.
    let path = save_path("intel_collab");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(country_collaboration_raw(&loaded, ger, pol).unwrap(), country_collaboration_raw(&w, ger, pol).unwrap());
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn an_ai_division_attacks_only_where_the_local_balance_favours_it() {
    // This fixture mutates static data after setup. Keep the library test's cache mode
    // so cached lookups cannot retain weak references to its formerly unique Arc.
    aoww_core::testkit::cache_mode::without_caches(|| {
        let Some((mut w, data)) = world(WarMode::None) else { return };
        let (ger, fra) = (data.tag("GER").unwrap(), data.tag("FRA").unwrap());
        let p = (0..w.st.map.num_provinces())
            .find(|&p| {
                w.controller[p] == fra
                    && w.st.land[p]
                    && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger && w.st.land[q as usize])
            })
            .unwrap();
        stage_battle(&mut w, p, ger, fra, 0, 0);
        // The attack power of the stack that stands next to the target, as the rule counts it.
        let q = w.divisions[1].loc;
        let named = aoww_core::sim::test_runtime::named_division_combat(&w);
        let power: i32 = w
            .divisions
            .iter()
            .filter(|d| d.loc == q && d.strength > 0 && !d.manual && d.owner.raw() == ger)
            .map(|d| aoww_sim_land::combat::div_power(&w.countries.template_combat, &named, d, &w.st.defines).0)
            .sum();
        assert!(power > 100, "the staged stack has attack power: {power}");
        // A defence far below the stack's attack: the AI attacks (terrain and rivers move the
        // estimate by well under this margin).
        assert_eq!(staged_attack_target(&mut w, p, 0, power / 5, 0, false, 1000), p as u32, "a weak defender is attacked");
        // A defence several times the attack: it holds off.
        assert_eq!(staged_attack_target(&mut w, p, 0, power * 3, 0, false, 1000), NO_HOP);
        // A strong fort turns the same numbers against the attacker.
        assert_eq!(staged_attack_target(&mut w, p, 0, power * 9 / 10, 10, false, 1000), NO_HOP, "level 10 forts: not worth it");
        // The stack's own defence strength no longer matters: only its attack does.
        assert_eq!(staged_attack_target(&mut w, p, 1_000_000, power * 3, 0, false, 1000), NO_HOP);
        assert_eq!(staged_attack_target(&mut w, p, 0, power / 5, 0, false, 1000), p as u32);
        // Off (0) the AI always attacks, as before.
        assert_eq!(staged_attack_target(&mut w, p, 0, power * 50, 10, false, 0), p as u32);
        // A player's front-line order is never held back.
        assert_eq!(staged_attack_target(&mut w, p, 0, power * 50, 10, true, 1000), p as u32);
    });
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_country_on_the_old_ai_attacks_as_it_always_did_and_the_flag_is_not_saved() {
    // This fixture mutates static data after setup. Keep the library test's cache mode
    // so cached lookups cannot retain weak references to its formerly unique Arc.
    aoww_core::testkit::cache_mode::without_caches(|| {
        let Some((mut w, data)) = world(WarMode::None) else { return };
        let (ger, fra) = (data.tag("GER").unwrap(), data.tag("FRA").unwrap());
        let p = (0..w.st.map.num_provinces())
            .find(|&p| {
                w.controller[p] == fra
                    && w.st.land[p]
                    && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger && w.st.land[q as usize])
            })
            .unwrap();
        stage_battle(&mut w, p, ger, fra, 0, 0);
        assert_eq!(staged_attack_target(&mut w, p, 1000, 5000, 0, false, 1000), NO_HOP, "the new AI holds off");
        set_ai_legacy(&mut w, &[ger]);
        assert_eq!(staged_attack_target(&mut w, p, 1000, 5000, 0, false, 1000), p as u32, "the old AI attacks anyway");
        set_ai_legacy(&mut w, &[fra]);
        assert_eq!(staged_attack_target(&mut w, p, 1000, 5000, 0, false, 1000), NO_HOP, "only the listed countries are old");
        // Configuration only: the save and the checksum do not carry it.
        let sum = crate::sim::world_day::checksum(&w);
        set_ai_legacy(&mut w, &[ger, fra]);
        assert_eq!(crate::sim::world_day::checksum(&w), sum);
    });
}

#[test]
fn a_civil_war_annexation_fires_the_before_and_end_hooks() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    {
        let st = Arc::make_mut(&mut w.st);
        let events = Arc::make_mut(&mut st.events);
        for id in ["cwe.before", "cwe.end"] {
            events.events.push(crate::events::EventDef {
                id: id.into(),
                news: false,
                state: false,
                leader: false,
                once_marker: String::new(),
                random_tag: None,
                trigger: None,
                mtth: None,
                triggered_only: true,
                fire_only_once: false,
                title: String::new(),
                desc: String::new(),
                picture: None,
                hidden: true,
                immediate: None,
                after: None,
                options: Vec::new(),
            });
        }
        events.insert("cwe.before".into(), 0);
        events.insert("cwe.end".into(), 1);
        let mut actions = Arc::make_mut(&mut st.on_actions).actions.clone();
        for (name, id) in [("on_civil_war_end_before_annexation", "cwe.before"), ("on_civil_war_end", "cwe.end")] {
            let defaults = crate::on_actions::OnActionDef::default();
            let a = crate::on_actions::OnActionDef { events: vec![crate::pdx::ScriptValue::Scalar(id.into())], ..defaults };
            actions.insert(name.into(), a);
        }
        Arc::make_mut(&mut st.on_actions).actions = actions;
    }
    let tag0 = w.st.tags[0].clone();
    let tag1 = w.st.tags[1].clone();
    declare_script_civil_war(&mut w, 0, 1);
    assert!(w.event_queue.pending_events.is_empty(), "war hooks are not registered in this fixture");
    let annex_script = format!("{tag0} = {{ annex_country = {{ target = {tag1} }} }}");
    let (root, _) = crate::pdx::parse(&annex_script);
    crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&root, &Default::default()), 0);
    assert!(
        w.event_queue.pending_events.iter().any(|&(_, e, r, f)| e == 0 && r == 0 && f == 1),
        "on_civil_war_end_before_annexation: ROOT winner, FROM the loser before annexation"
    );
    assert!(
        w.event_queue.pending_events.iter().any(|&(_, e, r, f)| e == 1 && r == 0 && f == 1),
        "on_civil_war_end: ROOT winner, FROM annexed, after on_annex"
    );
    assert!(!w.alive[1]);
}

#[test]
fn the_state_control_changed_hook_fires_on_net_holder_changes() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    {
        let st = Arc::make_mut(&mut w.st);
        let events = Arc::make_mut(&mut st.events);
        events.events.push(crate::events::EventDef {
            id: "state.flip".into(),
            news: false,
            state: false,
            leader: false,
            once_marker: String::new(),
            random_tag: None,
            trigger: None,
            mtth: None,
            triggered_only: true,
            fire_only_once: false,
            title: String::new(),
            desc: String::new(),
            picture: None,
            hidden: true,
            immediate: None,
            after: None,
            options: Vec::new(),
        });
        events.insert("state.flip".into(), 0);
        let defaults = crate::on_actions::OnActionDef::default();
        let a = crate::on_actions::OnActionDef { events: vec![crate::pdx::ScriptValue::Scalar("state.flip".into())], ..defaults };
        Arc::make_mut(&mut st.on_actions).actions.insert("on_state_control_changed".into(), a);
    }
    // First pulse: the baseline snapshot, nothing fires.
    fire_state_control_changed(&mut w);
    assert!(w.event_queue.pending_events.is_empty());
    // Flip one state's capital controller to the other country: one fire,
    // ROOT = new controller, FROM = old controller.
    let cap = w.st.states[0].capital as usize;
    let old = w.controller[cap].raw();
    let new = if old == 0 { 1u16 } else { 0u16 };
    w.controller[cap] = aoww_types::CountryId(new);
    fire_state_control_changed(&mut w);
    assert_eq!(w.event_queue.pending_events.len(), 1, "the flipped state fires once");
    assert_eq!(
        (w.event_queue.pending_events[0].2, w.event_queue.pending_events[0].3),
        (new, old),
        "ROOT new controller, FROM old controller"
    );
    // Same-day A→B→A nets out: flipping back and re-firing reports the return,
    // and an unchanged second pulse fires nothing more.
    w.controller[cap] = aoww_types::CountryId(old);
    fire_state_control_changed(&mut w);
    assert_eq!(w.event_queue.pending_events.len(), 2, "the return flip fires back");
    fire_state_control_changed(&mut w);
    assert_eq!(w.event_queue.pending_events.len(), 2, "no change, no fire");
}
