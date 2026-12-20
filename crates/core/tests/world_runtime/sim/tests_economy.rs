//! `sim` tests: economy. Shared helpers live in `tests.rs`.
use super::assessed_cas_battle_damage;
use super::assessed_cas_battle_world;
use super::battle_hour;
use super::concrete_artillery;
use super::mil_factories;
use super::save_path;
use super::stage_battle;
use super::supply_grace_idle_batch;
use super::supply_grace_idle_world;
use super::synthetic_producer;
use super::with_view;
use super::world;
use crate::country_ai::BuildingKind;
use crate::sim::Command;
use crate::sim::CountryId;
use crate::sim::Division;
use crate::sim::DivisionKind;
use crate::sim::DivisionTemplate;
use crate::sim::EquipmentType;
use crate::sim::FULL;
use crate::sim::LineKind;
use crate::sim::NO_HOP;
use crate::sim::NO_SLOT;
use crate::sim::NONE;
use crate::sim::ProductionLine;
use crate::sim::TacticalDirective;
use crate::sim::WarMode;
use crate::sim::WeatherCondition;
use crate::sim::World;
use crate::sim::division_template;
use crate::sim::res;
use crate::sim::supply::railway::repair_railway_edge;
use aoww_core::sim::test_runtime::move_one;
use aoww_core::testkit::scenarios::assign_battle_plans;
use aoww_core::testkit::scenarios::cleanup_and_recruit;
#[cfg(test)]
use aoww_core::testkit::scenarios::construction_budget;
use aoww_core::testkit::scenarios::damage_railway_edge;
use aoww_core::testkit::scenarios::rebalance_production;
use aoww_core::testkit::scenarios::trade;
#[cfg(test)]
use aoww_core::testkit::steps::country_ai;
use aoww_core::testkit::steps::declare_war;
use std::sync::Arc;

#[test]
fn supply_grace_idle_full_supply_recovers_lack_before_refilling_grace() {
    let (mut w, id) = supply_grace_idle_world(1000, 300, 70);
    assert_eq!(w.st.defines.supply_grace, 72);
    supply_grace_idle_batch(&mut w, 0, 1, 1);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!((d.supply_lack, d.supply_grace_left), (150, 70));
    supply_grace_idle_batch(&mut w, 1, 1, 1);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!((d.supply_lack, d.supply_grace_left), (0, 71));
    supply_grace_idle_batch(&mut w, 2, 2, 1);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!((d.supply_lack, d.supply_grace_left), (0, 72));
}

#[test]
fn supply_grace_idle_positive_supply_still_consumes_grace_at_partial_ratio() {
    let (mut w, id) = supply_grace_idle_world(500, 0, 2);
    assert!(w.supply[1] > 0);
    supply_grace_idle_batch(&mut w, 0, 2, 1);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!((d.supply_lack, d.supply_grace_left), (0, 0));
    supply_grace_idle_batch(&mut w, 2, 2, 1);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!((d.supply_lack, d.supply_grace_left), (300, 0));
}

#[test]
fn supply_grace_idle_save_continuation_and_one_eight_threads_are_byte_identical() {
    let (base, id) = supply_grace_idle_world(500, 0, 5);
    let mut single = base.clone();
    supply_grace_idle_batch(&mut single, 0, 16, 1);
    let mut eight = base.clone();
    supply_grace_idle_batch(&mut eight, 0, 16, 8);
    assert_eq!(crate::testkit::world_bytes(&single), crate::testkit::world_bytes(&eight));
    let mut split = base.clone();
    supply_grace_idle_batch(&mut split, 0, 8, 1);
    let path = crate::testkit::TempSave::new("idle-grace");
    crate::sim::save_state::save_to(&split, &path).unwrap();
    let mut resumed = base;
    crate::sim::save_state::load_from(&mut resumed, &path).unwrap();
    resumed.supply.fill(10);
    resumed.logistics.supply_ratio.fill(1000);
    resumed.logistics.supply_ratio[1] = 500; // Daily supply routing rebuilds these transient arrays.
    supply_grace_idle_batch(&mut resumed, 8, 8, 8);
    assert_eq!(crate::testkit::world_bytes(&single), crate::testkit::world_bytes(&resumed));
    let d = resumed.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!((d.supply_lack, d.supply_grace_left), (500, 0));
}

#[test]
fn front_line_spreads_divisions_along_the_border() {
    const COLS: usize = 12;
    const ROWS: usize = 12;
    let data = crate::testkit::grid_data(COLS, ROWS, &["GER", "POL"], 2, 2);
    let mut map = crate::testkit::grid_map(COLS, ROWS, 0);
    // One disconnected owned land province exercises an unreachable garrison.
    // Keep the capital on the mainland; this adds no sea transport policy.
    let island = (1 + (ROWS - 1) * COLS) as u32;
    let starts = std::mem::take(&mut map.adj_start);
    let edges = std::mem::take(&mut map.adj);
    let lengths = std::mem::take(&mut map.adj_len_m);
    for p in 0..map.defs.len() {
        map.adj_start.push(map.adj.len() as u32);
        if p as u32 != island {
            for i in starts[p] as usize..starts[p + 1] as usize {
                if edges[i] != island {
                    map.adj.push(edges[i]);
                    map.adj_len_m.push(lengths[i]);
                }
            }
        }
    }
    map.adj_start.push(map.adj.len() as u32);
    map.rebuild_river_lookup();
    assert!(map.neighbors(island as usize).is_empty());
    assert!(!map.adj.contains(&island), "the garrison is disconnected in both directions");
    let mut w = crate::sim::new_world(Arc::new(map), &data, WarMode::Chaos, 1.0);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    assert!(w.alive[ger as usize] && w.alive[pol as usize] && w.wars.at_war(ger, pol));
    assert_eq!(w.controller[island as usize], ger);
    assert_ne!(w.capital[ger as usize], island);
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger && d.loc != island).map(|d| d.id).take(24).collect();
    assert_eq!(ids.len(), 24, "the front must distribute 24 mainland divisions");
    let garrison = w.divisions.iter_mut().find(|d| d.owner == ger && !ids.contains(&d.id)).unwrap();
    garrison.loc = island;
    let garrison_id = garrison.id;
    let mut selected = ids.clone();
    selected.push(garrison_id);
    for d in w.divisions.iter().filter(|d| selected.contains(&d.id) || d.owner == pol) {
        assert_eq!((d.strength, d.org), (FULL, FULL));
        // The ordinary synthetic combat fixture uses the supported nonzero
        // division-kind profile when no unit catalog supplies template stats.
        let profile = w.countries.template_combat[d.owner.index()]
            .get(d.template_id as usize)
            .copied()
            .flatten()
            .map_or_else(|| division_template::DivProfile::fallback(d.kind), |c| c.profile);
        assert!(profile.soft_attack > 0.0 && profile.defense > 0.0 && profile.hp > 0.0);
    }
    let commanded = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::Front { owner: CountryId(ger), divisions: selected, enemy: CountryId(pol) })],
    );
    assert!(commanded.rejected.is_empty(), "Front rejected: {:?}", commanded.rejected);
    let border = |w: &World, p: u32| {
        w.controller[p as usize] == ger && w.st.map.neighbors(p as usize).iter().any(|&q| w.controller[q as usize] == pol)
    };
    // Mainland divisions spread across reachable border provinces. The separate
    // disconnected garrison keeps its front but cannot receive a movement order.
    let targets: std::collections::HashSet<u32> =
        w.divisions.iter().filter(|d| ids.contains(&d.id) && d.order != NO_HOP).map(|d| d.order).collect();
    assert!(targets.len() >= 8, "front orders not spread out: {} distinct targets", targets.len());
    assert!(targets.iter().all(|&t| border(&w, t)), "front order off the Polish border");
    let garrison = w.divisions.iter().find(|d| d.id == garrison_id).unwrap();
    assert_eq!((garrison.loc, garrison.order, garrison.next, garrison.front.raw()), (island, NO_HOP, NO_HOP, pol));
    // Run the normal daily AI and combat with both sides alive and at war;
    // routing must still use the current border after three full days.
    let start_day = w.day;
    let mut saw_combat = false;
    for _ in 0..3 {
        crate::sim::world_day::step_day(&mut w);
        assert!(w.alive[pol as usize] && w.wars.at_war(ger, pol));
        saw_combat |= !w.army_command.land_reserve_battles.is_empty();
    }
    assert_eq!(w.day, start_day + 3);
    assert!(saw_combat, "the normal hourly simulation must produce an active land battle");
    let divs: Vec<_> = w.divisions.iter().filter(|d| ids.contains(&d.id) && d.order != NO_HOP).collect();
    let bad: Vec<_> = divs
        .iter()
        .filter(|d| !(d.front == pol && border(&w, d.order)))
        .map(|d| (d.id, d.loc, d.order, d.front, w.controller[d.order as usize]))
        .collect();
    assert!(w.alive[pol as usize] && !divs.is_empty() && bad.is_empty(), "orders did not follow the border: {bad:?}");
    let garrison = w.divisions.iter().find(|d| d.id == garrison_id).unwrap();
    assert_eq!((garrison.loc, garrison.order, garrison.next, garrison.front.raw()), (island, NO_HOP, NO_HOP, pol));
}

