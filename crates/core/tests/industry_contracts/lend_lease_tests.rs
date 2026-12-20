//! Lend-lease: who may send, deliveries, convoys, war score, ending and saves.
use aoww_core::sim::EquipmentType;
use aoww_core::sim::KINDS;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::lend_lease::Cargo;
use aoww_core::sim::lend_lease::LEND_LEASE_FUEL;
use aoww_core::sim::lend_lease::LendLeaseError;
use aoww_core::sim::lend_lease::LendLeaseLine;
use aoww_core::sim::lend_lease::cancel_lend_lease;
use aoww_core::sim::lend_lease::game_rule;
use aoww_core::sim::lend_lease::lend_lease_state_valid;
use aoww_core::sim::lend_lease::note_lend_lease_model_production;
use aoww_core::sim::lend_lease::note_lend_lease_production;
use aoww_core::sim::lend_lease::ship_cargo;
use aoww_core::sim::lend_lease::ship_cargo_with_period;
use aoww_core::sim::lend_lease_ai::lend_lease_desire;
use aoww_core::sim::lend_lease_ai::tick_lend_lease_ai;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_world::state::peace::WarContribution;

const TAGS: [&str; 4] = ["GER", "FRA", "ENG", "USA"];
const GER: u16 = 0;
const FRA: u16 = 1;
const ENG: u16 = 2;
const USA: u16 = 3;

const INF: u8 = EquipmentType::InfantryWeapons as u8;
const SUP: u8 = EquipmentType::SupportEquipment as u8;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &TAGS, 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    declare_war(&mut w, CountryId(GER), CountryId(FRA));
    w.equipment.stockpiles[USA as usize] = [0; KINDS];
    w.equipment.stockpiles[USA as usize][EquipmentType::InfantryWeapons.stock_slot().unwrap()] = 250;
    w.equipment.stockpiles[USA as usize][EquipmentType::SupportEquipment.stock_slot().unwrap()] = 30;
    w
}

fn line(kind: u8, amount: u32, monthly: bool) -> LendLeaseLine {
    LendLeaseLine { kind, amount, monthly, percent: false, ..Default::default() }
}

fn share(kind: u8, per_mille: u32) -> LendLeaseLine {
    LendLeaseLine { kind, amount: per_mille, monthly: true, percent: true, ..Default::default() }
}

fn stock(w: &World, c: u16, kind: EquipmentType) -> i64 {
    w.equipment.stockpiles[c as usize][kind.stock_slot().unwrap()]
}

use aoww_core::testkit::encode_world as encode;

use aoww_core::testkit::decode_world as decode;

use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::FULL;
use aoww_core::sim::ProductionLine;
use aoww_core::sim::WarMode;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use std::sync::Arc;

fn assert_same_payload(actual: &World, expected: &World) {
    let a = aoww_core::testkit::world_bytes(actual);
    let e = aoww_core::testkit::world_bytes(expected);
    if a != e {
        let first = a.iter().zip(&e).position(|(x, y)| x != y).unwrap_or(a.len().min(e.len()));
        panic!(
            "world payload differs at {first}; actual {} bytes, expected {} bytes; hashes {:016x}/{:016x}",
            a.len(),
            e.len(),
            aoww_core::sim::world_day::checksum(actual),
            aoww_core::sim::world_day::checksum(expected)
        );
    }
}

#[test]
fn lend_lease_goes_to_a_country_at_war_within_the_tension_limit() {
    let mut w = world();
    assert_eq!(
        aoww_core::sim::lend_lease::can_lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(ENG)),
        Err(LendLeaseError::NotAtWar),
        "Britain is at peace"
    );
    assert_eq!(
        aoww_core::sim::lend_lease::can_lend_lease(&w, aoww_types::CountryId(GER), aoww_types::CountryId(FRA)),
        Err(LendLeaseError::Enemy)
    );
    assert_eq!(
        aoww_core::sim::lend_lease::can_lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(USA)),
        Err(LendLeaseError::Invalid)
    );
    assert_eq!(aoww_core::sim::lend_lease::can_lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)), Ok(()));
    // The economy law's `lend_lease_tension`: half world tension.
    w.countries.country_mods[USA as usize].lend_lease_tension = 0.5;
    w.statecraft.world_tension.tension = 499;
    assert_eq!(
        aoww_core::sim::lend_lease::can_lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)),
        Err(LendLeaseError::Tension)
    );
    w.statecraft.world_tension.tension = 500;
    assert_eq!(aoww_core::sim::lend_lease::can_lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)), Ok(()));
    // A sender at war is not held by it.
    w.statecraft.world_tension.tension = 0;
    declare_war(&mut w, CountryId(USA), CountryId(ENG));
    assert_eq!(aoww_core::sim::lend_lease::can_lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)), Ok(()));
    assert_eq!(
        aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(USA), CountryId(FRA), &[line(INF, 0, true)]),
        Err(LendLeaseError::NoEquipment)
    );
    assert_eq!(
        aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(USA), CountryId(FRA), &[line(EquipmentType::Train as u8, 5, true)]),
        Err(LendLeaseError::NoEquipment),
        "trains stay home"
    );
}

