//! Bounded witnesses for physical shore support in land combat. These tests
//! exercise the same front sides and damage accumulator used by `battle_one`.
use super::Command;
use super::CountryId;
use super::DivProfile;
use super::Division;
use super::DivisionKind;
use super::FULL;
use super::NONE;
use super::NavalMission;
use super::WarMode;
use super::WeatherCondition;
use super::World;
use super::naval_shore;
use crate::map::ProvKind;
use crate::naval_ship_catalog::HullDef;
use crate::naval_ship_catalog::ModuleDef;
use crate::naval_ship_catalog::ShipCatalog;
use crate::naval_ship_catalog::ShipRole;
use crate::naval_ship_catalog::SlotDef;
use crate::naval_ship_runtime::ShipDraft;
use crate::naval_ship_runtime::ShipRuntime;
use crate::testkit::scenarios::advance_naval_navigation;
use aoww_core::game_data::GameData;
use aoww_core::testkit::scenarios::set_fleet_hold;
use aoww_sim_land::combat;
use aoww_sim_land::combat::BattleView;
use aoww_sim_land::combat::CombatExtras;
use aoww_sim_land::combat::View;
use aoww_sim_land::combat::side::Side;
use aoww_sim_land::combat::side::apply_shore_bombardment;
use aoww_sim_naval_air::naval_navigation::naval_fleet_province;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::Arc;

fn shore_source(ship: u64, owner: u16, province: u32, power: f64) -> naval_shore::NavalShoreSource {
    naval_shore::NavalShoreSource { ship, owner, fleet: 10, province, heavy: 0.0, light: 1.0, power }
}

fn coastal_positions(w: &World) -> (u32, u32, u32) {
    // On the 12x7 coastal test map, x=5 belongs to GER and x=6 to POL.
    // The final land row touches the first sea row.
    let target = 1 + 5 * 12 + 6;
    let from = target - 1;
    let sea = target + 12;
    assert_eq!(w.controller[target as usize], 1);
    assert_eq!(w.controller[from as usize], 0);
    assert_eq!(w.st.map.defs[target as usize].kind, ProvKind::Land);
    assert_eq!(w.st.map.defs[sea as usize].kind, ProvKind::Sea);
    assert!(w.st.map.neighbors(target as usize).contains(&sea));
    (target, from, sea)
}

fn coastal_world_three() -> (World, GameData) {
    let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "ITA"], 2, 2);
    let world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    (world, data)
}

fn coastal_positions_three(w: &World) -> (u32, u32, u32) {
    // State ownership determines the frontier; tag-count bands do not split states.
    coastal_positions(w)
}

#[test]
fn shore_penalty_caps_adjacent_fire_and_excludes_other_fronts() {
    let (mut w, _) = coastal_world_three();
    let (target, _, sea) = coastal_positions_three(&w);
    w.wars.declare(0, 1);
    w.wars.declare(2, 0);
    w.wars.declare(2, 1);
    let snapshot = naval_shore::NavalShoreSnapshot {
        sources: vec![
            shore_source(1, 0, sea, 0.20),
            shore_source(2, 0, sea, 0.20),
            // This source is at war with the opposing front country (0), so
            // it is not attributed to the 0-vs-1 battle.
            shore_source(3, 2, sea, 0.20),
            // A valid enemy source too far away to support this province.
            shore_source(4, 0, sea - 2, 0.10),
        ],
    };
    let rules = &w.st.defines.naval_shore;
    let penalty = snapshot.penalty(&w.st.map, &w.wars, target, 1, &[0], rules);
    assert!((penalty - rules.cap as f32).abs() < 1e-6);
    let inland = target - 12;
    assert_eq!(snapshot.penalty(&w.st.map, &w.wars, inland, 1, &[0], rules), 0.0);
    assert_eq!(snapshot.penalty(&w.st.map, &w.wars, target, 1, &[], rules), 0.0);
}