/// An exclave beyond the enemy is held by the divisions standing in it; the front never sends
/// mainland divisions through enemy land to reach it (docs/land.md#front-segments).
#[test]
fn front_holds_an_exclave_with_its_own_divisions_and_the_mainland_with_the_rest() {
    let data = crate::testkit::grid_data(12, 12, &["GER", "POL"], 2, 2);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 12, 0)), &data, WarMode::Chaos, 1.0);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let own = |w: &World, p: usize, c: u16| w.st.land[p] && w.controller[p] == CountryId(c);
    // A Polish province surrounded by Poland becomes a German exclave.
    let exclave = (0..w.controller.len())
        .find(|&p| {
            own(&w, p, pol)
                && w.capital[pol as usize].index() != p
                && w.st.map.neighbors(p).iter().all(|&q| {
                    own(&w, q as usize, pol) && w.st.map.neighbors(q as usize).iter().all(|&r| r as usize == p || own(&w, r as usize, pol))
                })
        })
        .expect("a Polish province two rings deep");
    w.controller[exclave] = CountryId(ger);
    let mut mainland: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger).map(|d| d.id).take(24).collect();
    assert_eq!(mainland.len(), 24);
    let held: Vec<u32> = mainland.split_off(22);
    for d in w.divisions.iter_mut().filter(|d| held.contains(&d.id)) {
        d.loc = exclave as u32;
    }
    let selected: Vec<u32> = mainland.iter().chain(&held).copied().collect();
    let commanded = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::Front { owner: CountryId(ger), divisions: selected, enemy: CountryId(pol) })],
    );
    assert!(commanded.rejected.is_empty(), "Front rejected: {:?}", commanded.rejected);
    let order = |id: u32| w.divisions.iter().find(|d| d.id == id).unwrap().order;
    // Standing on its target, a division holds without a move order.
    for &id in &held {
        assert!([exclave as u32, NO_HOP].contains(&order(id)), "division {id} must hold the exclave it stands in, not {}", order(id));
    }
    let targets: Vec<u32> = mainland.iter().map(|&id| order(id)).collect();
    assert!(targets.iter().all(|&t| t != NO_HOP && t as usize != exclave), "a mainland division was sent to the exclave: {targets:?}");
    assert!(targets.iter().all(|&t| own(&w, t as usize, ger)), "mainland orders must stay on German land: {targets:?}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn strategic_fuel_and_oil_system_works() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let usa = data.tag("USA").unwrap();
    let eng = data.tag("ENG").unwrap();
    let sov = data.tag("SOV").unwrap();
    let fra = data.tag("FRA").unwrap();

    // 1. Initial fuel stockpiles and capacities
    assert_eq!(w.pools.max_fuel[usa as usize], 1_500_000);
    assert_eq!(w.pools.fuel[usa as usize], 1_500_000);
    assert_eq!(w.pools.max_fuel[ger as usize], 800_000);
    assert_eq!(w.pools.fuel[ger as usize], 500_000);
    assert_eq!(w.pools.max_fuel[eng as usize], 1_000_000);
    assert_eq!(w.pools.fuel[eng as usize], 800_000);
    assert_eq!(w.pools.max_fuel[sov as usize], 1_000_000);
    assert_eq!(w.pools.fuel[sov as usize], 800_000);

    // 2. Oil resources and synthetic refineries loaded from game data
    let total_oil: i32 = w.st.states.iter().map(|s| s.resources[res::OIL]).sum();
    let total_refineries: i32 = w.st.states.iter().map(|s| s.synthetic_refinery).sum();
    assert!(total_oil > 100, "Historical states should contain oil resources: got {total_oil}");
    assert!(total_refineries > 0, "Historical states should contain synthetic refineries: got {total_refineries}");

    // Daily refining produces fuel
    // The USA start with a smaller fuel stockpile limit (max_fuel_factor), so start below it.
    w.pools.fuel[usa as usize] = 500_000;
    aoww_core::testkit::scenarios::production(&mut w);
    assert!(w.pools.fuel[usa as usize] > 500_000, "Controlled oil should refine into stockpile fuel");

    // 3. Daily fuel consumption
    assert!(w.divisions.iter().any(|d| d.owner == ger && d.kind == DivisionKind::Armor));
    w.pools.fuel[ger as usize] = 500_000;
    // One real daily military cursor exercises fuel consumption without an
    // unrelated five-day campaign before the local movement/CAS assertions.
    crate::sim::world_day::step_day(&mut w);

    // 4. Out-of-fuel tank movement penalty (-60% speed)
    let loc = w.capital[ger as usize];
    let nbr = *w.st.map.neighbors(loc.index()).iter().find(|&&q| w.controller[q as usize] == ger).unwrap();
    let mut tank_with_fuel = Division {
        id: 99996,
        owner: aoww_types::CountryId(ger),
        loc: loc.raw(),
        strength: FULL,
        org: FULL,
        kind: DivisionKind::Armor,
        directive: TacticalDirective::None,
        directive_until_day: 0,
        template_id: 2,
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
    let mut tank_no_fuel = tank_with_fuel;
    tank_no_fuel.id = 99997;

    let incoming_zero = vec![0i32; w.st.map.num_provinces()];
    let dummy_field = vec![0u16; w.st.map.num_provinces()];
    let dummy_orders: Vec<Vec<u16>> = vec![];
    let rail = vec![0u8; w.st.map.num_provinces()];
    let no_fighters = vec![0i32; w.st.n_countries];

    let mut fuel_full = vec![0i64; w.st.n_countries];
    fuel_full[ger as usize] = 500_000;
    let fuel_empty = vec![0i64; w.st.n_countries];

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
        &no_fighters,
        &fuel_full,
        &w.state_grid.weather,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut tank_with_fuel,
    );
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
        &no_fighters,
        &fuel_empty,
        &w.state_grid.weather,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut tank_no_fuel,
    );

    assert!(tank_with_fuel.progress_m > 0, "Tank with fuel should advance at full speed");
    assert!(tank_no_fuel.progress_m > 0, "Tank without fuel can crawl at reduced speed");
    assert_eq!(
        tank_no_fuel.progress_m,
        (tank_with_fuel.progress_m * 40 + 50) / 100,
        "Depleted fuel inflicts 60% speed penalty on armor with the consumer's nearest-integer quantization"
    );

    // 5. Out-of-fuel combat and CAS penalties
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    let front_p = (0..w.st.map.num_provinces())
        .find(|&p| w.controller[p] == fra && w.st.land[p] && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger));
    let p = front_p.expect("GER-FRA border required for actual CAS damage regression");
    {
        stage_battle(&mut w, p, ger, fra, 0, 0);
        let mut prov_str = vec![0i32; w.st.map.num_provinces()];
        for &q in w.st.map.neighbors(p) {
            if w.controller[q as usize] == ger {
                prov_str[q as usize] = 1000;
            }
        }

        let clear = vec![WeatherCondition::Clear; w.st.map.num_provinces()];
        // Keep the physical wing below enemy frontage capacity, so reduced
        // sorties cannot be hidden by the per-battle admission cap.
        let fueled = assessed_cas_battle_world(&w, p, ger, 40, &clear, &fuel_full);
        let unfueled = assessed_cas_battle_world(&w, p, ger, 40, &clear, &fuel_empty);
        let full_eff = fueled.air.wings[0].mission_efficiency;
        let empty_eff = unfueled.air.wings[0].mission_efficiency;
        assert!(full_eff > empty_eff, "CAS daily fuel assessment must reduce sorties");
        assert!(
            (empty_eff as f64 - full_eff as f64 * w.st.defines.mission_efficiency_at_lack_of_fuel as f64).abs() <= 1.0,
            "fuel applies once, allowing only percentage rounding: full={full_eff}, empty={empty_eff}"
        );
        // Both land-combat views have fuel; the damage difference therefore
        // proves CAS readiness, rather than the separate land attack penalty.
        let out_fuel = assessed_cas_battle_damage(&fueled, p, &prov_str);
        let out_no_fuel = assessed_cas_battle_damage(&unfueled, p, &prov_str);
        assert!(out_fuel > out_no_fuel, "Daily CAS fuel assessment must reduce actual defender damage");
    }

    // 6. Script triggers and effects: add_fuel and has_fuel
    w.pools.fuel[ger as usize] = 10_000;
    let script = crate::pdx::Script::from_block(&crate::pdx::parse("add_fuel = 50000").0, &Default::default());
    crate::script::effect_dispatch::run_effects(&mut w, &script, ger);
    assert_eq!(w.pools.fuel[ger as usize], 60_000, "add_fuel should add 50,000 fuel");

    let trigger_pass = crate::pdx::Script::from_block(&crate::pdx::parse("has_fuel > 50000").0, &Default::default());
    let trigger_fail = crate::pdx::Script::from_block(&crate::pdx::parse("has_fuel > 100000").0, &Default::default());
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_pass, ger), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_fail, ger), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn production_lines_and_division_designer_work() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();

    // 1. Division Templates and Derived Stats
    let templates = &w.training_state.templates[ger as usize];
    assert!(templates.len() >= 4, "Initial templates should start with Infantry, Cavalry, Armor, Motorized");
    let inf_tmpl = &templates[0];
    let cav_tmpl = &templates[1];
    let arm_tmpl = &templates[2];
    let mot_tmpl = &templates[3];

    assert_eq!(inf_tmpl.kind, DivisionKind::Infantry);
    assert_eq!(cav_tmpl.kind, DivisionKind::Cavalry);
    assert_eq!(arm_tmpl.kind, DivisionKind::Armor);
    assert_eq!(mot_tmpl.kind, DivisionKind::Motorized);

    // Check derived stats for standard Infantry template (9 Inf + 1 Art, support art + engineer)
    assert_eq!(inf_tmpl.manpower_cost(), 9 * 1000 + 500 + 300 + 300);
    let inf_eq = inf_tmpl.equipment_costs();
    assert_eq!(inf_eq[0], 9 * 100 + 10); // 900 battalion + 10 engineer InfantryWeapons
    assert_eq!(inf_eq[1], 30 + 10); // 40 SupportEquipment (30 engineer + 10 support art)
    assert_eq!(inf_eq[2], 36 + 24); // 60 Artillery (36 battalion + 24 support art)
    assert_eq!(inf_tmpl.armor_rating(), 0);
    assert!(inf_tmpl.piercing_rating() > 0, "Infantry with artillery should have piercing rating");
    assert_eq!(inf_tmpl.max_entrench(), 25 + 5); // 25 base + 5 engineer = 30
    assert_eq!(inf_tmpl.speed_mult(), 1.0);

    // Check Armor template stats (6 Tanks + 4 Mot, support art + engineer)
    assert_eq!(arm_tmpl.manpower_cost(), 6 * 500 + 4 * 1200 + 300 + 300);
    let arm_eq = arm_tmpl.equipment_costs();
    assert_eq!(arm_eq[3], 6 * 50); // 300 Tanks
    assert_eq!(arm_eq[4], 4 * 50); // 200 Motorized
    assert!(arm_tmpl.armor_rating() > 0, "Armor template should have armor rating");

    // Check Motorized template recon speed bonus (+10% speed)
    assert_eq!(mot_tmpl.speed_mult(), 1.10);

    // 2. Production Lines & Efficiency Ramp-Up
    let lines_before = w.production.production_lines[ger as usize].clone();
    assert!(!lines_before.is_empty(), "GER should have initial military production lines");
    let initial_stock = w.equipment.stockpiles[ger as usize];
    assert!(initial_stock[0] > 0, "Major powers start with equipment stockpiles");

    // Run production over several days
    for _ in 0..10 {
        aoww_core::testkit::scenarios::production(&mut w);
    }

    // Efficiency should have increased from initial 100
    let lines_after = &w.production.production_lines[ger as usize];
    assert!(lines_after[0].efficiency > lines_before[0].efficiency, "Line efficiency should ramp up daily");
    assert!(w.equipment.stockpiles[ger as usize][0] > initial_stock[0], "Infantry weapons stockpile should increase from production");

    // 3. Player Commands: CreateTemplate, SetProductionLine, AddProductionLine
    // Release existing assignments before asking for a new 15-factory line.
    w.production.production_lines[ger as usize].iter_mut().for_each(|l| l.factories = 0);
    // A modular tank chassis has no anonymous complete design. A category-only
    // request must not invent its modules; choose an actual producible design.
    let before = crate::sim::world_day::checksum(&w);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(ger),
            equipment_type: EquipmentType::Tanks,
            factories: 10,
        })],
    );
    assert_eq!(crate::sim::world_day::checksum(&w), before, "incomplete anonymous tank line is atomically rejected");
    // History is not required to supply a currently producible tank design.
    // Grant an explicit native fitted variant for this command-path fixture.
    let effect = crate::pdx::Script::from_block(
        &crate::pdx::parse(
            r#"
        create_equipment_variant = {
            name = "Production command fixture" type = light_tank_chassis_1
            allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon }
        }"#,
        )
        .0,
        &Default::default(),
    );
    let designs_before = w.equipment.equipment_designs[ger as usize].len();
    crate::script::effect_dispatch::run_effects(&mut w, &effect, ger);
    assert_eq!(w.equipment.equipment_designs[ger as usize].len(), designs_before + 1);
    let tank_design = w.equipment.equipment_designs[ger as usize].last().unwrap().id;
    assert_eq!(
        crate::sim::equipment_designs::design_production_kind(&w, aoww_types::CountryId(ger), tank_design),
        Ok(EquipmentType::Tanks)
    );
    let line_count = w.production.production_lines[ger as usize].len();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::AddDesignProduction {
            owner: CountryId(ger),
            design_id: tank_design,
            factories: 10,
        })],
    );
    assert_eq!(w.production.production_lines[ger as usize].len(), line_count + 1);
    let new_line = *w.production.production_lines[ger as usize].last().unwrap();
    assert_eq!(new_line.design_id, tank_design);
    assert_eq!(new_line.equipment_type, EquipmentType::Tanks);
    assert_eq!(new_line.factories, 10);
    assert_eq!(new_line.efficiency, 100);

    // Retool line to Artillery -> efficiency resets to 100
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::SetProductionLine {
            owner: CountryId(ger),
            line_id: new_line.id,
            equipment_type: EquipmentType::Artillery,
            factories: 15,
        })],
    );
    let modified_line = w.production.production_lines[ger as usize].iter().find(|l| l.id == new_line.id).unwrap();
    assert_eq!(modified_line.equipment_type, EquipmentType::Artillery);
    assert_eq!(modified_line.factories, 15);
    assert_eq!(modified_line.efficiency, 100);

    // Create custom division template
    let custom_tmpl = DivisionTemplate {
        id: 0,
        name: "重装突击师".to_string(),
        kind: DivisionKind::Armor,
        infantry_battalions: 0,
        cavalry_battalions: 0,
        artillery_battalions: 2,
        tank_battalions: 8,
        motorized_battalions: 2,
        support_artillery: true,
        engineer: true,
        recon: true,
        ..Default::default()
    };
    w.experience.army_experience[ger as usize] = 50_000;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: custom_tmpl })],
    );
    let added_tmpl = w.training_state.templates[ger as usize].last().unwrap().clone();
    assert_eq!(added_tmpl.name, "重装突击师");
    // Ids continue after the defaults and the starting army's templates.
    assert!(added_tmpl.id >= 4);
    assert!(
        w.training_state.templates[ger as usize][..w.training_state.templates[ger as usize].len() - 1]
            .iter()
            .all(|t| t.id != added_tmpl.id)
    );
    let old_id = w.training_state.templates[ger as usize][0].id;
    let old_attack = w.countries.template_combat[ger as usize][0].unwrap().profile.soft_attack;
    let mut edited = w.training_state.templates[ger as usize][0].clone();
    edited.name = "新步兵编制".into();
    edited.infantry_battalions += 1;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: 0, template: edited })],
    );
    assert_eq!(w.training_state.templates[ger as usize][0].id, old_id);
    assert_eq!(w.training_state.templates[ger as usize][0].name, "新步兵编制");
    assert!(w.countries.template_combat[ger as usize][0].unwrap().profile.soft_attack > old_attack);
    assert!(added_tmpl.recon);
    assert_eq!(added_tmpl.speed_mult(), 1.10);

    // 4. Reinforcement Consuming Multi-Equipment Stockpiles
    let div_id = w.divisions.iter().find(|d| d.owner == ger && d.kind == DivisionKind::Armor).unwrap().id;
    let d = w.divisions.iter_mut().find(|d| d.id == div_id).unwrap();
    d.strength = 500; // missing 500 strength (half division)
    let stocks_before = w.equipment.stockpiles[ger as usize];
    let mp_before = w.pools.manpower[ger as usize];

    // Only reinforcement draws here: which template the role ratios recruit is not this test's
    // business, and a new recruit must not stand in for it.
    w.training_state.recruit_manual[ger as usize] = true;
    cleanup_and_recruit(&mut w);

    let d_after = w.divisions.iter().find(|d| d.id == div_id).unwrap();
    assert!(d_after.strength > 500, "Division in supply should reinforce");
    assert!(w.pools.manpower[ger as usize] < mp_before, "Reinforcement should consume manpower");
    // One day returns a few points of strength: whole tanks round down to nothing, but the
    // other equipment of the division's template is drawn from the stockpile.
    assert!(
        w.equipment.stockpiles[ger as usize].iter().sum::<i64>() < stocks_before.iter().sum::<i64>(),
        "Armored division reinforcement should consume equipment from the stockpile"
    );

    // 5. Armor vs Piercing Advantage in Tactical Combat
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    let front_p = (0..w.st.map.num_provinces())
        .find(|&p| w.controller[p] == fra && w.st.land[p] && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger));
    if let Some(p) = front_p {
        stage_battle(&mut w, p, ger, fra, 0, 0);
        let mut prov_str = vec![0i32; w.st.map.num_provinces()];
        for &q in w.st.map.neighbors(p) {
            if w.controller[q as usize] == ger {
                prov_str[q as usize] = 1000;
            }
        }
        prov_str[p] = 500;

        // Armour: tanks the defenders cannot pierce deal extra damage
        // (the game's armour-on-soft dice) and take only half.
        let (_, inf_vs_inf, inf_losses) = {
            stage_battle(&mut w, p, ger, fra, 0, 0);
            with_view(&w, |v| battle_hour(&w, v, p))
        };
        let (_, tanks_vs_inf, tank_losses) = {
            stage_battle(&mut w, p, ger, fra, 2, 0);
            with_view(&w, |v| battle_hour(&w, v, p))
        };
        assert!(tanks_vs_inf > inf_vs_inf, "unpierced tanks hit harder: {tanks_vs_inf} vs {inf_vs_inf}");
        assert!(tank_losses * 3 < inf_losses * 2, "unpierced tanks take less damage: {tank_losses} vs {inf_losses}");
    }

    // 6. Script Triggers and Effects for Equipment
    // Keep named tank batches and their aggregate consistent: query the actual
    // stock boundary instead of overwriting only the aggregate count.
    let tanks = w.equipment.stockpiles[ger as usize][3];
    let trigger_tanks_pass = crate::pdx::Script::from_block(
        &crate::pdx::parse(&format!("has_equipment = {{ type = tanks amount = {tanks} }}")).0,
        &Default::default(),
    );
    let trigger_tanks_fail = crate::pdx::Script::from_block(
        &crate::pdx::parse(&format!("has_equipment = {{ type = tanks amount = {} }}", tanks + 1)).0,
        &Default::default(),
    );
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_tanks_pass, ger), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_tanks_fail, ger), Some(false));

    // Script effect: add_equipment block
    let art_before = w.equipment.stockpiles[ger as usize][2];
    let add_art_script =
        crate::pdx::Script::from_block(&crate::pdx::parse("add_equipment = { type = artillery amount = 300 }").0, &Default::default());
    crate::script::effect_dispatch::run_effects(&mut w, &add_art_script, ger);
    assert_eq!(w.equipment.stockpiles[ger as usize][2], art_before + 300, "add_equipment block should add to artillery stockpile");
}