#[test]
fn deliveries_come_every_delivery_period_from_what_the_sender_holds() {
    let mut w = world();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(USA),
            target: FRA,
            lines: vec![line(INF, 100, true), line(SUP, 10, false), line(INF, 20, true)],
        })],
    );
    assert!(aoww_core::sim::lend_lease::is_lend_leasing(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)));
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap().lines,
        vec![line(INF, 120, true), line(SUP, 10, false)],
        "lines of one kind merge"
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_lend_leasing = FRA"), USA), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_lend_leasing = ENG"), USA), Some(false));
    let fra_inf = stock(&w, FRA, EquipmentType::InfantryWeapons);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, USA, EquipmentType::InfantryWeapons), 130);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), fra_inf + 120);
    assert_eq!(stock(&w, USA, EquipmentType::SupportEquipment), 20);
    let l = aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap();
    assert_eq!(l.lines, vec![line(INF, 120, true)], "a once line goes after its delivery");
    assert_eq!(l.next_delivery, w.day + w.st.defines.lend_lease_delivery_days, "LEND_LEASE_DELIVERY_TOTAL_DAYS");
    assert_eq!(l.delivered, vec![(INF, 120), (SUP, 10)]);
    // Not again before the next delivery; then only what is left in store.
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, USA, EquipmentType::InfantryWeapons), 130);
    w.day += w.st.defines.lend_lease_delivery_days;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    w.day += w.st.defines.lend_lease_delivery_days;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, USA, EquipmentType::InfantryWeapons), 0);
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap().delivered,
        vec![(INF, 250), (SUP, 10)]
    );
}

#[test]
fn aircraft_not_flying_in_a_wing_are_lend_leased() {
    let mut w = world();
    w.air.wings.retain(|wing| wing.owner != USA);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[USA as usize] = 40;
    let before = w.pools.fighters[FRA as usize];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(USA),
            target: FRA,
            lines: vec![line(EquipmentType::Fighter as u8, 25, false)],
        })],
    );
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.pools.fighters[FRA as usize], before + 25);
    assert_eq!(w.pools.fighters[USA as usize], 15);
    assert!(
        !aoww_core::sim::lend_lease::is_lend_leasing(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)),
        "nothing monthly is left"
    );
}

#[test]
fn lend_lease_ends_with_the_war_or_on_cancel() {
    let mut w = world();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(USA),
            target: FRA,
            lines: vec![line(INF, 10, true)],
        })],
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::CancelLendLease { owner: CountryId(USA), target: FRA })],
    );
    assert!(w.commerce.lend_lease.lend_leases.is_empty());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(USA),
            target: FRA,
            lines: vec![line(INF, 10, true)],
        })],
    );
    w.wars.end(GER, FRA);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert!(w.commerce.lend_lease.lend_leases.is_empty(), "the receiver is at peace");
}

#[test]
fn delivered_ic_is_war_score_for_a_co_belligerent_and_costs_the_receiver() {
    let mut w = world();
    declare_war(&mut w, CountryId(GER), CountryId(ENG));
    w.equipment.stockpiles[ENG as usize][EquipmentType::InfantryWeapons.stock_slot().unwrap()] = 1_000;
    w.war.war_contribution.push(WarContribution { actor: FRA, enemy: GER, score: 10.0 });
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(ENG),
            target: FRA,
            lines: vec![line(INF, 1_000, true)],
        })],
    );
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    let ic = 1_000.0 * EquipmentType::InfantryWeapons.ic_cost() as f64 / 100.0;
    let score = |w: &World, a: u16| w.war.war_contribution.iter().find(|r| r.actor == a && r.enemy == GER).map(|r| r.score);
    let rules = &w.st.peace_rules;
    assert!((score(&w, ENG).unwrap() - ic * rules.value("WAR_SCORE_LEND_LEASE_GIVEN_IC_FACTOR")).abs() < 1e-9);
    assert!((score(&w, FRA).unwrap() - (10.0 - ic * rules.value("WAR_SCORE_LEND_LEASE_RECEIVED_IC_FACTOR"))).abs() < 1e-9);
    // A sender at peace earns none.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(USA),
            target: FRA,
            lines: vec![line(INF, 100, true)],
        })],
    );
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(score(&w, USA), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_lend_lease_uses_the_games_limits_delivery_and_convoys() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!((d.lend_lease_delivery_days, d.lend_lease_stockpile_fraction), (30, 0.25));
    assert_eq!(w.st.equipment.lend_lease.get("infantry_equipment"), Some(&1.0));
    assert_eq!(w.st.equipment.lend_lease.get("small_plane_airframe"), Some(&8.0));
    assert_eq!(game_rule(&w, "allow_lend_lease"), Some("LIMITED"), "the rule's default");
    assert_eq!(w.st.game_rules.rule("allow_lend_lease").unwrap().options, ["FREE", "LIMITED", "SAME_IDEOLOGY", "SAME_FACTION", "BLOCKED"]);
    assert!(
        w.st.game_rules.lend_lease_desires.iter().any(|p| p.entries.iter().any(|(t, v)| t == "CHI" && *v == -999)),
        "GER_my_precisioussss"
    );
    let d = &w.st.defines;
    assert_eq!(
        (d.ll_to_overlord_autonomy_base, d.ll_to_overlord_autonomy_factor, d.ll_to_puppet_autonomy_base, d.ll_to_puppet_autonomy_factor),
        (0.0, 0.05, 0.0, -0.01)
    );
    assert_eq!(
        (d.ai_lend_lease_production_fraction, d.ai_lend_lease_min_monthly, d.ai_lend_lease_min_to_ask, d.ai_lend_lease_months_to_cancel),
        (0.5, 10, -100, 1)
    );
    assert_eq!((d.ai_lend_lease_same_ideology, d.ai_lend_lease_same_ideology_civil_war), (40, 25));
    assert_eq!(w.st.autonomy_states.iter().find(|t| t.id == "autonomy_colony").map(|t| t.lend_lease_tension_with_overlord), Some(-0.3));
    let (ger, pol, usa) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("USA").unwrap());
    // America's civilian economy: lend-lease from half world tension.
    assert!((w.countries.country_mods[usa as usize].lend_lease_tension - 0.5).abs() < 1e-6);
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    w.statecraft.world_tension.tension = 0;
    assert_eq!(
        aoww_core::sim::lend_lease::can_lend_lease(&w, aoww_types::CountryId(usa), aoww_types::CountryId(pol)),
        Err(LendLeaseError::Tension)
    );
    w.statecraft.world_tension.tension = 500;
    // Over the Atlantic in American convoys: 1 convoy per 100 rifles (lend_lease_cost 1 x 0.01).
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(usa),
            target: pol,
            lines: vec![line(INF, 1_000, true)],
        })],
    );
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    let before = w.equipment.stockpiles[pol as usize][slot];
    let usa_before = w.equipment.stockpiles[usa as usize][slot];
    let convoys = w.pools.convoys[usa as usize];
    w.pools.convoys[usa as usize] = 5;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.equipment.stockpiles[usa as usize][slot], usa_before - 500, "5 of the 10 convoys needed carry half; it leaves at once");
    assert_eq!(w.equipment.stockpiles[pol as usize][slot], before, "still at sea");
    let ship = w.commerce.lend_lease.lend_lease_shipments[0].clone();
    assert_eq!((ship.land[slot], ship.convoys, ship.sailed), (500, 5, 5));
    assert!(ship.arrives > w.day && ship.arrives <= w.day + 30, "a crossing at convoy speed");
    assert_eq!(aoww_core::sim::naval_invasion::free_convoys(&w, CountryId(usa)), 0, "the convoys sail with it");
    // Raiders sink two of the five: two fifths of the rifles go down.
    assert_eq!(sink_convoys(&mut w, CountryId(usa), 2, None), 2);
    assert_eq!(w.commerce.lend_lease.lend_lease_shipments[0].convoys, 3);
    w.day = ship.arrives;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert!(w.commerce.lend_lease.lend_lease_shipments.iter().all(|s| s.arrives > w.day), "the first shipment landed");
    assert_eq!(w.equipment.stockpiles[pol as usize][slot] - before, 300);
    w.pools.convoys[usa as usize] = convoys;
    // Spain's events can see it.
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_lend_leasing = POL"), usa), Some(true));
}

