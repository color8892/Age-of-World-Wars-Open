//! `sim` tests: air and navy. Shared helpers live in `tests.rs`.
use super::actual_convoy_defence_fleets;
use super::assessed_cas_battle_world;
use super::battle_hour;
use super::hull_naval_range;
use super::save_path;
use super::stage_battle;
use super::with_view;
use super::world;
use crate::country_ai::BuildingKind;
use crate::country_ai::Project;
use crate::sim::AirMission;
use crate::sim::AirWing;
use crate::sim::AirWingType;
use crate::sim::Command;
use crate::sim::CountryId;
use crate::sim::Division;
use crate::sim::DivisionKind;
use crate::sim::EquipmentType;
use crate::sim::FULL;
use crate::sim::Fleet;
use crate::sim::NO_HOP;
use crate::sim::NO_SLOT;
use crate::sim::NONE;
use crate::sim::NavalForce;
use crate::sim::NavalMission;
use crate::sim::RAIL_NAVAL;
use crate::sim::Sailing;
use crate::sim::TacticalDirective;
use crate::sim::Trade;
use crate::sim::WarMode;
use crate::sim::WeatherCondition;
use crate::sim::World;
use crate::sim::air_navy::force_balance;
use crate::sim::res;
use crate::testkit::scenarios::air_combat_hour;
use crate::testkit::scenarios::air_search_hour;
use crate::testkit::scenarios::air_strikes_hour;
use crate::testkit::scenarios::naval_operations_hour;
use crate::testkit::scenarios::tick_naval_search;
use aoww_core::country_ai::test_runtime::damaged_building_levels;
use aoww_core::sim::cmd_air_navy::NAVAL_RANGE_CAPITAL;
use aoww_core::sim::cmd_air_navy::NAVAL_RANGE_SCREEN;
use aoww_core::sim::cmd_air_navy::NAVAL_RANGE_SUBMARINE;
use aoww_core::sim::test_runtime::air_operations;
#[cfg(test)]
use aoww_core::sim::test_runtime::air_range_px;
use aoww_core::sim::test_runtime::convoy_raid;
use aoww_core::sim::test_runtime::move_one;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::scenarios::air_mission_base_assessment;
use aoww_core::testkit::scenarios::air_owner_contacts;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_coverage;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_in_range;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_coverage_fraction;
use aoww_core::testkit::scenarios::aircraft_design_profile;
use aoww_core::testkit::scenarios::aircraft_ground_support_daylight;
use aoww_core::testkit::scenarios::aircraft_model_stat_for;
use aoww_core::testkit::scenarios::complete_project;
use aoww_core::testkit::scenarios::connect_railways;
use aoww_core::testkit::scenarios::damage_railway_edge;
use aoww_core::testkit::scenarios::deploy_aircraft_batches;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::naval_range_px;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::queue_repairs;
use aoww_core::testkit::scenarios::rail_capacity_to_hubs;
use aoww_core::testkit::scenarios::refresh_country_mods;
use aoww_core::testkit::scenarios::reinforce_wings_and_fleets;
use aoww_core::testkit::scenarios::state_used_slots;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::scenarios::trade;
use aoww_core::testkit::steps::change_named_aircraft_stock;
#[cfg(test)]
use aoww_core::testkit::steps::country_ai;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::railway_graph_valid;
use aoww_sim_land::combat::View;
use aoww_sim_naval_air::air_navy::navy_ops::naval_raiding;
use std::sync::Arc;

#[test]
fn land_air_superiority_modifiers_reach_actual_battle_absorption_without_boosting_attack() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.politics.ideas.iter_mut().for_each(Vec::clear);
    w.people.country_leaders.fill(None);
    let p = (1..w.controller.len())
        .find(|&p| {
            w.controller[p] == 1
                && w.st.land[p]
                && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == 0 && w.st.land[q as usize])
        })
        .unwrap();
    {
        let st = Arc::make_mut(&mut w.st);
        st.prov_air_zone.fill(0);
        st.terrain_enemy_air_superiority.fill(0.0);
        Arc::make_mut(&mut st.idea_data).ideas.insert(
            "air_support_provider".into(),
            crate::ideas_data::IdeaDef { modifiers: [("army_bonus_air_superiority_factor".into(), 0.3)].into(), ..Default::default() },
        );
        Arc::make_mut(&mut st.idea_data).ideas.insert(
            "air_support_recipient".into(),
            crate::ideas_data::IdeaDef {
                modifiers: [("enemy_army_bonus_air_superiority_factor".into(), -1.0)].into(),
                ..Default::default()
            },
        );
    }
    stage_battle(&mut w, p, 0, 1, 0, 0);
    let sample = |w: &World, superiority: bool| {
        with_view(w, |v| {
            let zones = [superiority.then_some((0, 100))];
            let view = View { zone_air_superiority: &zones, ..*v };
            let (_, def, att) = battle_hour(w, &view, p);
            (def, att)
        })
    };
    let without_air = sample(&w, false);
    let base = sample(&w, true);
    assert!(base.0 > without_air.0, "hostile regional air lowers actual defence absorption");
    w.politics.ideas[0].push("air_support_provider".into());
    refresh_country_mods(&mut w);
    let boosted = sample(&w, true);
    assert!(boosted.0 > base.0, "provider doctrine/idea changes actual incoming damage");
    assert_eq!(boosted.1, base.1, "friendly air does not alter attacking troops' absorption or attack");
    w.politics.ideas[1].push("air_support_recipient".into());
    refresh_country_mods(&mut w);
    assert_eq!(sample(&w, true), without_air, "recipient immunity restores the same physical battle as no superiority");
    w.politics.ideas[1].clear();
    refresh_country_mods(&mut w);
    Arc::make_mut(&mut w.st).terrain_enemy_air_superiority[p] = -1.0;
    assert_eq!(sample(&w, true), without_air, "terrain reduction reaches the battle consumer independently");
}