#[test]
fn equipment_need_counts_missing_strength_and_training() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let base = aoww_sim_economy::trade::equipment_need(&w, CountryId(ger));
    let (base_field, base_training) = crate::sim::trade::equipment_need_breakdown(&w, aoww_types::CountryId(ger));
    assert_eq!(base, std::array::from_fn(|k| base_field[k] + base_training[k]));
    let d = w.divisions.iter().position(|d| d.owner == ger).unwrap();
    w.divisions[d].strength = FULL / 2;
    let hurt = aoww_sim_economy::trade::equipment_need(&w, CountryId(ger));
    assert!(hurt[0] > base[0], "a half-strength division needs rifles");
    let (hurt_field, hurt_training) = crate::sim::trade::equipment_need_breakdown(&w, aoww_types::CountryId(ger));
    assert!(hurt_field[0] > base_field[0]);
    assert_eq!(hurt_training, base_training);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(ger), template: 0, count: 1 })],
    );
    assert!(aoww_sim_economy::trade::equipment_need(&w, CountryId(ger))[0] > hurt[0], "so does a division in training");
    let (after_field, after_training) = crate::sim::trade::equipment_need_breakdown(&w, aoww_types::CountryId(ger));
    assert_eq!(after_field, hurt_field);
    assert!(after_training[0] > hurt_training[0]);
}

