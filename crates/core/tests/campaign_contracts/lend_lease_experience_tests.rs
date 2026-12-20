use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::KINDS;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs;
use aoww_sim_economy::lend_lease_experience::award_lend_lease_land_combat;
use aoww_sim_economy::lend_lease_experience::note_lend_lease_origins;
use aoww_sim_economy::lend_lease_experience::reconcile_lend_lease_origins;
use std::sync::Arc;
const USA: u16 = 3;
const FRA: u16 = 1;
const ENG: u16 = 2;
fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    w.divisions.clear();
    w.equipment.stockpiles.fill([0; KINDS]);
    w.experience.army_experience.fill(0);
    w
}
fn received(w: &mut World, sender: u16, count: i64) {
    reconcile_lend_lease_origins(w);
    w.equipment.stockpiles[FRA as usize][0] += count;
    note_lend_lease_origins(w, CountryId(sender), CountryId(FRA), &[(EquipmentType::LAND[0] as u8, count as u64)]);
}
fn fight(w: &mut World, pieces: f64, hours: f64) {
    let mut row = [0.0; KINDS];
    row[0] = pieces * hours;
    award_lend_lease_land_combat(w, &[(FRA, row)]);
}
#[test]
fn ll_delivery_reserve_and_no_combat_never_award_experience() {
    let mut w = world();
    received(&mut w, USA, 100);
    assert_eq!(w.experience.army_experience[USA as usize], 0);
    fight(&mut w, 0.0, 24.0);
    assert_eq!(w.experience.army_experience[USA as usize], 0);
    fight(&mut w, 100.0, 24.0);
    assert_eq!(w.experience.army_experience[USA as usize], 5);
}
#[test]
fn named_domestic_stock_does_not_dilute_anonymous_donor_usage() {
    let mut w = world();
    received(&mut w, USA, 100);
    w.equipment.equipment_designs[FRA as usize].push(equipment_designs::EquipmentDesign {
        id: 777,
        kind: Some(EquipmentType::LAND[0]),
        ..Default::default()
    });
    w.equipment.stockpiles[FRA as usize][0] += 900;
    w.equipment.named_inventory.stock[FRA as usize].0.insert(777, 900);
    reconcile_lend_lease_origins(&mut w);
    assert_eq!(w.commerce.lend_lease.lend_lease_origins[0].held, 100);
    assert_eq!(w.commerce.lend_lease.lend_lease_origins[0].origins[0].ppm, 1_000_000);
    fight(&mut w, 100.0, 24.0);
    assert_eq!(w.experience.army_experience[USA as usize], 5);
}
#[test]
fn ll_multiple_donors_domestic_dilution_and_losses_do_not_revive_origins() {
    let mut w = world();
    received(&mut w, USA, 100);
    received(&mut w, ENG, 100);
    assert_eq!(w.commerce.lend_lease.lend_lease_origins[0].origins.iter().map(|o| o.ppm).sum::<u32>(), 1_000_000);
    w.equipment.stockpiles[FRA as usize][0] += 200;
    reconcile_lend_lease_origins(&mut w);
    assert_eq!(w.commerce.lend_lease.lend_lease_origins[0].origins.iter().map(|o| o.ppm).sum::<u32>(), 500_000);
    fight(&mut w, 400.0, 24.0);
    assert_eq!((w.experience.army_experience[USA as usize], w.experience.army_experience[ENG as usize]), (5, 5));
    w.equipment.stockpiles[FRA as usize][0] = 0;
    reconcile_lend_lease_origins(&mut w);
    w.equipment.stockpiles[FRA as usize][0] = 400;
    reconcile_lend_lease_origins(&mut w);
    fight(&mut w, 400.0, 24.0);
    assert_eq!((w.experience.army_experience[USA as usize], w.experience.army_experience[ENG as usize]), (5, 5));
}
