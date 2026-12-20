//! Coal as the seventh resource (v106): read from the state histories, needed for energy, traded
//! on the market and kept in saves. See docs/economy-supply.md#script-energy-evidence.
use super::FULL;
use super::WarMode;
use super::World;
use super::res;
use aoww_core::sim::test_runtime::coal_need;
use aoww_core::testkit::scenarios::energy_demand;
use aoww_core::testkit::scenarios::energy_factories;
#[cfg(test)]
use aoww_core::testkit::scenarios::energy_report;
use aoww_core::testkit::scenarios::resource_need;
use aoww_core::testkit::scenarios::trade;

fn world() -> Option<(World, &'static crate::game_data::GameData)> {
    crate::testkit::real_world(WarMode::None)
}

use crate::testkit::script;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn coal_is_the_seventh_resource_of_the_histories_and_the_market() {
    let Some((w, data)) = world() else { return };
    assert_eq!((res::NAMES[res::COAL], res::N), ("coal", 7));
    assert_eq!((w.st.resource_data.cic[res::COAL], w.st.resource_data.convoys[res::COAL]), (0.125, 0.1), "common/resources");
    for (i, s) in w.st.states.iter().enumerate() {
        assert_eq!(s.resources[res::COAL], s.coal, "state {}", s.id);
        assert_eq!(w.resources.state_resources[i][res::COAL], s.coal);
    }
    let ger = data.tag("GER").unwrap() as usize;
    let mined = crate::sim::trade::resource_production(&w)[ger][res::COAL];
    assert!(mined > 0, "Germany mines its coal: {mined}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn italy_buys_coal_for_its_energy_and_germany_needs_none() {
    let Some((mut w, data)) = world() else { return };
    let (ger, ita) = (data.tag("GER").unwrap() as usize, data.tag("ITA").unwrap() as usize);
    let need = resource_need(&w);
    let production = crate::sim::trade::resource_production(&w);
    assert!(
        need[ita][res::COAL] > production[ita][res::COAL],
        "Italy lacks coal: {} against {}",
        need[ita][res::COAL],
        production[ita][res::COAL]
    );
    assert!(need[ger][res::COAL] > 0 && need[ger][res::COAL] < production[ger][res::COAL], "Germany covers its own");
    let before = energy_report(&w, ita);
    assert!(before.coverage < 1.0, "{before:?}");
    trade(&mut w);
    assert!(w.commerce.trade.res_imported[ita][res::COAL] > 0, "Italy imports coal");
    assert_eq!(w.commerce.trade.res_imported[ger][res::COAL], 0);
    let imported: i32 = w.commerce.trade.res_imported.iter().map(|r| r[res::COAL]).sum();
    let exported: i32 = w.commerce.trade.res_exported.iter().map(|r| r[res::COAL]).sum();
    assert_eq!(imported, exported, "every unit bought is sold by someone");
    assert!(w.commerce.trade.trades[ita].iter().any(|t| t.res as usize == res::COAL), "a coal deal, paid in civilian factories");
    let after = energy_report(&w, ita);
    assert!(after.coal_available > before.coal_available && after.coverage > before.coverage, "{before:?} -> {after:?}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn energy_modifiers_change_the_coal_a_country_needs() {
    let Some((mut w, data)) = world() else { return };
    let ita = data.tag("ITA").unwrap() as usize;
    let factories = energy_factories(&w)[ita];
    let base = coal_need(&w, ita, factories);
    w.countries.country_mods[ita].factory_energy_consumption = 0.5;
    let total_mobilisation = coal_need(&w, ita, factories);
    assert!(total_mobilisation > base, "+50% consumption: {base} -> {total_mobilisation}");
    w.countries.country_mods[ita].factory_energy_consumption = 0.0;
    w.countries.country_mods[ita].energy_gain = 0.3;
    assert!(coal_need(&w, ita, factories) < base, "more energy per coal, less coal");
    // The demand follows the defines: base 0.25 plus 0.0225 per factory, per factory.
    let (per, demand) = energy_demand(&w, ita, factories);
    assert!((per - (0.25 + 0.0225 * factories as f32)).abs() < 1e-4);
    assert!((demand - per * factories as f32).abs() < 1e-3);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn scripts_and_sabotage_reach_coal() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let i = w.st.states.iter().position(|s| s.id == 64).unwrap();
    let before = crate::sim::resource_effects::state_resource_deposits(&w, i)[res::COAL];
    crate::script::effect_dispatch::run_effects(&mut w, &script("64 = { add_resource = { type = coal amount = 5 } }"), ger);
    assert_eq!(crate::sim::resource_effects::state_resource_deposits(&w, i)[res::COAL], before + 5);
    let check = |w: &World, op: &str, n: i32| {
        crate::script::conditions::trigger(
            w,
            &script(&format!("64 = {{ has_resources_amount = {{ resource = coal amount {op} {n} }} }}")),
            ger,
        )
    };
    assert_eq!(check(&w, ">", before + 4), Some(true));
    assert_eq!(check(&w, ">", before + 5), Some(false));
}

/// Deals are paid in civilian factories: a country with civilian factories and no military ones
/// can buy, one with only military factories cannot (the market used to count military ones).
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn trade_deals_are_paid_from_civilian_not_military_factories() {
    let Some((mut w, data)) = world() else { return };
    let ita = data.tag("ITA").unwrap();
    let owned: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == ita).collect();
    let (civ, mil): (i32, i32) = owned.iter().fold((0, 0), |(c, m), &i| (c + w.buildings.state_civ[i], m + w.buildings.state_mil[i]));
    assert!(civ > 0 && mil > 0);
    // No coal of its own, so it must buy whatever its factories draw.
    for &i in &owned {
        w.resources.state_resources[i][res::COAL] = 0;
    }
    let mut no_mil = w.clone();
    for &i in &owned {
        no_mil.buildings.state_mil[i] = 0;
    }
    no_mil.buildings.offsite_buildings[ita as usize][1] = 0;
    trade(&mut no_mil);
    assert!(no_mil.commerce.trade.res_imported[ita as usize][res::COAL] > 0, "civilian factories pay for the coal");
    for &i in &owned {
        w.buildings.state_civ[i] = 0;
    }
    w.buildings.offsite_buildings[ita as usize][0] = 0;
    trade(&mut w);
    assert_eq!(crate::sim::trade::trade_civs(&w, ita), 0, "no civilian factory, no deal");
    // The player's own purchase follows the same rule.
    let ger = data.tag("GER").unwrap();
    crate::sim::trade::add_trade(&mut w, aoww_types::CountryId(ita), aoww_types::CountryId(ger), res::COAL as u8);
    assert_eq!(crate::sim::trade::trade_civs(&w, ita), 0);
    no_mil.commerce.trade.trades[ita as usize].clear();
    crate::sim::trade::add_trade(&mut no_mil, aoww_types::CountryId(ita), aoww_types::CountryId(ger), res::COAL as u8);
    assert_eq!(crate::sim::trade::trade_civs(&no_mil, ita), 1);
}

/// A country's own core states mine and produce in full from the first day, as in vanilla.
#[test]
fn core_states_work_in_full_from_the_start() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let cores: Vec<usize> = (0..w.st.states.len())
        .filter(|&i| w.state_owner[i] == ger && crate::sim::world_map_state::state_has_core(&w, aoww_types::CountryId(ger), i))
        .collect();
    assert!(cores.iter().all(|&i| w.state_grid.state_eff[i] == FULL));
    let deposits: i32 = (0..w.st.states.len())
        .filter(|&i| w.controller[w.st.states[i].capital as usize] == ger)
        .map(|i| crate::sim::resource_effects::state_resource_deposits(&w, i)[res::COAL])
        .sum();
    let mined = crate::sim::trade::resource_production(&w)[ger as usize][res::COAL];
    assert_eq!(mined, deposits, "every German state is a core: all its coal on day one");
}