#[test]
fn snapped_frontline_stays_on_one_country_border() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let anchor =
        w.st.states
            .iter()
            .flat_map(|s| s.provinces.iter().copied())
            .find(|&p| w.controller[p as usize] == ger && w.st.map.neighbors(p as usize).iter().any(|&q| w.controller[q as usize] == pol))
            .unwrap();
    let full = crate::sim::battle_plan::border_plan_path(&w, CountryId(ger), pol, anchor, None).expect("frontier chain");
    assert!(full.len() >= 2);
    assert!(
        full.iter()
            .all(|&p| w.controller[p as usize] == ger && w.st.map.neighbors(p as usize).iter().any(|&q| w.controller[q as usize] == pol))
    );
    assert!(full.windows(2).all(|pair| w.st.map.neighbors(pair[0] as usize).contains(&pair[1])));
    let end = full[full.len() / 2];
    let partial = crate::sim::battle_plan::border_plan_path(&w, CountryId(ger), pol, anchor, Some(end)).expect("cropped frontier");
    assert_eq!(partial[0], anchor);
    assert_eq!(*partial.last().unwrap(), end);
    assert!(partial.windows(2).all(|pair| w.st.map.neighbors(pair[0] as usize).contains(&pair[1])));
    assert!(crate::sim::battle_plan::border_plan_path(&w, CountryId(ger), ger, anchor, None).is_none());
}