#[test]
fn fuel_and_a_share_of_production_are_lend_leased() {
    let mut w = world();
    w.pools.fuel[USA as usize] = 10_000;
    let fra_fuel = w.pools.fuel[FRA as usize];
    w.pools.max_fuel[FRA as usize] = w.pools.max_fuel[FRA as usize].max(fra_fuel + 10_000);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(USA),
            target: FRA,
            lines: vec![line(LEND_LEASE_FUEL, 4_000, true), share(INF, 500)],
        })],
    );
    // What America makes between deliveries: half of it goes.
    note_lend_lease_production(&mut w, &[(USA, INF, 81), (GER, INF, 1_000), (USA, SUP, 50)]);
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap().produced,
        vec![(INF, 81)],
        "only the sender's share-line kinds"
    );
    let fra_inf = stock(&w, FRA, EquipmentType::InfantryWeapons);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.pools.fuel[USA as usize], 6_000);
    assert_eq!(w.pools.fuel[FRA as usize], fra_fuel + 4_000);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), fra_inf + 40, "500 thousandths of 81");
    let l = aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap();
    assert!(l.produced.is_empty(), "the count restarts each delivery");
    assert_eq!(l.delivered, vec![(INF, 40), (LEND_LEASE_FUEL, 4_000)]);
    assert_eq!(
        aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(USA), CountryId(FRA), &[share(LEND_LEASE_FUEL, 500)]),
        Err(LendLeaseError::NoEquipment),
        "fuel only in units"
    );
    assert_eq!(
        aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(USA), CountryId(FRA), &[share(INF, 1_001)]),
        Err(LendLeaseError::NoEquipment)
    );
}

#[test]
fn fuel_counts_for_war_score() {
    let mut w = world();
    declare_war(&mut w, CountryId(GER), CountryId(ENG));
    w.pools.fuel[ENG as usize] = 100_000;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(ENG),
            target: FRA,
            lines: vec![line(LEND_LEASE_FUEL, 10_000, true)],
        })],
    );
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    let score = w.war.war_contribution.iter().find(|r| r.actor == ENG && r.enemy == GER).map(|r| r.score).unwrap();
    assert!((score - 100.0 * w.st.peace_rules.value("WAR_SCORE_LEND_LEASE_GIVEN_FUEL_FACTOR")).abs() < 1e-9, "per 100 fuel");
}