/// Exercise actual paid CAS with the By Blood Alone qualification withdrawn, so the history's
/// non-BBA branches choose the legacy native aircraft.
#[test]
#[ignore = "isolated real-data CAS component loading its own non-BBA world; run alone, no campaign simulation"]
fn actual_cas_assessment_uses_native_equipment_without_bba() {
    let dir = crate::testkit::game_dir().expect("requires actual installed game data");
    let mounted = crate::data_mount::mount(&dir).unwrap().without_qualification("By Blood Alone").unwrap();
    let data = crate::game_data::load_mounted(&mounted).expect("actual non-BBA data");
    let map = Arc::new(crate::map::load_mounted(&mounted).expect("actual map"));
    let w = crate::sim::new_world(map, &data, WarMode::Historical, 1.0);
    let data = &data;
    assert!(!w.st.installed_dlcs.contains("By Blood Alone"));
    let owner = data.tag("GER").unwrap();
    let enemy = data.tag("POL").unwrap();
    let p = w.capital[enemy as usize].index();
    let weather = vec![WeatherCondition::Clear; w.state_grid.weather.len()];
    let fuel = vec![1_000_000; w.st.n_countries];
    let assessed = assessed_cas_battle_world(&w, p, owner, 40, &weather, &fuel);
    let wing = &assessed.air.wings[0];
    let assignment = assessed.air.air_service.aircraft_service.wing_assignment(wing.id).unwrap();
    assert_eq!(assignment.anonymous, 0);
    assert_eq!(assignment.named.len(), 1);
    let model = *assignment.named.keys().next().unwrap();
    assert_eq!(
        crate::sim::equipment_designs::equipment_design(&assessed, aoww_types::CountryId(owner), model).unwrap().kind,
        Some(EquipmentType::Cas)
    );
    assert!(aircraft_design_profile(&assessed, model).is_none(), "the physical CAS uses a legacy native model");
    let support = aircraft_ground_support_daylight(&assessed, CountryId(owner), p);
    assert!(support.0 > 0.0 && support.1 > 0.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn naval_missions_beyond_the_fleet_range_are_refused() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    assert_eq!(hull_naval_range(&dir, "ship_hull_heavy.txt"), NAVAL_RANGE_CAPITAL, "the constant follows the game's data");
    assert_eq!(hull_naval_range(&dir, "ship_hull_light.txt"), NAVAL_RANGE_SCREEN);
    assert_eq!(hull_naval_range(&dir, "ship_hull_submarine.txt"), NAVAL_RANGE_SUBMARINE);
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let chi = data.tag("CHI").unwrap();
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == ger).cloned().unwrap();
    let near = fleet.target_zone.unwrap();
    let far = (0..w.controller.len())
        .find(|&p| w.st.orig_owner[p] == chi && w.st.coastal_sea_zone[p] != u16::MAX)
        .map(|p| w.st.coastal_sea_zone[p])
        .unwrap();
    assert!(crate::sim::cmd_air_navy::sea_zone_in_range(&w, &fleet, near), "a fleet's own patrol zone is in range");
    assert!(!crate::sim::cmd_air_navy::sea_zone_in_range(&w, &fleet, far), "the China Sea is far beyond a German fleet");
    // A submarine-only fleet has the shortest range of the classes present.
    let subs = Fleet { capitals: 0, screens: 0, submarines: 4, ..fleet.clone() };
    let heavy = Fleet { capitals: 3, screens: 0, submarines: 0, ..fleet.clone() };
    assert!(naval_range_px(&w, &heavy) > naval_range_px(&w, &subs));
    let mixed = Fleet { capitals: 3, screens: 2, submarines: 0, ..fleet.clone() };
    assert_eq!(
        naval_range_px(&w, &mixed),
        naval_range_px(&w, &Fleet { capitals: 0, screens: 2, submarines: 0, ..fleet.clone() }),
        "the slowest class sets the range"
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(ger),
            fleet_id: fleet.id,
            mission: NavalMission::StrikeForce,
            target_zone: Some(far),
        })],
    );
    assert_ne!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet.id).unwrap().target_zone, Some(far), "the far zone is refused");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_missions_beyond_the_wing_range_are_refused() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let chi = data.tag("CHI").unwrap();
    let wing = w.air.wings.iter().find(|x| x.owner == ger && x.wing_type == AirWingType::Fighter).cloned().unwrap();
    let home_zone = w.st.prov_air_zone[w.st.states[wing.base_state as usize].capital as usize];
    let far_zone = (0..w.controller.len())
        .find(|&p| w.st.orig_owner[p] == chi && w.st.prov_air_zone[p] != u16::MAX)
        .map(|p| w.st.prov_air_zone[p])
        .unwrap();
    assert!(air_range_px(&w, AirWingType::StrategicBomber) > air_range_px(&w, AirWingType::Fighter));
    assert!(air_zone_in_range(&w, wing.wing_type, wing.base_state, home_zone), "the wing's own region is in range");
    assert!(!air_zone_in_range(&w, wing.wing_type, wing.base_state, far_zone), "China is far beyond a fighter's 700 km");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(ger),
            wing_id: wing.id,
            mission: AirMission::AirSuperiority,
            target_zone: Some(far_zone),
        })],
    );
    assert_ne!(w.air.wings.iter().find(|x| x.id == wing.id).unwrap().target_zone, Some(far_zone), "the far region is refused");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(ger),
            wing_id: wing.id,
            mission: AirMission::Interception,
            target_zone: Some(home_zone),
        })],
    );
    let after = w.air.wings.iter().find(|x| x.id == wing.id).unwrap();
    assert_eq!((after.mission, after.target_zone), (AirMission::Interception, Some(home_zone)));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_superiority_and_cas_support_work() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();

    // 1. Initial aircraft counts for major powers
    // (the counts of the air OOB files the country histories name)
    for tag in ["GER", "ENG", "SOV", "FRA"] {
        let c = data.tag(tag).unwrap() as usize;
        assert_eq!((w.pools.fighters[c], w.pools.cas[c], w.pools.bombers[c]), data.oob.air[tag], "{tag} starts with its air OOB");
    }
    // Ground support: 480 tactical bombers, 80 Hs 123 and 72 Do 22 naval bombers.
    assert_eq!((w.pools.fighters[ger as usize], w.pools.cas[ger as usize]), (280, 632), "Germany's Luftwaffe of 1936");

    // 2. Production: aircraft lines produce planes (a plane costs 22+ IC,
    // so it takes days of a line's output).
    let ger_f0 = w.pools.fighters[ger as usize];
    let ger_c0 = w.pools.cas[ger as usize];
    for _ in 0..30 {
        aoww_core::testkit::scenarios::production(&mut w);
    }
    assert!(w.pools.fighters[ger as usize] > ger_f0, "GER should produce fighters from military factories");
    assert!(w.pools.cas[ger as usize] > ger_c0, "GER should produce CAS from military factories");

    // 3. Real named fighters must share actual physical coverage. Merely
    // pointing short-range 1936 wings at Paris does not make them meet.
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    let german = *w
        .air
        .wings
        .iter()
        .find(|a| {
            a.owner == ger
                && a.wing_type == AirWingType::Fighter
                && a.count > 0
                && !crate::sim::carrier_aircraft::is_carrier_air_wing(&w, a.id)
        })
        .unwrap();
    let french = *w
        .air
        .wings
        .iter()
        .find(|a| {
            a.owner == fra
                && a.wing_type == AirWingType::Fighter
                && a.count > 0
                && !crate::sim::carrier_aircraft::is_carrier_air_wing(&w, a.id)
        })
        .unwrap();
    let reachable = crate::sim::airport_fuel::airport_fuel_reach(&w);
    let bases = |owner| {
        (0..w.st.states.len())
            .filter(|&s| {
                is_air_base_of(&w, s, owner)
                    && crate::sim::raids::setup::air_base_location(&w, s)
                        .is_some_and(|b| reachable[b.province as usize] && w.logistics.supply_ratio[b.province as usize] > 0)
            })
            .collect::<Vec<_>>()
    };
    let border_zones = (0..w.controller.len())
        .filter(|&p| w.controller[p] == fra && w.st.land[p] && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger))
        .map(|p| w.st.prov_air_zone[p])
        .filter(|&z| z != u16::MAX)
        .collect::<std::collections::BTreeSet<_>>();
    let mut shared = Vec::new();
    for gb in bases(CountryId(ger)) {
        for fb in bases(CountryId(fra)) {
            for &zone in &border_zones {
                let g = AirWing {
                    base_state: gb as u16,
                    mission: AirMission::AirSuperiority,
                    target_zone: Some(zone),
                    days_in_zone: 90,
                    ..german
                };
                let f = AirWing {
                    base_state: fb as u16,
                    mission: AirMission::AirSuperiority,
                    target_zone: Some(zone),
                    days_in_zone: 90,
                    ..french
                };
                if w.st
                    .prov_air_zone
                    .provinces(zone)
                    .iter()
                    .any(|&p| aircraft_coverage_fraction(&w, &g, p) > 0.0 && aircraft_coverage_fraction(&w, &f, p) > 0.0)
                {
                    let coverage = air_mission_base_assessment(&w, &g).coverage.min(air_mission_base_assessment(&w, &f).coverage);
                    if coverage > 0.0 {
                        shared.push((coverage, gb, fb, zone));
                    }
                }
            }
        }
    }
    let (_, ger_base, fra_base, front_zone) =
        shared.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).expect("original German and French fighters share a reachable border region");
    w.state_grid.weather.fill(WeatherCondition::Clear);
    for c in [ger, fra] {
        w.pools.fuel[c as usize] = 1_000_000;
        w.research.researched[c as usize].fill(true);
    }
    // Pre-existing, researched radar keeps this combat witness independent of
    // the tiny no-radar discovery fraction (which can round every shot to zero).
    let radar_cap = w.st.buildings.defs["radar_station"].state_max as u8;
    for state in 0..w.st.states.len() {
        if [ger, fra].contains(&crate::sim::world_map_state::state_holder(&w, state)) {
            w.buildings.state_radar[state] = radar_cap;
        }
    }
    w.buildings.state_air_base[ger_base] = 10;
    w.buildings.state_air_base[fra_base] = 10;
    for wing in w.air.wings.iter_mut().filter(|a| a.owner == ger || a.owner == fra) {
        if wing.wing_type == AirWingType::Fighter {
            wing.base_state = if wing.owner == ger { ger_base as u16 } else { fra_base as u16 };
            wing.mission = AirMission::AirSuperiority;
            wing.target_zone = Some(front_zone);
            wing.days_in_zone = 90;
        } else {
            wing.mission = AirMission::None;
        }
    }
    // This is a combat witness: fund the actual airport stores through the
    // common fuel fixture rather than letting a cold store hide all dogfights.
    w.day += 1;
    crate::testkit::fuel_fixture_airports(&mut w);
    step_air(&mut w);
    for owner in [ger, fra] {
        assert!(
            w.air.wings.iter().filter(|a| a.owner == owner && a.mission == AirMission::AirSuperiority).any(|a| {
                let assessment = crate::sim::air_operations::air_mission_assessment(&w, a);
                assessment.blocked.is_none() && assessment.sorties > 0
            }),
            "both countries must fund real fighter sorties in the selected region"
        );
    }
    assert!(air_owner_contacts(&w).allows(front_zone, ger, fra), "fighter footprints overlap, not just their region labels");
    let fra_f_before = w.pools.fighters[fra as usize];
    let fra_c_before = w.pools.cas[fra as usize];
    let mut days = 0;
    while w.pools.fighters[fra as usize] >= fra_f_before && days < 60 {
        aoww_core::testkit::scenarios::air_combat(&mut w);
        w.day += 1;
        days += 1;
    }
    assert!(w.pools.fighters[fra as usize] < fra_f_before, "FRA should take fighter attrition in admitted dogfights");
    assert_eq!(w.pools.cas[fra as usize], fra_c_before, "standby ground-support aircraft do not join the fighter-only witness");

    // 4. Air interdiction / strafing movement debuff (-20% speed)
    let loc = w.capital[fra as usize];
    let nbr = *w.st.map.neighbors(loc.index()).iter().find(|&&q| w.controller[q as usize] == fra).unwrap();

    let mut div_normal = Division {
        id: 99994,
        owner: aoww_types::CountryId(fra),
        loc: loc.raw(),
        strength: FULL,
        org: FULL,
        kind: DivisionKind::Infantry,
        directive: TacticalDirective::None,
        directive_until_day: 0,
        template_id: 0,
        supply_lack: 0,
        supply_grace_left: 0,
        supply_attrition_carry: 0,
        acclimatization: [0.0; 2],
        planning: 0,
        exp: 0,
        rail_ready_hour: 0,
        progress_m: 0,
        next: nbr,
        manual: true,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        leader_attack: 0,
        leader_defense: 0,
        entrenchment: 0,
    };
    let mut div_interdicted = div_normal;
    div_interdicted.id = 99995;

    let incoming_zero = vec![0i32; w.st.map.num_provinces()];
    let dummy_field = vec![0u16; w.st.map.num_provinces()];
    let dummy_orders: Vec<Vec<u16>> = vec![];
    let rail = vec![0u8; w.st.map.num_provinces()];

    // Isolate the native air constant from winter weather and its later integer truncation.
    let movement_weather = vec![WeatherCondition::Clear; w.st.map.num_provinces()];

    // Normal movement with equal air (no hostile air superiority)
    let mut equal_fighters = vec![0i32; w.st.n_countries];
    equal_fighters[fra as usize] = 500;
    equal_fighters[ger as usize] = 500;

    // National inventory alone is not regional sortie presence.
    let mut hostile_fighters = vec![0i32; w.st.n_countries];
    hostile_fighters[fra as usize] = 100;
    hostile_fighters[ger as usize] = 800;

    let fuel = vec![1_000_000i64; w.st.n_countries];

    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &w.logistics.supply_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &equal_fighters,
        &fuel,
        &movement_weather,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_normal,
    );
    let mut div_remote = div_interdicted;
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &w.logistics.supply_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &hostile_fighters,
        &fuel,
        &movement_weather,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_remote,
    );
    assert_eq!(div_remote.progress_m, div_normal.progress_m, "national stock alone cannot authorize interdiction");
    let mut regional = vec![None; w.war.zones.air_superiority.len()];
    regional[w.st.prov_air_zone[loc.index()] as usize] = Some((ger, 100));
    aoww_core::sim::test_runtime::move_one_with_belligerent(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &w.logistics.supply_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &hostile_fighters,
        &fuel,
        &movement_weather,
        &w.training_state.templates,
        &[],
        (0, 0),
        false,
        &mut div_interdicted,
        None,
        &[],
        &[],
        w.day * 24,
        1000,
        fra,
        &regional,
    );

    assert!(div_normal.progress_m > 0, "Normal division should advance");
    assert!(div_interdicted.progress_m > 0, "Interdicted division should advance");
    assert_eq!(w.st.defines.air_superiority_speed_impact, -0.3 * aoww_data::defines::AIR_INFLUENCE_FACTOR);
    let expected = div_normal.progress_m as f32 * (1.0 + w.st.defines.air_superiority_speed_impact);
    assert!(
        (div_interdicted.progress_m as f32 - expected).abs() <= 1.0,
        "100% hostile regional superiority uses the native speed penalty: {} vs {expected}",
        div_interdicted.progress_m
    );

    // 5. CAS support increases attack power in tactical combat
    let front_p = (0..w.st.map.num_provinces())
        .find(|&p| w.controller[p] == fra && w.st.land[p] && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger));
    if let Some(p) = front_p {
        stage_battle(&mut w, p, ger, fra, 0, 0);
        let cas_none = vec![0i32; w.st.n_countries];
        let mut cas_heavy = vec![0i32; w.st.n_countries];
        cas_heavy[ger as usize] = 500;

        let mut prov_str = vec![0i32; w.st.map.num_provinces()];
        for &q in w.st.map.neighbors(p) {
            if w.controller[q as usize] == ger {
                prov_str[q as usize] = 1000;
            }
        }

        let view_no_cas = View {
            st: &w.st,
            wars: &w.wars,
            controller: &w.controller,
            prov_def: &prov_str,
            soft_attack: &w.research.tech_soft_attack,
            defense: &w.research.tech_defense,

            cas: &cas_none,

            weather: &w.state_grid.weather,
            land_forts: &w.buildings.land_forts,
            coastal_forts: &w.buildings.coastal_forts,
            prov_entrench: &w.combat.prov_entrench,
            zone_air_superiority: &w.war.zones.air_superiority,
            air_wings: &w.air.wings,
        };
        let cas_base = (0..w.st.states.len())
            .find(|&s| is_air_base_of(&w, s, CountryId(ger)) && air_operations::reaches(&w.st, AirWingType::CAS, s as u16, p))
            .unwrap();
        let cas_wings = (0..5)
            .map(|id| AirWing {
                id: u32::MAX - id,
                owner: ger,
                base_state: cas_base as u16,
                wing_type: AirWingType::CAS,
                count: 100,
                mission: AirMission::CloseAirSupport,
                target_zone: Some(w.st.prov_air_zone[p]),
                mission_efficiency: 100,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let view_with_cas = View {
            st: &w.st,
            wars: &w.wars,
            controller: &w.controller,
            prov_def: &prov_str,
            soft_attack: &w.research.tech_soft_attack,
            defense: &w.research.tech_defense,

            cas: &cas_heavy,

            weather: &w.state_grid.weather,
            land_forts: &w.buildings.land_forts,
            coastal_forts: &w.buildings.coastal_forts,
            prov_entrench: &w.combat.prov_entrench,
            zone_air_superiority: &w.war.zones.air_superiority,
            air_wings: &cas_wings,
        };

        let out_no_cas = battle_hour(&w, &view_no_cas, p);
        let out_with_cas = battle_hour(&w, &view_with_cas, p);
        assert!(out_with_cas.1 > out_no_cas.1, "CAS support should increase incoming damage to defenders");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn naval_power_convoys_and_raiding_works() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let eng = data.tag("ENG").unwrap();
    let ger = data.tag("GER").unwrap();

    // 1. Initial fleets and convoys
    // Ships and submarines come from the naval OOB files; convoys are estimates.
    for (tag, convoys) in [("ENG", 1000), ("USA", 400), ("GER", 200)] {
        let c = data.tag(tag).unwrap() as usize;
        assert_eq!((w.pools.ships[c], w.pools.submarines[c]), data.oob.navy[tag], "{tag} starts with its fleet");
        assert_eq!(w.pools.convoys[c], convoys);
    }
    assert_eq!(
        (w.pools.ships[ger as usize], w.pools.submarines[ger as usize]),
        if w.st.installed_dlcs.contains("Man the Guns") { (24, 14) } else { (22, 14) },
        "the active Kriegsmarine OOB of 1936"
    );

    assert!(w.buildings.state_dock.iter().sum::<i32>() > 0, "Dockyards should be loaded from states");

    // 2. Dockyard production
    let initial_ships = w.pools.ships[eng as usize];
    let initial_subs = w.pools.submarines[eng as usize];
    let initial_convoys = w.pools.convoys[eng as usize];
    // Give ENG enough dockyards to build ships, subs, and convoys quickly
    let mut dock_states = Vec::new();
    for (i, _s) in w.st.states.iter().enumerate() {
        if w.state_owner[i] == eng {
            dock_states.push((i, w.buildings.state_dock[i]));
            w.buildings.state_dock[i] = 40;
            break;
        }
    }
    for _ in 0..10 {
        aoww_core::testkit::scenarios::production(&mut w);
    }
    // With the real ship catalog (v120), warships and submarines come only from explicit design
    // orders; dockyards without one build convoys.
    assert_eq!(
        (w.pools.ships[eng as usize], w.pools.submarines[eng as usize]),
        (initial_ships, initial_subs),
        "no warship without a design order"
    );
    assert!(w.pools.convoys[eng as usize] > initial_convoys, "Dockyards should produce merchant convoys");
    // A surface and a submarine design order, one day from done, deliver through production.
    let port =
        w.st.naval_base_provinces
            .iter()
            .copied()
            .find(|&p| crate::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(eng), p) > 0)
            .expect("a British port");
    let choices = crate::sim::naval_construction::work_orders::naval_design_choices(&w, CountryId(eng));
    let is_sub = |hull: &str| hull.contains("submarine");
    let surface = choices.iter().find(|c| !is_sub(&c.0)).expect("a surface design").clone();
    let sub = choices.iter().find(|c| is_sub(&c.0)).expect("a submarine design").clone();
    crate::sim::naval_construction::work_orders::set_naval_repair_limit(&mut w, CountryId(eng), 0).unwrap();
    for (i, (hull, variant, _, cost, _)) in [surface, sub].into_iter().enumerate() {
        let id = crate::sim::naval_construction::work_orders::queue_named_ship(
            &mut w,
            CountryId(eng),
            &hull,
            variant.as_deref(),
            &format!("Dockyard test {i}"),
            port,
            1,
        )
        .unwrap();
        w.naval.work.iter_mut().find(|o| o.id == id).unwrap().progress = cost - 0.01;
    }
    w.commerce.trade.res_shortage[eng as usize].fill(0.0);
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.pools.ships[eng as usize], initial_ships + 1, "Dockyards should produce capital/surface warships");
    assert_eq!(w.pools.submarines[eng as usize], initial_subs + 1, "Dockyards should produce submarines");

    // Zero dockyards during raiding test so daily shipyard output does not offset convoy casualties
    w.buildings.state_dock.fill(0);

    // 3. Submarine convoy raiding and escort defense (using fleet-based system)
    w.wars.declare(ger, eng);
    w.pools.convoys[eng as usize] = 500;
    let n = w.st.map.num_provinces();
    let eng_coast: Vec<_> = (0..n).filter(|&p| w.st.map.defs[p].coastal && w.controller[p] == eng).map(|p| p as u32).collect();
    let eng_port = eng_coast[0] as usize;
    let route = crate::sea_route::find(&w.st.map, &[eng_port as u32], &eng_coast[1..]).unwrap();
    let test_zone = route
        .provinces
        .iter()
        .filter_map(|&p| w.st.prov_sea_zone.get(p as usize).copied())
        .find(|&z| (z as usize) < w.st.num_sea_zones)
        .unwrap();
    let division = w.divisions.iter_mut().find(|d| d.owner == eng).unwrap();
    division.loc = eng_port as u32;
    division.strength = FULL;
    division.org = FULL;
    let id = division.id;
    w.logistics.transit.sailings =
        vec![Sailing { division: id, owner: eng, target: *route.provinces.last().unwrap(), arrive_day: w.day + 100, convoys: 400 }];
    w.naval.sailing_routes.insert(id, route);

    let (fleets, start) = actual_convoy_defence_fleets(
        &mut w,
        &[(ger, test_zone, NavalMission::ConvoyRaiding, 40), (eng, test_zone, NavalMission::ConvoyEscort, 150)],
    );
    w.logistics.transit.sailings[0].arrive_day = w.day + 100;
    let mut unprotected = w.clone();
    unprotected.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleets[1]).unwrap().mission = NavalMission::Hold;

    // Sub-case 3a: Protected convoys (ENG has escorts in zone)
    let eng_convoys_before = w.pools.convoys[eng as usize];
    let ger_subs_before = w.pools.submarines[ger as usize];
    for hour in start..start + 24 {
        w.day = (hour / 24) as u32;
        aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, hour);
        tick_naval_search(&mut w, hour);
        naval_operations_hour(&mut w, hour);
    }
    assert!(w.pools.convoys[eng as usize] < eng_convoys_before, "Convoys should take raiding damage");
    assert!(w.pools.submarines[ger as usize] < ger_subs_before, "Escort warships should sink attacking submarines");
    let escorted_convoy_loss = eng_convoys_before - w.pools.convoys[eng as usize];

    // Sub-case 3b: Unprotected wolfpack raiding (remove escort fleets)
    let eng_convoys_unprotected_before = unprotected.pools.convoys[eng as usize];
    for hour in start..start + 24 {
        unprotected.day = (hour / 24) as u32;
        aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut unprotected, hour);
        tick_naval_search(&mut unprotected, hour);
        naval_operations_hour(&mut unprotected, hour);
    }
    let unescorted_convoy_loss = eng_convoys_unprotected_before - unprotected.pools.convoys[eng as usize];
    assert!(unescorted_convoy_loss > escorted_convoy_loss, "Unescorted convoys should suffer much higher losses than escorted ones");

    // 4. Overseas supply uses a funded daily ledger before connectivity.
    prepare_sea_supply(&mut w);
    connect_railways(&mut w);
    let naval_p = (0..w.st.map.num_provinces()).find(|&p| w.logistics.rail_connected[p] == RAIL_NAVAL);
    assert!(naval_p.is_some(), "There should be overseas railway nodes supplied by sea");
    if let Some(p) = naval_p {
        let owner = w.controller[p];
        w.pools.convoys[owner.index()] = 100;
        aoww_core::testkit::scenarios::supply(&mut w);
        let supply_with_convoys = w.supply[p];

        w.pools.convoys[owner.index()] = 0;
        aoww_core::testkit::scenarios::supply(&mut w);
        let supply_no_convoys = w.supply[p];
        assert!(supply_with_convoys > supply_no_convoys, "Overseas supply should suffer severe starvation when convoys reach 0");
    }

    // 6. Capitulation convoy partitioning
    let fra = data.tag("FRA").unwrap();
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    w.pools.convoys[fra as usize] = 300;
    let ger_convoys_before = w.pools.convoys[ger as usize];
    let cap = w.capital[fra as usize];
    for p in 0..w.controller.len() {
        if w.st.orig_owner[p] == fra && (p as u32 == cap || p % 5 != 4) {
            w.controller[p] = aoww_types::CountryId(ger);
        }
    }
    check_capitulations(&mut w);
    // France's faction leader Britain is at war with Germany here, so France goes into exile: at
    // legitimacy 0 it keeps no convoys and receives GIE_CONVOY_ON_CREATION.
    let expected = if crate::sim::exile::exile_host(&w, fra).is_some() { w.st.defines.gie_convoys_on_creation } else { 0 };
    assert_eq!(w.pools.convoys[fra as usize], expected, "Capitulated country convoys should be wiped");
    assert_eq!(w.pools.ships[fra as usize], 0, "Capitulated country ships should be wiped");
    assert_eq!(w.pools.submarines[fra as usize], 0, "Capitulated country submarines should be wiped");
    assert!(w.pools.convoys[ger as usize] > ger_convoys_before, "Victor country should capture capitulated convoys");

    // 7. Script triggers and effects: add_convoys, has_convoys, has_navy_size
    w.pools.convoys[ger as usize] = 100;
    let script = crate::pdx::Script::from_block(&crate::pdx::parse("add_convoys = 250").0, &Default::default());
    crate::script::effect_dispatch::run_effects(&mut w, &script, ger);
    assert_eq!(w.pools.convoys[ger as usize], 350, "add_convoys should add 250 convoys");

    let trigger_conv_pass = crate::pdx::Script::from_block(&crate::pdx::parse("has_convoys > 200").0, &Default::default());
    let trigger_conv_fail = crate::pdx::Script::from_block(&crate::pdx::parse("has_convoys > 500").0, &Default::default());
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_conv_pass, ger), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_conv_fail, ger), Some(false));

    let trigger_navy_pass = crate::pdx::Script::from_block(&crate::pdx::parse("has_navy_size > 10").0, &Default::default());
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_navy_pass, ger), Some(true));
}