#[test]
fn front_lines_deploy_when_executed_and_advances_take_over_as_the_front() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    // Two German provinces on the Polish border, and some German divisions.
    let border: Vec<u32> = (0..w.controller.len() as u32)
        .filter(|&p| {
            w.controller[p as usize] == ger
                && w.st.land[p as usize]
                && w.st.map.neighbors(p as usize).iter().any(|&q| w.controller[q as usize] == pol && w.st.land[q as usize])
        })
        .collect();
    assert!(border.len() >= 2, "Germany borders Poland");
    let (a, b) = (border[0], *border.last().unwrap());
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == ger).take(4).map(|d| d.id).collect();
    assert_eq!(ids.len(), 4);
    let draw = |w: &mut World, kind: LineKind, points: Vec<u32>, divisions: Vec<u32>| {
        let _ = crate::sim::world_commands::apply_commands(
            w,
            &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
                owner: CountryId(ger),
                kind,
                points,
                divisions,
                parent: None,
            })],
        );
    };
    draw(&mut w, LineKind::Front, vec![a, b], ids.clone());
    assert_eq!(w.army_command.battle_plans.len(), 1, "the front line exists");
    let front = w.army_command.battle_plans[0].id;
    let path = w.army_command.battle_plans[0].path.clone();
    assert!(
        path.contains(&a) && path.contains(&b) && path.windows(2).all(|pair| w.st.map.neighbors(pair[0] as usize).contains(&pair[1])),
        "a connected line through both clicks"
    );
    // Nothing moves until the plans are executed.
    let orders: Vec<u32> = w.divisions.iter().filter(|d| ids.contains(&d.id)).map(|d| d.order).collect();
    assign_battle_plans(&mut w);
    assert_eq!(
        w.divisions.iter().filter(|d| ids.contains(&d.id)).map(|d| d.order).collect::<Vec<_>>(),
        orders,
        "a drawn line gives no orders yet"
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(ger), execute: true })],
    );
    assign_battle_plans(&mut w);
    for id in &ids {
        let d = w.divisions.iter().find(|d| d.id == *id).unwrap();
        assert!(d.manual && d.front == NONE && path.contains(&d.order), "each division is ordered onto the line: {}", d.order);
    }
    // An offensive line beyond it hangs off the front line; it does not hold divisions.
    let objective =
        w.st.map.neighbors(a as usize).iter().copied().find(|&q| w.controller[q as usize] == pol && w.st.land[q as usize]).unwrap();
    draw(&mut w, LineKind::Offensive, vec![objective], Vec::new());
    assert_eq!(w.army_command.battle_plans.len(), 2);
    let advance = w.army_command.battle_plans[1].id;
    assert_eq!(
        (w.army_command.battle_plans[1].kind, w.army_command.battle_plans[1].parent, w.army_command.battle_plans[1].divisions.len()),
        (LineKind::Offensive, Some(front), 0)
    );
    assert!(!w.army_command.battle_plans[1].active, "it waits for the execute button");
    assign_battle_plans(&mut w);
    let d = w.divisions.iter().find(|d| d.id == ids[0]).unwrap();
    assert!(path.contains(&d.order), "still holding the front");
    // At war, executing starts it: the divisions go for the objective.
    w.wars.declare(ger, pol);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(ger), execute: true })],
    );
    assert!(w.army_command.battle_plans.iter().find(|p| p.id == advance).unwrap().active);
    assign_battle_plans(&mut w);
    assert!(w.divisions.iter().filter(|d| ids.contains(&d.id)).all(|d| d.order == objective), "every division marches on the objective");
    // The forecast starts at the front and heads for the objective.
    assert!(!crate::sim::battle_plan::plan_forecast(&w, CountryId(ger), advance).is_empty());
    // Taking the objective ends the advance: its line is the new front.
    w.controller[objective as usize] = aoww_types::CountryId(ger);
    assign_battle_plans(&mut w);
    assert!(w.army_command.battle_plans.iter().all(|p| p.id != advance), "the finished advance is gone");
    assert_eq!(w.army_command.battle_plans[0].path, vec![objective], "and its line is now the front line");
    // A save keeps the plans.
    draw(&mut w, LineKind::Spearhead, vec![objective, objective], Vec::new());
    let path_file = save_path("battle_plans");
    crate::sim::save_state::save_to(&w, &path_file).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path_file).unwrap();
    std::fs::remove_file(&path_file).ok();
    assert_eq!(loaded.army_command.battle_plans.len(), w.army_command.battle_plans.len());
    assert_eq!(loaded.army_command.battle_plans[0].path, w.army_command.battle_plans[0].path);
    assert_eq!(loaded.army_command.battle_plans[0].active, w.army_command.battle_plans[0].active);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    // A move order takes a division out of its plan; deleting a front line takes its advances too.
    let first = ids[0];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::Move { owner: CountryId(ger), divisions: vec![first], target: a })],
    );
    assert!(w.army_command.battle_plans.iter().all(|p| !p.divisions.contains(&first)));
    let remaining = w.army_command.battle_plans[0].id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(crate::sim::BattlePlanCommand::DeleteBattlePlan { owner: CountryId(ger), plan_id: remaining })],
    );
    assert!(w.army_command.battle_plans.is_empty(), "the front line and its advances are gone");
    // A line that cannot be walked is refused, and a fallback line must be in our own land.
    let sea = (0..w.controller.len() as u32).find(|&p| !w.st.land[p as usize]).unwrap();
    draw(&mut w, LineKind::Front, vec![a, sea], ids.clone());
    assert!(w.army_command.battle_plans.is_empty());
    draw(&mut w, LineKind::Fallback, vec![objective, a], ids.clone());
    assert!(w.army_command.battle_plans.is_empty() || w.army_command.battle_plans[0].path.iter().all(|&q| w.controller[q as usize] == ger));
}