#[test]
fn shore_multiplier_reduces_both_fronts_only_for_an_eligible_enemy_source() {
    let (mut w, _) = coastal_world_three();
    let (target, _, sea) = coastal_positions_three(&w);
    w.wars.declare(0, 1);
    w.wars.declare(2, 0);
    let snapshot = naval_shore::NavalShoreSnapshot { sources: vec![shore_source(1, 0, sea, 0.05), shore_source(2, 2, sea, 0.04)] };
    let divs = vec![
        Division { id: 10, owner: aoww_types::CountryId(0), loc: target - 1, strength: FULL, org: FULL, ..Default::default() },
        Division { id: 11, owner: aoww_types::CountryId(1), loc: target, strength: FULL, org: FULL, ..Default::default() },
    ];
    let mut dummy_org = Vec::new();
    let mut dummy_strength = Vec::new();
    let shore_penalty = aoww_core::sim::test_runtime::CoreNavalShorePenalty(&snapshot);
    let bt = BattleView {
        targeted_combat: &[],
        extras: CombatExtras { naval_shore: Some(&shore_penalty), ..Default::default() },
        peace_credit: None,
        intel_credit: None,
        active_ciphers: &[],
        paradrops: &[],
        day: 0,
        landings: &[],
        hour: 0,
        divisions: &divs,
        div_start: &[],
        div_list: &[],
        tc: &[],
        named_combat: &HashMap::new(),
        orders: &[],
        dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut dummy_org),
        dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut dummy_strength),
        reserve: None,
    };
    let profile = DivProfile::fallback(DivisionKind::Infantry);
    let mut att = Side { front: vec![(0, profile, 1.0, 1.0)], ..Default::default() };
    let mut def = Side { front: vec![(1, profile, 1.0, 1.0)], ..Default::default() };
    let st = &w.st;
    let view = View {
        st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &[],
        soft_attack: &[],
        defense: &[],

        cas: &[],

        weather: &[],
        land_forts: &[],
        coastal_forts: &[],
        prov_entrench: &[],
        zone_air_superiority: &[],

        air_wings: &[],
    };
    apply_shore_bombardment(&view, &bt, target as usize, &mut att, &mut def);
    assert!((att.front[0].2 - 0.96).abs() < 1e-6);
    assert!((att.front[0].3 - 0.96).abs() < 1e-6);
    assert!((def.front[0].2 - 0.95).abs() < 1e-6);
    assert!((def.front[0].3 - 0.95).abs() < 1e-6);

    // The attacker is supplied by country 1 but fights as receiver 0.
    // Own receiver-0 guns must not hit it; country-2 guns still do.
    let mut volunteer_divs = divs.clone();
    volunteer_divs[0].owner = aoww_types::CountryId(1);
    let volunteer_bt = BattleView {
        divisions: &volunteer_divs,
        reserve: None,
        extras: CombatExtras { volunteer_belligerents: &[(10, 0)], ..bt.extras },
        ..bt
    };
    let mut volunteer_att = Side { front: vec![(0, profile, 1.0, 1.0)], ..Default::default() };
    let mut volunteer_def = Side { front: vec![(1, profile, 1.0, 1.0)], ..Default::default() };
    apply_shore_bombardment(&view, &volunteer_bt, target as usize, &mut volunteer_att, &mut volunteer_def);
    assert!((volunteer_att.front[0].2 - 0.96).abs() < 1e-6);
    assert!((volunteer_att.front[0].3 - 0.96).abs() < 1e-6);
    assert!((volunteer_def.front[0].2 - 0.95).abs() < 1e-6);
    assert!((volunteer_def.front[0].3 - 0.95).abs() < 1e-6);

    // With no physical snapshot, the legacy/default path has no shore penalty.
    let bt_without_source = BattleView { extras: CombatExtras::default(), ..bt };
    let mut att_plain = Side { front: vec![(0, profile, 1.0, 1.0)], ..Default::default() };
    let mut def_plain = Side { front: vec![(1, profile, 1.0, 1.0)], ..Default::default() };
    apply_shore_bombardment(&view, &bt_without_source, target as usize, &mut att_plain, &mut def_plain);
    assert!((att_plain.front[0].2 - 1.0).abs() < 1e-6);
    assert!((att_plain.front[0].3 - 1.0).abs() < 1e-6);
    assert!((def_plain.front[0].2 - 1.0).abs() < 1e-6);
    assert!((def_plain.front[0].3 - 1.0).abs() < 1e-6);
}

