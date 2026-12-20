use aoww_core::naval_ship_catalog::DlcSet;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ModuleDef;
use aoww_core::naval_ship_catalog::NamedVariant;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::VariantCondition;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRole;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::naval_ship_runtime::SinkRequest;
use aoww_core::save::Bin;
#[cfg(test)]
use aoww_core::sim::CommandError;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::LicenseCatalog;
use aoww_core::sim::LicenseSource;
use aoww_core::sim::ProductionLine;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::licenses::license_versions::ONWARD_LICENSING;
use aoww_core::sim::licenses::license_versions::licensed_mio_is_buyer_bound;
use aoww_core::sim::mio::mio_design_change_xp;
use aoww_core::sim::mio::mio_task_room;
use aoww_core::sim::naval_construction::NavalEquipmentSnapshot;
use aoww_core::sim::naval_construction::work_orders::NavalStrikeSync;
use aoww_core::sim::naval_construction::work_orders::naval_order_design;
use aoww_core::sim::naval_construction::work_orders::naval_order_resources;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::activate_pending_naval_history;
use aoww_core::testkit::scenarios::apply_named_naval_port_damage;
use aoww_core::testkit::scenarios::energy_report;
use aoww_core::testkit::scenarios::init_mios;
use aoww_core::testkit::scenarios::initialize_naval_history;
use aoww_core::testkit::scenarios::initialize_naval_ships;
use aoww_core::testkit::scenarios::naval_repair_schedule;
use aoww_core::testkit::scenarios::naval_resource_need;
use aoww_core::testkit::scenarios::naval_work_day;
use aoww_core::testkit::scenarios::production_licensing_valid;
use aoww_core::testkit::scenarios::queue_named_ship_with_mio;
use aoww_core::testkit::scenarios::queue_ship_refit_with_mio;
use aoww_core::testkit::scenarios::resolve_history_mio;
use aoww_core::testkit::scenarios::resolve_naval_license_version;
use aoww_core::testkit::scenarios::resolve_naval_work_design;
#[cfg(test)]
use aoww_core::testkit::scenarios::set_naval_manufacturer;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::trade;
use aoww_core::testkit::scenarios::unlock_mio_trait;
use aoww_core::testkit::scenarios::validate_naval_production_design;
use aoww_sim_naval_air::naval_construction::naval_format_ship_name;
use aoww_sim_naval_air::naval_construction::naval_name_format_number;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;
fn yard() -> (World, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0][2] = 3;
    let port = w.st.naval_base_provinces.iter().copied().find(|p| w.controller[*p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "test_hull".into(),
        HullDef {
            name: "test_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("build_cost_ic".into(), 10.0), ("max_strength".into(), 25.0)]),
            resources: BTreeMap::from([("steel".into(), 1)]),
            default_modules: BTreeMap::from([("gun".into(), "gun1".into())]),
            slots: Some(BTreeMap::from([(
                "gun".into(),
                aoww_core::naval_ship_catalog::SlotDef { categories: vec!["gun".into()], required: true, ..Default::default() },
            )])),
            ..Default::default()
        },
    );
    for (name, cost, attack) in [("gun1", 1.0, 1.0), ("gun2", 3.0, 2.0)] {
        catalog.modules.insert(
            name.into(),
            ModuleDef {
                name: name.into(),
                category: Some("gun".into()),
                add_stats: BTreeMap::from([("build_cost_ic".into(), cost), ("lg_attack".into(), attack)]),
                ..Default::default()
            },
        );
    }
    let tag = w.st.tags[0].clone();
    catalog.variants.insert(
        (tag.clone(), "test_hull".into(), "New guns".into()),
        vec![NamedVariant {
            owner: tag,
            hull: "test_hull".into(),
            name: "New guns".into(),
            modules: BTreeMap::from([("gun".into(), "gun2".into())]),
            condition: VariantCondition::ALWAYS,
            ..Default::default()
        }],
    );
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.naval_catalog = std::sync::Arc::new(catalog);
    st.naval_bases[port as usize] = 1;
    (w, port)
}
fn ship(w: &mut World, port: u32, name: &str, hp: f32) -> u64 {
    let id = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "test_hull".into(),
            variant: None,
            name: name.into(),
            fleet: None,
            home_port: Some(port),
            hp,
            hp_max: 25.0,
            experience: 0.2,
            pride: false,
        })
        .unwrap();
    w.pools.ships[0] += 1;
    id.0
}

#[test]
fn powered_dockyard_bonus_scales_positive_sum_but_keeps_negative_penalty() {
    for (coal, ordinary, powered, expected) in [
        (0, 0.10, 0.10, 4.0),
        (3, 0.10, 0.10, 6.0),
        (0, -0.25, 0.125, 3.5),
        (3, -0.25, 0.125, 4.375),
        (0, 0.375, -0.125, 4.0),
        (3, 0.375, -0.125, 6.25),
    ] {
        let (mut w, port) = yard();
        w.buildings.state_civ.fill(0);
        w.buildings.state_mil.fill(0);
        w.resources.state_resources.fill([0; res::N]);
        w.commerce.trade.res_imported[0][res::COAL] = coal;
        let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
        let d = std::sync::Arc::make_mut(&mut st.defines);
        d.base_country_energy = 0.0;
        d.base_energy_cost = 1.0;
        d.energy_scaling_cost = 0.0;
        d.energy_per_coal = 1.0;
        w.countries.country_mods[0].dockyard_output = ordinary;
        w.countries.country_mods[0].dockyard_powered_output = powered;
        assert_eq!(energy_report(&w, 0).coverage, if coal == 0 { 0.0 } else { 1.0 });
        let order = aoww_core::sim::naval_construction::work_orders::queue_named_ship(
            &mut w,
            CountryId(0),
            "test_hull",
            None,
            "Powered output",
            port,
            2,
        )
        .unwrap();
        naval_work_day(&mut w, &[3, 0]);
        let work = w.naval.work.iter().find(|work| work.id == order).unwrap();
        assert!((work.progress - expected).abs() < 1e-4, "coal={coal} progress={}", work.progress);
    }
}

#[test]
fn equipment_rewards_instant_naval_stats_preserve_status_damage_and_queued_work() {
    let (mut w, port) = yard();
    let id = ship(&mut w, port, "Reward ship", 12.5);
    let before = w.naval.runtime.ship(ShipId(id)).unwrap().clone();
    aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(0),
        "test_hull",
        None,
        "Queued reward ship",
        port,
        2,
    )
    .unwrap();
    let cost = w.naval.work.last().unwrap().cost;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("add_equipment_bonus = { bonus = { test_hull = { max_strength = 0.2 lg_attack = 0.5 build_cost_ic = -0.1 instant = yes } } }").0,&Default::default()),0);
    let after = w.naval.runtime.ship(ShipId(id)).unwrap();
    assert_eq!(before.status, after.status);
    assert_eq!(before.variant, after.variant);
    assert_eq!(before.fleet, after.fleet);
    assert!((after.hp_max - before.hp_max * 1.2).abs() < 1e-5);
    assert!((after.hp / after.hp_max - before.hp / before.hp_max).abs() < 1e-6);
    assert!((w.naval.work.last().unwrap().cost - cost * 0.9).abs() < 1e-5);
    assert_eq!(w.naval.equipment_snapshots[&id].rewards.bonus("lg_attack"), 0.5);
}
#[test]
fn equipment_rewards_noninstant_naval_bonus_does_not_upgrade_base_hull_queueing() {
    let (mut w, port) = yard();
    aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "Before", port, 2).unwrap();
    let cost = w.naval.work.last().unwrap().cost;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &aoww_core::pdx::Script::from_block(
            &aoww_core::pdx::parse("add_equipment_bonus = { bonus = { test_hull = { build_cost_ic = -0.2 } } }").0,
            &Default::default(),
        ),
        0,
    );
    aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "After", port, 2).unwrap();
    assert!(w.naval.work.iter().all(|order| order.equipment_rewards.is_empty() && order.cost == cost));
}
#[test]
fn carrier_new_build_capital_deck_preserves_type_capacity_and_full_restore() {
    let (mut w, port, _) = conversion_yard();
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    let deck = catalog.modules.get_mut("deck").unwrap();
    deck.add_equipment_type = Some("capital_ship".into());
    deck.add_stats.insert("carrier_size".into(), 3.0);
    assert_eq!(resolve_naval_work_design(&w, CountryId(0), "conversion_carrier", None).unwrap().ship_kind.as_deref(), Some("carrier"));
    let mut fresh = w.clone();
    let order = aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(0),
        "conversion_carrier",
        None,
        "Built carrier",
        port,
        1,
    )
    .unwrap();
    let index = w.naval.work.iter().position(|o| o.id == order).unwrap();
    w.naval.work[index].progress = w.naval.work[index].cost - 0.01;
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.work[index].status, "completed");
    let ship = w.naval.runtime.active_ships().find(|s| s.name == "Built carrier").unwrap();
    let id = ship.id.0;
    assert_eq!(ship.role, ShipRole::Capital);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, id), 30);
    let file = aoww_core::testkit::TempSave::new("built-carrier-type");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&fresh, id), 30);
}

fn conversion_yard() -> (World, u32, u64) {
    let (mut w, port) = yard();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    let catalog = std::sync::Arc::make_mut(&mut st.naval_catalog);
    catalog.modules.get_mut("gun1").unwrap().dismantle_cost_ic = 2.0;
    catalog.modules.insert(
        "deck".into(),
        ModuleDef {
            name: "deck".into(),
            category: Some("ship_deck_space".into()),
            add_stats: BTreeMap::from([("build_cost_ic".into(), 4.0)]),
            ..Default::default()
        },
    );
    for (name, sources) in [("conversion_carrier", vec!["test_hull".into()]), ("forbidden_carrier", vec![])] {
        catalog.hulls.insert(
            name.into(),
            HullDef {
                name: name.into(),
                ship_kind: Some("carrier".into()),
                convert_from: sources,
                stats: BTreeMap::from([("build_cost_ic".into(), 20.0), ("max_strength".into(), 50.0)]),
                default_modules: BTreeMap::from([("deck_slot".into(), "deck".into())]),
                slots: Some(BTreeMap::from([(
                    "deck_slot".into(),
                    aoww_core::naval_ship_catalog::SlotDef {
                        categories: vec!["ship_deck_space".into()],
                        required: true,
                        ..Default::default()
                    },
                )])),
                ..Default::default()
            },
        );
    }
    let id = ship(&mut w, port, "Converted identity", 10.0);
    (w, port, id)
}

