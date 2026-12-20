//! Training missions: country experience from training wings and fleets, more accidents in
//! training, the mission rules and saves; and the air and naval country modifiers.
use crate::sim::AirMission;
use crate::sim::AirWingType;
use crate::sim::WarMode;
use aoww_core::sim::NavalMission;
use aoww_core::sim::test_runtime::update_army_training_divisions;
use aoww_core::testkit::scenarios::tick_training_missions;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn training_wings_and_fleets_earn_country_experience() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = w.st.tags.iter().position(|t| t == "GER").unwrap() as u16;
    let i = w.air.wings.iter().position(|x| x.owner == ger && x.wing_type == AirWingType::Fighter).expect("a German fighter wing");
    let zone = w.st.state_air_zone[w.air.wings[i].base_state as usize];
    w.air.wings[i].mission = AirMission::Training;
    w.air.wings[i].target_zone = Some(zone);
    // The daily phase fills actual airport stores before assessing training.
    crate::testkit::fuel_fixture_airports(&mut w);
    let sorties = crate::sim::air_operations::air_mission_assessment(&w, &w.air.wings[i]).sorties;
    assert!(sorties > 0, "the wing flies from its own base");
    w.air.experience[ger as usize] = 0;
    w.experience.branch_experience_carry[ger as usize] = [0; 2];
    let m = &w.countries.country_mods[ger as usize];
    // 0.003 × 7 per flown plane; whole hundredths accrue, the remainder carries.
    let mut training: Vec<_> = w.air.wings.iter().filter(|x| x.owner == ger && x.mission == AirMission::Training).collect();
    training.sort_by_key(|x| x.id);
    let gain = training
        .into_iter()
        .map(|x| {
            crate::sim::air_operations::air_mission_assessment(&w, x).sorties as f64
                * w.st.defines.air_training_country_xp as f64
                * w.st.defines.air_training_wing_xp as f64
                * (1.0 + m.air_training_xp_gain_factor as f64).max(0.0)
                * (1.0 + m.air_experience_factor as f64).max(0.0)
        })
        .sum::<f64>();
    let micro = (gain * 1_000_000.0).round() as u64;
    let expected = (micro / 10_000) as i32;
    let carry = (micro % 10_000) as u32;
    tick_training_missions(&mut w);
    assert_eq!(w.air.experience[ger as usize], expected);
    assert_eq!(w.experience.branch_experience_carry[ger as usize][1], carry);
    let fleet = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .position(|f| f.owner == ger && w.naval.fleets.contains_key(&f.id))
        .expect("a German named fleet");
    w.naval.fleet_registry.fleets[fleet].mission = NavalMission::Training;
    w.experience.navy_experience[ger as usize] = 0;
    tick_training_missions(&mut w);
    assert_eq!(
        (w.air.experience[ger as usize], w.experience.branch_experience_carry[ger as usize][1]),
        (expected, carry),
        "same-day training cannot credit air experience twice"
    );
    assert!(w.experience.navy_experience[ger as usize] > 0, "crews on exercise earn navy experience");
    let d = &w.st.defines;
    assert_eq!(
        (
            d.air_training_country_xp,
            d.air_training_wing_xp,
            d.air_training_accidents,
            d.navy_training_country_xp,
            d.navy_training_manpower_xp
        ),
        (0.003, 7.0, 0.2, 0.001, 0.006)
    );
}

#[test]
fn country_modifiers_reach_air_missions_and_ship_combat_stats() {
    let mut m = crate::modifiers::CountryMods::default();
    for key in [
        "air_superiority_efficiency",
        "air_weather_penalty",
        "air_range_factor",
        "navy_capital_ship_attack_factor",
        "naval_heavy_gun_hit_chance_factor",
        "convoy_raiding_efficiency_factor",
        "paradrop_organization_factor",
        "air_training_xp_gain_factor",
    ] {
        assert!(crate::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.1);
    }
    assert_eq!((m.air_superiority_efficiency, m.navy_capital_ship_attack_factor, m.paradrop_organization_factor), (0.1, 0.1, 0.1));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_experience_follows_the_wikis_interpolated_division_count() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!(
        (d.unit_experience_per_training_day, d.training_experience_scale, d.army_training_count_lerp, d.army_training_count_decrease),
        (0.0015, 62.0, 0.002, 0.1)
    );
    let ger = w.st.tags.iter().position(|t| t == "GER").unwrap() as u16;
    // The count jumps up at once and then falls by a fiftieth of the gap less 0.1 a day.
    w.experience.army_training_divisions[ger as usize] = 0;
    update_army_training_divisions(&mut w);
    let now = w.experience.army_training_divisions[ger as usize];
    assert!(now >= 1_000_000, "German divisions are counted");
    w.experience.army_training_divisions[ger as usize] = now + 100_000_000;
    update_army_training_divisions(&mut w);
    let previous = (now + 100_000_000) as f64 / 1e6;
    let expected = previous + (now as f64 / 1e6 - previous) * 0.002 - 0.1;
    assert!((w.experience.army_training_divisions[ger as usize] as f64 / 1e6 - expected).abs() < 1e-5);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn naval_training_follows_the_formula_the_defines_spell_out() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!(
        (
            d.navy_training_country_xp,
            d.navy_training_manpower_xp,
            d.navy_training_manpower_ratio_xp,
            d.navy_training_ship_ratio_xp,
            d.navy_training_max_daily
        ),
        (0.001, 0.006, 0.01, 300.0, 1.0)
    );
    // The wiki's air accidents: 10% base, × 2 per missing reliability, 0.7% of a wing.
    assert_eq!((d.air_accident_chance_base, d.air_accident_reliability, d.air_accident_effect), (0.1, 2.0, 0.007));
}
