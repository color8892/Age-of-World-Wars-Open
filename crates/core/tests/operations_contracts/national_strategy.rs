//! Country-level decisions through the same entry point used by the daily tick.
use aoww_core::country_ai::{BuildingKind, Ideology};
use aoww_core::sim::{CountryId, DivisionKind, FULL, ProductionLine, WarMode, World};
use aoww_core::testkit::{equipment::new_division, steps::country_ai};
use aoww_types::{ai_rules, res};
use aoww_world::types::TacticalDirective;
use std::sync::Arc;

fn state() -> World {
    let (mut w, _) = aoww_core::testkit::synthetic_world(WarMode::Historical);
    w.day = 7;
    w.session.human_country = None;
    w.production.production_manual.fill(false);
    w.training_state.recruit_manual.fill(false);
    w.focus.manual.fill(false);
    w.production.build_manual.fill(false);
    w.research.tech_manual.fill(false);
    w.production.build_queue.iter_mut().for_each(Vec::clear);
    w.politics.ideology[0] = Ideology::Fascism;
    w.politics.ideology[1] = Ideology::Democratic;
    w.pools.manpower.fill(1_000_000);
    w.politics.political_power[0] = 20_000;
    w.statecraft.world_tension.tension = 900;
    w.divisions.clear();
    for _ in 0..30 {
        let mut d = new_division(&mut w, CountryId(0), 6, DivisionKind::Armor, 0);
        d.strength = FULL;
        d.org = FULL;
        d.supply_lack = 0;
        d.manual = false;
        w.divisions.push(d);
    }
    w.experience.command_power[0] = 40_00;
    w.logistics.supply_ratio.fill(1000);
    w
}

#[test]
fn new_justifications_wait_for_army_recovery_and_respect_human_control() {
    let mut w = state();
    let mut ready = w.clone();
    country_ai(&mut ready);
    assert_eq!(ready.statecraft.war_goals.justifying[0].map(|p| p.0), Some(1));
    for d in &mut w.divisions {
        d.supply_lack = 600;
    }
    let mut legacy = w.clone();
    aoww_core::sim::set_ai_legacy_rules(&mut legacy, &[(0, ai_rules::ATTACK)]);
    country_ai(&mut legacy);
    assert!(legacy.statecraft.war_goals.justifying[0].is_some());
    country_ai(&mut w);
    assert_eq!(w.statecraft.war_goals.justifying[0], None);
    for d in &mut w.divisions {
        d.supply_lack = 0;
    }
    w.day = 14;
    let mut human = w.clone();
    human.session.human_country = Some(0);
    country_ai(&mut human);
    assert_eq!(human.statecraft.war_goals.justifying[0], None);
    country_ai(&mut w);
    assert!(w.statecraft.war_goals.justifying[0].is_some());
}

#[test]
fn capital_defence_precedes_discretionary_orders_and_manual_divisions_keep_control() {
    let mut w = state();
    w.wars.declare(0, 1);
    let mut ready = w.clone();
    ready.divisions[0].manual = true;
    ready.divisions[2].supply_lack = 700;
    ready.logistics.transit.sailings.push(aoww_core::sim::Sailing {
        division: ready.divisions[3].id,
        owner: 0,
        target: 7,
        arrive_day: 10,
        convoys: 1,
    });
    country_ai(&mut ready);
    assert_eq!(ready.divisions[0].directive, TacticalDirective::None);
    assert_eq!(ready.divisions[1].directive, TacticalDirective::ForceAttack);
    assert_eq!(ready.divisions[2].directive, TacticalDirective::None);
    assert_eq!(ready.divisions[3].directive, TacticalDirective::None);
    for d in &mut w.divisions {
        d.supply_lack = 600;
    }
    let reserve = w.experience.command_power[0];
    country_ai(&mut w);
    assert!(w.divisions.iter().all(|d| d.directive == TacticalDirective::None));
    assert_eq!(w.experience.command_power[0], reserve);
    let cap = w.capital[0];
    w.combat.incoming[cap.index()] = 55;
    w.divisions[0].loc = cap.raw();
    w.divisions[1].loc = cap.raw();
    w.divisions[1].manual = true;
    country_ai(&mut w);
    assert_eq!(w.divisions[0].directive, TacticalDirective::LastStand);
    assert_eq!(w.divisions[1].directive, TacticalDirective::None);
    assert_eq!(w.experience.command_power[0], reserve - 25_00);
}