#[test]
fn parallel_dock_projection_tracks_initial_orders_and_delivers_stable_ship_ids() {
    use aoww_core::naval_repair_scheduler::WaitReason;
    use aoww_core::sim::NavalMission;
    let (mut w, port) = yard();
    w.naval.repair_limits[0] = 1;
    let first = ship(&mut w, port, "First", 10.0);
    let next = ship(&mut w, port, "Next", 12.0);
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[first]).unwrap();
    for i in 0..520 {
        ship(&mut w, port, &format!("Reserve {i}"), 25.0);
    }
    let project = |w: &World| {
        let run = |n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap().install(|| naval_repair_schedule(w, &[3, 0]));
        let one = run(1);
        assert_eq!(one, run(8));
        assert_eq!(one.assignments.len(), 1);
        assert_eq!(one.waiting.len(), 521);
        one
    };
    assert_eq!(project(&w).assignments[0].ship, ShipId(first));
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::Patrol;
    // An explicit docked position still wins over a changed order.
    assert_eq!(project(&w).assignments[0].ship, ShipId(first));
    // Initial fleets have no navigation record. Only the original Hold
    // order can then establish that a vessel is physically at its base.
    w.naval.navigation_runtime.fleets.clear();
    let departed = project(&w);
    assert_eq!(departed.assignments[0].ship, ShipId(next));
    assert!(departed.waiting.iter().any(|row| row.ship == ShipId(first) && row.reason == WaitReason::AtSea));
    // No production order requests resources, but repairs must still be paid.
    assert!(naval_resource_need(&w).iter().flatten().all(|&v| v == 0));
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.dockyards_used, vec![1, 0]);
    assert_eq!(w.naval.runtime.ship(ShipId(first)).unwrap().hp, 10.0);
    assert!(w.naval.runtime.ship(ShipId(next)).unwrap().hp > 12.0);
}

#[test]
fn naval_ally_repair_spends_port_controllers_actual_production_budget() {
    let (mut w, port) = yard();
    let guest = ship(&mut w, port, "Guest repair", 10.0);
    w.diplomacy.factions.leader.fill(Some(0));
    w.controller[port as usize] = aoww_types::CountryId(1);
    w.buildings.offsite_buildings[0][2] = 0;
    w.buildings.offsite_buildings[1][2] = 3;
    w.naval.repair_limits[1] = 1;
    assert_eq!(aoww_core::sim::naval_construction::naval_ship_repair_supplier(&w, guest), Some(1));
    let order = aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(1),
        "test_hull",
        None,
        "Controller production",
        port,
        3,
    )
    .unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    let projection = naval_repair_schedule(&w, &[0, 3]);
    assert_eq!(projection.assignments[0].budget_owner, 1);
    assert_eq!(projection.assignments[0].owner, 0);
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    naval_work_day(&mut w, &[0, 3]);
    assert!(w.naval.runtime.ship(ShipId(guest)).unwrap().hp > 10.0);
    assert_eq!(w.naval.dockyards_used, vec![0, 3]);
    assert_eq!(w.naval.work.iter().find(|work| work.id == order).unwrap().allocated, 2);
    assert!(aoww_core::sim::naval_construction::work_orders::set_naval_port_repair_policy(&mut w, CountryId(0), port, 2, false).is_err());
    aoww_core::sim::naval_construction::work_orders::set_naval_port_repair_policy(&mut w, CountryId(1), port, 2, false).unwrap();
    let hp = w.naval.runtime.ship(ShipId(guest)).unwrap().hp;
    naval_work_day(&mut w, &[0, 3]);
    assert_eq!(w.naval.runtime.ship(ShipId(guest)).unwrap().hp, hp);
}

#[test]
fn naval_ally_repair_revalidates_access_capture_and_supplier_limit() {
    let (mut w, port) = yard();
    let guest = ship(&mut w, port, "Access repair", 10.0);
    w.controller[port as usize] = aoww_types::CountryId(1);
    w.naval.repair_limits.fill(3);
    assert!(aoww_core::sim::naval_construction::naval_ship_repair_supplier(&w, guest).is_none());
    naval_work_day(&mut w, &[3, 3]);
    assert_eq!(w.naval.runtime.ship(ShipId(guest)).unwrap().hp, 10.0);
    w.diplomacy.factions.leader.fill(Some(0));
    w.naval.repair_limits[1] = 0;
    naval_work_day(&mut w, &[3, 3]);
    assert_eq!(w.naval.runtime.ship(ShipId(guest)).unwrap().hp, 10.0);
    w.naval.repair_limits[1] = 1;
    naval_work_day(&mut w, &[3, 3]);
    assert!(w.naval.runtime.ship(ShipId(guest)).unwrap().hp > 10.0);
    aoww_core::sim::naval_construction::work_orders::set_naval_port_repair_policy(&mut w, CountryId(1), port, 1, false).unwrap();
    w.controller[port as usize] = aoww_types::CountryId(0);
    let hp = w.naval.runtime.ship(ShipId(guest)).unwrap().hp;
    naval_work_day(&mut w, &[3, 3]);
    assert!(w.naval.runtime.ship(ShipId(guest)).unwrap().hp > hp, "old controller's disabled policy is not imposed after capture");
    assert_eq!(w.naval.dockyards_used, vec![1, 0]);
}

fn mio_yard() -> (World, u32, u32) {
    let (mut w, port) = yard();
    let source = r#"naval_test_org = {
            allowed = { original_tag = GER } equipment_type = { test_hull conversion_carrier }
            initial_trait = { name = first equipment_bonus = { lg_attack = 0.5 max_strength = 0.2 build_cost_ic = -0.2 resources = -0.5 }
                production_bonus = { production_capacity_factor = 0.5 production_cost_factor = -0.1 production_conversion_speed_factor = 0.5 } }
            trait = { token = later position = { x = 0 y = 0 } equipment_bonus = { lg_attack = 0.5 }
                production_bonus = { production_capacity_factor = 0.5 } }
        }"#;
    std::sync::Arc::get_mut(&mut w.st).unwrap().mio = std::sync::Arc::new(aoww_core::mio::from_texts(&[], &[source.to_owned()]));
    std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().defines).mio_enable_task_capacity = true;
    init_mios(&mut w);
    w.experience.navy_experience[0] = 50_000;
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(0), "naval_test_org").unwrap();
    w.production.mio.mios[m as usize].design_change_base = Some(250);
    w.production.mio.mios[m as usize].task_capacity = 1;
    (w, port, m)
}

fn designer_yard() -> (World, u32) {
    let (mut w, port) = yard();
    w.experience.navy_experience[0] = 50_000;
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.installed_dlcs.insert("Man the Guns".into());
    let catalog = std::sync::Arc::make_mut(&mut st.naval_catalog);
    catalog.modules.get_mut("gun2").unwrap().parent = Some("gun1".into());
    catalog.modules.insert(
        "gun3".into(),
        ModuleDef {
            name: "gun3".into(),
            category: Some("gun".into()),
            parent: Some("gun2".into()),
            add_stats: BTreeMap::from([("build_cost_ic".into(), 5.0), ("lg_attack".into(), 3.0)]),
            ..Default::default()
        },
    );
    (w, port)
}

fn naming_yard() -> (World, u32) {
    use aoww_core::naval_ship_catalog::ShipNameGroup;
    let (mut w, port) = yard();
    let tag = w.st.tags[0].clone();
    let catalog = std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().naval_catalog);
    catalog.name_groups.insert(
        "MAIN".into(),
        ShipNameGroup {
            countries: BTreeSet::from([tag.clone()]),
            ship_types: BTreeSet::from(["test_hull".into()]),
            prefix: "MS ".into(),
            fallback: "Ship %s".into(),
            ordered: BTreeMap::from([(1, vec!["First".into()]), (2, vec!["Second".into(), "Second alternative".into()])]),
            linked: BTreeSet::from(["PEER".into()]),
            ..Default::default()
        },
    );
    catalog.name_groups.insert(
        "PEER".into(),
        ShipNameGroup {
            countries: BTreeSet::from([tag]),
            ship_types: BTreeSet::from(["test_hull".into()]),
            prefix: "MS ".into(),
            fallback: "Peer %d".into(),
            ordered: BTreeMap::from([(3, vec!["Peer".into()])]),
            ..Default::default()
        },
    );
    (w, port)
}

#[test]
fn naval_names_live_sunk_linked_reservations_and_actual_build() {
    let (mut w, port) = naming_yard();
    let first = ship(&mut w, port, "MS First", 25.0);
    ship(&mut w, port, "MS Peer", 25.0);
    w.naval.runtime.mark_sunk(&[SinkRequest { ship: ShipId(first), by: None }], w.day).unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(
        aoww_core::sim::naval_construction::naming_history::preview_naval_ship_name(&w, CountryId(0), "test_hull", None).unwrap(),
        "MS Second"
    );
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    assert_eq!(checksum, aoww_core::sim::world_day::checksum(&w));
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "", port, 0).is_err()
    );
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    let cancelled =
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "", port, 1).unwrap();
    aoww_core::sim::naval_construction::work_orders::cancel_naval_work(&mut w, CountryId(0), cancelled).unwrap();
    assert_eq!(w.naval.name_reservations[0].name, "MS Second");
    assert_eq!(
        aoww_core::sim::naval_construction::naming_history::preview_naval_ship_name(&w, CountryId(0), "test_hull", None).unwrap(),
        "MS Ship IV"
    );
    let built =
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "", port, 3).unwrap();
    for _ in 0..5 {
        naval_work_day(&mut w, &[3, 0]);
    }
    assert_eq!(w.naval.work.iter().find(|o| o.id == built).unwrap().status, "completed");
    assert!(w.naval.runtime.active_ships().any(|s| s.name == "MS Ship IV"));
    assert_eq!(
        aoww_core::sim::naval_construction::naming_history::preview_naval_ship_name(&w, CountryId(0), "test_hull", None).unwrap(),
        "MS Ship V"
    );
    assert_eq!(naval_format_ship_name("X ", "100%% %d / %s", 14).unwrap(), "X 100% 14 / XIV");
    assert_eq!(naval_name_format_number("MS ", "Ship %s", "MS Ship IV"), Some(4));
    assert_eq!(naval_name_format_number("MS ", "Ship %s", "MS Ship IIII"), None);
}