#[test]
fn a_subject_gains_autonomy_lend_leasing_to_its_overlord_and_loses_it_receiving() {
    let mut w = world();
    declare_war(&mut w, CountryId(GER), CountryId(USA));
    w.diplomacy.subjects.overlord[ENG as usize] = Some(USA);
    w.diplomacy.subjects.autonomy_freedom[ENG as usize] = 5_000;
    w.equipment.stockpiles[ENG as usize][EquipmentType::InfantryWeapons.stock_slot().unwrap()] = 2_000;
    let before = (w.diplomacy.subjects.autonomy_freedom[ENG as usize], w.diplomacy.subjects.autonomy_freedom_remainder[ENG as usize]);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(ENG),
            target: USA,
            lines: vec![line(INF, 2_000, false)],
        })],
    );
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    let after = (w.diplomacy.subjects.autonomy_freedom[ENG as usize], w.diplomacy.subjects.autonomy_freedom_remainder[ENG as usize]);
    assert!(after > before, "LL_TO_OVERLORD_AUTONOMY_DAILY_FACTOR per IC");
    // The overlord sending to its subject takes autonomy away.
    w.wars.end(GER, USA);
    declare_war(&mut w, CountryId(GER), CountryId(ENG));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LendLease {
            owner: CountryId(USA),
            target: ENG,
            lines: vec![line(INF, 250, false)],
        })],
    );
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    let last = (w.diplomacy.subjects.autonomy_freedom[ENG as usize], w.diplomacy.subjects.autonomy_freedom_remainder[ENG as usize]);
    assert!(last < after, "LL_TO_PUPPET_AUTONOMY_DAILY_FACTOR");
}

#[test]
fn the_ai_offers_lend_lease_to_a_fellow_ideology_and_answers_requests() {
    let mut w = world();
    w.politics.ideology[..4].fill(aoww_core::country_ai::Ideology::Democratic);
    w.politics.ideology[GER as usize] = aoww_core::country_ai::Ideology::Fascism;
    // America holds far more rifles than its army needs.
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    w.equipment.stockpiles[USA as usize][slot] = 1_000_000;
    assert!(lend_lease_desire(&w, CountryId(USA), CountryId(FRA)) >= w.st.defines.ai_lend_lease_same_ideology);
    assert!(lend_lease_desire(&w, CountryId(GER), CountryId(FRA)) < w.st.defines.ai_lend_lease_same_ideology);
    // Nothing to a country that lacks nothing.
    w.equipment.stockpiles[FRA as usize][slot] = 1_000_000;
    let offer = aoww_core::sim::lend_lease_ai::lend_lease_offer(&w, CountryId(USA), CountryId(FRA), true, false);
    assert!(offer.iter().all(|l| l.kind != INF));
    short_of_rifles(&mut w, FRA);
    let lacks = -aoww_core::sim::lend_lease_ai::lend_lease_balance(&w, CountryId(FRA))[slot];
    let offer = aoww_core::sim::lend_lease_ai::lend_lease_offer(&w, CountryId(USA), CountryId(FRA), true, false);
    assert!(offer.iter().all(|l| !l.percent));
    assert!(offer.iter().any(|l| l.kind == INF && i64::from(l.amount) == lacks), "no more than the receiver lacks");
    w.day = 30;
    tick_lend_lease_ai(&mut w);
    assert!(aoww_core::sim::lend_lease::is_lend_leasing(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)), "the AI offers it");
    // Not to the enemy of a faction member.
    w.diplomacy.factions.leader[USA as usize] = Some(USA);
    w.diplomacy.factions.leader[GER as usize] = Some(USA);
    assert!(lend_lease_desire(&w, CountryId(USA), CountryId(FRA)) < 0);
    w.diplomacy.factions.leader[USA as usize] = None;
    w.diplomacy.factions.leader[GER as usize] = None;
    // The player asks the AI: it sends what the player is short of.
    w.session.human_country = Some(FRA);
    cancel_lend_lease(&mut w, CountryId(USA), CountryId(FRA));
    w.equipment.stockpiles[FRA as usize] = [0; KINDS];
    // France's divisions are at half strength: it is short of rifles.
    for d in w.divisions.iter_mut().filter(|d| d.owner == FRA) {
        d.strength = FULL / 2;
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::SendDiplomaticRequest {
            owner: CountryId(FRA),
            target: USA,
            kind: aoww_core::diplomacy::RequestKind::LendLease,
        })],
    );
    assert!(
        aoww_core::sim::lend_lease::is_lend_leasing(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)),
        "the AI accepts a request it can fill"
    );
}

/// Halve the country's divisions and empty its rifle stock.
fn short_of_rifles(w: &mut World, c: u16) {
    w.equipment.stockpiles[c as usize][EquipmentType::InfantryWeapons.stock_slot().unwrap()] = 0;
    for d in w.divisions.iter_mut().filter(|d| d.owner == c) {
        d.strength = FULL / 2;
    }
}

fn rifles_promised(w: &World, sender: u16, receiver: u16) -> i64 {
    aoww_core::sim::lend_lease::lend_lease(w, aoww_types::CountryId(sender), aoww_types::CountryId(receiver))
        .map_or(0, |l| l.lines.iter().filter(|x| x.kind == INF).map(|x| i64::from(x.amount)).sum())
}

#[test]
fn the_ai_splits_one_share_of_its_surplus_and_an_exile_still_reviews() {
    let mut w = world();
    w.politics.ideology[..4].fill(aoww_core::country_ai::Ideology::Democratic);
    w.politics.ideology[GER as usize] = aoww_core::country_ai::Ideology::Fascism;
    declare_war(&mut w, CountryId(GER), CountryId(ENG));
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    w.equipment.stockpiles[USA as usize] = [0; KINDS];
    short_of_rifles(&mut w, FRA);
    short_of_rifles(&mut w, ENG);
    // A surplus whose share covers less than the two shortages together.
    let need = -aoww_core::sim::lend_lease_ai::lend_lease_balance(&w, CountryId(FRA))[slot];
    let held = aoww_core::sim::lend_lease_ai::lend_lease_balance(&w, CountryId(USA))[slot];
    let surplus = (need as f64 / f64::from(w.st.defines.lend_lease_stockpile_fraction)) as i64;
    w.equipment.stockpiles[USA as usize][slot] = surplus - held;
    w.day = 30;
    tick_lend_lease_ai(&mut w);
    w.day = 60;
    tick_lend_lease_ai(&mut w);
    let (to_france, to_britain) = (rifles_promised(&w, USA, FRA), rifles_promised(&w, USA, ENG));
    assert!(to_france > 0 && to_britain > 0, "{to_france} {to_britain}");
    assert!(to_france + to_britain <= need, "one share, not one for each: {to_france} + {to_britain} > {need}");
    // In exile it offers nothing new but keeps its leases to what it has.
    w.people.exile.hosts[USA as usize] = Some(ENG);
    w.equipment.stockpiles[USA as usize][slot] /= 2;
    w.day = 90;
    tick_lend_lease_ai(&mut w);
    assert!(rifles_promised(&w, USA, FRA) < to_france, "the lease follows the smaller surplus");
}

