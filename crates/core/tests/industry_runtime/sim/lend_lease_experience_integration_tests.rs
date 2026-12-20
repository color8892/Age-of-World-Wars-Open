//! Lend-lease provenance through delivery, the market, convoy losses and actual hourly combat.
use super::Command;
use super::CountryId;
use super::DivisionKind;
use super::EquipmentType;
use super::FULL;
use super::KINDS;
use super::LendLeaseLine;
use super::NO_HOP;
use super::WarMode;
use super::World;
use super::equipment_readiness;
use crate::sim::market::buy_from_market;
use crate::sim::market::set_market_offer;
use crate::sim::market::tick_market;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::testkit::steps::declare_war;
use aoww_sim_economy::lend_lease_experience;
use std::sync::Arc;

const GER: u16 = 0;
const FRA: u16 = 1;
const USA: u16 = 3;
const INF: u8 = EquipmentType::InfantryWeapons as u8;

fn world() -> World {
    let data = crate::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.equipment.stockpiles.fill([0; KINDS]);
    w.equipment.captured.fill([0; KINDS]);
    w.experience.army_experience.fill(0);
    w.equipment.stockpiles[USA as usize][0] = 10_000;
    declare_war(&mut w, CountryId(GER), CountryId(FRA));
    w
}
fn line(amount: u32, daily: bool) -> LendLeaseLine {
    LendLeaseLine { kind: INF, amount, monthly: true, daily, ..Default::default() }
}
fn pool(w: &World, c: u16) -> &lend_lease_experience::LendLeasePool {
    w.commerce.lend_lease.lend_lease_origins.iter().find(|p| p.receiver == c && p.kind == INF).expect("landed rifle source recorded")
}
fn battle(mut w: World) -> (World, u32) {
    let (g, f) = (0..w.controller.len())
        .filter(|&p| w.controller[p] == GER && w.st.land[p])
        .find_map(|p| {
            w.st.map.neighbors(p).iter().copied().find(|&q| w.controller[q as usize] == FRA && w.st.land[q as usize]).map(|q| (p as u32, q))
        })
        .unwrap();
    let mut attacker = aoww_core::testkit::equipment::new_division(&mut w, CountryId(GER), g, DivisionKind::Infantry, 0);
    attacker.manual = true;
    attacker.org = FULL;
    attacker.next = f;
    let mut defender = aoww_core::testkit::equipment::new_division(&mut w, CountryId(FRA), f, DivisionKind::Infantry, 0);
    defender.manual = true;
    defender.org = FULL;
    let id = defender.id;
    let issued = crate::sim::equipment_readiness::division_equipment_held(&w, &defender)[0];
    assert!(issued > 0 && issued <= w.equipment.stockpiles[FRA as usize][0]);
    w.equipment.stockpiles[FRA as usize][0] -= issued;
    w.divisions.extend([attacker, defender]);
    w.supply.fill(10_000);
    w.logistics.supply_ratio.fill(1000);
    aoww_core::testkit::steps::rebuild_front(&mut w);
    // A short one-day wiring test needs no long accumulation to reveal a missing hook.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).lend_lease_field_experience_scale = 0.1;
    (w, id)
}

#[test]
fn ll_actual_daily_delivery_records_accepted_origin_once_and_cancel_keeps_it() {
    let mut w = world();
    crate::sim::lend_lease::start_lend_lease(&mut w, CountryId(USA), CountryId(FRA), &[line(100, true)]).unwrap();
    assert!(w.commerce.lend_lease.lend_lease_origins.is_empty(), "a promised shipment is not delivered provenance");
    crate::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.equipment.stockpiles[FRA as usize][0], 100);
    assert_eq!((pool(&w, FRA).held, pool(&w, FRA).origins[0].sender, pool(&w, FRA).origins[0].ppm), (100, USA, 1_000_000));
    let source = w.commerce.lend_lease.lend_lease_origins.clone();
    crate::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.commerce.lend_lease.lend_lease_origins, source, "same-day daily dispatch guard also protects provenance");
    w.day += 1;
    crate::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(pool(&w, FRA).held, 200);
    assert_eq!(pool(&w, FRA).origins.len(), 1);
    assert_eq!(pool(&w, FRA).origins[0].ppm, 1_000_000);
    assert_eq!(w.experience.army_experience[USA as usize], 0, "receipt and reserve holding earn no XP");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::CancelLendLease { owner: CountryId(USA), target: FRA })],
    );
    assert!(w.commerce.lend_lease.lend_leases.is_empty());
    let source = w.commerce.lend_lease.lend_lease_origins.clone();
    w.day += 1;
    crate::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.commerce.lend_lease.lend_lease_origins, source, "cancellation preserves already delivered equipment's origin");
    assert_eq!(w.equipment.stockpiles[FRA as usize][0], 200);
}