#[test]
fn conditional_naval_name_prefixes_share_ordinals_and_refuse_ambiguous_branches() {
    let (mut w, port) = naming_yard();
    let trigger = |text: &str| {
        let (root, errors) = aoww_core::pdx::parse(text);
        assert!(errors.is_empty());
        aoww_core::pdx::Script::from_block(&root, &Default::default())
    };
    let catalog = std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().naval_catalog);
    let main = catalog.name_groups.get_mut("MAIN").unwrap();
    let mut alternate = main.clone();
    alternate.prefix = "RNS ".into();
    alternate.can_use = Some(trigger("has_government=communism"));
    main.can_use = Some(trigger("not={has_government=communism}"));
    main.alternatives.push(alternate);
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Democratic;
    aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "", port, 1).unwrap();
    assert_eq!(w.naval.name_reservations[0].name, "MS First");
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Communism;
    assert_eq!(
        aoww_core::sim::naval_construction::naming_history::preview_naval_ship_name(&w, CountryId(0), "test_hull", None).unwrap(),
        "RNS Second"
    );
    assert_eq!(w.naval.name_reservations[0].name, "MS First", "existing reservations keep their original prefix");
    let catalog = std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().naval_catalog);
    catalog.name_groups.get_mut("MAIN").unwrap().can_use = Some(trigger("always=yes"));
    catalog.name_groups.get_mut("PEER").unwrap().countries = BTreeSet::from(["FOREIGN".into()]);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "", port, 1).is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn naval_names_country_hull_and_can_use_are_authoritative() {
    let (mut w, port) = naming_yard();
    let (root, errors) = aoww_core::pdx::parse("always=no");
    assert!(errors.is_empty());
    let script = aoww_core::pdx::Script::from_block(&root, &Default::default());
    let catalog = std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().naval_catalog);
    catalog.name_groups.get_mut("MAIN").unwrap().can_use = Some(script);
    catalog.name_groups.get_mut("PEER").unwrap().countries = BTreeSet::from(["FOREIGN".into()]);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::naval_construction::naming_history::preview_naval_ship_name(&w, CountryId(0), "test_hull", None).is_err());
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "", port, 1).is_err()
    );
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "Player chosen", port, 1)
        .unwrap();
    assert!(w.naval.name_reservations.is_empty());
}

fn delayed_history_yard() -> (World, u32, u32, u16) {
    let (mut w, port, m) = mio_yard();
    let tag = w.st.tags[0].clone();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    let techs = std::sync::Arc::make_mut(&mut st.tech);
    let tech = techs.techs.len() as u16;
    techs.id_to_index.insert("test_naval_unlock".into(), tech);
    techs.techs.push(aoww_core::tech::Technology {
        id: "test_naval_unlock".into(),
        enables: vec!["test_hull".into()],
        ..Default::default()
    });
    let catalog = std::sync::Arc::make_mut(&mut st.naval_catalog);
    let (root, errors) = aoww_core::pdx::parse(
        r#"
            create_equipment_variant={type=test_hull name=Immediate allow_without_tech=yes modules={gun=gun1} design_team=mio:naval_test_org}
            create_equipment_variant={type=test_hull name=Deferred parent_version=1 modules={gun=gun2} design_team=mio:naval_test_org}
            create_equipment_variant={type=test_hull name=DeferredChild parent_version=2 design_team=mio:naval_test_org}
        "#,
    );
    assert!(errors.is_empty());
    catalog.histories.insert(tag, aoww_core::pdx::Script::from_block(&root, &Default::default()));
    for researched in &mut w.research.researched {
        researched.push(false);
    }
    initialize_naval_history(&mut w);
    (w, port, m, tech)
}

#[test]
fn naval_history_delayed_type_research_frozen_mio_and_parent_versions() {
    let (mut w, port, m, tech) = delayed_history_yard();
    assert!(!w.naval.historical_designs[0][0].pending);
    assert!(w.naval.historical_designs[0][1].pending);
    assert!(w.naval.historical_designs[0][2].pending);
    assert_eq!(w.naval.historical_designs[0][1].snapshot, NavalEquipmentSnapshot::default());
    assert_eq!(w.naval.historical_designs[0][2].modules["gun"], "gun2");
    assert!(resolve_naval_license_version(&w, 0, "test_hull", Some(2), None).is_err());
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(
            &mut w,
            CountryId(0),
            "test_hull",
            Some("Deferred"),
            "Premature",
            port,
            1
        )
        .is_err()
    );
    let later = aoww_core::sim::mio::mio_def(&w, m).unwrap().trait_index("later").unwrap();
    assert!(unlock_mio_trait(&mut w, m, later, true));
    w.research.tech_manual.fill(true);
    w.research.research_slots[0] = 1;
    w.research.current_research[0] = vec![Some((tech, 0, 1))];
    aoww_core::testkit::scenarios::research(&mut w);
    assert!(w.naval.historical_designs[0].iter().all(|r| !r.pending));
    let frozen = w.naval.historical_designs[0][1].snapshot.clone();
    assert_eq!(frozen.equipment_bonus["lg_attack"], 1.0);
    assert_eq!(w.naval.historical_designs[0][0].snapshot.equipment_bonus["lg_attack"], 0.5);
    assert_eq!(resolve_naval_license_version(&w, 0, "test_hull", Some(3), None).unwrap().as_deref(), Some("DeferredChild"));
    aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(0),
        "test_hull",
        Some("DeferredChild"),
        "Researched child",
        port,
        1,
    )
    .unwrap();
    assert_eq!(w.naval.work.last().unwrap().equipment_bonus, frozen.equipment_bonus);
    activate_pending_naval_history(&mut w, CountryId(0));
    assert_eq!(w.naval.historical_designs[0][1].snapshot, frozen);
}

fn historical_yard() -> (World, u32, u32) {
    let (mut w, port, m) = mio_yard();
    let tag = w.st.tags[0].clone();
    let catalog = std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().naval_catalog);
    catalog.hulls.get_mut("test_hull").unwrap().upgrades = vec!["history_gun".into()];
    catalog.upgrades.insert(
        "history_gun".into(),
        aoww_core::naval_ship_catalog::NavalUpgradeDef {
            max_level: 5,
            deltas: BTreeMap::from([("lg_attack".into(), 0.1)]),
            ..Default::default()
        },
    );
    let (root, errors) = aoww_core::pdx::parse(
        r#"
            create_equipment_variant = { type=test_hull name="Zulu first" name_group=GER_DD_HISTORICAL
                design_team=mio:naval_test_org modules={gun=gun2} upgrades={history_gun=2} }
            create_equipment_variant = { type=test_hull name="Alpha child" parent_version=1 design_team=mio:naval_test_org
                upgrades={history_gun=0} }
            1939.1.1={create_equipment_variant={type=test_hull name="Future ship" parent_version=2}}
        "#,
    );
    assert!(errors.is_empty());
    catalog.histories.insert(tag, aoww_core::pdx::Script::from_block(&root, &Default::default()));
    initialize_naval_history(&mut w);
    (w, port, m)
}

#[test]
fn naval_design_history_oob_frozen_build_save_and_foreign_service() {
    let (mut w, port, m) = historical_yard();
    let records = &w.naval.historical_designs[0];
    assert_eq!(records.len(), 2);
    assert_eq!((records[0].version, records[1].version), (1, 2));
    assert_eq!(records[1].modules["gun"], "gun2");
    assert!(records[1].upgrades.is_empty());
    assert_eq!(records[1].name_group.as_deref(), Some("GER_DD_HISTORICAL"));
    let snapshot = records[1].snapshot.clone();
    assert_eq!(snapshot.design_org, Some(w.production.mio.mios[m as usize].org));
    assert_eq!(snapshot.equipment_bonus["lg_attack"], 0.5);
    let (_, mut data) = aoww_core::testkit::coastal_world(WarMode::None);
    data.naval_oobs = vec![None; w.st.n_countries];
    data.naval_oobs[0] = Some(
        aoww_core::naval_ship_catalog::parse_naval_oob(&format!(
            r#"units={{fleet={{name="History fleet" naval_base={port}
            task_force={{name="Historical force" ship={{name="OOB identity" definition=destroyer
                equipment={{test_hull={{amount=1 owner=GER version_name="Alpha child"}}}}}}}}}}}}"#
        ))
        .oob,
    );
    initialize_naval_ships(&mut w, &data, 1);
    let oob = w.naval.runtime.active_ships().find(|s| s.name == "OOB identity").unwrap().clone();
    assert!((oob.hp_max - 30.0).abs() < 0.001);
    assert_eq!(w.naval.equipment_snapshots[&oob.id.0], snapshot);
    let mut actual = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, &oob).unwrap();
    actual.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    assert_eq!(actual.stats.lg_attack, 3.0, "historical module attack plus exactly one frozen MIO application");
    let later = aoww_core::sim::mio::mio_def(&w, m).unwrap().trait_index("later").unwrap();
    assert!(unlock_mio_trait(&mut w, m, later, true));
    let xp = w.experience.navy_experience[0];
    let funds = w.production.mio.mios[m as usize].funds;
    let order = queue_named_ship_with_mio(&mut w, CountryId(0), "test_hull", Some("Alpha child"), "Later identity", port, 2, Some(m), None)
        .unwrap();
    assert_eq!(w.naval.work.last().unwrap().equipment_bonus["lg_attack"], 0.5);
    assert_eq!(w.experience.navy_experience[0], xp);
    assert_eq!(w.production.mio.mios[m as usize].funds, funds, "reusing initial design is not a new assignment");
    let path = aoww_core::testkit::TempSave::new("naval-history");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.naval.historical_designs[0].clear();
    loaded.naval.history_start_day = None;
    loaded.naval.work.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    for _ in 0..5 {
        naval_work_day(&mut w, &[3, 0]);
        naval_work_day(&mut loaded, &[3, 0]);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    assert_eq!(w.naval.work.iter().find(|o| o.id == order).unwrap().status, "completed");
    let built = w.naval.runtime.active_ships().find(|s| s.name == "Later identity").unwrap().clone();
    assert_eq!(w.naval.equipment_snapshots[&built.id.0], snapshot);
    assert_eq!(built.hp_max, oob.hp_max);
    w.naval.historical_designs[0][1].retired = true;
    w.naval.historical_designs[0][1].obsolete = true;
    let mut foreign = built;
    foreign.owner = 1;
    assert_eq!(
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, &foreign).unwrap().stats.lg_attack,
        2.0,
        "retired source still resolves its immutable physical fit"
    );
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(
            &mut w,
            CountryId(0),
            "test_hull",
            Some("Alpha child"),
            "Retired",
            port,
            1
        )
        .is_err()
    );
}