#[test]
fn damaged_factories_and_forts_repair_in_queue_and_survive_save() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    use crate::country_ai::BuildingKind;
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let s =
        (0..w.st.states.len()).find(|&s| w.state_owner[s] == ger && w.buildings.state_civ[s] > 0 && w.buildings.state_mil[s] > 0).unwrap();
    let province = *w.st.states[s].provinces.iter().find(|&&p| w.controller[p as usize] == ger).unwrap();
    let slots = state_used_slots(&w, s);
    let (civ, mil) = (w.buildings.state_civ[s], w.buildings.state_mil[s]);
    w.buildings.state_civ[s] -= 1;
    w.buildings.state_mil[s] -= 1;
    w.buildings.state_civ_damage[s] = 1;
    w.buildings.state_mil_damage[s] = 1;
    w.buildings.land_forts[province as usize] = 2;
    w.buildings.land_fort_damage[province as usize] = 1;
    assert_eq!(state_used_slots(&w, s), slots, "damage does not create free building slots");
    // Native terrain caps now precede the physical fort hard cap10. Damage
    // and queued repair preserve completed physical levels at this boundary.
    let terrain = &w.st.map.defs[province as usize].terrain;
    let source_cap = w.st.terrain_building_limits.get(terrain).and_then(|limits| limits.get("bunker")).copied().unwrap_or(10).min(10);
    let available = (source_cap - 3).max(0);
    assert_eq!(crate::country_ai::queueable_levels(&w, ger, s as u32, province, BuildingKind::LandFort), available);
    w.production.build_queue[c].push(Project {
        state: s as u32,
        province: 0,
        target_province: 0,
        rail_level: 0,
        kind: BuildingKind::Infrastructure,
        repair: false,
        progress: 77,
    });
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::QueueRepairs { owner: CountryId(ger) })],
    );
    assert_eq!(w.production.build_queue[c].len(), 4);
    assert!(w.production.build_queue[c][..3].iter().all(|p| p.repair));
    assert_eq!(crate::country_ai::unqueued_repair_levels(&w, ger), 0, "queued repairs disappear from the action count");
    assert_eq!(
        crate::country_ai::queueable_levels(&w, ger, s as u32, province, BuildingKind::LandFort),
        available,
        "a queued repair does not consume a new fort level"
    );
    assert_eq!(w.production.build_queue[c][3].progress, 77, "a repair may reorder but not erase other progress");
    assert_eq!(queue_repairs(&mut w, ger), 0, "repeated clicks must not queue duplicate repairs");

    let path = save_path("damaged_buildings");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.buildings.state_civ_damage[s], 1);
    assert_eq!(loaded.buildings.state_mil_damage[s], 1);
    assert_eq!(loaded.buildings.land_fort_damage[province as usize], 1);
    assert!(loaded.production.build_queue[c][0].repair);

    for _ in 0..3 {
        let cost = w.production.build_queue[c][0].cost();
        w.production.build_queue[c][0].progress = cost - 1;
        country_ai(&mut w);
    }
    assert_eq!(damaged_building_levels(&w, ger), 0);
    assert_eq!((w.buildings.state_civ[s], w.buildings.state_mil[s]), (civ, mil));
    assert_eq!(w.buildings.land_forts[province as usize], 3);
    assert_eq!(state_used_slots(&w, s), slots);
    assert!(w.production.build_queue[c][0].progress >= 77, "repair completion leaves the older project intact and lets it progress");
}