#[test]
fn the_player_builds_factories() {
    let _profile = crate::testkit::profile_test("sim::tests::the_player_builds_factories");
    let (mut w, c) = synthetic_producer(0, 0);
    let ger = c as u16;
    // A small, explicit civilian budget completes the real-cost project within
    // the unchanged 400 full country-AI calls, without native history or geography.
    for s in 0..w.state_owner.len() {
        if w.state_owner[s] == ger {
            w.buildings.state_civ[s] = 4;
        }
    }
    assert!(w.alive[c]);
    assert!(w.production.build_queue[c].is_empty());
    let civ = crate::sim::trade::economy(&w)[c].1;
    let (free, speed) = construction_budget(&w, ger, civ);
    assert!(civ > 0 && free >= 8 && speed > 0.0, "fixture needs an explicit usable civilian budget");
    let state = w.state_owner.iter().position(|&owner| owner == ger).expect("synthetic country has an owned state") as u32;
    assert!(w.st.states[state as usize].provinces.iter().all(|&p| w.controller[p as usize] == ger));
    assert!(crate::country_ai::free_slots(&w, ger, state, crate::country_ai::BuildingKind::MilitaryFactory) >= 2);
    let (civ0, mil0) = (w.buildings.state_civ[state as usize], w.buildings.state_mil[state as usize]);
    let built = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: 0,
            kind: crate::country_ai::BuildingKind::MilitaryFactory,
            count: 2,
        })],
    );
    assert_eq!(built.attempted, 1);
    assert!(built.rejected.is_empty(), "Build rejected: {:?}", built.rejected);
    assert!(w.production.build_manual[c]);
    let queued = w.production.build_queue[c].len();
    assert_eq!(queued, 2);
    assert!(
        w.production.build_queue[c]
            .iter()
            .all(|p| p.state == state && p.kind == crate::country_ai::BuildingKind::MilitaryFactory && p.progress == 0)
    );
    // Equal new projects otherwise make a no-op MoveBuild unobservable. One
    // accrued construction point identifies the last project through both edits.
    w.production.build_queue[c][queued - 1].progress = 1;
    let mut expected = w.production.build_queue[c].clone();
    expected.swap(queued - 2, queued - 1);
    let moved = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::MoveBuild { owner: CountryId(ger), index: (queued - 1) as u16, up: true })],
    );
    assert_eq!(moved.attempted, 1);
    assert!(moved.rejected.is_empty(), "MoveBuild rejected: {:?}", moved.rejected);
    assert_eq!(w.production.build_queue[c], expected, "MoveBuild must move the actual project and its progress");
    let removed = expected.remove(0);
    assert_eq!(removed.progress, 1);
    let cancelled = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::CancelBuild { owner: CountryId(ger), index: 0 })],
    );
    assert_eq!(cancelled.attempted, 1);
    assert!(cancelled.rejected.is_empty(), "CancelBuild rejected: {:?}", cancelled.rejected);
    assert_eq!(w.production.build_queue[c].len(), queued - 1);
    assert_eq!(w.production.build_queue[c], expected, "CancelBuild must remove the reordered project");
    // Retain 400 full AI passes through the ordinary construction path.
    for _ in 0..400 {
        country_ai(&mut w);
    }
    assert!(w.production.build_queue[c].is_empty());
    assert_eq!(w.buildings.state_mil[state as usize], mil0 + 1, "the remaining military factory was built there");
    assert_eq!(w.buildings.state_civ[state as usize], civ0, "military construction leaves civilian factories unchanged");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn ai_construction_uses_multiple_capped_projects() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let usa = data.tag("USA").unwrap();
    let c = usa as usize;
    let civ = crate::sim::trade::economy(&w)[c].1;
    let free = construction_budget(&w, usa, civ).0;
    assert!(free > crate::country_ai::MAX_FACTORIES_PER_PROJECT);
    country_ai(&mut w);
    let queue = &w.production.build_queue[c];
    assert!(queue.len() >= 2, "AI should run projects in parallel when factories are free");
    let allocation = crate::country_ai::build_allocation(&w, usa, civ);
    assert!(allocation.iter().all(|&f| f <= crate::country_ai::MAX_FACTORIES_PER_PROJECT));
    assert_eq!(allocation.iter().sum::<i64>(), free.min(queue.len() as i64 * crate::country_ai::MAX_FACTORIES_PER_PROJECT));
    assert!(queue.iter().take(2).all(|p| p.progress > 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn ai_construction_keeps_progress_from_older_saves() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let usa = data.tag("USA").unwrap();
    let state = (0..w.state_owner.len())
        .find(|&s| {
            w.state_owner[s] == usa
                && crate::country_ai::free_slots(&w, usa, s as u32, crate::country_ai::BuildingKind::MilitaryFactory) > 0
        })
        .unwrap() as u32;
    w.countries.construction[usa as usize].target = Some((state, crate::country_ai::BuildingKind::MilitaryFactory));
    w.countries.construction[usa as usize].progress = 100;
    country_ai(&mut w);
    let first = w.production.build_queue[usa as usize][0];
    assert_eq!((first.state, first.kind), (state, crate::country_ai::BuildingKind::MilitaryFactory));
    assert!(first.progress > 100);
    assert_eq!(w.countries.construction[usa as usize].target, None);
}

#[test]
fn the_player_can_remove_a_production_line() {
    let (mut w, ger) = synthetic_producer(0, 0);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(ger as u16),
            equipment_type: EquipmentType::InfantryWeapons,
            factories: 2,
        })],
    );
    let id = w.production.production_lines[ger].last().unwrap().id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::RemoveProductionLine { owner: CountryId(ger as u16), line_id: id })],
    );
    assert!(w.production.production_lines[ger].iter().all(|l| l.id != id));
    assert!(w.production.production_manual[ger], "the AI leaves the player's lines alone after that");
}

#[test]
fn ai_rebalances_lines_over_new_factories() {
    let (mut w, ger) = synthetic_producer(0, 0);
    w.production.production_lines[ger].clear();
    let fra = (0..w.st.n_countries).find(|&c| c != ger && w.alive[c]).unwrap();
    w.production.production_manual[fra] = true;
    let fra_lines = w.production.production_lines[fra].clone();
    rebalance_production(&mut w);
    let used: u32 = w.production.production_lines[ger].iter().map(|l| l.factories).sum();
    assert_eq!(used, mil_factories(&w, ger) as u32, "every factory gets a line");
    assert_eq!(w.production.production_lines[fra], fra_lines, "the player's lines are left alone");
}

#[test]
fn military_factories_are_counted_once() {
    let (mut w, ger) = synthetic_producer(0, 0);
    let mil = mil_factories(&w, ger) as u32;
    assert!(mil > 0);
    // One line uses every factory at 80%: that is all the output there is.
    w.production.production_lines[ger] = vec![ProductionLine {
        id: 1,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: mil,
        efficiency: 800,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    }];
    let before = w.equipment.stockpiles[ger];
    aoww_core::testkit::scenarios::production(&mut w);
    let expected = (mil as f64 * w.st.defines.mil_ic_per_factory_day() as f64 * 0.8) as i64 / EquipmentType::InfantryWeapons.ic_cost();
    assert_eq!(w.equipment.stockpiles[ger][0] - before[0], expected);
    assert_eq!(w.equipment.stockpiles[ger][1..], before[1..], "only the line's equipment is produced");
}

#[test]
fn lines_cannot_use_more_factories_than_exist() {
    let (mut w, ger) = synthetic_producer(0, 0);
    let mil = mil_factories(&w, ger) as u32;
    let (mut over, _) = synthetic_producer(mil * 10, 800);
    let before = over.equipment.stockpiles[ger][0];
    aoww_core::testkit::scenarios::production(&mut over);
    w.production.production_lines[ger] = vec![ProductionLine {
        id: 1,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: mil,
        efficiency: 800,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    }];
    let exact_before = w.equipment.stockpiles[ger][0];
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(over.equipment.stockpiles[ger][0] - before, w.equipment.stockpiles[ger][0] - exact_before);
}

#[test]
fn idle_factories_preserve_stock_without_an_equipment_order() {
    let (mut w, ger) = synthetic_producer(0, 0);
    assert!(mil_factories(&w, ger) > 0);
    let before = w.equipment.stockpiles[ger];
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.equipment.stockpiles[ger], before);
}

/// T05 acceptance: with one stockpile for two starving divisions, the
/// higher-priority template takes the equipment; the other stays lower.
#[test]
fn priority_orders_reinforcement_under_shortage() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    // Two divisions on two templates that differ only in priority.
    let mut low = DivisionTemplate::standard_infantry();
    low.priority = DivisionTemplate::PRIORITY_LOW;
    let mut high = DivisionTemplate::standard_infantry();
    high.priority = DivisionTemplate::PRIORITY_HIGH;
    w.training_state.templates[c].push(low);
    w.training_state.templates[c].push(high);
    let (low_idx, high_idx) = ((w.training_state.templates[c].len() - 2) as u8, (w.training_state.templates[c].len() - 1) as u8);
    let loc = w.divisions.iter().find(|d| d.owner == ger).unwrap().loc;
    w.divisions.retain(|d| d.owner != ger);
    let mut a = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), loc, DivisionKind::Infantry, low_idx);
    a.id = 900;
    let mut b = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), loc, DivisionKind::Infantry, high_idx);
    b.id = 901;
    // Both are half strength; the stockpile can reinforce a few percent
    // of one division, not both.
    for d in [&mut a, &mut b] {
        d.strength = FULL / 2;
        d.supply_lack = 0;
    }
    w.divisions.push(a);
    w.divisions.push(b);
    w.pools.manpower[c] = 10_000_000;
    let need = w.training_state.templates[c][high_idx as usize].equipment_costs_from(&w.st.unit_data);
    for k in 0..crate::sim::KINDS {
        w.equipment.stockpiles[c][k] = (need[k] as f64 * 0.05) as i64;
    }
    let strength_of = |w: &World, id: u32| w.divisions.iter().find(|d| d.id == id).map_or(0, |d| d.strength);
    let (before_low, before_high) = (strength_of(&w, 900), strength_of(&w, 901));
    crate::sim::world_day::step_day(&mut w);
    let low_gain = strength_of(&w, 900) - before_low;
    let high_gain = strength_of(&w, 901) - before_high;
    assert!(high_gain > 0, "the high-priority division is reinforced");
    assert!(low_gain < high_gain, "the low-priority one waits: {low_gain} vs {high_gain}");
    // With the high-priority division filled, the stockpile serves the other.
    w.divisions.iter_mut().find(|d| d.id == 901).unwrap().strength = FULL;
    // Restock as on day one, so the outcome does not hinge on what the
    // day's production happened to add or leave.
    for k in 0..crate::sim::KINDS {
        w.equipment.stockpiles[c][k] = (need[k] as f64 * 0.05) as i64;
    }
    crate::sim::world_day::step_day(&mut w);
    assert!(strength_of(&w, 900) > before_low + low_gain, "the low-priority division draws next");
}