#[test]
fn naval_design_external_sinking_releases_refit_manufacturer_and_budget() {
    let (mut w, port, m) = mio_yard();
    let id = ship(&mut w, port, "Externally sunk", 20.0);
    let order = queue_ship_refit_with_mio(&mut w, CountryId(0), id, "test_hull", Some("New guns"), 2, Some(m), Some(m)).unwrap();
    assert!(!mio_task_room(&w, m, false));
    w.naval.repair_paused.insert(id);
    let before = named_counts(&w);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(id), 0.0)], w.day).unwrap();
    synchronize_naval_counts(&mut w, &before);
    naval_work_day(&mut w, &[3, 0]);
    assert!(!w.naval.work.iter().any(|o| o.id == order));
    assert!(!w.naval.repair_paused.contains(&id));
    assert!(mio_task_room(&w, m, false));
    assert_eq!(w.naval.dockyards_used[0], 0);
    assert_eq!(w.naval.runtime.ship(ShipId(id)).unwrap().status, ShipStatus::Sunk);
    queue_named_ship_with_mio(&mut w, CountryId(0), "test_hull", None, "Released budget", port, 2, None, Some(m)).unwrap();
    naval_work_day(&mut w, &[3, 0]);
    assert!(w.naval.work.last().unwrap().progress > 0.0);
}

#[test]
fn naval_design_history_numeric_selector_is_not_player_stable_id() {
    let (mut w, _, _) = historical_yard();
    assert_eq!(resolve_naval_license_version(&w, 0, "test_hull", Some(0), None).unwrap(), None);
    assert_eq!(resolve_naval_license_version(&w, 0, "test_hull", Some(1), None).unwrap().as_deref(), Some("Zulu first"));
    assert_eq!(resolve_naval_license_version(&w, 0, "test_hull", Some(2), Some("Alpha child")).unwrap().as_deref(), Some("Alpha child"));
    assert!(resolve_naval_license_version(&w, 0, "test_hull", Some(1), Some("Alpha child")).is_err());
    assert!(resolve_naval_license_version(&w, 0, "test_hull", Some(3), None).is_err());
    aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(0),
        "test_hull",
        "Player identity",
        None,
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!(
        resolve_naval_license_version(&w, 0, "test_hull", None, Some("Player identity")).unwrap().as_deref(),
        Some("Player identity")
    );
    assert!(resolve_naval_license_version(&w, 0, "test_hull", Some(1), Some("Player identity")).is_err());
    w.naval.history_start_day = None;
    w.naval.historical_designs.iter_mut().for_each(Vec::clear);
    assert!(resolve_naval_license_version(&w, 0, "test_hull", Some(1), None).is_err(), "missing old numeric identity cannot be inferred");
}

#[test]
fn naval_design_history_unnamed_parent_saved_named_child_is_buildable() {
    let (mut w, port, _) = historical_yard();
    let tag = w.st.tags[0].clone();
    let (root, warnings) = aoww_core::pdx::parse(
        r#"
            create_equipment_variant={type=test_hull modules={gun=gun2} name_group=REAL_GROUP}
            create_equipment_variant={type=test_hull name="Named child" parent_version=1}
        "#,
    );
    assert!(warnings.is_empty());
    std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().naval_catalog)
        .histories
        .insert(tag, aoww_core::pdx::Script::from_block(&root, &Default::default()));
    initialize_naval_history(&mut w);
    assert!(w.naval.historical_designs[0][0].name.is_empty());
    assert_eq!(w.naval.historical_designs[0][1].modules["gun"], "gun2");
    assert!(
        resolve_naval_license_version(&w, 0, "test_hull", Some(1), None).is_err(),
        "do not invent the original unnamed runtime identity"
    );
    assert!(aoww_core::sim::naval_construction::naming_history::frozen_naval_design_snapshot(&w, 0, "test_hull", Some("")).is_err());
    assert!(
        !aoww_core::sim::naval_construction::work_orders::naval_design_choices(&w, CountryId(0))
            .iter()
            .any(|(_, name, _, _, _)| name.as_deref() == Some(""))
    );
    let order = aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(0),
        "test_hull",
        Some("Named child"),
        "Inherited actual ship",
        port,
        2,
    )
    .unwrap();
    let path = aoww_core::testkit::TempSave::new("naval-unnamed-parent");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.naval.historical_designs[0].clear();
    restored.naval.work.clear();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&restored));
    assert!(restored.naval.historical_designs[0][0].name.is_empty());
    for _ in 0..5 {
        naval_work_day(&mut w, &[3, 0]);
        naval_work_day(&mut restored, &[3, 0]);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&restored));
    assert_eq!(w.naval.work.iter().find(|o| o.id == order).unwrap().status, "completed");
    let actual = w.naval.runtime.active_ships().find(|s| s.name == "Inherited actual ship").unwrap();
    assert_eq!(aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, actual).unwrap().stats.lg_attack, 2.0);
}