#[test]
fn reordering_keeps_progress_and_forts_can_be_repaired() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let state = (0..w.state_owner.len()).find(|&s| w.state_owner[s] == ger).unwrap() as u32;
    let p0 = w.st.states[state as usize].provinces[0] as usize;

    // Two projects with different progress; moving one must not mix them up.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: 0,
            kind: BuildingKind::CivilFactory,
            count: 1,
        })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: p0 as u32,
            kind: BuildingKind::LandFort,
            count: 1,
        })],
    );
    w.production.build_queue[c][0].progress = 1234;
    w.production.build_queue[c][1].progress = 567;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::MoveBuild { owner: CountryId(ger), index: 1, up: true })],
    );
    assert_eq!(w.production.build_queue[c][0].progress, 567, "the fort project carries its own progress up");
    assert_eq!(w.production.build_queue[c][1].progress, 1234, "and the factory keeps its own");
    assert_eq!(w.production.build_queue[c][0].kind, BuildingKind::LandFort);

    // Cancelling leaves the other project untouched.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::CancelBuild { owner: CountryId(ger), index: 0 })],
    );
    assert_eq!(w.production.build_queue[c].len(), 1);
    assert_eq!(w.production.build_queue[c][0].progress, 1234, "cancel does not lose the survivor's progress");

    // A damaged fort is rebuilt by the same project kind (the queue is
    // cleared first so the fort project is the one that finishes).
    w.production.build_queue[c].clear();
    w.buildings.land_forts[p0] = 3;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: p0 as u32,
            kind: BuildingKind::LandFort,
            count: 1,
        })],
    );
    assert_eq!(w.production.build_queue[c][0].kind, BuildingKind::LandFort, "queued at the province given");
    w.production.build_queue[c][0].progress = BuildingKind::LandFort.cost() - 1;
    crate::sim::world_day::step_day(&mut w);
    assert_eq!(w.buildings.land_forts[p0], 4, "the damaged fort is a level higher again");
}