#[test]
fn the_ai_lends_fuel_above_its_reserve_to_an_ally_without_any() {
    let mut w = world();
    w.politics.ideology[..4].fill(aoww_core::country_ai::Ideology::Democratic);
    w.politics.ideology[GER as usize] = aoww_core::country_ai::Ideology::Fascism;
    w.equipment.stockpiles.fill([0; KINDS]);
    w.pools.max_fuel.fill(100_000);
    w.pools.fuel.fill(50_000);
    let promised = |w: &World, r: u16| {
        aoww_core::sim::lend_lease::lend_lease(w, CountryId(USA), CountryId(r))
            .map_or(0, |l| l.lines.iter().filter(|x| x.kind == LEND_LEASE_FUEL).map(|x| i64::from(x.amount)).sum())
    };
    w.pools.fuel[USA as usize] = 90_000;
    w.day = 30;
    tick_lend_lease_ai(&mut w);
    assert_eq!(promised(&w, FRA), 0, "a receiver at its reserve gets none");
    w.pools.fuel[FRA as usize] = 0;
    w.day = 60;
    tick_lend_lease_ai(&mut w);
    assert_eq!(promised(&w, FRA), 10_000, "a quarter of the 40,000 above the sender's reserve");
    // At its own reserve the sender has nothing to spare, so the lease stops once it may be cancelled.
    w.pools.fuel[USA as usize] = 50_000;
    w.day += 30 * w.st.defines.ai_lend_lease_months_to_cancel;
    tick_lend_lease_ai(&mut w);
    assert_eq!(promised(&w, FRA), 0);
}

fn daily(mut l: LendLeaseLine) -> LendLeaseLine {
    l.daily = true;
    l
}

fn named_air_world() -> (World, u32, u32) {
    let source = aoww_core::testkit::aircraft::fixture();
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let st = std::sync::Arc::make_mut(&mut w.st);
    st.aircraft_catalog = std::sync::Arc::clone(&source.st.aircraft_catalog);
    st.tech = std::sync::Arc::clone(&source.st.tech);
    w.research.researched.iter_mut().for_each(|r| *r = vec![true]);
    w.air.experience.fill(50_000);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.transports.fill(0);
    w.divisions.clear();
    w.equipment.stockpiles.fill([0; KINDS]);
    w.pools.fuel.fill(0);
    w.pools.max_fuel.fill(100_000);
    declare_war(&mut w, CountryId(2), CountryId(1));
    let gun = std::collections::BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]);
    let (a, _) = aoww_core::testkit::scenarios::create_aircraft_design(&mut w, CountryId(0), "test_plane", "LL model A", &gun).unwrap();
    let mut other = gun;
    other.insert("special_type_slot_1".into(), "fuel_tanks".into());
    let (b, _) = aoww_core::testkit::scenarios::create_aircraft_design(&mut w, CountryId(0), "test_plane", "LL model B", &other).unwrap();
    (w, a, b)
}
fn named_line(model: u32, amount: u32) -> LendLeaseLine {
    LendLeaseLine { kind: EquipmentType::Fighter as u8, model, amount, ..Default::default() }
}

#[test]
fn lend_lease_recurring_arrears_retry_without_double_accrual() {
    let mut w = world();
    w.equipment.stockpiles[USA as usize][0] = 0;
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(USA), CountryId(FRA), &[line(INF, 10, true)]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap().lines[0].pending,
        10
    );
    w.day = 1;
    w.equipment.stockpiles[USA as usize][0] = 3;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap().lines[0].pending,
        7
    );
    w.day = w.st.defines.lend_lease_delivery_days;
    w.equipment.stockpiles[USA as usize][0] = 30;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap().lines[0].pending,
        0
    );
    assert_eq!(w.equipment.stockpiles[USA as usize][0], 13);
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(USA), aoww_types::CountryId(FRA)).unwrap().delivered,
        vec![(INF, 20)]
    );
}