#[test]
fn license_naval_same_org_foreign_mio_takeover_fee_default_snapshot_and_save() {
    let (mut w, _, _) = mio_yard();
    // coastal_world supplies coastal candidates, not built naval bases;
    // mio_yard equips the seller only. Give the buyer its own real yard.
    let buyer_port =
        w.st.naval_base_provinces.iter().copied().find(|&p| w.controller[p as usize] == 1 && w.st.map.defs[p as usize].coastal).unwrap();
    std::sync::Arc::get_mut(&mut w.st).unwrap().naval_bases[buyer_port as usize] = 1;
    w.buildings.offsite_buildings[1][2] = 3;
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(1), buyer_port), 1);
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_dockyard_counts(&w)[1], 3);
    std::sync::Arc::get_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().mio).unwrap().organizations[0].allowed = None;
    init_mios(&mut w);
    let seller_m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(0), "naval_test_org").unwrap();
    let buyer_m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(1), "naval_test_org").unwrap();
    assert_eq!(w.production.mio.mios[seller_m as usize].org, w.production.mio.mios[buyer_m as usize].org);
    w.production.mio.mios[buyer_m as usize].design_change_base = Some(5_000);
    let fee = mio_design_change_xp(&w, buyer_m);
    assert_eq!(fee, 500);
    let later = aoww_core::sim::mio::mio_def(&w, buyer_m).unwrap().trait_index("later").unwrap();
    assert!(unlock_mio_trait(&mut w, buyer_m, later, true));
    let root = std::env::temp_dir().join(format!("aoww-naval-license-mio-{}", std::process::id()));
    let directory = root.join("common/units/equipment");
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("models.txt");
    std::fs::write(&file, "equipments={test_hull={year=1936 can_license=yes}}").unwrap();
    std::sync::Arc::get_mut(&mut w.st).unwrap().license_catalog = LicenseCatalog::load(&root).unwrap();
    std::fs::remove_file(file).unwrap();
    for path in [directory, root.join("common/units"), root.join("common"), root.clone()] {
        std::fs::remove_dir(path).unwrap();
    }
    w.experience.navy_experience[0] = 50_000;
    aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(0),
        "test_hull",
        "Foreign exported ship",
        None,
        &BTreeMap::new(),
        &BTreeMap::new(),
        Some(seller_m),
    )
    .unwrap();
    let access =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(1), aoww_types::CountryId(0))
            .unwrap();
    aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(0), access, true).unwrap();
    let request = aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(1),
        CountryId(0),
        LicenseSource::Naval { hull: "test_hull".into(), version: Some("Foreign exported ship".into()) },
        0.0,
    )
    .unwrap();
    let (_, imported) =
        aoww_core::sim::license_imports::reply_named_production_license(&mut w, CountryId(0), request, true).unwrap().unwrap();
    let imported = w.naval.designs[1].iter().find(|d| d.id == imported).unwrap().clone();
    let foreign_snapshot = imported.snapshot.clone();
    assert_eq!(foreign_snapshot.equipment_bonus["lg_attack"], 0.5);
    assert!(!licensed_mio_is_buyer_bound(&w, CountryId(1), imported.id, true));
    let buyer_funds = w.production.mio.mios[buyer_m as usize].funds;
    w.experience.navy_experience[1] = fee - 1;
    let (foreign, paid) = aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(1),
        "test_hull",
        "Frozen foreign inheritance",
        Some(&imported.name),
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!(paid, 0);
    assert_eq!(w.naval.designs[1].iter().find(|d| d.id == foreign).unwrap().snapshot, foreign_snapshot);
    assert_eq!(
        w.production.mio.mios[buyer_m as usize].funds, buyer_funds,
        "default foreign inheritance cannot assign a buyer organization by catalog-number coincidence"
    );
    assert!(!licensed_mio_is_buyer_bound(&w, CountryId(1), foreign, true));
    assert_eq!(
        aoww_core::sim::naval_construction::designs::preview_naval_design(
            &w,
            CountryId(1),
            "test_hull",
            "First takeover",
            Some("Frozen foreign inheritance"),
            &BTreeMap::new(),
            &BTreeMap::new(),
            Some(buyer_m)
        )
        .unwrap()
        .2,
        fee
    );
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::naval_construction::designs::create_naval_design(
            &mut w,
            CountryId(1),
            "test_hull",
            "First takeover",
            Some("Frozen foreign inheritance"),
            &BTreeMap::new(),
            &BTreeMap::new(),
            Some(buyer_m)
        )
        .is_err()
    );
    assert_eq!(before, aoww_core::testkit::world_bytes(&w), "underfunded same-org takeover is atomic");
    w.experience.navy_experience[1] = fee;
    let (bound, paid) = aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(1),
        "test_hull",
        "First takeover",
        Some("Frozen foreign inheritance"),
        &BTreeMap::new(),
        &BTreeMap::new(),
        Some(buyer_m),
    )
    .unwrap();
    assert_eq!((paid, w.experience.navy_experience[1]), (fee, 0));
    assert!(licensed_mio_is_buyer_bound(&w, CountryId(1), bound, true));
    let buyer_snapshot = w.naval.designs[1].iter().find(|d| d.id == bound).unwrap().snapshot.clone();
    assert_eq!(buyer_snapshot.equipment_bonus["lg_attack"], 1.0);
    let (inherited, paid) = aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(1),
        "test_hull",
        "Bound buyer inheritance",
        Some("First takeover"),
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!(paid, 0);
    assert!(licensed_mio_is_buyer_bound(&w, CountryId(1), inherited, true));
    assert_eq!(w.naval.designs[1].iter().find(|d| d.id == inherited).unwrap().snapshot, buyer_snapshot);
    let path = aoww_core::testkit::TempSave::new("naval-licensed-team");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.commerce.equipment_market.production_licensing = Default::default();
    restored.naval.designs[1].clear();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&restored));
    for world in [&mut w, &mut restored] {
        let (repeated, paid) = aoww_core::sim::naval_construction::designs::create_naval_design(
            world,
            CountryId(1),
            "test_hull",
            "Same buyer after save",
            Some("Bound buyer inheritance"),
            &BTreeMap::new(),
            &BTreeMap::new(),
            Some(buyer_m),
        )
        .unwrap();
        assert_eq!(paid, 0);
        assert!(licensed_mio_is_buyer_bound(world, CountryId(1), repeated, true));
        assert_eq!(world.controller[buyer_port as usize], 1);
        assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(world, CountryId(1), buyer_port), 1);
        aoww_core::sim::naval_construction::work_orders::set_naval_repair_limit(world, CountryId(1), 0).unwrap();
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(
            world,
            CountryId(1),
            "test_hull",
            Some("Frozen foreign inheritance"),
            "Foreign physical ship",
            buyer_port,
            1,
        )
        .unwrap();
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(
            world,
            CountryId(1),
            "test_hull",
            Some("Same buyer after save"),
            "Buyer physical ship",
            buyer_port,
            1,
        )
        .unwrap();
    }
    for _ in 0..12 {
        naval_work_day(&mut w, &[0, 3]);
        naval_work_day(&mut restored, &[0, 3]);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&restored));
    for (name, attack, snapshot) in [("Foreign physical ship", 1.5, &foreign_snapshot), ("Buyer physical ship", 2.0, &buyer_snapshot)] {
        let ship = w.naval.runtime.active_ships().find(|s| s.name == name).unwrap();
        assert_eq!(&w.naval.equipment_snapshots[&ship.id.0], snapshot);
        let mut design = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, ship).unwrap();
        design.stats.apply_equipment_bonus(&snapshot.combined_bonus());
        assert_eq!(design.stats.lg_attack, attack);
    }
    let mut corrupt = w.clone();
    corrupt
        .commerce
        .equipment_market
        .production_licensing
        .derivatives
        .iter_mut()
        .find(|d| d.design == bound && d.naval)
        .unwrap()
        .buyer_mio_bound = false;
    assert!(!production_licensing_valid(&corrupt));
    let mut out = Bin::writer();
    aoww_core::testkit::steps::state_all(&mut corrupt, &mut out);
    assert!(out.written().is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_design_history_real_eng_oob_mio_build_save_and_continue() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed data required");
    let owner = data.tag("ENG").unwrap();
    let c = owner as usize;
    let mtg = w.st.installed_dlcs.contains("Man the Guns");
    let obsolete_hull = if mtg { "ship_hull_light_1" } else { "destroyer_1" };
    let obsolete = w.naval.historical_designs[c].iter().find(|d| d.hull == obsolete_hull && d.name == "A/B/C/D Class").unwrap().clone();
    assert!(obsolete.obsolete && !obsolete.retired, "the original starting destroyer design is explicitly obsolete");
    assert_eq!(obsolete.design_team.as_deref(), Some("mio:ENG_yarrow_shipbuilders_organization"));
    let obsolete_m = resolve_history_mio(&w, CountryId(owner), obsolete.design_team.as_deref().unwrap())
        .expect("original ENG Yarrow organization must resolve");
    assert_eq!(obsolete.snapshot.design_org, Some(w.production.mio.mios[obsolete_m as usize].org));
    let obsolete_ship = w
        .naval
        .runtime
        .active_ships()
        .find(|s| s.owner == owner && s.variant.as_ref().is_some_and(|(_, name)| name == "A/B/C/D Class"))
        .unwrap()
        .clone();
    assert_eq!(w.naval.equipment_snapshots[&obsolete_ship.id.0], obsolete.snapshot);
    let (mut oob_expected, oob_snapshot) = aoww_core::sim::naval_construction::naming_history::frozen_naval_design_snapshot(
        &w,
        owner,
        &obsolete_ship.hull,
        Some("A/B/C/D Class"),
    )
    .unwrap();
    oob_expected.stats.apply_equipment_bonus(&oob_snapshot.equipment_bonus);
    assert!((obsolete_ship.hp_max - oob_expected.stats.max_strength).abs() < 0.001, "obsolete OOB ships retain their actual frozen design");
    // Both are original active designs used by the 1936 OOB. The legacy
    // branch has no active named destroyer, so use its John Brown submarine.
    let (hull, variant, team) = if mtg {
        ("ship_hull_light_2", "E/F/G/H Class", "mio:ENG_yarrow_shipbuilders_organization")
    } else {
        ("submarine_1", "O/P/R Class", "mio:ENG_john_brown_organization")
    };
    let record = w.naval.historical_designs[c].iter().find(|d| d.hull == hull && d.name == variant).unwrap().clone();
    assert!(!record.obsolete && !record.retired);
    assert_eq!(record.design_team.as_deref(), Some(team));
    let m = resolve_history_mio(&w, CountryId(owner), team).expect("original active ENG ship organization must resolve");
    assert_eq!(record.snapshot.design_org, Some(w.production.mio.mios[m as usize].org));
    let starting = w
        .naval
        .runtime
        .active_ships()
        .find(|s| s.owner == owner && s.hull == hull && s.variant.as_ref().is_some_and(|(_, name)| name == variant))
        .unwrap()
        .clone();
    assert_eq!(w.naval.equipment_snapshots[&starting.id.0], record.snapshot);
    let (mut expected, snapshot) =
        aoww_core::sim::naval_construction::naming_history::frozen_naval_design_snapshot(&w, owner, hull, Some(variant)).unwrap();
    expected.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    assert!((starting.hp_max - expected.stats.max_strength).abs() < 0.001);
    let port = starting
        .home_port
        .filter(|&p| aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(owner), p) > 0)
        .or_else(|| {
            w.st.naval_base_provinces
                .iter()
                .copied()
                .find(|&p| aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(owner), p) > 0)
        })
        .unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    assert_eq!(
        queue_named_ship_with_mio(
            &mut w,
            CountryId(owner),
            obsolete_hull,
            Some("A/B/C/D Class"),
            "Obsolete build refused",
            port,
            1,
            Some(obsolete_m),
            None
        )
        .unwrap_err()
        .to_string(),
        "naval design is retired or obsolete"
    );
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    validate_naval_production_design(&w, CountryId(owner), hull, Some(variant))
        .expect("the original active design and its modules must actually be researched");
    let xp = w.experience.navy_experience[c];
    let funds = w.production.mio.mios[m as usize].funds;
    let id =
        queue_named_ship_with_mio(&mut w, CountryId(owner), hull, Some(variant), "Historical continued identity", port, 1, Some(m), None)
            .unwrap();
    assert_eq!(w.experience.navy_experience[c], xp);
    assert_eq!(w.production.mio.mios[m as usize].funds, funds);
    let i = w.naval.work.iter().position(|o| o.id == id).unwrap();
    assert!((w.naval.work[i].cost - expected.stats.build_cost_ic).abs() < 0.001);
    // A nearly finished saved real design isolates the completion path
    // without turning this focused check into a multi-year simulation.
    w.naval.work[i].progress = (w.naval.work[i].cost - 0.01).max(0.0);
    let path = aoww_core::testkit::TempSave::new("real-naval-history");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.naval.historical_designs[c].clear();
    loaded.naval.work.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    let mut yards = vec![0; w.st.n_countries];
    yards[c] = 1;
    naval_work_day(&mut w, &yards);
    naval_work_day(&mut loaded, &yards);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    assert_eq!(w.naval.work.iter().find(|o| o.id == id).unwrap().status, "completed");
    let built = w.naval.runtime.active_ships().find(|s| s.name == "Historical continued identity").unwrap();
    assert_eq!(built.hull, hull);
    assert_eq!(built.variant, Some(("ENG".into(), variant.into())));
    assert_eq!(w.naval.equipment_snapshots[&built.id.0], record.snapshot);
    assert!((built.hp_max - expected.stats.max_strength).abs() < 0.001);
}

#[test]
fn naval_design_player_submit_build_refit_and_immutable_service() {
    let (mut w, port) = designer_yard();
    let original = w.experience.navy_experience[0];
    let invalid = BTreeMap::from([("gun".into(), "empty".into())]);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::naval_construction::designs::create_naval_design(
            &mut w,
            CountryId(0),
            "test_hull",
            "Invalid",
            None,
            &invalid,
            &BTreeMap::new(),
            None
        )
        .is_err()
    );
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    let (id, xp) = aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(0),
        "test_hull",
        "Mark I",
        None,
        &BTreeMap::from([("gun".into(), "gun2".into())]),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!((id, xp), (1, 300));
    assert_eq!(w.experience.navy_experience[0], original - 300);
    assert!(
        aoww_core::sim::naval_construction::designs::create_naval_design(
            &mut w,
            CountryId(0),
            "test_hull",
            "Mark I",
            None,
            &BTreeMap::new(),
            &BTreeMap::new(),
            None
        )
        .is_err()
    );
    let order = aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(0),
        "test_hull",
        Some("Mark I"),
        "Player ship",
        port,
        2,
    )
    .unwrap();
    aoww_core::sim::naval_construction::designs::set_naval_design_obsolete(&mut w, CountryId(0), id, true).unwrap();
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(
            &mut w,
            CountryId(0),
            "test_hull",
            Some("Mark I"),
            "Hidden",
            port,
            1
        )
        .is_err()
    );
    for _ in 0..5 {
        naval_work_day(&mut w, &[3, 0]);
    }
    assert_eq!(w.naval.work.iter().find(|o| o.id == order).unwrap().status, "completed");
    let ship = w.naval.runtime.active_ships().find(|s| s.name == "Player ship").unwrap().clone();
    assert_eq!(aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, &ship).unwrap().stats.lg_attack, 2.0);
    let (_, xp) = aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(0),
        "test_hull",
        "Mark II",
        Some("Mark I"),
        &BTreeMap::from([("gun".into(), "gun3".into())]),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!(xp, 300);
    assert_eq!(aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, &ship).unwrap().stats.lg_attack, 2.0);
    let refit =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), ship.id.0, "test_hull", Some("Mark II"), 2)
            .unwrap();
    for _ in 0..5 {
        naval_work_day(&mut w, &[3, 0]);
    }
    assert_eq!(w.naval.work.iter().find(|o| o.id == refit).unwrap().status, "completed");
    let actual = w.naval.runtime.ship(ship.id).unwrap();
    assert_eq!(actual.name, "Player ship");
    assert_eq!(actual.variant.as_ref().unwrap().1, "Mark II");
    let combat = aoww_core::naval_ship_combat::CombatShip::from_design(
        actual,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, actual).unwrap(),
    );
    assert_eq!(combat.stats.lg_attack, 3.0);
    assert_eq!(w.experience.navy_experience[0], original - 600, "ship orders do not repay variant XP");
}