/// T06 acceptance: a project advances with the factories on it, and what
/// it finishes has a real effect (an air base takes wings, infrastructure
/// carries more supply, a fort defends the province).
#[test]
fn building_projects_advance_and_change_the_world() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let state = (0..w.state_owner.len()).find(|&s| w.state_owner[s] == ger).unwrap() as u32;
    let provinces = w.st.states[state as usize].provinces.clone();
    let p0 = provinces[0] as usize;

    // An air base: finished in one day when it is cheap enough.
    let before_ab = w.buildings.state_air_base[state as usize];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: 0,
            kind: BuildingKind::AirBase,
            count: 1,
        })],
    );
    w.production.build_queue[c][0].progress = BuildingKind::AirBase.cost() - 1;
    crate::sim::world_day::step_day(&mut w);
    assert_eq!(w.buildings.state_air_base[state as usize], before_ab + 1, "the air base was raised");
    assert!(w.production.build_queue[c].is_empty(), "and the project left the queue");

    // Infrastructure: the state's provinces gain a level and supply follows.
    let before_infra = w.buildings.infra_eff[p0];
    let supply_before = w.supply[p0];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: 0,
            kind: BuildingKind::Infrastructure,
            count: 1,
        })],
    );
    w.production.build_queue[c][0].progress = BuildingKind::Infrastructure.cost() - 1;
    crate::sim::world_day::step_day(&mut w);
    assert_eq!(w.buildings.infra_eff[p0], before_infra + 1, "built infrastructure shows up in the effective level");
    assert!(w.supply[p0] >= supply_before, "and can only help supply");
    assert_eq!(w.buildings.infra_bonus[p0], 1, "the bonus is what the save keeps");

    // A land fort in a province.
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
    w.production.build_queue[c][0].progress = BuildingKind::LandFort.cost() - 1;
    let before_fort = w.buildings.land_forts[p0];
    crate::sim::world_day::step_day(&mut w);
    assert_eq!(w.buildings.land_forts[p0], before_fort + 1, "the fort was raised");

    // A refinery: the country's refining capacity goes up with it.
    let before_ref = w.buildings.state_refinery[state as usize];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: 0,
            kind: BuildingKind::Refinery,
            count: 1,
        })],
    );
    w.production.build_queue[c][0].progress = BuildingKind::Refinery.cost() - 1;
    crate::sim::world_day::step_day(&mut w);
    assert_eq!(w.buildings.state_refinery[state as usize], before_ref + 1);
}

/// T06: a fort damaged in fighting is raised again by queueing it, and
/// reordering the queue keeps every project's own progress.
#[test]
fn construction_rejects_wrong_provinces_and_capped_levels() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    use crate::country_ai::BuildingKind;
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let state = w.state_owner.iter().position(|&owner| owner == ger).unwrap();
    let province = w.st.states[state].provinces[0];
    let foreign = w.st.states.iter().enumerate().find(|(s, st)| *s != state && !st.provinces.is_empty()).unwrap().1.provinces[0];
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state: state as u32,
            province: foreign,
            kind: BuildingKind::LandFort,
            count: 1,
        })],
    );
    assert!(w.production.build_queue[c].is_empty(), "a fort must belong to its chosen state");

    let terrain = &w.st.map.defs[province as usize].terrain;
    let source_cap = w.st.terrain_building_limits.get(terrain).and_then(|limits| limits.get("bunker")).copied().unwrap_or(10).min(10);
    assert!(source_cap > 0 && source_cap <= 10, "native chosen terrain must admit physical forts");
    w.buildings.land_forts[province as usize] = (source_cap - 1) as u8;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state: state as u32,
            province,
            kind: BuildingKind::LandFort,
            count: 3,
        })],
    );
    assert_eq!(w.production.build_queue[c].len(), 1, "pending projects count against the level cap");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state: state as u32,
            province,
            kind: BuildingKind::LandFort,
            count: 1,
        })],
    );
    assert_eq!(w.production.build_queue[c].len(), 1);

    w.production.build_queue[c].clear();
    w.buildings.state_air_base[state] = 10;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state: state as u32,
            province: 0,
            kind: BuildingKind::AirBase,
            count: 1,
        })],
    );
    assert!(w.production.build_queue[c].is_empty(), "an air base at level ten cannot be queued");
}

