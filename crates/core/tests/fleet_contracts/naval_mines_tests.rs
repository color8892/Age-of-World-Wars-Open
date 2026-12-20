use aoww_core::map::ProvKind;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::save::Bin;
use aoww_core::sim::CountryId;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::advance_naval_mines;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_navy::naval_mines::MINE_MICRO;
use aoww_navy::naval_mines::NavalMineRuntime;
use aoww_navy::naval_mines::mine_roll;
use aoww_sim_naval_air::naval_navigation::naval_fleet_province;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use std::collections::BTreeMap;
use std::sync::Arc;

fn mine_world() -> (World, u64) {
    let (mut w, ship, _) = aoww_core::testkit::observation::navy();
    // Complete the real arrival's movement receipts before installing a
    // mine loadout or planting any field. No earlier voyage can hit a field
    // that is introduced only after arrival.
    advance_naval_mines(&mut w, 24);
    let hull = w.naval.runtime.ship(ShipId(ship)).unwrap().hull.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .hulls
        .get_mut(&hull)
        .unwrap()
        .stats
        .extend([("mines_planting".into(), 1.0), ("mines_sweeping".into(), 1.0)]);
    let real = w.naval.runtime.ship(ShipId(ship)).unwrap().fleet.unwrap();
    let sea = naval_fleet_province(&w, real).unwrap();
    assert_eq!(w.st.map.defs[sea as usize].kind, ProvKind::Sea);
    assert_eq!(w.st.prov_sea_zone[sea as usize], 0);
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 0).unwrap().mission = NavalMission::MineLaying;
    (w, ship)
}

#[test]
fn strategy_threat_is_local_to_exposed_fleets_and_weekly_convoy_losses() {
    let (mut w, _) = mine_world();
    let check = |w: &World, s: &str| aoww_core::script::conditions::trigger(w, &aoww_core::testkit::script(s), 0);
    w.wars.end_all(0);
    let cap = aoww_navy::naval_mines::mine_daily_micro(w.st.defines.naval_mines.capacity);
    assert!(cap > 0);
    w.naval.mine_runtime.plant(1, 0, cap / 2, cap);
    assert_eq!(check(&w, "mine_threat > 0.2"), Some(false));
    w.wars.declare(0, 1);
    assert_eq!(check(&w, "mine_threat > 0.2"), Some(true));
    assert_eq!(check(&w, "mine_threat > 0.5"), Some(false));
    w.naval.fleet_registry.fleets.retain(|f| f.owner != 0);
    assert_eq!(check(&w, "mine_threat > 0.2"), Some(false));
    w.countries.weekly_convoys_lost[0] = 2;
    w.pools.convoys[0] = 8;
    assert_eq!(check(&w, "convoy_threat > 0.2"), Some(false));
    w.pools.convoys[0] = 7;
    assert_eq!(check(&w, "convoy_threat > 0.2"), Some(true));
    w.countries.weekly_convoys_lost[0] = 0;
    w.pools.convoys[0] = 0;
    assert_eq!(check(&w, "convoy_threat = 0"), Some(true));
}

#[test]
fn hourly_relation_lookup_tracks_changes_between_ticks() {
    let (mut w, _) = mine_world();
    w.day = 1;
    w.wars.end_all(0);
    advance_naval_mines(&mut w, 25);
    assert!(w.naval.mine_runtime.fields.is_empty());
    w.wars.declare(0, 1);
    advance_naval_mines(&mut w, 26);
    assert!(!w.naval.mine_runtime.fields.is_empty());
    let fields = w.naval.mine_runtime.fields.clone();
    w.wars.end_all(0);
    advance_naval_mines(&mut w, 27);
    assert_eq!(w.naval.mine_runtime.fields, fields);
}

#[test]
fn naval_mines_actual_ship_day_output_missing_module_and_duplicate_hour() {
    let (mut w, ship) = mine_world();
    for hour in 25..49 {
        w.day = (hour / 24) as u32;
        advance_naval_mines(&mut w, hour);
    }
    assert_eq!(w.naval.mine_runtime.fields[0].mines, 10_000);
    let before = w.naval.mine_runtime.clone();
    advance_naval_mines(&mut w, 48);
    assert_eq!(w.naval.mine_runtime, before);
    let hull = w.naval.runtime.ship(ShipId(ship)).unwrap().hull.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut(&hull).unwrap().stats.remove("mines_planting");
    advance_naval_mines(&mut w, 49);
    assert_eq!(w.naval.mine_runtime.fields[0].mines, 10_000);
    // Leaving the actual target zone cannot lay mines from a mission tag.
    w.naval.navigation_runtime.fleets.clear();
    advance_naval_mines(&mut w, 50);
    assert_eq!(w.naval.mine_runtime.fields[0].mines, 10_000);
}