#[test]
fn ll_actual_market_delivery_does_not_create_donor_provenance() {
    let mut w = world();
    w.buildings.state_civ.fill(20);
    assert!(set_market_offer(&mut w, CountryId(USA), INF, 100, 1));
    let id = buy_from_market(&mut w, CountryId(FRA), CountryId(USA), INF, 100, 1).unwrap();
    let p = w.commerce.equipment_market.purchase_contracts.iter_mut().find(|p| p.id == id).unwrap();
    p.paid = 100 * p.unit_price as i64;
    p.next_delivery = w.day;
    let before = w.equipment.stockpiles[FRA as usize][0];
    tick_market(&mut w);
    assert_eq!(w.equipment.stockpiles[FRA as usize][0], before + 100, "actual paid market cargo reached its buyer");
    assert!(w.commerce.lend_lease.lend_lease_origins.is_empty(), "shared shipment landing bypasses donor credit for market cargo");
    assert_eq!(w.experience.army_experience[USA as usize], 0);
}

#[test]
fn ll_actual_hours_credit_cancelled_donor_only_for_issued_combat_equipment() {
    let mut w = world();
    crate::sim::lend_lease::start_lend_lease(&mut w, CountryId(USA), CountryId(FRA), &[line(1000, false)]).unwrap();
    crate::sim::lend_lease::tick_lend_lease(&mut w);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::CancelLendLease { owner: CountryId(USA), target: FRA })],
    );
    let (mut w, id) = battle(w);
    let donor_before = w.experience.army_experience[USA as usize];
    let mut idle = w.clone();
    for d in &mut idle.divisions {
        d.next = NO_HOP;
        d.manual = true;
    }
    aoww_core::testkit::steps::hours(&mut idle);
    assert_eq!(idle.experience.army_experience[USA as usize], donor_before, "idle troops do not use donated weapons in combat");
    let mut peaceful = w.clone();
    peaceful.wars.end(GER, FRA);
    aoww_core::testkit::steps::rebuild_front(&mut peaceful);
    aoww_core::testkit::steps::hours(&mut peaceful);
    assert_eq!(peaceful.experience.army_experience[USA as usize], donor_before, "peace does not count as combat exposure");
    let mut reserve = w.clone();
    let d = reserve.divisions.iter().find(|d| d.id == id).unwrap();
    let need = crate::sim::equipment_readiness::division_equipment_required(&reserve, d)[0];
    assert!(need > 0);
    let mut missing = [0; KINDS];
    missing[0] = need;
    reserve.equipment.stockpiles[FRA as usize][0] += need;
    reserve.equipment.equipment_deficits.insert(id, equipment_readiness::EquipmentDeficit { division: id, strength: d.strength, missing });
    assert_eq!(crate::sim::equipment_readiness::division_equipment_held(&reserve, d)[0], 0);
    aoww_core::testkit::steps::hours(&mut reserve);
    assert_eq!(
        reserve.experience.army_experience[USA as usize], donor_before,
        "donated stock left in reserve is not issued-piece exposure"
    );
    assert_eq!(pool(&reserve, FRA).origins[0].carry, 0);
    aoww_core::testkit::steps::hours(&mut w);
    assert!(w.experience.army_experience[USA as usize] > donor_before, "the actual 24-hour combat phase credits the donor");
    assert!(w.commerce.lend_lease.lend_leases.is_empty(), "an active agreement is not required after delivered equipment fights");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn ll_real_atlantic_arrival_records_only_survivors_after_raiding() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, pol, usa) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("USA").unwrap());
    assert_eq!(w.st.defines.lend_lease_field_experience_scale, 0.0005);
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.naval.sea_supply_shipments.clear();
    w.equipment.stockpiles[pol as usize][0] = 0;
    w.equipment.stockpiles[usa as usize][0] = 1000;
    w.pools.convoys[usa as usize] = 5;
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    w.statecraft.world_tension.tension = 1000;
    crate::sim::lend_lease::start_lend_lease(&mut w, CountryId(usa), CountryId(pol), &[line(1000, false)]).unwrap();
    crate::sim::lend_lease::tick_lend_lease(&mut w);
    let s = w.commerce.lend_lease.lend_lease_shipments.iter().find(|s| s.sender == usa && s.receiver == pol).unwrap().clone();
    assert_eq!((s.land[0], s.sailed), (500, 5), "five actual convoys carry half the requested cargo");
    assert!(w.commerce.lend_lease.lend_lease_origins.is_empty(), "unlanded cargo earns no source share");
    assert_eq!(sink_convoys(&mut w, CountryId(usa), 2, None), 2);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::CancelLendLease { owner: CountryId(usa), target: pol })],
    );
    w.day = s.arrives;
    crate::sim::lend_lease::tick_lend_lease(&mut w);
    assert_eq!(w.equipment.stockpiles[pol as usize][0], 300);
    let p = pool(&w, pol);
    assert_eq!(p.held, 300, "the 200 sunken pieces never become received provenance");
    assert_eq!((p.origins.len(), p.origins[0].sender, p.origins[0].ppm), (1, usa, 1_000_000));
}
