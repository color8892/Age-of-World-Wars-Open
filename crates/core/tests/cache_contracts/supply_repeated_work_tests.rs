//! Exact ordered reference checks for the batched capital capacity calculation.
use aoww_core::sim::WarMode;
use std::sync::Arc;

#[test]
fn perf_repeat_work_capacities_match_original_per_country() {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "POL", "ENG", "FRA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.capital_supply_base = 0.071_428_57;
    d.capital_supply_civilian_factories = 0.123_456_7;
    d.capital_supply_military_factories = 1.9375;
    d.capital_supply_dockyards = -0.012_345_67;
    let mut positive = 0;
    let mut zero = 0;
    for case in 0..32 {
        for s in 0..w.state_owner.len() {
            w.buildings.state_civ[s] = ((s * 17 + case * 11) % 113) as i32 - 10;
            w.buildings.state_mil[s] = ((s * 7 + case * 5) % 47) as i32 - 7;
            w.buildings.state_dock[s] = ((s * 13 + case * 3) % 29) as i32 - 4;
            w.controller[w.st.states[s].capital as usize] = aoww_types::CountryId(((s + case / 4) % w.st.n_countries) as u16);
        }
        for c in 0..w.st.n_countries {
            w.alive[c] = (c + case) % 5 != 0;
            w.capital[c] = if (c + case) % 7 == 0 {
                aoww_types::ProvinceId(u32::MAX)
            } else {
                aoww_types::ProvinceId(w.st.states[(c + case) % w.st.states.len()].capital)
            };
        }
        let reference = (0..w.st.n_countries as u16)
            .map(|c| aoww_sim_economy::supply::domestic_plan::capital_supply_capacity100(&w, aoww_types::CountryId(c)))
            .collect::<Vec<_>>();
        assert_eq!(aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w), reference, "case {case}");
        positive += reference.iter().filter(|&&n| n > 0).count();
        zero += reference.iter().filter(|&&n| n == 0).count();
    }
    assert!(positive > 0 && zero > 0, "exercise valid, inactive and lost/invalid capital cases");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual country/state distribution")]
fn perf_repeat_work_native_capacity_probe() {
    let (w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
    let expected = (0..w.st.n_countries as u16)
        .map(|c| aoww_sim_economy::supply::domestic_plan::capital_supply_capacity100(&w, aoww_types::CountryId(c)))
        .collect::<Vec<_>>();
    assert_eq!(aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w), expected);
    let naive = || {
        let w = std::hint::black_box(&w);
        (0..w.st.n_countries as u16)
            .map(|c| aoww_sim_economy::supply::domestic_plan::capital_supply_capacity100(w, aoww_types::CountryId(c)))
            .collect::<Vec<_>>()
    };
    let batched = || aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(std::hint::black_box(&w));
    for round in 0..3 {
        for batch in if round % 2 == 0 { [false, true] } else { [true, false] } {
            let start = std::time::Instant::now();
            for _ in 0..20 {
                std::hint::black_box(if batch { batched() } else { naive() });
            }
            eprintln!("PERF_CAPACITY round={round} batch={batch} calls=20 elapsed_ns={}", start.elapsed().as_nanos());
        }
    }
}
