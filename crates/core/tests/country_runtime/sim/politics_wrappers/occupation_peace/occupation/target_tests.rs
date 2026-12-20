use std::sync::Arc;

use crate::sim::WarMode;
use aoww_core::sim::KINDS;
use aoww_core::sim::World;

fn occupied() -> (World, usize) {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let state = w.state_owner.iter().position(|&owner| owner == 1).unwrap();
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(0);
    w.occupation.state_compliance_owner[state] = 0;
    w.pools.manpower[0] = 1_000_000_000;
    w.equipment.stockpiles[0] = [1_000_000_000; KINDS];
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    // Make the pre-compliance floor decisive without depending on population,
    // VP or law approximation. These are controlled synthetic inputs.
    d.resistance_target_base = -200.0;
    d.compliance_growth_base = 0.0;
    d.compliance_growth_min = 0.0;
    d.compliance_growth_max = 0.0;
    assert_eq!(crate::sim::value_flags::resisting_country(&w, state), 1);
    assert!(crate::sim::value_flags::resists(&w, state, 0));
    (w, state)
}

#[test]
fn daily_target_applies_cap_before_compliance_and_allows_final_zero() {
    for (compliance, expected) in [(0, 1000), (1900, 50), (1999, 1), (2000, 0)] {
        let (mut w, state) = occupied();
        w.occupation.state_compliance[state] = compliance;
        crate::sim::occupation::tick_occupation(&mut w);
        assert_eq!(w.occupation.state_resistance_target[state], expected);
        assert_eq!(w.occupation.state_resistance_target[0], 0, "the cap cannot activate an own core state");
    }
    let (mut w, state) = occupied();
    w.occupation.state_compliance[state] = 0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).resistance_target_min_non_compliance_raw = 0;
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_resistance_target[state], 0);
}

#[test]
fn daily_target_uses_compliance_before_this_states_growth() {
    let (mut w, state) = occupied();
    w.occupation.state_compliance[state] = 1999;
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.compliance_growth_base = 0.04;
    d.compliance_growth_max = 100.0;
    crate::sim::occupation::tick_occupation(&mut w);
    assert!(w.occupation.state_compliance[state] >= 2000, "the fixture actually crosses the 20 percent boundary");
    assert_eq!(w.occupation.state_resistance_target[state], 1, "target uses the pre-growth 19.99 percent");
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_resistance_target[state], 0);
}
