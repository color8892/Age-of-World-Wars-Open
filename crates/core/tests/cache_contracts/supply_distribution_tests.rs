//! Integration coverage for the core supply adapter.
use aoww_core::testkit::scenarios::current_domestic_supply_plan;
#[test]
fn supply_distribution_world_empty_provinces_reserve_no_capital_goods() {
    use aoww_core::sim::{FULL, WarMode};
    use std::sync::Arc;
    let data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    let mut d = *w.divisions.iter().find(|d| d.owner == 0).unwrap();
    d.loc = w.capital[0].raw();
    d.strength = FULL;
    w.divisions = vec![d];
    aoww_core::testkit::scenarios::supply(&mut w);
    let p = d.loc as usize;
    let need = w.logistics.supply_demand[p].saturating_sub(w.buildings.local_supply[p]).max(0) as u32;
    assert!(need > 0 && need < aoww_sim_economy::supply::domestic_plan::capital_supply_capacity100(&w, aoww_types::CountryId(0)));
    assert!(w.buildings.local_supply.iter().enumerate().any(|(q, &n)| q != p && n > 0 && w.logistics.supply_demand[q] == 0));
    let plan = current_domestic_supply_plan(&w);
    assert_eq!(plan.allocation.delivered[p], need, "one actual consumer gets its funded requirement");
    assert_eq!(plan.allocation.root_used.iter().sum::<u32>(), need);
    assert!(plan.allocation.delivered.iter().enumerate().all(|(q, &n)| q == p || n == 0));
    assert_eq!(w.logistics.supply_ratio[p], 1000);
    w.divisions.clear();
    aoww_core::testkit::scenarios::supply(&mut w);
    let plan = current_domestic_supply_plan(&w);
    assert!(plan.allocation.root_used.iter().all(|&n| n == 0));
    assert!(plan.allocation.delivered.iter().all(|&n| n == 0));
    assert!(w.supply.iter().any(|&n| n > 0), "map potential stays visible without reserving cargo");
}