#[test]
fn naval_design_legacy_player_upgrade_actual_ship_and_requirement() {
    let (mut w, port) = yard();
    w.experience.navy_experience[0] = 50_000;
    let tag = w.st.tags[0].clone();
    let catalog = std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().naval_catalog);
    catalog.hulls.get_mut("test_hull").unwrap().upgrades = vec!["legacy_gun".into()];
    let (condition, _) = aoww_core::pdx::parse("is_special_project_completed = sp:advanced");
    catalog.upgrades.insert(
        "legacy_gun".into(),
        aoww_core::naval_ship_catalog::NavalUpgradeDef {
            max_level: 7,
            deltas: BTreeMap::from([("lg_attack".into(), 0.1)]),
            level_requirements: BTreeMap::from([(6, aoww_core::pdx::Script::from_block(&condition, &Default::default()))]),
        },
    );
    catalog.variants.insert(
        (tag.clone(), "test_hull".into(), "Historical zero".into()),
        vec![NamedVariant {
            owner: tag,
            hull: "test_hull".into(),
            name: "Historical zero".into(),
            upgrades: BTreeMap::from([("legacy_gun".into(), 0)]),
            condition: VariantCondition::ALWAYS,
            ..Default::default()
        }],
    );
    let (_, copy_xp) = aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(0),
        "test_hull",
        "Canonical copy",
        Some("Historical zero"),
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!(copy_xp, 0);
    assert!(w.naval.designs[0][0].upgrades.is_empty());
    let (_, xp) = aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(0),
        "test_hull",
        "Legacy II",
        None,
        &BTreeMap::new(),
        &BTreeMap::from([("legacy_gun".into(), 2)]),
        None,
    )
    .unwrap();
    assert_eq!(xp, 5500);
    let path = aoww_core::testkit::TempSave::new("naval-legacy-zero");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.naval.designs[0].clear();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&restored));
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::naval_construction::designs::create_naval_design(
            &mut w,
            CountryId(0),
            "test_hull",
            "Locked VI",
            None,
            &BTreeMap::new(),
            &BTreeMap::from([("legacy_gun".into(), 6)]),
            None
        )
        .is_err()
    );
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(0),
        "test_hull",
        Some("Legacy II"),
        "Actual legacy",
        port,
        1,
    )
    .unwrap();
    for _ in 0..8 {
        naval_work_day(&mut w, &[3, 0]);
    }
    let ship = w.naval.runtime.active_ships().find(|s| s.name == "Actual legacy").unwrap();
    assert!(
        (aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, ship).unwrap().stats.lg_attack - 1.2).abs() < 0.0001
    );
}

#[test]
fn naval_design_refit_resources_speed_and_repair_modifier() {
    let (mut w, port) = yard();
    let source = ship(&mut w, port, "Old ship", 10.0);
    // Isolate refit/output modifiers with actual full coal coverage.
    w.commerce.trade.res_imported[0][res::COAL] = 1_000_000;
    assert_eq!(energy_report(&w, 0).coverage, 1.0);
    let order =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), source, "test_hull", Some("New guns"), 3)
            .unwrap();
    assert_eq!(naval_resource_need(&w)[0][res::STEEL], 1, "three yards consume ceil(3*.2) for retained steel");
    let design = naval_order_design(&w, w.naval.work.iter().find(|o| o.id == order).unwrap()).unwrap();
    assert!(
        (naval_order_resources(&w, w.naval.work.iter().find(|o| o.id == order).unwrap(), &design).unwrap()["steel"] - 0.2).abs() < 0.00001
    );
    let mut fast = w.clone();
    fast.countries.country_mods[0].ship_refit_speed_factor = 0.5;
    fast.countries.country_mods[0].dockyard_output = 0.25;
    naval_work_day(&mut w, &[1, 0]);
    naval_work_day(&mut fast, &[1, 0]);
    let progress = |world: &World| world.naval.work.iter().find(|o| o.id == order).unwrap().progress;
    assert!((progress(&fast) / progress(&w) - 1.75).abs() < 0.0001);
    let (mut build, port) = yard();
    aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut build, CountryId(0), "test_hull", None, "Build", port, 1)
        .unwrap();
    let mut refit_only = build.clone();
    refit_only.countries.country_mods[0].ship_refit_speed_factor = 5.0;
    naval_work_day(&mut build, &[1, 0]);
    naval_work_day(&mut refit_only, &[1, 0]);
    assert_eq!(build.naval.work[0].progress, refit_only.naval.work[0].progress);
    let (mut repair, port) = yard();
    let source = ship(&mut repair, port, "Damaged", 10.0);
    aoww_core::sim::naval_construction::work_orders::set_naval_repair_limit(&mut repair, CountryId(0), 1).unwrap();
    let mut quicker = repair.clone();
    quicker.countries.country_mods[0].ship_repair_speed_factor = 1.0;
    naval_work_day(&mut repair, &[1, 0]);
    naval_work_day(&mut quicker, &[1, 0]);
    let hp = |world: &World| world.naval.runtime.ship(ShipId(source)).unwrap().hp;
    assert!((hp(&quicker) - 10.0 - 2.0 * (hp(&repair) - 10.0)).abs() < 0.0001);
}

#[test]
fn naval_design_generic_conversion_bonus_does_not_accelerate_refit() {
    fn setup(conversion: f32) -> (World, u64) {
        let (mut w, port, m) = mio_yard();
        let org = w.production.mio.mios[m as usize].org as usize;
        let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
        std::sync::Arc::make_mut(&mut st.naval_catalog).modules.get_mut("gun2").unwrap().add_stats.insert("build_cost_ic".into(), 30.0);
        let initial = std::sync::Arc::make_mut(&mut st.mio).organizations[org].initial_trait.as_mut().unwrap();
        initial.production_bonus.retain(|(key, _)| key != "production_conversion_speed_factor");
        initial.production_bonus.push(("production_conversion_speed_factor".into(), conversion));
        let ship = ship(&mut w, port, "Refit source", 25.0);
        let order = queue_ship_refit_with_mio(&mut w, CountryId(0), ship, "test_hull", Some("New guns"), 1, Some(m), Some(m)).unwrap();
        (w, order)
    }
    let (mut base, a) = setup(0.0);
    let (mut bonus, b) = setup(10.0);
    naval_work_day(&mut base, &[1, 0]);
    naval_work_day(&mut bonus, &[1, 0]);
    let progress = |w: &World, id| w.naval.work.iter().find(|o| o.id == id).unwrap().progress;
    assert!(progress(&base, a) > 0.0 && progress(&base, a) < base.naval.work[0].cost);
    assert_eq!(progress(&base, a), progress(&bonus, b));
}

#[test]
fn naval_design_refit_damage_hook_and_explicit_scuttle() {
    let (mut w, port) = yard();
    let ship = ship(&mut w, port, "Refitting", 25.0);
    let order =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), ship, "test_hull", Some("New guns"), 1)
            .unwrap();
    let index = w.naval.work.iter().position(|o| o.id == order).unwrap();
    let cost = w.naval.work[index].cost;
    w.naval.work[index].progress = cost * 0.8;
    apply_named_naval_port_damage(&mut w, ship, 5.0, &mut NavalStrikeSync::default()).unwrap();
    assert!((w.naval.work[index].progress - cost * 0.7).abs() < 0.0001);
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hp, 25.0);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::naval_construction::work_orders::cancel_naval_work(&mut w, CountryId(0), order).is_err());
    assert_eq!(before, aoww_core::testkit::world_bytes(&w));
    let count = w.pools.ships[0];
    let named = w.naval.runtime.country_counts(0);
    aoww_core::sim::naval_construction::work_orders::scuttle_naval_refit(&mut w, CountryId(0), order).unwrap();
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().status, ShipStatus::Sunk);
    assert!(w.naval.work.iter().all(|o| o.id != order));
    assert_eq!(w.pools.ships[0], count - 1);
    assert_eq!(
        w.naval.runtime.country_counts(0).screens,
        named.screens - 1,
        "only the refitting identity is removed; legacy aggregates remain"
    );
    assert!(aoww_core::sim::naval_construction::work_orders::scuttle_naval_refit(&mut w, CountryId(0), order).is_err());
}