#[test]
fn lend_lease_named_planes_leave_deployed_batches_and_other_models_in_place() {
    let (mut w, a, b) = named_air_world();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model A", 10).unwrap();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model B", 20).unwrap();
    w.pools.fighters[0] += 15;
    let wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Fighter, 5);
    let wid = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(0), wid, &[(Some(a), 5)]).unwrap();
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[named_line(a, 8)]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(1, a), 5);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, b), 20);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wid).unwrap().batch_of(Some(a)), Some(5));
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(0), aoww_types::CountryId(1)).unwrap().lines[0].pending,
        3,
        "other models cannot fill an explicit model commitment"
    );
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model A", 3).unwrap();
    w.day += 1;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(1, a), 8);
    assert!(w.commerce.lend_lease.lend_leases.is_empty());
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
fn lend_lease_named_aircraft_cargo_survives_partial_sinking_and_save_resume() {
    let (mut w, a, _) = named_air_world();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model A", 10).unwrap();
    w.pools.fighters[0] += 10;
    let mut cargo = Cargo::default();
    cargo.planes[0] = 9;
    cargo.aircraft_models.0.insert(a, 7);
    ship_cargo(&mut w, 0, 1, cargo, Some((aoww_core::sea_route::SeaRoute { provinces: vec![0], distance_m: 1000 }, 3)), 0);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, a), 3);
    assert_eq!(w.pools.fighters[0], 11);
    w.commerce.lend_lease.lend_lease_shipments[0].convoys = 2;
    let bytes = encode(&w).unwrap();
    let mut resumed = w.clone();
    resumed.commerce.lend_lease.lend_lease_shipments.clear();
    decode(&mut resumed, bytes).unwrap();
    for state in [&mut w, &mut resumed] {
        state.day += 1;
        aoww_core::sim::lend_lease::tick_lend_lease(state);
    }
    assert_eq!(w.pools.fighters[1], 6);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(1, a), 5);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
fn lend_lease_actual_two_aircraft_lines_preserve_models_and_specific_share() {
    let (mut w, a, b) = named_air_world();
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.buildings.offsite_buildings[0][1] = 100;
    w.state_grid.state_eff.fill(FULL);
    w.commerce.trade.res_shortage[0].fill(0.0);
    for (line_id, model) in [(1, a), (2, b)] {
        let cost = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().effective_ic_cost();
        w.production.production_lines[0].push(ProductionLine {
            id: line_id,
            equipment_type: EquipmentType::Fighter,
            design_id: model,
            factories: 1,
            efficiency: 1000,
            progress: cost - 1,
            remaining: Some(1),
            ..Default::default()
        });
    }
    let mut l = named_line(b, 1000);
    l.monthly = true;
    l.daily = true;
    l.percent = true;
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[l]).unwrap();
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.pools.fighters[0], 2);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, a), 1);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, b), 1);
    assert_eq!(w.commerce.lend_lease.lend_leases[0].daily_produced_models, vec![(b, 1)]);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(1, b), 1);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, a), 1);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, b), 0);
    assert_eq!(w.commerce.lend_lease.lend_leases[0].lines[0].pending, 0);
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
    let bytes = encode(&w).unwrap();
    let mut resumed = w.clone();
    decode(&mut resumed, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
}

#[test]
fn lend_lease_two_named_aircraft_sinking_keeps_one_real_model_for_reexport() {
    let (mut w, a, b) = named_air_world();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model A", 1).unwrap();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model B", 1).unwrap();
    let mut cargo = Cargo::default();
    cargo.planes[0] = 2;
    cargo.aircraft_models.0.extend([(a, 1), (b, 1)]);
    ship_cargo(&mut w, 0, 1, cargo, Some((aoww_core::sea_route::SeaRoute { provinces: vec![0], distance_m: 1000 }, 2)), 0);
    w.commerce.lend_lease.lend_lease_shipments[0].convoys = 1;
    let bytes = encode(&w).unwrap();
    let mut resumed = w.clone();
    decode(&mut resumed, bytes).unwrap();
    for state in [&mut w, &mut resumed] {
        state.day += 1;
        aoww_core::sim::lend_lease::tick_lend_lease(state);
        assert_eq!(state.pools.fighters[1], 1);
        assert_eq!(state.air.air_service.aircraft_service.named_stock(1, a), 1);
        assert_eq!(state.air.air_service.aircraft_service.named_stock(1, b), 0);
        declare_war(state, CountryId(2), CountryId(3));
        aoww_core::sim::lend_lease::start_lend_lease(state, CountryId(1), CountryId(3), &[named_line(a, 1)]).unwrap();
        aoww_core::sim::lend_lease::tick_lend_lease(state);
        assert_eq!(state.pools.fighters[1], 0);
        assert_eq!(state.air.air_service.aircraft_service.named_stock(3, a), 1);
        assert!(state.commerce.lend_lease.lend_leases.is_empty());
        state.air.air_service.aircraft_service.check_invariants(&service_source(state)).unwrap();
    }
    let expected = w.clone();
    assert_eq!(encode(&expected).unwrap(), encode(&resumed).unwrap());
}

