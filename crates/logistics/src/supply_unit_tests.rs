use super::*;

const DEFS: CapitalSupplyDefines = CapitalSupplyDefines { base: 10.0, civilian_factories: 0.5, military_factories: 1.0, dockyards: 0.25 };

#[test]
fn capital_supply_capacity100_handles_inactive_normal_and_negative_factories() {
    let holders = [0, 1, 0, 2];
    let civ = [4, 10, -3, 8];
    let mil = [2, 5, 1, 4];
    let dock = [8, 0, -2, 4];

    // Inactive country always yields 0.
    assert_eq!(capital_supply_capacity100(false, 0, &holders, &civ, &mil, &dock, DEFS), 0);

    // Owner 0: base 10 + state0 (4*0.5 + 2*1.0 + 8*0.25 = 6.0) + state2 (0 + 1*1.0 + 0 = 1.0) = 17.0 -> 1700.
    assert_eq!(capital_supply_capacity100(true, 0, &holders, &civ, &mil, &dock, DEFS), 1700);

    // Owner 99 has no states -> base 10.0 -> 1000.
    assert_eq!(capital_supply_capacity100(true, 99, &holders, &civ, &mil, &dock, DEFS), 1000);

    // Negative base with no factories clamps to 0.
    let neg_defs = CapitalSupplyDefines { base: -5.0, ..DEFS };
    assert_eq!(capital_supply_capacity100(true, 99, &holders, &civ, &mil, &dock, neg_defs), 0);
}

#[test]
fn capital_supply_capacities100_matches_single_country_and_ignores_inactive() {
    let active = [true, false, true];
    let holders = [0, 1, 0, 2, 99];
    let civ = [4, 10, -3, 2, 50];
    let mil = [2, 5, 1, 3, 50];
    let dock = [8, 0, -2, 4, 50];

    let caps = capital_supply_capacities100(&active, &holders, &civ, &mil, &dock, DEFS);
    assert_eq!(caps.len(), 3);
    assert_eq!(caps[0], capital_supply_capacity100(true, 0, &holders, &civ, &mil, &dock, DEFS));
    assert_eq!(caps[1], 0);
    // Owner 2: base 10 + 2*0.5 + 3*1.0 + 4*0.25 = 15.0 -> 1500.
    assert_eq!(caps[2], 1500);

    // All inactive short-circuits to zeros.
    assert_eq!(capital_supply_capacities100(&[false, false], &holders, &civ, &mil, &dock, DEFS), vec![0, 0]);
    assert_eq!(capital_supply_capacities100(&[], &holders, &civ, &mil, &dock, DEFS), Vec::<u32>::new());
}

#[test]
fn recover_supply_disruption_saturates_and_skips_zero_recovery() {
    let mut disruptions = [0, 150, 500];
    recover_supply_disruption(&mut disruptions, 0.25, 1000);
    assert_eq!(disruptions, [0, 0, 250]);

    // Zero or negative daily recovery leaves values untouched.
    recover_supply_disruption(&mut disruptions, 0.0, 1000);
    assert_eq!(disruptions, [0, 0, 250]);
    recover_supply_disruption(&mut disruptions, -1.0, 1000);
    assert_eq!(disruptions, [0, 0, 250]);
    recover_supply_disruption(&mut disruptions, 0.5, 0);
    assert_eq!(disruptions, [0, 0, 250]);

    let mut empty: [u32; 0] = [];
    recover_supply_disruption(&mut empty, 1.0, 1000);
}