#[test]
fn mio_naval_snapshot_live_manufacturer_budget_and_capacity() {
    let (mut w, port, m) = mio_yard();
    w.production.mio.mios[m as usize].task_capacity = 1;
    let xp = w.experience.navy_experience[0];
    let expense = mio_design_change_xp(&w, m);
    let id = queue_named_ship_with_mio(&mut w, CountryId(0), "test_hull", None, "Frozen ship", port, 2, Some(m), Some(m)).unwrap();
    assert_eq!(w.experience.navy_experience[0], xp - expense);
    let order = w.naval.work.iter().find(|o| o.id == id).unwrap();
    assert_eq!(order.manufacturer, Some(w.production.mio.mios[m as usize].org));
    assert!((order.cost - 8.8).abs() < 0.001);
    assert_eq!(naval_resource_need(&w)[0][res::STEEL], 1, "two docks use frozen .5 resource demand");
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(queue_named_ship_with_mio(&mut w, CountryId(0), "test_hull", None, "Over task", port, 1, None, Some(m)).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert!(queue_named_ship_with_mio(&mut w, CountryId(0), "test_hull", None, "Foreign", port, 1, Some(u32::MAX), None).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    let mut plain = w.clone();
    set_naval_manufacturer(&mut plain, CountryId(0), id, None).unwrap();
    let funds = naval_work_day(&mut w, &[3, 0]);
    naval_work_day(&mut plain, &[3, 0]);
    assert!(!funds.is_empty());
    assert!(w.naval.work[0].progress > plain.naval.work[0].progress);
    let later = aoww_core::sim::mio::mio_def(&w, m).unwrap().trait_index("later").unwrap();
    assert!(unlock_mio_trait(&mut w, m, later, true));
    assert_eq!(w.naval.work[0].equipment_bonus["lg_attack"], 0.5, "already queued design retains frozen effects");
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.work[0].status, "completed");
    let ship = w.naval.runtime.active_ships().find(|s| s.name == "Frozen ship").unwrap();
    assert!((ship.hp_max - 30.0).abs() < 0.001);
    assert_eq!(w.naval.equipment_snapshots[&ship.id.0].equipment_bonus["lg_attack"], 0.5);
    let mut combat = aoww_core::naval_ship_combat::CombatShip::from_instance(
        ship,
        &w.st.naval_catalog,
        |c| Some(w.st.tags[c as usize].clone()),
        &DlcSet(Default::default()),
    )
    .unwrap();
    combat.stats.apply_equipment_bonus(&w.naval.equipment_snapshots[&ship.id.0].equipment_bonus);
    assert_eq!(combat.stats.lg_attack, 1.5);
    assert!(mio_task_room(&w, m, false), "completed manufacturing releases its task");
    assert!(queue_named_ship_with_mio(&mut w, CountryId(0), "test_hull", None, "New snapshot", port, 1, Some(m), Some(m)).is_ok());
    assert_eq!(w.naval.work.last().unwrap().equipment_bonus["lg_attack"], 1.0);
}

#[test]
fn mio_naval_zero_need_avoids_other_line_resource_shortage() {
    let (mut w, port, m) = mio_yard();
    let org = w.production.mio.mios[m as usize].org as usize;
    std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().mio).organizations[org]
        .initial_trait
        .as_mut()
        .unwrap()
        .production_bonus
        .push(("production_resource_need_factor".into(), -1.0));
    let id = queue_named_ship_with_mio(&mut w, CountryId(0), "test_hull", None, "No steel request", port, 1, Some(m), Some(m)).unwrap();
    assert_eq!(naval_resource_need(&w)[0][res::STEEL], 0);
    for lines in &mut w.production.production_lines {
        lines.clear();
    }
    let design = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let mut plan =
        aoww_core::equipment::DesignPlan { equipment: "infantry_equipment".into(), ic_cost: 100, complete: true, ..Default::default() };
    plan.resources[res::STEEL] = 3;
    w.equipment.equipment_designs[0].push(equipment_designs::EquipmentDesign {
        id: design,
        version: 1,
        name: "Other steel user".into(),
        plan,
        kind: Some(EquipmentType::InfantryWeapons),
        ready: true,
        allow_without_tech: true,
        ..Default::default()
    });
    let line = w.production.next_line_id;
    w.production.next_line_id += 1;
    w.production.production_lines[0].push(ProductionLine {
        id: line,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: 2,
        efficiency: 1000,
        design_id: design,
        ..Default::default()
    });
    trade(&mut w);
    assert!(
        w.commerce.trade.res_need[0][res::STEEL] > 0 && w.commerce.trade.res_shortage[0][res::STEEL] > 0.0,
        "actual military line requests unavailable steel through trade"
    );
    let mut no_shortage = w.clone();
    no_shortage.commerce.trade.res_shortage[0][res::STEEL] = 0.0;
    // The country's other military line consumes steel and is completely starved.
    // This naval order no longer requests steel, so that unrelated deficit may not block it.
    let funded = naval_work_day(&mut w, &[3, 0]);
    let funded_control = naval_work_day(&mut no_shortage, &[3, 0]);
    let progress = |w: &World| w.naval.work.iter().find(|o| o.id == id).unwrap().progress;
    assert!(progress(&w) > 0.0);
    assert_eq!(progress(&w), progress(&no_shortage));
    assert_eq!(funded, funded_control, "manufacturing funding follows identical actual work");
    assert_ne!(w.naval.work.iter().find(|o| o.id == id).unwrap().status, "resource blocked");
}

#[test]
fn naval_engineering_conversion_authorization_cost_and_identity() {
    let (mut w, port, id) = conversion_yard();
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), id, "forbidden_carrier", None, 2).is_err()
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "unlisted destination rejects atomically");
    let order =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), id, "conversion_carrier", None, 2).unwrap();
    let index = w.naval.work.iter().position(|o| o.id == order).unwrap();
    // Archived refit formula: original complete design 11*.2 + dismantle2 + deck4.
    assert!((w.naval.work[index].cost - 8.2).abs() < 0.0001);
    assert_eq!(w.naval.runtime.ship(ShipId(id)).unwrap().status, ShipStatus::Repairing);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), id, "conversion_carrier", None, 2).is_err()
    );
    aoww_core::sim::naval_construction::work_orders::set_naval_work_paused(&mut w, CountryId(0), order, true).unwrap();
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.work[index].progress, 0.0);
    assert_eq!(w.naval.work[index].allocated, 0);
    aoww_core::sim::naval_construction::work_orders::set_naval_work_paused(&mut w, CountryId(0), order, false).unwrap();
    w.naval.work[index].progress = w.naval.work[index].cost - 0.01;
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.work[index].status, "completed");
    let ship = w.naval.runtime.ship(ShipId(id)).unwrap();
    assert_eq!(
        (ship.id.0, ship.name.as_str(), ship.hull.as_str(), ship.hp_max, ship.hp),
        (id, "Converted identity", "conversion_carrier", 50.0, 20.0)
    );
    assert_eq!((ship.role, ship.experience, ship.home_port), (ShipRole::Capital, 0.2, Some(port)));
    assert_eq!(ship.status, ShipStatus::Available);
    assert_eq!(w.naval.runtime.active_ships().count(), 1, "conversion does not create a second identity");
    assert!(!w.st.naval_catalog.can_convert_hull("conversion_carrier", "test_hull"), "permission is directional");
}