#[test]
fn lend_lease_model_share_counts_only_its_actual_production() {
    let (mut w, a, b) = named_air_world();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model A", 10).unwrap();
    let mut l = named_line(a, 500);
    l.monthly = true;
    l.percent = true;
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[l]).unwrap();
    note_lend_lease_model_production(&mut w, &[(0, EquipmentType::Fighter as u8, a, 4), (0, EquipmentType::Fighter as u8, b, 200)]);
    assert_eq!(w.commerce.lend_lease.lend_leases[0].produced_models, vec![(a, 4)]);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(1, a), 2);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, a), 8);
    let before = aoww_core::sim::world_day::checksum(&w);
    let mut wrong = l;
    wrong.kind = EquipmentType::Cas as u8;
    assert_eq!(
        aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[wrong]),
        Err(LendLeaseError::NoEquipment)
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn lend_lease_aircraft_receiving_capacity_does_not_duplicate_batches_or_xp_origin() {
    let (mut w, a, _) = named_air_world();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model A", 10).unwrap();
    w.pools.fighters[1] = i32::MAX - 2;
    let mut cargo = Cargo::default();
    cargo.planes[0] = 9;
    cargo.aircraft_models.0.insert(a, 9);
    ship_cargo(&mut w, 0, 1, cargo, None, 0);
    assert_eq!(w.pools.fighters[1], i32::MAX);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(1, a), 2);
    let origins = w.air.air_service.aircraft_service.snapshot().origins;
    assert_eq!(
        origins.iter().filter(|r| r.owner == 1 && r.model == a && r.sender == 0).map(|r| r.count).sum::<u32>(),
        2,
        "only accepted named planes acquire donor credit"
    );
    assert!(w.commerce.lend_lease.lend_lease_origins.is_empty(), "named donor batches cannot also enter the anonymous XP pool");
    assert!(lend_lease_state_valid(&w));
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
fn lend_lease_reexport_preserves_the_actual_aircraft_model() {
    let (mut w, a, _) = named_air_world();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "test_plane", "LL model A", 10).unwrap();
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(0), CountryId(1), &[named_line(a, 10)]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    declare_war(&mut w, CountryId(2), CountryId(3));
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(1), CountryId(3), &[named_line(a, 6)]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(1, a), 4);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(3, a), 6);
    assert_eq!(w.pools.fighters.iter().sum::<i32>(), 10);
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn lend_lease_real_named_land_and_category_budget_resume() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).unwrap();
    let donor = data.tag("GER").unwrap();
    let receiver = data.tag("POL").unwrap();
    let enemy = data.tag("SOV").unwrap();
    declare_war(&mut w, CountryId(enemy), CountryId(receiver));
    w.statecraft.world_tension.tension = 1000;
    w.research.researched[donor as usize].fill(true);
    aoww_core::testkit::scenarios::refresh_technology_effects(&mut w, CountryId(donor));
    w.experience.army_experience[donor as usize] = 50_000;
    let equipment = "artillery_equipment_1";
    // Non-modular original variants use the same grant path as country history/scripts.
    let mut variant = equipment_designs::EquipmentDesign {
        name: "LL artillery A".into(),
        plan: aoww_core::equipment::DesignPlan { equipment: equipment.into(), ..Default::default() },
        ..Default::default()
    };
    let a = grant_equipment_design(&mut w, CountryId(donor), variant.clone(), &Default::default(), &Default::default(), 0).unwrap();
    variant.name = "LL artillery B".into();
    let b = grant_equipment_design(&mut w, CountryId(donor), variant, &Default::default(), &Default::default(), 0).unwrap();
    let kind = EquipmentType::Artillery;
    let slot = kind.stock_slot().unwrap();
    for country in [donor, receiver] {
        w.equipment.stockpiles[country as usize].fill(0);
        w.equipment.named_inventory.stock[country as usize].0.clear();
    }
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(donor), CountryId(donor), equipment, "LL artillery A", 5)
        .unwrap();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(donor), CountryId(donor), equipment, "LL artillery B", 10)
        .unwrap();
    w.equipment.stockpiles[donor as usize][slot] += 4;
    let exact = LendLeaseLine { kind: kind as u8, amount: 8, model: a, ..Default::default() };
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(donor), CountryId(receiver), &[line(kind as u8, 4, false), exact])
        .unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.equipment.named_inventory.stock[receiver as usize].count(a), 5);
    assert_eq!(w.equipment.named_inventory.stock[receiver as usize].count(b), 0);
    assert_eq!(w.equipment.stockpiles[receiver as usize][slot], 9, "anonymous and explicit lines share the real physical stock budget");
    assert_eq!(w.equipment.named_inventory.stock[donor as usize].count(b), 10, "a different model cannot fill an explicit shortage");
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(donor), aoww_types::CountryId(receiver)).unwrap().lines[0].pending,
        3
    );
    let bytes = encode(&w).unwrap();
    let mut loaded = w.clone();
    decode(&mut loaded, bytes).unwrap();
    for state in [&mut w, &mut loaded] {
        aoww_core::sim::equipment_inventory::change_named_stock(state, CountryId(donor), CountryId(donor), equipment, "LL artillery A", 3)
            .unwrap();
        state.day += 1;
        aoww_core::sim::lend_lease::tick_lend_lease(state);
    }
    assert!(aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(donor), aoww_types::CountryId(receiver)).is_none());
    assert_eq!(w.equipment.named_inventory.stock[receiver as usize].count(a), 8);
    assert_eq!(w.equipment.named_inventory.stock[donor as usize].count(b), 10);
    assert_eq!(w.equipment.stockpiles[receiver as usize][slot], 12);
    assert_same_payload(&loaded, &w);
}

#[test]
fn backend_daily_mio_lend_lease_mixed_frequencies_and_repeat_guard() {
    let mut w = world();
    let before = stock(&w, FRA, EquipmentType::InfantryWeapons);
    aoww_core::sim::lend_lease::start_lend_lease(
        &mut w,
        CountryId(USA),
        CountryId(FRA),
        &[daily(line(INF, 2, true)), line(INF, 10, true), line(INF, 3, false)],
    )
    .unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + 15);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + 15, "same day cannot dispatch twice");
    w.day = 1;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + 17);
    w.day = w.st.defines.lend_lease_delivery_days;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + 29, "daily plus monthly; once is gone");
    w.equipment.stockpiles[USA as usize][0] = 1;
    w.day += 1;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, USA, EquipmentType::InfantryWeapons), 0);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + 30);
    cancel_lend_lease(&mut w, CountryId(USA), CountryId(FRA));
    w.day += 1;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + 30);
}