/// Audit real saves written by Ctrl+S during desktop acceptance, without replaying clicks.
#[test]
#[ignore = "requires AOWW_DESKTOP_COAL_DIR containing desktop-generated saves"]
fn desktop_coal_trade_saves_match_the_clicked_contract() {
    let dir = std::env::var_os("AOWW_DESKTOP_COAL_DIR").expect("desktop evidence directory");
    let (w, data) = world().expect("real game data required for desktop audit");
    let ita = data.tag("ITA").unwrap();
    let ger = data.tag("GER").unwrap();
    let load = |name: &str| {
        let mut saved = w.clone();
        crate::sim::save_state::load_from(&mut saved, &std::path::Path::new(&dir).join(name)).unwrap();
        saved
    };
    let before = load("before.aoww");
    let mut added = load("added.aoww");
    let mut cancelled = load("cancelled.aoww");
    assert_eq!(before.day, 0);
    assert_eq!(added.day, before.day);
    assert_eq!(cancelled.day, before.day);
    assert!(before.commerce.trade.trades[ita as usize].is_empty());
    let contracts = &added.commerce.trade.trades[ita as usize];
    assert_eq!(contracts.len(), 1);
    let t = &contracts[0];
    assert_eq!((t.seller, t.res, t.factories, t.manual, t.sea), (ger, res::COAL as u8, 1, true, false));
    assert_eq!(crate::sim::trade::trade_civs(&added, ita), crate::sim::trade::trade_civs(&before, ita) + 1);
    assert!(added.commerce.trade.trade_manual[ita as usize]);
    assert!(cancelled.commerce.trade.trades[ita as usize].is_empty());
    assert_eq!(crate::sim::trade::trade_civs(&cancelled, ita), crate::sim::trade::trade_civs(&before, ita));
    assert!(cancelled.commerce.trade.trade_manual[ita as usize], "cancellation must retain player trade control");
    // Imports are a daily ledger: the paused GUI displays the contract immediately.
    assert_eq!(added.commerce.trade.res_imported[ita as usize], before.commerce.trade.res_imported[ita as usize]);
    let units = crate::sim::trade::deal_units(&added, aoww_types::CountryId(ita), aoww_types::CountryId(ger), res::COAL);
    assert_eq!(units, 8);
    trade(&mut added);
    assert_eq!(added.commerce.trade.res_imported[ita as usize][res::COAL], units);
    trade(&mut cancelled);
    assert_eq!(cancelled.commerce.trade.res_imported[ita as usize][res::COAL], 0);
    assert_eq!(crate::sim::trade::trade_civs(&cancelled, ita), 0);
    println!(
        "Desktop coal saves verified: day=0, GER coal contract=1, manual=true, land=true, payment=1 civilian factory, units=8; cancel restores payment and next daily ledger has zero coal imports."
    );
}