#[test]
fn convoy_raids_are_blunted_by_escorts() {
    assert_eq!(convoy_raid(0, 100, 0), (0, 0));
    assert_eq!(convoy_raid(50, 0, 0), (0, 0));
    // Unescorted: 50 submarines sink 6 convoys and lose none.
    assert_eq!(convoy_raid(50, 100, 0), (6, 0));
    // Escorts outnumber the raiders: 30% of the losses, and submarines die.
    assert_eq!(convoy_raid(50, 100, 60), (1, 5));
    // Losses never exceed what is there.
    assert_eq!(convoy_raid(1000, 3, 0), (3, 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_wings_bases_and_missions_work() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let _eng = data.tag("ENG").unwrap();
    let fra = data.tag("FRA").unwrap();

    // 1. Initial air wings and air bases
    assert!(!w.air.wings.is_empty(), "World should have starting air wings");
    assert!(w.air.wings.iter().any(|wing| wing.owner == ger && wing.wing_type == AirWingType::Fighter));
    assert!(w.air.wings.iter().any(|wing| wing.owner == ger && wing.wing_type == AirWingType::CAS));
    // Germany's 1936 air OOB lists no strategic bombers: none start.
    assert!(!w.air.wings.iter().any(|wing| wing.owner == ger && wing.wing_type == AirWingType::StrategicBomber));

    let ger_base_state = (0..w.st.states.len())
        .find(|&s| w.state_owner[s] == ger && w.buildings.state_air_base[s] > 0)
        .expect("GER should have a base state");
    assert!(w.buildings.state_air_base[ger_base_state] > 0);

    // 2. AirNavyCommand::DeployAirWing: forms a wing from reserve planes (new
    // fighters from production land in the reserve).
    let initial_wings = w.air.wings.len();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing {
            owner: CountryId(ger),
            base_state: ger_base_state as u16,
            wing_type: AirWingType::Fighter,
            count: 100,
        })],
    );
    assert_eq!(w.air.wings.len(), initial_wings, "no reserve planes, no new wing");
    w.pools.fighters[ger as usize] += 100;
    let initial_ger_fighters = w.pools.fighters[ger as usize];
    let initial_mp = w.pools.manpower[ger as usize];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing {
            owner: CountryId(ger),
            base_state: ger_base_state as u16,
            wing_type: AirWingType::Fighter,
            count: 100,
        })],
    );
    assert_eq!(w.air.wings.len(), initial_wings + 1);
    let deployed_wing = *w.air.wings.last().unwrap();
    assert_eq!(deployed_wing.owner, ger);
    assert_eq!(deployed_wing.count, 100);
    assert_eq!(deployed_wing.wing_type, AirWingType::Fighter);
    assert_eq!(deployed_wing.mission, AirMission::AirSuperiority);
    assert_eq!(deployed_wing.base_state, ger_base_state as u16);
    assert_eq!(w.pools.fighters[ger as usize], initial_ger_fighters, "deploying moves planes, it does not create them");
    assert_eq!(w.pools.manpower[ger as usize], initial_mp);

    // 3. AirNavyCommand::SetAirMission
    let wing_id = deployed_wing.id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(ger),
            wing_id,
            mission: AirMission::Interception,
            target_zone: Some(4),
        })],
    );
    let updated_wing = w.air.wings.iter().find(|wing| wing.id == wing_id).unwrap();
    assert_eq!(updated_wing.mission, AirMission::Interception);
    assert_eq!(updated_wing.target_zone, Some(4));

    // 4. AirNavyCommand::RebaseAirWing
    // An airport the capital's supply actually reaches, so its fuel store can be refilled.
    let reach = crate::sim::airport_fuel::airport_fuel_reach(&w);
    let other_state = (0..w.st.states.len())
        .find(|&s| {
            s != ger_base_state
                && w.state_owner[s] == ger
                && crate::sim::raids::setup::air_base_location(&w, s).is_some_and(|b| reach[b.province as usize])
        })
        .unwrap();
    w.buildings.state_air_base[other_state] = 2;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing {
            owner: CountryId(ger),
            wing_id,
            new_base_state: other_state as u16,
        })],
    );
    let rebased_wing = w.air.wings.iter().find(|wing| wing.id == wing_id).unwrap();
    assert_eq!(rebased_wing.base_state, other_state as u16);

    // 5. Air base overcrowding penalty
    w.buildings.state_air_base[other_state] = 1; // 200 plane capacity
    w.air.wings.retain(|wing| wing.base_state != other_state as u16);
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fuel[ger as usize] = 1_000_000;
    w.pools.fighters[ger as usize] += 400;
    // Four native-size wings still put 400 planes into the 200-capacity base.
    for _ in 0..4 {
        let _ = crate::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing {
                owner: CountryId(ger),
                base_state: other_state as u16,
                wing_type: AirWingType::Fighter,
                count: 100,
            })],
        );
    }
    // Clear weather and settled wings isolate the 200/400 capacity factor.
    // Real regions need not have complete range coverage; retain that measured
    // input and independently apply half/full capacity to the same four wings.
    let coverage_zone = (0..w.st.num_air_zones as u16)
        .max_by(|&a, &b| {
            air_zone_coverage(&w, AirWingType::Fighter, other_state as u16, a).total_cmp(&air_zone_coverage(
                &w,
                AirWingType::Fighter,
                other_state as u16,
                b,
            ))
        })
        .unwrap();
    let coverage = air_zone_coverage(&w, AirWingType::Fighter, other_state as u16, coverage_zone);
    assert!(coverage > 0.0);
    for wing in w.air.wings.iter_mut().filter(|wing| wing.base_state == other_state as u16) {
        wing.target_zone = Some(coverage_zone);
        wing.days_in_zone = 90;
    }
    w.state_grid.weather.fill(WeatherCondition::Clear);
    // Likewise isolate it from this base's supply-limited airport fuel flow.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.air_max_fuel_flow_mult = 1_000.0;
    w.day += 1;
    step_air(&mut w);
    let crowded: Vec<_> = w.air.wings.iter().filter(|wing| wing.base_state == other_state as u16).collect();
    assert_eq!(crowded.len(), 4);
    for wing in crowded {
        // 100% over capacity: −2% per 1% leaves nothing but the 5% readiness floor.
        assert_eq!(
            wing.mission_efficiency,
            (5.0 * coverage).round() as u8,
            "200 capacity / 400 planes leaves the 5% floor of the same actual regional coverage"
        );
    }
    w.buildings.state_air_base[other_state] = 2; // 400 capacity for the unchanged 400 planes.
    w.day += 1;
    step_air(&mut w);
    for wing in w.air.wings.iter().filter(|wing| wing.base_state == other_state as u16) {
        assert_eq!(wing.mission_efficiency, (100.0 * coverage).round() as u8);
    }

    // 6. AirNavyCommand::DisbandAirWing
    let disband_id = w.air.wings.iter().find(|wing| wing.base_state == other_state as u16).unwrap().id;
    let fighters_before = w.pools.fighters[ger as usize];
    let mp_before = w.pools.manpower[ger as usize];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(ger), wing_id: disband_id })],
    );
    assert!(w.air.wings.iter().all(|wing| wing.id != disband_id));
    assert_eq!(w.pools.fighters[ger as usize], fighters_before, "disbanded planes return to the reserve");
    assert_eq!(w.pools.manpower[ger as usize], mp_before);

    // 7. Contested Air Superiority & CAS in a zone
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    let (combat_ger_base, fra_base, test_zone) = (0..w.st.states.len())
        .filter(|&s| is_air_base_of(&w, s, CountryId(ger)))
        .find_map(|gb| {
            (0..w.st.states.len()).filter(|&s| is_air_base_of(&w, s, CountryId(fra))).find_map(|fb| {
                (0..w.st.num_air_zones as u16)
                    .find(|&z| {
                        air_zone_coverage(&w, AirWingType::Fighter, gb as u16, z) > 0.2
                            && air_zone_coverage(&w, AirWingType::Fighter, fb as u16, z) > 0.0
                            && air_zone_coverage(&w, AirWingType::Fighter, gb as u16, z)
                                > air_zone_coverage(&w, AirWingType::Fighter, fb as u16, z)
                    })
                    .map(|z| (gb, fb, z))
            })
        })
        .expect("both sides fly in shared airspace with stronger German coverage");
    w.air.wings.retain(|wing| wing.target_zone != Some(test_zone));
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.buildings.state_air_base[combat_ger_base] = 10;
    w.buildings.state_air_base[fra_base] = 10;
    w.pools.fuel[ger as usize] = 1_000_000;
    w.pools.fuel[fra as usize] = 1_000_000;

    for wing in w.air.wings.iter_mut().filter(|a| a.owner == ger || a.owner == fra) {
        wing.mission = AirMission::None;
    }
    for (owner, base, kind, count) in [
        (ger, combat_ger_base, AirWingType::Fighter, 600u32),
        (fra, fra_base, AirWingType::Fighter, 150),
        (ger, combat_ger_base, AirWingType::CAS, 300),
    ] {
        let mut remaining = count;
        while remaining > 0 {
            let size = remaining.min(100);
            let mut wing = new_wing(&mut w, CountryId(owner), base as u16, kind, size);
            wing.target_zone = Some(test_zone);
            wing.days_in_zone = 90;
            wing.mission = if kind == AirWingType::CAS { AirMission::CloseAirSupport } else { AirMission::AirSuperiority };
            w.air.wings.push(wing);
            remaining -= size;
        }
    }
    // The countries own the planes in these wings.
    w.pools.fighters[ger as usize] += 600;
    w.pools.fighters[fra as usize] += 150;
    w.pools.cas[ger as usize] += 300;

    w.state_grid.weather.fill(WeatherCondition::Clear);
    // Covered share (at least `AIR_COVERAGE_FLOOR`) × (1 + `air_cas_efficiency`), at most 100%.
    let cas_efficiency = 1.0 + w.countries.country_mods[ger as usize].air_cas_efficiency as f64;
    let expected_cas = 300
        * (100.0
            * air_zone_coverage(&w, AirWingType::CAS, combat_ger_base as u16, test_zone)
                .max(aoww_sim_naval_air::air_operations::AIR_COVERAGE_FLOOR)
            * cas_efficiency)
            .round()
            .min(100.0) as i32
        / 100;
    assert!(expected_cas > 0, "CAS actually reaches the shared airspace");
    w.day += 1;
    step_air(&mut w);
    assert_eq!(
        w.war.zones.air_superiority[test_zone as usize].map(|(c, _)| c),
        Some(ger),
        "GER should dominate air superiority in test zone"
    );
    assert_eq!(w.war.zones.cas[test_zone as usize][ger as usize], expected_cas, "active CAS uses the actual covered sorties");

    let trig_sup = crate::pdx::Script::from_block(&crate::pdx::parse("has_air_superiority = yes").0, &Default::default());
    assert_eq!(crate::script::conditions::trigger(&w, &trig_sup, ger), Some(true));

    // 8. Strategic bombing needs an actual bombing payload, not an anonymous
    // 1936 role representative with no bomb bay. Use a legal researched design.
    w.research.researched[ger as usize].fill(true);
    w.air.experience[ger as usize] = 100_000;
    let modules = std::collections::BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "large_bomb_bay".into()),
        ("engine_type_slot".into(), "engine_3_4x".into()),
    ]);
    let (bomber_model, _) =
        crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(ger), "large_plane_airframe_1", "Bombing fixture", &modules)
            .unwrap();
    assert!(aircraft_model_stat_for(&w, CountryId(ger), bomber_model, AirMission::StrategicBombing, "air_bombing").unwrap() > 0.0);
    change_named_aircraft_stock(&mut w, CountryId(ger), bomber_model, EquipmentType::Bomber, 500).unwrap();
    let first_bomber = w.air.wings.len();
    for _ in 0..5 {
        deploy_aircraft_batches(
            &mut w,
            CountryId(ger),
            ger_base_state as u16,
            AirWingType::StrategicBomber,
            &[(Some(bomber_model), 100)],
            None,
        )
        .unwrap();
    }
    let bomber_ids = w.air.wings[first_bomber..].iter().map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(bomber_ids.len(), 5);
    let original_bomber = w.air.wings[first_bomber];
    let reach = crate::sim::airport_fuel::airport_fuel_reach(&w);
    let (bombing_base, fra_state_idx) = (0..w.st.states.len())
        .filter(|&base| {
            is_air_base_of(&w, base, CountryId(ger))
                && crate::sim::raids::setup::air_base_location(&w, base)
                    .is_some_and(|b| reach[b.province as usize] && w.logistics.supply_ratio[b.province as usize] > 0)
        })
        .find_map(|base| {
            let probe = AirWing { base_state: base as u16, mission: AirMission::StrategicBombing, ..original_bomber };
            (0..w.st.states.len())
                .find(|&state| {
                    crate::sim::world_map_state::state_holder(&w, state) == fra
                        && aircraft_batch_reaches(&w, &probe, Some(bomber_model), w.st.states[state].capital as usize)
                })
                .map(|state| (base, state))
        })
        .expect("the actual bombing model reaches a controlled French target");
    let bomb_zone = w.st.state_air_zone[fra_state_idx];
    let enemy_states = (0..w.st.states.len())
        .filter(|&state| w.st.state_air_zone[state] == bomb_zone && crate::sim::world_map_state::state_holder(&w, state) == fra)
        .collect::<Vec<_>>();
    assert!(!enemy_states.is_empty());
    for &state in &enemy_states {
        w.buildings.state_civ[state] += 5;
    }
    for wing in w.air.wings.iter_mut().filter(|a| a.owner == ger || a.owner == fra) {
        if bomber_ids.contains(&wing.id) {
            wing.base_state = bombing_base as u16;
            wing.target_zone = Some(bomb_zone);
            wing.mission = AirMission::StrategicBombing;
            wing.days_in_zone = 90;
        } else {
            wing.mission = AirMission::None;
        }
    }
    w.buildings.state_air_base[bombing_base] = 10;
    w.pools.fuel[ger as usize] = 1_000_000;
    w.day += 1;
    crate::testkit::fuel_fixture_airports(&mut w);
    assert!(
        bomber_ids.iter().all(|id| {
            let a = crate::sim::air_operations::air_mission_assessment(&w, w.air.wings.iter().find(|a| a.id == *id).unwrap());
            a.blocked.is_none() && a.sorties > 0
        }),
        "bombing wings have funded, reachable physical sorties"
    );
    let factory_hp = |w: &World| {
        let levels = enemy_states.iter().map(|&state| (w.buildings.state_mil[state] + w.buildings.state_civ[state]) as i64).sum::<i64>();
        let fractional = w
            .air
            .bombing_runtime
            .fractions
            .iter()
            .filter(|r| {
                enemy_states.contains(&(r.state as usize))
                    && matches!(r.kind, crate::country_ai::BuildingKind::CivilFactory | crate::country_ai::BuildingKind::MilitaryFactory)
            })
            .map(|r| r.hp_micro as i64)
            .sum::<i64>();
        levels * 100_000_000 - fractional
    };
    let industry_before = factory_hp(&w);
    // Run completed native mission windows directly: construction/repair must
    // not conceal bombing damage, and partial 100-HP levels count as damage.
    let start = w.day as u64 * 24;
    for hour in start..=start + 5 * 24 {
        w.day = (hour / 24) as u32;
        w.event_queue.script_military_hour = Some(hour);
        air_search_hour(&mut w, hour);
        air_combat_hour(&mut w, hour);
        air_strikes_hour(&mut w, hour);
    }
    assert!(factory_hp(&w) < industry_before, "actual strategic strikes damage whole or fractional factory HP");
    w.event_queue.script_military_hour = None;

    // 9. Script triggers and effects: add_air_base, add_air_wing, has_air_base, has_air_superiority
    let add_base_script = crate::pdx::Script::from_block(&crate::pdx::parse("add_air_base = 3").0, &Default::default());
    crate::script::effect_dispatch::run_effects(&mut w, &add_base_script, ger);
    assert!(w.buildings.state_air_base.iter().any(|&lvl| lvl >= 3), "add_air_base should increase air base level");

    let add_wing_script =
        crate::pdx::Script::from_block(&crate::pdx::parse("add_air_wing = { type = fighter count = 100 }").0, &Default::default());
    let wings_count_pre = w.air.wings.len();
    crate::script::effect_dispatch::run_effects(&mut w, &add_wing_script, ger);
    assert_eq!(w.air.wings.len(), wings_count_pre + 1);
    assert_eq!(w.air.wings.last().unwrap().count, 100);

    let trig_base_pass = crate::pdx::Script::from_block(&crate::pdx::parse("has_air_base = yes").0, &Default::default());
    let trig_base_high = crate::pdx::Script::from_block(&crate::pdx::parse("has_air_base > 20").0, &Default::default());
    assert_eq!(crate::script::conditions::trigger(&w, &trig_base_pass, ger), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &trig_base_high, ger), Some(false));
}