fn battle_damage(snapshot: Option<&naval_shore::NavalShoreSnapshot>) -> (i32, i32, i32, i32) {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    let (target, from, _) = coastal_positions(&w);
    w.wars.declare(0, 1);
    let n = w.controller.len();
    let mut divs = (0..3)
        .map(|i| Division {
            id: 100 + i,
            owner: aoww_types::CountryId(0),
            loc: from,
            strength: FULL,
            org: FULL,
            manual: true,
            next: target,
            ..Default::default()
        })
        .collect::<Vec<_>>();
    divs.push(Division { id: 200, owner: aoww_types::CountryId(1), loc: target, strength: FULL, org: FULL, ..Default::default() });
    let mut start = vec![0; n + 1];
    let mut list = vec![0; divs.len()];
    let mut fill = vec![0; n + 1];
    combat::index_divisions(&divs, &mut start, &mut list, &mut fill);
    let empty_i32 = vec![0; w.st.n_countries];
    let prov_def = vec![0; n];
    let weather = vec![WeatherCondition::Clear; n];
    let zero_u8 = vec![0; n];
    let view = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &prov_def,
        soft_attack: &[],
        defense: &[],

        cas: &empty_i32,

        weather: &weather,
        land_forts: &zero_u8,
        coastal_forts: &zero_u8,
        prov_entrench: &zero_u8,
        zone_air_superiority: &[],

        air_wings: &[],
    };
    let (mut org, mut strength) = (vec![0; divs.len()], vec![0; divs.len()]);
    let shore_penalty = snapshot.map(aoww_core::sim::test_runtime::CoreNavalShorePenalty);
    {
        let bt = BattleView {
            targeted_combat: &[],
            extras: CombatExtras {
                naval_shore: shore_penalty.as_ref().map(|p| p as &dyn aoww_sim_land::combat::NavalShorePenalty),
                ..Default::default()
            },
            peace_credit: None,
            intel_credit: None,
            active_ciphers: &[],
            paradrops: &[],
            day: 1,
            landings: &[],
            hour: 24,
            divisions: &divs,
            div_start: &start,
            div_list: &list,
            tc: &[],
            named_combat: &HashMap::new(),
            orders: &[],
            dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut org),
            dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut strength),
            reserve: None,
        };
        let _ = aoww_core::sim::test_runtime::battle_one(&view, &bt, target as usize, 0);
    }
    (strength[..3].iter().map(|v| v.abs()).sum(), org[..3].iter().map(|v| v.abs()).sum(), strength[3].abs(), org[3].abs())
}

#[test]
fn battle_one_shore_fire_changes_real_org_and_strength_packets() {
    let (w, _) = crate::testkit::coastal_world(WarMode::None);
    let (target, _, sea) = coastal_positions(&w);
    let mut war = w.wars.clone();
    war.declare(0, 1);
    let snapshot = naval_shore::NavalShoreSnapshot { sources: vec![shore_source(1, 0, sea, 0.12)] };
    let baseline = battle_damage(None);
    let bombarded = battle_damage(Some(&snapshot));
    assert!(baseline.0 > 0 && baseline.1 > 0 && baseline.2 > 0 && baseline.3 > 0, "both sides must receive real damage");
    assert!(bombarded.0 < baseline.0, "the supporting navy reduces the attacked country's return fire");
    assert!(bombarded.1 < baseline.1, "the supporting navy reduces the attacked country's return-fire organisation loss");
    assert!(bombarded.2 > baseline.2, "reduced defence lets the opposing frontage inflict more damage");
    assert!(bombarded.3 > baseline.3, "the actual organisation packet also reflects reduced defence");
    assert_eq!(snapshot.penalty(&w.st.map, &war, target, 1, &[0], &w.st.defines.naval_shore), 0.12);
}