#[test]
fn naval_mines_actual_sweeper_daily_budget_preserves_friendly_field() {
    let (mut w, _) = mine_world();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 0).unwrap().mission = NavalMission::MineSweeping;
    w.naval.mine_runtime.plant(1, 0, 100_000, 1_000_000_000);
    w.naval.mine_runtime.plant(0, 0, 20_000, 1_000_000_000);
    for h in 25..49 {
        w.day = (h / 24) as u32;
        advance_naval_mines(&mut w, h);
    }
    assert_eq!(w.naval.mine_runtime.fields.iter().filter(|f| f.owner != 0).map(|f| f.mines).sum::<u64>(), 91_000);
    assert_eq!(w.naval.mine_runtime.fields.iter().find(|f| f.owner == 0).unwrap().mines, 20_000);
}

fn arrive_dominance_fleets(w: &mut World, fleets: &[u32]) -> u64 {
    // A destination tag grants no presence. Navigate the newly registered
    // capitals before beginning the measured 24 mine-production hours.
    let start = w.day as u64 * 24;
    w.pools.fuel.fill(100_000);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(w, start);
    advance_naval_navigation(w, start);
    for hour in start + 1..=start + 24 {
        w.day = (hour / 24) as u32;
        w.event_queue.script_military_hour = Some(hour);
        aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(w, hour);
        advance_naval_navigation(w, hour);
        if fleets
            .iter()
            .all(|&id| w.naval.fleet_registry.fleets.iter().find(|f| f.id == id).is_some_and(|f| naval_order_zone(w, f) == Some(0)))
        {
            w.event_queue.script_military_hour = None;
            return hour + 1;
        }
    }
    panic!("dominance fleets must physically reach the synthetic sea zone");
}

#[test]
fn naval_mines_native_dominance_bonus_applies_to_the_dominant_owner_only() {
    use aoww_core::naval_ship_catalog::HullDef;
    use aoww_core::naval_ship_catalog::ShipRole;
    use aoww_core::naval_ship_runtime::ShipDraft;
    let (mut w, _) = mine_world();
    // A patrolling capital of owner 0 gives it the zone's naval dominance
    // (50 points over the enemy submarine), while the mine fleet itself
    // contributes no presence. NAVAL_DOMINANCE_MINES_PLANTING_BONUS=0.2.
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    catalog.hulls.insert(
        "search_capital".into(),
        HullDef {
            name: "search_capital".into(),
            ship_kind: Some("capital_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 1000.0), ("naval_speed".into(), 30.0), ("surface_visibility".into(), 20.0)]),
            ..Default::default()
        },
    );
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let capital = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "search_capital".into(),
            role: ShipRole::Capital,
            hull: "search_capital".into(),
            variant: None,
            name: "dominance_capital".into(),
            fleet: None,
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[capital.0]).unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.target_zone = Some(0);
    f.mission = NavalMission::Patrol;
    f.mission_efficiency = 100;
    f.capitals = 1;
    let start = arrive_dominance_fleets(&mut w, &[fleet]);
    for h in start..start + 24 {
        w.day = (h / 24) as u32;
        advance_naval_mines(&mut w, h);
    }
    assert_eq!(w.naval.mine_runtime.fields[0].mines, 12_000);
    // The same fleet without a dominance holder lays at the native rate.
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::Hold;
    for h in start + 24..start + 48 {
        w.day = (h / 24) as u32;
        advance_naval_mines(&mut w, h);
    }
    assert_eq!(w.naval.mine_runtime.fields[0].mines, 22_000);
}

#[test]
fn naval_mines_dominance_sweeping_does_not_borrow_another_owners_bonus() {
    use aoww_core::naval_ship_catalog::HullDef;
    use aoww_core::naval_ship_catalog::ShipRole;
    use aoww_core::naval_ship_runtime::ShipDraft;
    let (mut w, _) = mine_world();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 0).unwrap().mission = NavalMission::MineSweeping;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.insert(
        "sweep_dominance_capital".into(),
        HullDef {
            name: "sweep_dominance_capital".into(),
            ship_kind: Some("capital_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 1000.0), ("naval_speed".into(), 30.0), ("surface_visibility".into(), 20.0)]),
            ..Default::default()
        },
    );
    let mut fleets = Vec::new();
    for owner in [0, 1] {
        let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == owner).unwrap();
        let capital = w
            .naval
            .runtime
            .register(ShipDraft {
                owner,
                class: "sweep_dominance_capital".into(),
                role: ShipRole::Capital,
                hull: "sweep_dominance_capital".into(),
                variant: None,
                name: format!("sweep_dominance_{owner}"),
                fleet: None,
                home_port: Some(port),
                hp: 1000.0,
                hp_max: 1000.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap();
        let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(owner), port, &[capital.0]).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
        f.target_zone = Some(0);
        f.capitals = 1;
        f.mission = NavalMission::Patrol;
        fleets.push(fleet);
    }
    let start = arrive_dominance_fleets(&mut w, &fleets);
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleets[0]).unwrap().mission = NavalMission::Hold;
    w.naval.mine_runtime.plant(1, 0, 100_000, 1_000_000_000);
    w.naval.mine_runtime.plant(0, 0, 20_000, 1_000_000_000);
    for h in start..start + 24 {
        w.day = (h / 24) as u32;
        advance_naval_mines(&mut w, h);
    }
    assert_eq!(w.war.zones.naval_supremacy[0].map(|x| x.0), Some(1));
    assert_eq!(
        w.naval.mine_runtime.fields.iter().find(|f| f.owner == 1).unwrap().mines,
        91_000,
        "another owner's dominance cannot accelerate the sweeper"
    );
    for f in &mut w.naval.fleet_registry.fleets {
        if f.id == fleets[0] {
            f.mission = NavalMission::Patrol;
        } else if f.id == fleets[1] {
            f.mission = NavalMission::Hold;
        }
    }
    for h in start + 24..start + 48 {
        w.day = (h / 24) as u32;
        advance_naval_mines(&mut w, h);
    }
    assert_eq!(w.war.zones.naval_supremacy[0].map(|x| x.0), Some(0));
    assert_eq!(
        w.naval.mine_runtime.fields.iter().find(|f| f.owner == 1).unwrap().mines,
        80_200,
        "the owner's dominance increases 9,000/day to 10,800/day exactly once"
    );
    assert_eq!(w.naval.mine_runtime.fields.iter().find(|f| f.owner == 0).unwrap().mines, 20_000);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary defines")]