#[test]
fn wings_and_fleets_never_hold_more_than_countries_own() {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::Historical);
    assert!(!w.air.wings.is_empty() && !w.naval.fleet_registry.fleets.is_empty());
    for day in 0..60 {
        crate::sim::world_day::step_day(&mut w);
        for (c, r) in force_balance(&w).iter().enumerate() {
            assert!(r.fighters >= 0 && r.cas >= 0 && r.ships >= 0 && r.submarines >= 0, "day {day}, country {c}: {r:?}");
        }
        assert!(w.air.wings.iter().all(|x| w.alive[x.owner as usize]));
        assert!(w.naval.fleet_registry.fleets.iter().all(|f| w.alive[f.owner as usize]));
    }
}

#[test]
fn reserve_planes_refill_wings() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let i = w.air.wings.iter().position(|x| x.owner == ger && x.wing_type == AirWingType::Fighter).unwrap();
    w.air.wings[i].count = 50; // 50 planes now sit in the reserve
    let (fighters, manpower) = (w.pools.fighters[ger as usize], w.pools.manpower[ger as usize]);
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.wings[i].count, 55);
    assert_eq!(w.pools.fighters[ger as usize], fighters, "no planes are created");
    assert_eq!(w.pools.manpower[ger as usize], manpower, "no manpower is spent");
    assert_eq!(crate::sim::air_navy::reserves(&w)[ger as usize].fighters, 45);
}