#[test]
fn naval_shore_snapshot_uses_a_real_stationary_hold_ship() {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.wars.declare(0, 1);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.naval.hold_orders.clear();
    w.pools.ships.fill(0);
    w.pools.fuel[0] = 100_000;
    w.pools.max_fuel[0] = 200_000;
    let port = w.st.naval_base_provinces.iter().copied().find(|&p| w.controller[p as usize] == 0).unwrap();
    let sea = *w.st.map.neighbors(port as usize).iter().find(|&&p| w.st.map.defs[p as usize].kind == ProvKind::Sea).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "shore_hull".into(),
        HullDef {
            name: "shore_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("build_cost_ic".into(), 20.0),
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 10.0),
                ("fuel_consumption".into(), 10.0),
            ]),
            default_modules: BTreeMap::from([("gun".into(), "shore_gun".into())]),
            slots: Some(BTreeMap::from([("gun".into(), SlotDef { categories: vec!["gun".into()], required: true, ..Default::default() })])),
            ..Default::default()
        },
    );
    catalog.modules.insert(
        "shore_gun".into(),
        ModuleDef {
            name: "shore_gun".into(),
            category: Some("gun".into()),
            add_stats: BTreeMap::from([("build_cost_ic".into(), 1.0), ("lg_attack".into(), 4.0)]),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut w.st).naval_catalog = Arc::new(catalog);
    Arc::make_mut(&mut w.st).naval_bases[port as usize] = 2;
    {
        let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
        let offset = map.neighbors(port as usize).iter().position(|&p| p == sea).unwrap();
        let index = map.adj_start[port as usize] as usize + offset;
        map.adj_len_m[index] = 1_000;
        let reverse = map.neighbors(sea as usize).iter().position(|&p| p == port).unwrap();
        map.adj_len_m[map.adj_start[sea as usize] as usize + reverse] = 1_000;
    }
    w.capital[0] = aoww_types::ProvinceId(port);
    aoww_core::testkit::scenarios::supply(&mut w);
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "shore_hull".into(),
            variant: None,
            name: "Shore witness".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    let fleet = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let zone = w.st.prov_sea_zone[sea as usize];
    assert_ne!(zone, NONE);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(zone),
        }),
    );
    let rules = &w.st.defines.supply_routing;
    let (flow, capacity) = (rules.navy_max_fuel_flow_mult, rules.unit_fuel_capacity_hours);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_max_fuel_flow_mult = capacity;
    w.event_queue.script_military_hour = Some(0);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).supply_routing.navy_max_fuel_flow_mult = flow;
    w.event_queue.script_military_hour = Some(1);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 1);
    advance_naval_navigation(&mut w, 1);
    let naval_id = w.naval.fleets[&fleet];
    assert_eq!(naval_fleet_province(&w, naval_id), Some(sea), "the ship must physically reach the sea province");
    crate::sim::naval_hold::fleet_hold_order_check(&w, CountryId(0), fleet, true).unwrap();
    set_fleet_hold(&mut w, CountryId(0), fleet, true).unwrap();
    let snapshot = crate::sim::naval_shore::naval_shore_snapshot(&w, 12);
    let source = snapshot.sources.iter().find(|s| s.ship == ship).expect("eligible Hold ship is a physical source");
    assert_eq!(source.owner, 0);
    assert_eq!(source.fleet, fleet);
    assert_eq!(source.province, sea);
    assert!(source.light > 0.0 && source.power > 0.0);
}