/// The market: a country lacking a resource imports it in deals of 8
/// for 1 civilian factory, the seller earns them, a shortage halves the
/// line's output, and the player can place and cancel deals by hand.
#[test]
fn countries_trade_for_missing_resources() {
    let (cols, rows) = (12, 6);
    // Supply enough real civilian factories to pay the 40-factory line's
    // imports after consumer goods; resource need scales with manufactured items,
    // not simply the number of assigned factories.
    let mut data = crate::testkit::grid_data(cols, rows, &["GER", "POL"], 2, 32);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    // POL holds tungsten, GER none; an artillery line costs tungsten.
    for s in &mut data.states {
        if s.owner == Some(pol) {
            s.resources[res::TUNGSTEN] = 1000;
        }
    }
    concrete_artillery(&mut data, ger);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(cols, rows, 0)), &data, WarMode::None, 1.0);
    w.production.production_lines[ger as usize].push(ProductionLine {
        id: 1,
        equipment_type: EquipmentType::Artillery,
        factories: 40,
        efficiency: 1000,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    });
    w.production.production_manual[ger as usize] = true;
    // Keep training from drawing on the stockpile the comparison watches.
    w.training_state.recruit_manual[ger as usize] = true;
    w.training_state.training[ger as usize].clear();

    // With nothing on the market, the uncovered need halves the line.
    let mut poor = crate::testkit::grid_data(cols, rows, &["GER", "POL"], 2, 32);
    concrete_artillery(&mut poor, ger);
    let mut starved = crate::sim::new_world(Arc::new(crate::testkit::grid_map(cols, rows, 0)), &poor, WarMode::None, 1.0);
    starved.production.production_lines[ger as usize].push(ProductionLine {
        id: 1,
        equipment_type: EquipmentType::Artillery,
        factories: 40,
        efficiency: 1000,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    });
    // Ten days: the shortage penalty (5% a day) bottoms out at half
    // speed while the importer runs at full rate throughout.
    for _ in 0..10 {
        trade(&mut starved);
        aoww_core::testkit::scenarios::production(&mut starved);
    }
    assert_eq!(starved.commerce.trade.res_shortage[ger as usize][res::TUNGSTEN], 1.0);
    assert_eq!(starved.production.production_lines[ger as usize].last().unwrap().penalty, 500);

    for _ in 0..10 {
        crate::sim::world_day::step_day(&mut w);
    }
    let deals = w.commerce.trade.trades[ger as usize]
        .iter()
        .find(|t| t.seller == pol && t.res as usize == res::TUNGSTEN)
        .map(|t| t.factories)
        .unwrap_or(0);
    assert!(deals >= 1, "GER imports tungsten from POL: {:?}", w.commerce.trade.trades[ger as usize]);
    assert_eq!(w.commerce.trade.res_imported[ger as usize][res::TUNGSTEN], deals * crate::sim::trade::units_per_deal(&w, res::TUNGSTEN));
    assert_eq!(w.commerce.trade.res_exported[pol as usize][res::TUNGSTEN], deals * crate::sim::trade::units_per_deal(&w, res::TUNGSTEN));
    assert_eq!(crate::sim::trade::trade_civs(&w, ger), deals, "the buyer pays a factory per deal");
    let base = w.st.states.iter().zip(&w.state_owner).filter(|&(_, &o)| o == pol).map(|(s, _)| s.civ as i64).sum::<i64>();
    assert_eq!(crate::sim::trade::economy(&w)[pol as usize].1, base + deals as i64, "the seller earns them");
    assert_eq!(w.commerce.trade.res_shortage[ger as usize][res::TUNGSTEN], 0.0, "the import covers the line");
    assert!(
        w.equipment.stockpiles[ger as usize][EquipmentType::Artillery as usize]
            > starved.equipment.stockpiles[ger as usize][EquipmentType::Artillery as usize],
        "imports keep the line at full speed"
    );

    // The player buys by hand: 8 more units from POL, and the country's
    // imports become the player's to manage.
    for s in &mut data.states {
        if s.owner == Some(ger) {
            s.resources[res::STEEL] = 100;
        }
    }
    let mut w2 = crate::sim::new_world(Arc::new(crate::testkit::grid_map(cols, rows, 0)), &data, WarMode::None, 1.0);
    crate::sim::trade::add_trade(&mut w2, aoww_types::CountryId(pol), aoww_types::CountryId(ger), res::STEEL as u8);
    assert_eq!(w2.commerce.trade.trades[pol as usize].len(), 1, "the deal is placed");
    assert!(w2.commerce.trade.trades[pol as usize][0].manual);
    assert!(w2.commerce.trade.trade_manual[pol as usize], "manual from now on");
    crate::sim::trade::add_trade(&mut w2, aoww_types::CountryId(pol), aoww_types::CountryId(ger), res::STEEL as u8);
    assert_eq!(w2.commerce.trade.trades[pol as usize][0].factories, 2, "clicking again adds another deal");
    // A country at war cannot be bought from.
    declare_war(&mut w2, CountryId(pol), CountryId(ger));
    crate::sim::trade::add_trade(&mut w2, aoww_types::CountryId(pol), aoww_types::CountryId(ger), res::ALUMINIUM as u8);
    assert_eq!(w2.commerce.trade.trades[pol as usize].len(), 1, "no new deal with an enemy");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w2,
        &[Command::Economy(crate::sim::EconomyCommand::CancelTradesOf { owner: CountryId(pol), res: res::STEEL as u8 })],
    );
    assert!(w2.commerce.trade.trades[pol as usize].is_empty(), "the card's cancel button clears the resource's imports");
}

#[test]
fn raising_a_railway_path_builds_then_upgrades_in_place() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let a = (0..w.controller.len()).find(|&p| w.st.is_land(p) && w.st.map.neighbors(p).iter().any(|&q| w.st.is_land(q as usize))).unwrap()
        as u32;
    let b = *w.st.map.neighbors(a as usize).iter().find(|&&q| w.st.is_land(q as usize)).unwrap();
    let max = w.st.defines.max_railway_level;
    assert_eq!(crate::sim::supply::railway::railway_edge_level(&w, a, b), 0);

    // A new segment appears in both directions.
    assert!(crate::sim::supply::railway::raise_railway_path(&mut w, &[a, b], 1));
    assert_eq!(
        (crate::sim::supply::railway::railway_edge_level(&w, a, b), crate::sim::supply::railway::railway_edge_level(&w, b, a)),
        (1, 1)
    );

    // An existing segment is raised without rebuilding the graph.
    let adj_before = w.logistics.railway_adj.clone();
    if max >= 2 {
        assert!(crate::sim::supply::railway::raise_railway_path(&mut w, &[a, b], 1));
        assert_eq!(
            (crate::sim::supply::railway::railway_edge_level(&w, a, b), crate::sim::supply::railway::railway_edge_level(&w, b, a)),
            (2, 2)
        );
    }
    assert_eq!(w.logistics.railway_adj, adj_before, "no structural change");

    // Damage counts against the cap, and a full segment reports no change.
    while crate::sim::supply::railway::raise_railway_path(&mut w, &[a, b], 1) {}
    assert_eq!(crate::sim::supply::railway::railway_edge_level(&w, a, b), max);
    assert!(!crate::sim::supply::railway::raise_railway_path(&mut w, &[a, b], 1), "nothing left to raise");
    assert!(damage_railway_edge(&mut w, a, b));
    assert_eq!(crate::sim::supply::railway::railway_edge_level(&w, a, b), max - 1);
    assert!(!crate::sim::supply::railway::raise_railway_path(&mut w, &[a, b], 1), "the damaged level is reserved for repair");
    assert!(repair_railway_edge(&mut w, a, b));
    assert_eq!(crate::sim::supply::railway::railway_edge_level(&w, a, b), max);
}

/// The kinds the AI of the synthetic producer queues on one pass, under the given strategy text.
fn ai_queue_under(strategy: Option<&str>) -> (Vec<(BuildingKind, u32)>, usize) {
    let (mut w, c) = synthetic_producer(0, 0);
    for s in 0..w.state_owner.len() {
        if w.state_owner[s] == c as u16 {
            w.buildings.state_civ[s] = 4;
        }
    }
    if let Some(text) = strategy {
        let rules = aoww_data::game_rules::from_texts(&[], &[text.to_owned()]);
        std::sync::Arc::make_mut(&mut w.st).game_rules = std::sync::Arc::new(rules);
    }
    w.production.build_queue[c].clear();
    w.production.build_manual[c] = false;
    country_ai(&mut w);
    (w.production.build_queue[c].iter().map(|p| (p.kind, p.state)).collect(), c)
}

#[test]
fn ai_construction_follows_its_strategy_plans_and_then_the_factory_rule() {
    let (plain, _) = ai_queue_under(None);
    assert!(!plain.is_empty());
    let default_kind = plain[0].0;
    let (other_id, other_kind) = if default_kind == BuildingKind::MilitaryFactory {
        ("industrial_complex", BuildingKind::CivilFactory)
    } else {
        ("arms_factory", BuildingKind::MilitaryFactory)
    };
    // A heavy weight for the other factory goes first, whatever the factory rule would pick.
    let weighted = format!("S = {{ ai_strategy = {{ type = build_building id = {other_id} value = 100000 }} }}");
    let (queue, _) = ai_queue_under(Some(&weighted));
    assert_eq!(queue[0].0, other_kind, "the weighted entry is built first: {queue:?}");
    // A weight of zero or a plan whose enable fails changes nothing.
    let zero = format!("S = {{ ai_strategy = {{ type = build_building id = {other_id} value = 0 }} }}");
    assert_eq!(ai_queue_under(Some(&zero)).0, plain);
    let off = format!("S = {{ enable = {{ always = no }} ai_strategy = {{ type = build_building id = {other_id} value = 100000 }} }}");
    assert_eq!(ai_queue_under(Some(&off)).0, plain);
    // building_target holds its kind first until the count is reached.
    let target = format!("S = {{ ai_strategy = {{ type = building_target id = {other_id} value = 1000 }} }}");
    let (queue, _) = ai_queue_under(Some(&target));
    assert!(!queue.is_empty() && queue.iter().all(|(k, _)| *k == other_kind), "every project of the pass serves the target: {queue:?}");
    // An id the queue cannot raise is ignored.
    let unknown = "S = { ai_strategy = { type = build_building id = fuel_silo value = 100000 } }";
    assert_eq!(ai_queue_under(Some(unknown)).0, plain);
}