#[test]
fn deploying_a_wing_needs_reserve_planes_and_an_own_air_base() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let own = (0..w.st.states.len()).find(|&s| w.state_owner[s] == ger).unwrap() as u16;
    let foreign = (0..w.st.states.len()).find(|&s| w.state_owner[s] == pol).unwrap() as u16;
    let deploy = |base_state| {
        Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing {
            owner: CountryId(ger),
            base_state,
            wing_type: AirWingType::Fighter,
            count: 100,
        })
    };
    let wings = w.air.wings.len();
    assert_eq!(crate::sim::air_navy::reserves(&w)[ger as usize].fighters, 0);
    let _ = crate::sim::world_commands::apply_commands(&mut w, &[deploy(own)]);
    assert_eq!(w.air.wings.len(), wings, "every plane is already in a wing");
    w.pools.fighters[ger as usize] += 100;
    let _ = crate::sim::world_commands::apply_commands(&mut w, &[deploy(foreign)]);
    assert_eq!(w.air.wings.len(), wings, "not at another country's air base");
    let _ = crate::sim::world_commands::apply_commands(&mut w, &[deploy(own)]);
    assert_eq!(w.air.wings.len(), wings + 1);
    assert_eq!(crate::sim::air_navy::reserves(&w)[ger as usize].fighters, 0);
}

#[test]
fn air_wing_effect_in_an_unowned_state_is_ignored() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    w.state_owner[0] = aoww_types::CountryId(NONE);
    let (wings, fighters) = (w.air.wings.len(), w.pools.fighters.clone());
    let script =
        crate::pdx::Script::from_block(&crate::pdx::parse("1 = { add_air_wing = { type = fighter count = 10 } }").0, &Default::default());
    crate::script::effect_dispatch::run_effects(&mut w, &script, ger);
    assert_eq!(w.air.wings.len(), wings);
    assert_eq!(w.pools.fighters, fighters);
}

#[test]
fn submarines_outside_fleets_cannot_raid_without_a_location() {
    let (mut w, data) = crate::testkit::coastal_world(WarMode::Historical);
    let (ger, pol) = (data.tag("GER").unwrap() as usize, data.tag("POL").unwrap() as usize);
    // POL raids with a fleet; GER's submarines are in no fleet.
    w.naval.fleet_registry.fleets.retain(|f| f.owner as usize != ger);
    w.pools.ships[ger] = 0;
    w.pools.submarines[ger] = 50;
    w.pools.convoys[pol] = 300;
    let hoisted = w.day as u64 * 24;
    naval_operations_hour(&mut w, hoisted);
    assert!(w.war.zones.raiders.iter().any(|z| z[pol] > 0), "POL's fleet raids at sea");
    let before = w.pools.convoys[pol];
    naval_raiding(&mut w);
    assert_eq!(w.pools.convoys[pol], before, "idle reserves cannot raid any route");
}

#[test]
fn fleet_raiders_cannot_strike_idle_convoy_stock() {
    let (mut w, data) = crate::testkit::coastal_world(WarMode::Historical);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let fleet = |id, owner, mission, screens, submarines| Fleet {
        id,
        owner,
        base_prov: 0,
        target_zone: Some(0),
        mission,
        capitals: 0,
        screens,
        submarines,
        mission_efficiency: 100,
    };
    w.naval.fleet_registry.fleets =
        vec![fleet(1, ger, NavalMission::ConvoyRaiding, 0, 40), fleet(2, pol, NavalMission::ConvoyEscort, 20, 0)];
    w.pools.fuel.fill(1_000_000);
    w.pools.convoys[pol as usize] = 500;
    let expected = 0; // No trade or voyage is deployed: all 500 hulls are idle.
    let hoisted = w.day as u64 * 24;
    naval_operations_hour(&mut w, hoisted);
    assert_eq!(500 - w.pools.convoys[pol as usize], expected);
}