fn naval_mines_native_dominance_defines_are_loaded() {
    let dir = aoww_core::testkit::game_dir().expect("installed data is required");
    let rules = aoww_core::defines::load(&dir).unwrap().naval_mines;
    assert_eq!(rules.dominance_planting, 0.2);
    assert_eq!(rules.dominance_sweeping, 0.2);
}

#[test]
fn naval_mines_only_actual_sailing_contacts_consume_and_damage_once() {
    let (mut w, ship) = mine_world();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 0).unwrap().mission = NavalMission::Patrol;
    let capacity = 1_000_000_000;
    w.naval.mine_runtime.plant(1, 0, capacity, capacity);
    let hour = (26..525).find(|&h| mine_roll(ship, h, 0x6d696e65, 0.05)).unwrap();
    w.day = (hour / 24) as u32;
    advance_naval_mines(&mut w, hour - 1);
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hp, 1000.0);
    w.naval.mine_runtime.record_voyage(ship, 0, hour, &[0]);
    w.naval.mine_runtime.record_voyage(ship, 0, hour, &[0]);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_mines.critical_chance = 1.0;
    advance_naval_mines(&mut w, hour);
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hp, 750.0);
    assert_eq!(w.naval.mine_runtime.fields[0].mines, capacity - MINE_MICRO);
    let before = w.naval.mine_runtime.clone();
    advance_naval_mines(&mut w, hour);
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hp, 750.0);
    assert_eq!(w.naval.mine_runtime, before);
}

#[test]
fn naval_mines_layer_damage_factor_scales_the_hit() {
    let (mut w, ship) = mine_world();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 0).unwrap().mission = NavalMission::Patrol;
    w.countries.country_mods[1].naval_mines_damage_factor = 1.0;
    let capacity = 1_000_000_000;
    w.naval.mine_runtime.plant(1, 0, capacity, capacity);
    let hour = (26..525).find(|&h| mine_roll(ship, h, 0x6d696e65, 0.05)).unwrap();
    w.day = (hour / 24) as u32;
    advance_naval_mines(&mut w, hour - 1);
    w.naval.mine_runtime.record_voyage(ship, 0, hour, &[0]);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_mines.critical_chance = 1.0;
    advance_naval_mines(&mut w, hour);
    // The plain hit takes 250 of 1000; +100% from the country that laid the mines doubles it.
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hp, 500.0);
}

#[test]
fn naval_mines_v165_carry_voyage_codec_and_old_write_guard() {
    let mut original = NavalMineRuntime::default();
    original.plant(1, 0, 100, 1000);
    original.hourly_budget(0, 1, 0, 0, 5);
    original.last_hour = Some(8);
    original.record_voyage(1, 0, 9, &[0]);
    let mut b = Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    b.item(&mut original);
    let mut reader = Bin::reader(b.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    let mut restored = NavalMineRuntime::default();
    reader.item(&mut restored);
    assert!(!reader.is_err());
    assert_eq!(restored, original);
    assert!(restored.validate(2, 1, 1000, 9));
    restored.carries[0].remainder = 24;
    assert!(!restored.validate(2, 1, 1000, 9));
}

#[test]
fn naval_mines_country_modifiers_scale_fleet_planting_and_effect_reduction() {
    let (mut w, _ship) = mine_world();
    w.countries.country_mods[0].mines_planting_by_fleets_factor = 1.0;
    for hour in 25..49 {
        w.day = (hour / 24) as u32;
        advance_naval_mines(&mut w, hour);
    }
    // Baseline without modifier was 10_000; with 1.0 (+100%) it is 20_000.
    assert_eq!(w.naval.mine_runtime.fields[0].mines, 20_000);
}