#[test]
fn naval_engineering_conversion_save_and_continue() {
    let (mut w, _, id) = conversion_yard();
    let order =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), id, "conversion_carrier", None, 1).unwrap();
    naval_work_day(&mut w, &[3, 0]);
    let path = aoww_core::testkit::TempSave::new("conversion");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.naval.work.clear();
    loaded.naval.runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(loaded.naval.work.iter().find(|o| o.id == order).unwrap().hull, "conversion_carrier");
    assert_eq!(loaded.naval.runtime.ship(ShipId(id)).unwrap().hull, "test_hull", "source remains intact while work is incomplete");
    for _ in 0..10 {
        naval_work_day(&mut w, &[3, 0]);
        naval_work_day(&mut loaded, &[3, 0]);
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    }
    assert_eq!(loaded.naval.runtime.ship(ShipId(id)).unwrap().hull, "conversion_carrier");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_engineering_real_carrier_conversion_sources() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let catalog = &w.st.naval_catalog;
    for source in ["ship_hull_heavy_1", "ship_hull_heavy_2", "ship_hull_heavy_3", "ship_hull_heavy_4", "ship_hull_super_heavy_1"] {
        assert!(catalog.can_convert_hull(source, "ship_hull_carrier_conversion_bb"), "{source}");
        assert!(!catalog.can_convert_hull(source, "ship_hull_carrier_conversion_ca"));
    }
    for source in
        ["ship_hull_cruiser_1", "ship_hull_cruiser_2", "ship_hull_cruiser_3", "ship_hull_cruiser_4", "ship_hull_cruiser_panzerschiff"]
    {
        assert!(catalog.can_convert_hull(source, "ship_hull_carrier_conversion_ca"), "{source}");
        assert!(!catalog.can_convert_hull(source, "ship_hull_carrier_conversion_bb"));
    }
    assert!(!catalog.can_convert_hull("ship_hull_light_1", "ship_hull_carrier_conversion_ca"));
    assert!(!catalog.can_convert_hull("ship_hull_carrier_conversion_bb", "ship_hull_heavy_1"));
    let heavy = &catalog.hulls["ship_hull_carrier_conversion_bb"];
    assert_eq!(heavy.stats.get("build_cost_ic"), Some(&2700.0));
    assert_eq!(heavy.stats.get("max_strength"), Some(&325.0));
}
#[test]
fn naval_dockyard_budget_completion_refit_and_shortage_share_one_pool() {
    let (mut w, p) = yard();
    let a = ship(&mut w, p, "Damaged A", 10.0);
    let b = ship(&mut w, p, "Damaged B", 10.0);
    aoww_core::sim::naval_construction::work_orders::set_naval_repair_limit(&mut w, CountryId(0), 3).unwrap();
    let id = aoww_core::sim::naval_construction::work_orders::queue_named_ship(&mut w, CountryId(0), "test_hull", None, "Built ship", p, 3)
        .unwrap();
    let schedule = naval_repair_schedule(&w, &[3, 0]);
    assert_eq!(schedule.assignments.len(), 1);
    assert_eq!(schedule.ports.iter().find(|port| port.port == p).unwrap().used_slots, 1);
    let need = naval_resource_need(&w);
    assert_eq!(need[0][res::STEEL], 2);
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.dockyards_used[0], 3);
    assert_eq!(w.naval.work[0].allocated, 2);
    assert!(w.naval.runtime.ship(ShipId(a)).unwrap().hp > 10.0);
    assert_eq!(w.naval.runtime.ship(ShipId(b)).unwrap().hp, 10.0);
    aoww_core::sim::naval_construction::work_orders::set_named_repair_paused(&mut w, CountryId(0), a, true).unwrap();
    aoww_core::sim::naval_construction::work_orders::set_named_repair_paused(&mut w, CountryId(0), b, true).unwrap();
    w.commerce.trade.res_shortage[0][res::STEEL] = 1.0;
    w.commerce.trade.res_need[0][res::STEEL] = 40;
    let progress = w.naval.work[0].progress;
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.work[0].status, "resource blocked");
    assert_eq!(w.naval.work[0].progress, progress);
    w.commerce.trade.res_shortage[0][res::STEEL] = 0.0;
    w.naval.work[0].progress = w.naval.work[0].cost - 0.01;
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.work[0].status, "completed");
    let built = w.naval.runtime.active_ships().find(|s| s.name == "Built ship").unwrap().clone();
    assert_eq!(built.hull, "test_hull");
    assert_eq!(built.hp, 25.0);
    assert!(built.id.0 != a && built.id.0 != b);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), built.id.0, "other_hull", None, 2).is_err()
    );
    let refit = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut w,
        CountryId(0),
        built.id.0,
        "test_hull",
        Some("New guns"),
        2,
    )
    .unwrap();
    assert!(aoww_core::sim::naval_construction::work_orders::set_named_repair_paused(&mut w, CountryId(0), built.id.0, true).is_err());
    aoww_core::sim::naval_construction::work_orders::cancel_naval_work(&mut w, CountryId(0), refit).unwrap();
    let refit = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut w,
        CountryId(0),
        built.id.0,
        "test_hull",
        Some("New guns"),
        2,
    )
    .unwrap();
    let i = w.naval.work.iter().position(|w| w.id == refit).unwrap();
    w.naval.work[i].progress = w.naval.work[i].cost * 0.5;
    assert!(aoww_core::sim::naval_construction::work_orders::cancel_naval_work(&mut w, CountryId(0), refit).is_err());
    aoww_core::sim::naval_construction::work_orders::set_naval_work_paused(&mut w, CountryId(0), refit, true).unwrap();
    let progress = w.naval.work[i].progress;
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.work[i].progress, progress);
    aoww_core::sim::naval_construction::work_orders::set_naval_work_paused(&mut w, CountryId(0), refit, false).unwrap();
    w.naval.work[i].progress = w.naval.work[i].cost - 0.01;
    naval_work_day(&mut w, &[3, 0]);
    let s = w.naval.runtime.ship(built.id).unwrap();
    assert_eq!(s.id, built.id);
    assert_eq!(s.variant.as_ref().unwrap().1, "New guns");
    assert_eq!(s.name, "Built ship");
    assert_eq!(w.naval.work[i].status, "completed");
    assert_eq!(id, 1);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_dockyard_real_starting_design_cost_resources_and_completion_identity() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed data required");
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    assert_eq!(w.st.defines.naval_line_max, 10);
    assert_eq!(w.st.defines.naval_capital_line_max, 5);
    assert_eq!(w.st.defines.naval_refit_base_cost, 0.2);
    assert_eq!(w.st.defines.naval_repair_ratio, 0.25);
    let port =
        w.st.naval_base_provinces
            .iter()
            .copied()
            .find(|&p| aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(owner), p) > 0)
            .unwrap();
    let (hull, variant, _, cost, cap) = aoww_core::sim::naval_construction::work_orders::naval_design_choices(&w, CountryId(owner))
        .into_iter()
        .find(|(_, v, _, _, _)| v.is_some())
        .expect("actual starting variant buildable");
    assert!(
        !aoww_core::sim::naval_construction::work_orders::naval_design_choices(&w, CountryId(owner))
            .iter()
            .any(|(h, _, _, _, _)| h == "convoy_1"),
        "convoys stay on their existing aggregate production path"
    );
    let design = resolve_naval_work_design(&w, CountryId(owner), &hull, variant.as_deref()).unwrap();
    assert_eq!(cost, design.stats.build_cost_ic);
    let resources = w.st.naval_catalog.design_resources(&design).unwrap();
    assert!(resources.get("steel").copied().unwrap_or(0) > 0);
    assert!(
        aoww_core::sim::naval_construction::work_orders::queue_named_ship(
            &mut w,
            CountryId(owner),
            &hull,
            variant.as_deref(),
            "Over cap",
            port,
            cap + 1
        )
        .is_err()
    );
    aoww_core::sim::naval_construction::work_orders::set_naval_repair_limit(&mut w, CountryId(owner), 0).unwrap();
    let id = aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(owner),
        &hull,
        variant.as_deref(),
        "Dockyard identity test",
        port,
        1,
    )
    .unwrap();
    let need = naval_resource_need(&w);
    assert_eq!(need[c][res::STEEL], resources["steel"]);
    let i = w.naval.work.iter().position(|o| o.id == id).unwrap();
    w.naval.work[i].progress = cost - 0.01;
    w.commerce.trade.res_shortage[c].fill(0.0);
    let docks =
        aoww_core::sim::naval_construction::work_orders::naval_dockyard_counts(&w).into_iter().map(|n| n as i32).collect::<Vec<_>>();
    naval_work_day(&mut w, &docks);
    assert_eq!(w.naval.work[i].status, "completed");
    let ship = w.naval.runtime.active_ships().find(|s| s.name == "Dockyard identity test").unwrap();
    assert_eq!(ship.hull, hull);
    assert_eq!(ship.variant, design.variant);
    assert_eq!(ship.hp_max, design.stats.max_strength);
    assert_eq!(ship.home_port, Some(port));
}

#[test]
fn refit_ic_cost_scales_the_refit_order_work_cost() {
    let (mut w, port) = yard();
    let source = ship(&mut w, port, "Old ship", 10.0);
    let order_plain =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), source, "test_hull", Some("New guns"), 2)
            .unwrap();
    let plain_cost = w.naval.work.iter().find(|o| o.id == order_plain).unwrap().cost;
    w.naval.work.clear();
    w.countries.country_mods[0].refit_ic_cost = 0.5;
    let order_scaled =
        aoww_core::sim::naval_construction::work_orders::queue_ship_refit(&mut w, CountryId(0), source, "test_hull", Some("New guns"), 2)
            .unwrap();
    let scaled_cost = w.naval.work.iter().find(|o| o.id == order_scaled).unwrap().cost;
    assert!((scaled_cost - plain_cost * 1.5).abs() < 1e-4);
}

#[test]
fn naval_sublicensing_rules_for_imported_design_bare_hull_and_starting_ship() {
    let (mut w, _) = yard();
    let buyer_tag = w.st.tags[1].clone();
    let buyer_port = w.st.naval_base_provinces.iter().copied().find(|&p| w.controller[p as usize] == 1).unwrap();
    let root = std::env::temp_dir().join(format!("aoww-naval-sublicense-{}", std::process::id()));
    let directory = root.join("common/units/equipment");
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("models.txt");
    std::fs::write(&file, "equipments={test_hull={year=1936 can_license=yes}}").unwrap();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.license_catalog = LicenseCatalog::load(&root).unwrap();
    st.equipment = std::sync::Arc::new(aoww_core::equipment::load(&directory).unwrap());
    std::fs::remove_file(file).unwrap();
    for path in [directory, root.join("common/units"), root.join("common"), root.clone()] {
        std::fs::remove_dir(path).unwrap();
    }
    let techs = std::sync::Arc::make_mut(&mut st.tech);
    let tech = techs.techs.len() as u16;
    techs.id_to_index.insert("test_naval_unlock".into(), tech);
    techs.techs.push(aoww_core::tech::Technology {
        id: "test_naval_unlock".into(),
        enables: vec!["test_hull".into()],
        ..Default::default()
    });
    let (hist_root, errors) = aoww_core::pdx::parse(
        r#"create_equipment_variant={type=test_hull name="Starting Class" allow_without_tech=yes modules={gun=gun1}}"#,
    );
    assert!(errors.is_empty());
    std::sync::Arc::make_mut(&mut st.naval_catalog)
        .histories
        .insert(buyer_tag.clone(), aoww_core::pdx::Script::from_block(&hist_root, &Default::default()));
    for researched in &mut w.research.researched {
        researched.push(false);
    }
    w.research.researched[0][tech as usize] = true;
    initialize_naval_history(&mut w);

    w.experience.navy_experience[0] = 50_000;
    aoww_core::sim::naval_construction::designs::create_naval_design(
        &mut w,
        CountryId(0),
        "test_hull",
        "Exported Design",
        None,
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    let access =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(1), aoww_types::CountryId(0))
            .unwrap();
    aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(0), access, true).unwrap();
    let request = aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(1),
        CountryId(0),
        LicenseSource::Naval { hull: "test_hull".into(), version: Some("Exported Design".into()) },
        0.0,
    )
    .unwrap();
    let (_, imported_id) =
        aoww_core::sim::license_imports::reply_named_production_license(&mut w, CountryId(0), request, true).unwrap().unwrap();
    let imported_name = w.naval.designs[1].iter().find(|d| d.id == imported_id).unwrap().name.clone();
    assert_eq!(
        aoww_core::sim::licenses::license_versions::freeze_license_source(
            &w,
            CountryId(1),
            &LicenseSource::Naval { hull: "test_hull".into(), version: Some(imported_name) }
        )
        .err(),
        Some(CommandError::Forbidden(ONWARD_LICENSING))
    );

    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 1, "test_hull", 0.0));
    let bare_hull = LicenseSource::Naval { hull: "test_hull".into(), version: None };
    assert_eq!(
        aoww_core::sim::licenses::license_versions::freeze_license_source(&w, CountryId(1), &bare_hull).err(),
        Some(CommandError::Forbidden(ONWARD_LICENSING))
    );

    w.naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "test_hull".into(),
            variant: Some((buyer_tag, "Starting Class".into())),
            name: "Starting Ship".into(),
            fleet: None,
            home_port: Some(buyer_port),
            hp: 25.0,
            hp_max: 25.0,
            experience: 0.2,
            pride: false,
        })
        .unwrap();
    let starting_variant = LicenseSource::Naval { hull: "test_hull".into(), version: Some("Starting Class".into()) };
    assert!(aoww_core::sim::licenses::license_versions::freeze_license_source(&w, CountryId(1), &starting_variant).is_ok());
    assert_eq!(
        aoww_core::sim::licenses::license_versions::freeze_license_source(&w, CountryId(1), &bare_hull).err(),
        Some(CommandError::Forbidden(ONWARD_LICENSING))
    );
}