#[test]
fn naval_losses_follow_the_screen_ratio() {
    let screened = NavalForce { capitals: 2, screens: 10, submarines: 0 };
    let enemy = NavalForce { capitals: 10, screens: 0, submarines: 0 };
    // 80 firepower / 25 = 3 hits, all absorbed by screens.
    assert_eq!(screened.losses_against(enemy, 25), NavalForce { capitals: 0, screens: 3, submarines: 0 });
    let exposed = NavalForce { capitals: 4, screens: 2, submarines: 5 };
    let hunters = NavalForce { capitals: 10, screens: 20, submarines: 0 };
    // 120 / 25 = 4 hits: 1 capital, 2 screens; 20 enemy screens sink 3 submarines.
    assert_eq!(exposed.losses_against(hunters, 25), NavalForce { capitals: 1, screens: 2, submarines: 3 });
}

#[test]
fn air_combat_happens_only_where_both_sides_fly() {
    let (cols, rows) = (12, 6);
    let mut data = crate::testkit::grid_data(cols, rows, &["GER", "POL"], 2, 2);
    data.defines.air_zone_px = 30.0; // 4 × 2 air zones on the 120 × 60 map
    // This hand-derived dogfight isolates settlement/zone eligibility from night.
    data.defines.air_attack_night_factor = 1.0;
    crate::testkit::full_air_detection(&mut data.defines);
    // These fixtures check sortie, cap and allocation mechanics with hand values in 60s.
    data.defines.air_plane_hp_per_defence = 60.0;
    data.defines.air_wing_experience_min = Default::default();
    data.defines.air_wing_experience_max = Default::default();
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(cols, rows, 0)), &data, WarMode::None, 1.0);
    assert!(w.st.num_air_zones >= 3);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.wars.declare(ger, pol);
    let wing = |id, owner, zone| AirWing {
        id,
        owner,
        base_state: (0..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(owner))).unwrap() as u16,
        wing_type: AirWingType::Fighter,
        count: 200,
        target_zone: Some(zone),
        mission: AirMission::AirSuperiority,
        mission_efficiency: 100,
        days_in_zone: 90,
    };
    let fight = |zones: [u16; 2]| {
        let mut w = w.clone();
        w.air.wings = vec![wing(1, ger, zones[0]), wing(2, pol, zones[1])];
        crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
        w.pools.fighters.fill(200);
        aoww_core::testkit::scenarios::air_combat(&mut w);
        (w.pools.fighters[ger as usize], w.pools.fighters[pol as usize])
    };
    assert_eq!(fight([0, 2]), (200, 200), "different zones: no dogfight");
    // Same zone: 200 fighters * 0.2 * 3 combats / (defence 1 * 60) = 2 lost each on average (the synthetic data
    // defines no aircraft, so both fly the neutral model). Each combat rounds its fraction with a random draw, so
    // a side loses one plane either way of that. Old rule: 3% of the other's 200 fighters plus one = 7 each.
    let (ger_left, pol_left) = fight([1, 1]);
    assert!((197..=199).contains(&ger_left) && (197..=199).contains(&pol_left), "({ger_left}, {pol_left})");
}

#[test]
fn railway_bomb_damage_queues_unique_repairs_and_restores_supply_after_save() {
    let (cols, rows) = (6, 4);
    let mut map = crate::testkit::grid_map(cols, rows, 0);
    let (cap, mid, hub_p) = (1, 2, 3);
    map.railways = vec![crate::map::Railway { level: 2, provinces: vec![cap, mid, hub_p] }];
    map.supply_nodes = vec![(1, hub_p)];
    (map.rail_start, map.rail_adj, map.rail_level) = crate::map::build_rail_graph(&map.railways, map.num_provinces());
    let map = Arc::new(map);
    let mut data = crate::testkit::grid_data(cols, rows, &["GER", "POL"], 2, 2);
    // Capital output also caps every node (NSupply); keep the railway the bottleneck.
    data.defines.capital_supply_base = 20.0;
    let ger = data.tag("GER").unwrap();
    let mut w = crate::sim::new_world(map.clone(), &data, WarMode::None, 1.0);
    w.capital[ger as usize] = aoww_types::ProvinceId(cap);
    rail_capacity_to_hubs(&mut w);
    assert_eq!(w.logistics.hub_supply[hub_p as usize], 15.0);

    assert!(damage_railway_edge(&mut w, mid, hub_p));
    rail_capacity_to_hubs(&mut w);
    assert_eq!(w.logistics.hub_supply[hub_p as usize], 10.0);
    assert!(damage_railway_edge(&mut w, mid, hub_p));
    rail_capacity_to_hubs(&mut w);
    assert_eq!(w.logistics.hub_supply[hub_p as usize], 5.0, "a fully damaged but existing railway carries the vanilla minimum flow");
    assert_eq!(
        crate::sim::supply::railway::railway_queueable_levels(&w, ger, mid, hub_p),
        3,
        "damaged built track must not be counted as free construction space"
    );
    assert_eq!(damaged_building_levels(&w, ger), 2);
    assert_eq!(queue_repairs(&mut w, ger), 2);
    assert_eq!(queue_repairs(&mut w, ger), 0);
    assert_eq!(crate::country_ai::unqueued_repair_levels(&w, ger), 0);

    let path = save_path("railway_damage");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = crate::sim::new_world(map, &data, WarMode::None, 1.0);
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(crate::sim::supply::railway::railway_edge_damage(&loaded, mid, hub_p), 2);
    assert_eq!(loaded.production.build_queue[ger as usize].iter().filter(|p| p.repair && p.kind == BuildingKind::Railway).count(), 2);
    rail_capacity_to_hubs(&mut loaded);
    assert_eq!(loaded.logistics.hub_supply[hub_p as usize], 5.0, "fully damaged railway flow survives save/load");

    for supply in [10.0, 15.0] {
        let project = loaded.production.build_queue[ger as usize].remove(0);
        assert!(complete_project(&mut loaded, ger, project));
        rail_capacity_to_hubs(&mut loaded);
        assert_eq!(loaded.logistics.hub_supply[hub_p as usize], supply);
    }
    assert_eq!(crate::sim::supply::railway::railway_edge_damage(&loaded, mid, hub_p), 0);
    assert!(railway_graph_valid(&loaded));
}

/// Sea imports deliver only what the surviving convoys carry.
#[test]
fn sea_imports_shrink_without_convoys() {
    let (cols, rows) = (12, 6);
    let mut data = crate::testkit::grid_data(cols, rows, &["GER", "POL"], 2, 2);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    // The seller must actually offer the 16 units this shipping test buys.
    data.states.iter_mut().find(|s| s.owner == Some(pol)).unwrap().resources[res::TUNGSTEN] = 100;
    data.autonomy_states.iter_mut().find(|level| level.id == "autonomy_puppet").unwrap().autonomy_gain_global_factor = -0.3;
    let mut map = crate::testkit::grid_map(cols, rows + 1, 1);
    // A water channel separates the two capitals but joins both coasts.
    for y in 0..rows {
        map.defs[1 + y * cols + 5].kind = crate::map::ProvKind::Sea;
    }
    let mut w = crate::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    let st = Arc::get_mut(&mut w.st).unwrap();
    for p in 0..w.controller.len() {
        if st.map.defs[p].coastal {
            st.naval_bases[p] = 1;
        }
    }
    w.commerce.trade.trade_manual[ger as usize] = true;
    w.pools.convoys[ger as usize] = 0;
    w.diplomacy.subjects.overlord[pol as usize] = Some(ger);
    w.diplomacy.subjects.autonomy_state[pol as usize] = "autonomy_puppet".into();
    w.diplomacy.subjects.autonomy_freedom[pol as usize] = 5_000;
    w.countries.country_mods[pol as usize].autonomy_gain_trade_factor = -0.2;
    // Two deals of 8 tungsten shipped over sea (1.6 convoys needed).
    w.commerce.trade.trades[ger as usize].push(Trade { seller: pol, res: res::TUNGSTEN as u8, factories: 2, manual: true, sea: true });
    trade(&mut w);
    assert_eq!(w.commerce.trade.res_imported[ger as usize][res::TUNGSTEN], 0, "no convoys, nothing delivered");
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[pol as usize], 5_000, "an undelivered shipment grants no autonomy");
    w.pools.convoys[ger as usize] = 1;
    trade(&mut w);
    // 1 convoy carries 1/1.6 of the shipment: 16 × 0.625 = 10 units.
    assert_eq!(w.commerce.trade.res_imported[ger as usize][res::TUNGSTEN], 10);
    for _ in 0..19 {
        trade(&mut w);
    }
    assert_eq!(
        w.diplomacy.subjects.autonomy_freedom[pol as usize], 5_001,
        "fractional daily autonomy points accumulate at the configured 5000-point scale"
    );
    assert_eq!(
        w.diplomacy.subjects.autonomy_freedom_remainder[pol as usize], 120_000,
        "only the unrounded 0.12 stored point remains after 20 daily deliveries"
    );
}