fn shortage(w: &mut World) {
    w.production.production_lines[0] = vec![ProductionLine { id: 1, factories: 5, penalty: 300, efficiency: 600, ..Default::default() }];
    let books = &mut w.commerce.trade;
    books.res_need[0].fill(0);
    books.res_need[0][res::STEEL] = 20;
    books.res_production[0][res::STEEL] = 5;
    books.res_imported[0][res::STEEL] = 0;
    books.res_exported[0][res::STEEL] = 0;
    books.res_shortage[0][res::STEEL] = 0.75;
}

#[test]
fn delivered_material_releases_the_war_review_even_while_penalties_recover() {
    let mut w = state();
    shortage(&mut w);
    let mut delivered = w.clone();
    delivered.commerce.trade.res_imported[0][res::STEEL] = 15;
    delivered.commerce.trade.res_shortage[0][res::STEEL] = 0.0;
    country_ai(&mut w);
    assert!(w.statecraft.war_goals.justifying[0].is_none());
    country_ai(&mut delivered);
    assert!(delivered.statecraft.war_goals.justifying[0].is_some());
}

#[test]
fn recovery_builds_a_retained_deposit_and_never_takes_over_a_manual_queue() {
    let mut w = state();
    shortage(&mut w);
    let s = w.state_owner.iter().position(|&owner| owner == 0).unwrap();
    w.buildings.state_civ[s] = 0;
    w.buildings.state_mil[s] = 0;
    w.buildings.state_dock[s] = 0;
    w.buildings.state_air_base[s] = 0;
    w.resources.state_resources.fill([0; res::N]);
    w.resources.state_resources[s][res::STEEL] = 100;
    w.state_grid.state_eff[s] = FULL;
    let st = Arc::make_mut(&mut w.st);
    for &p in &st.states[s].provinces {
        st.infra[p as usize] = 3;
    }
    Arc::make_mut(&mut st.buildings).defs.insert(
        "industrial_infrastructure".into(),
        aoww_core::buildings::BuildingDef {
            name: "industrial_infrastructure".into(),
            base_cost: 12000,
            state_max: 1,
            shares_slots: true,
            state_modifiers: [("local_resource_gain_efficiency_per_infrastructure".into(), 0.1)].into(),
            ..Default::default()
        },
    );
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, s as u32, 0, BuildingKind::IndustrialInfrastructure), 1);
    let mut manual = w.clone();
    manual.production.build_manual[0] = true;
    country_ai(&mut manual);
    assert!(manual.production.build_queue[0].is_empty());
    let mut concession = w.clone();
    concession.resources.resource_rights.push(aoww_core::sim::resource_effects::ResourceRight {
        grantor: 0,
        receiver: 1,
        state: s as u32,
        resources: 1 << res::STEEL,
    });
    country_ai(&mut concession);
    assert!(!concession.production.build_queue[0].iter().any(|p| p.kind == BuildingKind::IndustrialInfrastructure));
    country_ai(&mut w);
    let project = w.production.build_queue[0].first().expect("a viable project");
    assert_eq!((project.kind, project.state), (BuildingKind::IndustrialInfrastructure, s as u32));
    country_ai(&mut w);
    assert_eq!(w.production.build_queue[0].iter().filter(|p| p.kind == BuildingKind::IndustrialInfrastructure).count(), 1);
}

#[test]
fn overseas_troops_cannot_back_a_second_commitment() {
    let mut w = state();
    for _ in 0..10 {
        let mut d = new_division(&mut w, CountryId(1), 7, DivisionKind::Infantry, 0);
        d.strength = FULL;
        d.org = FULL;
        w.divisions.push(d);
    }
    let mut all_home = w.clone();
    country_ai(&mut all_home);
    assert_eq!(all_home.statecraft.war_goals.justifying[0].map(|p| p.0), Some(1));
    for d in w.divisions.iter().filter(|d| d.owner == 0).skip(1) {
        w.logistics.transit.sailings.push(aoww_core::sim::Sailing { division: d.id, owner: 0, target: 7, arrive_day: 12, convoys: 1 });
    }
    let mut legacy = w.clone();
    aoww_core::sim::set_ai_legacy_rules(&mut legacy, &[(0, ai_rules::ATTACK)]);
    country_ai(&mut legacy);
    assert_eq!(legacy.statecraft.war_goals.justifying[0].map(|p| p.0), Some(1));
    country_ai(&mut w);
    assert!(w.statecraft.war_goals.justifying[0].is_none());
}