#[test]
fn backend_daily_mio_lend_lease_daily_share_carries_fractions_without_reusing_monthly_production() {
    let mut w = world();
    aoww_core::sim::lend_lease::start_lend_lease(&mut w, CountryId(USA), CountryId(FRA), &[daily(share(INF, 500)), share(INF, 500)])
        .unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w); // Begin the regular period without production.
    let before = stock(&w, FRA, EquipmentType::InfantryWeapons);
    for day in 1..=2 {
        w.day = day;
        note_lend_lease_production(&mut w, &[(USA, INF, 1)]);
        aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
        assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + (day / 2) as i64);
    }
    assert_eq!(w.commerce.lend_lease.lend_leases[0].produced, [(INF, 2)]);
    w.day = 3;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + 1, "no production today");
    w.day = w.st.defines.lend_lease_delivery_days;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), before + 2, "monthly count is independent");
}

#[test]
fn backend_daily_mio_lend_lease_autonomy_uses_one_day_and_inflight_survives_cancel() {
    let mut daily_world = world();
    Arc::make_mut(&mut Arc::make_mut(&mut daily_world.st).defines).ll_to_overlord_autonomy_base = 1.0;
    daily_world.diplomacy.subjects.overlord[USA as usize] = Some(FRA);
    daily_world.diplomacy.subjects.autonomy_freedom[USA as usize] = 5_000;
    let mut monthly = daily_world.clone();
    aoww_core::sim::lend_lease::start_lend_lease(&mut daily_world, CountryId(USA), CountryId(FRA), &[daily(line(INF, 100, true))]).unwrap();
    aoww_core::sim::lend_lease::start_lend_lease(&mut monthly, CountryId(USA), CountryId(FRA), &[line(INF, 100, true)]).unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut daily_world);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut monthly);
    let gain = |w: &World| {
        (w.diplomacy.subjects.autonomy_freedom[USA as usize] as i64 - 5_000) * 1_000_000
            + w.diplomacy.subjects.autonomy_freedom_remainder[USA as usize] as i64
    };
    assert!(gain(&daily_world) < gain(&monthly), "daily base is counted for one day, monthly base for the regular period");
    // Exercise the shared sea-arrival path independently of the synthetic grid's land connection.
    let mut w = world();
    let before = stock(&w, FRA, EquipmentType::InfantryWeapons);
    let mut cargo = Cargo::default();
    cargo.land[0] = 7;
    ship_cargo_with_period(&mut w, USA, FRA, cargo, Some((aoww_core::sea_route::SeaRoute::default(), 1)), 0, 1);
    assert_eq!(w.commerce.lend_lease.lend_lease_shipments[0].autonomy_days, 1);
    let bytes = encode(&w).unwrap();
    let mut loaded = world();
    decode(&mut loaded, bytes).unwrap();
    loaded.day = loaded.commerce.lend_lease.lend_lease_shipments[0].arrives;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut loaded);
    assert_eq!(stock(&loaded, FRA, EquipmentType::InfantryWeapons), before + 7);
    assert!(loaded.commerce.lend_lease.lend_lease_shipments.is_empty());
}

#[test]
fn backend_daily_mio_lend_lease_tracks_actual_production_and_daily_fuel() {
    // Production requires a loaded and unlocked physical equipment model.
    // The generic diplomacy fixture deliberately has an empty catalog.
    let (_, catalog) = aoww_core::testkit::production_world(WarMode::None);
    let mut data = aoww_core::testkit::grid_data(24, 6, &TAGS, 2, 2);
    data.equipment = catalog.equipment;
    data.tech = catalog.tech;
    for history in &mut data.history {
        history.technologies.push("fixture_production_model".into());
    }
    for state in &mut data.states {
        state.coal = 100_000;
        state.resources[res::COAL] = 100_000;
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    declare_war(&mut w, CountryId(GER), CountryId(FRA));
    w.equipment.stockpiles[USA as usize] = [0; KINDS];
    w.equipment.stockpiles[USA as usize][0] = 250;
    w.equipment.stockpiles[USA as usize][1] = 30;
    aoww_core::sim::lend_lease::start_lend_lease(
        &mut w,
        CountryId(USA),
        CountryId(FRA),
        &[daily(share(INF, 500)), daily(line(LEND_LEASE_FUEL, 3, true))],
    )
    .unwrap();
    w.production.production_lines[USA as usize] = vec![ProductionLine {
        id: 1,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: 2,
        efficiency: 1000,
        ..Default::default()
    }];
    aoww_core::testkit::scenarios::production(&mut w);
    w.pools.fuel[USA as usize] = 10;
    let fuel = w.pools.fuel[FRA as usize];
    w.pools.max_fuel[FRA as usize] = fuel + 10;
    let made = w.commerce.lend_lease.lend_leases[0].daily_produced.iter().find(|p| p.0 == INF).unwrap().1;
    assert!(made > 0, "actual production feeds the daily ledger");
    let rifles = stock(&w, FRA, EquipmentType::InfantryWeapons);
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(stock(&w, FRA, EquipmentType::InfantryWeapons), rifles + (made / 2) as i64);
    assert_eq!(w.pools.fuel[FRA as usize], fuel + 3);
    assert_eq!(w.pools.fuel[USA as usize], 7);
    w.day += 1;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.pools.fuel[FRA as usize], fuel + 6);
    w.wars.end(GER, FRA);
    w.day += 1;
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    assert!(w.commerce.lend_lease.lend_leases.is_empty(), "daily contracts end at peace too");
    assert_eq!(w.pools.fuel[USA as usize], 4);
}
