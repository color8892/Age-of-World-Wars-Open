//! `sim` tests: occupation. Shared helpers live in `tests.rs`.
use super::clean_day_for;
use super::save_path;
use super::world;
use crate::sim::Agency;
use crate::sim::Command;
use crate::sim::ConscriptionLaw;
use crate::sim::CountryId;
use crate::sim::FULL;
use crate::sim::NONE;
use crate::sim::Operative;
use crate::sim::ResourceSabotage;
use crate::sim::RunningOperation;
use crate::sim::WarMode;
use crate::sim::World;
use crate::sim::intel_networks;
use crate::sim::resistance_after_daily_change;
use aoww_core::sim::test_runtime::effective_local_supply;
use aoww_core::sim::test_runtime::occupation_threshold_modifier;
use aoww_core::sim::test_runtime::schedule_occupation_thresholds;
use aoww_core::sim::test_runtime::spread_resistance;
use aoww_core::testkit::scenarios::controlled_factory_cap;
use aoww_core::testkit::scenarios::controller_occupation_penalties;
use aoww_core::testkit::scenarios::refresh_garrisons;
use aoww_core::testkit::scenarios::refresh_infra;
use aoww_core::testkit::scenarios::tick_resistance_activity;
use aoww_core::testkit::steps::declare_war;
use aoww_sim_land::combat;
use std::sync::Arc;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn occupation_compliance_grows_and_resets_on_control_change() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let i =
        w.st.states
            .iter()
            .position(|s| {
                let original = w.st.orig_owner[s.capital as usize];
                original != ger && original != NONE && w.controller[s.capital as usize] != ger
            })
            .unwrap();
    let cap = w.st.states[i].capital as usize;
    let original = w.st.orig_owner[cap].raw();
    w.pools.manpower[ger as usize] = 1_000_000_000;
    w.equipment.stockpiles[ger as usize] = [1_000_000_000; crate::sim::KINDS];
    w.controller[cap] = aoww_types::CountryId(ger);
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_compliance[i], 0);
    for _ in 0..20 {
        crate::sim::occupation::tick_occupation(&mut w);
    }
    assert_eq!(w.occupation.state_compliance[i], 65); // 0.03 base growth × 1.10 peace bonus, 20 days, less the high-compliance decay
    w.controller[cap] = aoww_types::CountryId(original);
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_compliance[i], 10_000);

    // Retaking it recovers the lost-state memory (65 less one day's decay),
    // then grows at the unmodified wartime rate.
    w.controller[cap] = aoww_types::CountryId(ger);
    declare_war(&mut w, CountryId(ger), CountryId(original));
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_compliance[i], 60);
    for _ in 0..20 {
        crate::sim::occupation::tick_occupation(&mut w);
    }
    assert_eq!(w.occupation.state_compliance[i], 118);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn occupation_thresholds_are_scheduled_daily_and_raise_occupied_output() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let i = w.st.states.iter().position(|s| w.st.orig_owner[s.capital as usize] == pol).unwrap();
    let cap = w.st.states[i].capital as usize;
    w.pools.manpower[ger as usize] = 1_000_000_000;
    w.equipment.stockpiles[ger as usize] = [1_000_000_000; crate::sim::KINDS];
    w.controller[cap] = aoww_types::CountryId(ger);
    crate::sim::occupation::tick_occupation(&mut w);
    assert!(crate::sim::value_flags::resists(&w, i, ger));
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&w, ger, pol, "compliance_40"), Some(false));
    let base = controlled_factory_cap(&w, i);
    w.occupation.state_compliance[i] = 5000;
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&w, ger, pol, "compliance_40"), Some(true));
    assert!((occupation_threshold_modifier(&w, i, "local_factories") - 0.1).abs() < 1e-6);
    assert_eq!(controlled_factory_cap(&w, i), (base + 100).min(FULL));
    // Losing the state ends its context and the group.
    w.controller[cap] = aoww_types::CountryId(pol);
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(occupation_threshold_modifier(&w, i, "local_factories"), 0.0);
    assert_eq!(aoww_core::testkit::steps::core_occupation_active(&w, ger, pol, "compliance_40"), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn occupation_thresholds_reach_garrison_manpower_supply_and_movement() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let i = w.st.states.iter().position(|s| w.st.orig_owner[s.capital as usize] == pol && s.manpower > 0).unwrap();
    for &p in &w.st.states[i].provinces {
        w.controller[p as usize] = aoww_types::CountryId(ger);
    }
    w.pools.manpower[ger as usize] = 1_000_000_000;
    w.equipment.stockpiles[ger as usize] = [1_000_000_000; crate::sim::KINDS];
    crate::sim::occupation::tick_occupation(&mut w);
    assert!(crate::sim::value_flags::resists(&w, i, ger));
    // compliance_15 and compliance_25: detection, garrison need and a one-off
    // recruitable population gain.
    w.occupation.state_compliance[i] = 3000;
    w.occupation.state_resistance[i] = 0;
    let pool = |w: &World, c: u16| i128::from(w.pools.manpower[c as usize]) * 1_000_000 + i128::from(w.countries.trickle_carry[c as usize]);
    assert_eq!(w.pools.conscription_law[ger as usize], ConscriptionLaw::LimitedConscription);
    assert_eq!(w.pools.conscription_law[pol as usize], ConscriptionLaw::LimitedConscription);
    assert!(crate::sim::world_map_state::state_has_core(&w, CountryId(pol), i));
    assert!(!crate::sim::world_map_state::state_has_core(&w, CountryId(ger), i));
    let pol_claim = w.state_grid.state_recruitment[i].claims.get(&pol).copied().expect("original Polish funded claim");
    assert_eq!(u128::from(pol_claim), w.st.states[i].manpower as u128 * 25_000);
    let pol_pool = pool(&w, pol);
    let blocked_before = pool(&w, ger);
    schedule_occupation_thresholds(&mut w);
    assert!((occupation_threshold_modifier(&w, i, "enemy_operative_detection_chance") - 0.25).abs() < 1e-6);
    assert!((occupation_threshold_modifier(&w, i, "required_garrison_factor") + 0.25).abs() < 1e-6);
    assert_eq!(pool(&w, ger), blocked_before, "foreign funded claim prevents a second grant");
    assert_eq!(pool(&w, pol), pol_pool);
    assert_eq!(w.state_grid.state_recruitment[i].claims.get(&pol), Some(&pol_claim));
    // Turn the threshold off before establishing full access, so its own
    // subsequent positive settlement remains separately observable.
    w.occupation.state_compliance[i] = 0;
    schedule_occupation_thresholds(&mut w);
    assert_eq!(occupation_threshold_modifier(&w, i, "recruitable_population"), 0.0);
    let state_id = w.st.states[i].id;
    let effect = crate::pdx::Script::from_block(
        &crate::pdx::parse(&format!("{state_id} = {{ add_state_modifier = {{ modifier = {{ local_non_core_manpower = 1 }} }} }}")).0,
        &Default::default(),
    );
    crate::script::effect_dispatch::run_effects(&mut w, &effect, ger);
    let full_access = crate::sim::state_recruitment::state_recruitment_report(&w, ger, i).unwrap().unwrap();
    assert_eq!(full_access.non_core_access_millionths, 1_000_000);
    assert_eq!(full_access.target_micro, pol_claim);
    assert_eq!(full_access.mobilized_micro, pol_claim);
    assert_eq!(w.state_grid.state_recruitment[i].claims.get(&pol), Some(&pol_claim));
    assert_eq!(pool(&w, pol), pol_pool);
    let before = pool(&w, ger);
    w.occupation.state_compliance[i] = 3000;
    w.occupation.state_resistance[i] = 0;
    schedule_occupation_thresholds(&mut w);
    let gain = i128::from(w.st.states[i].manpower) * 5_000;
    assert!(gain > 0);
    assert_eq!(pool(&w, ger), before, "new occupation target grants no same-day people");
    assert_eq!(crate::sim::state_recruitment::state_recruitment_report(&w, ger, i).unwrap().unwrap().target_micro, pol_claim + gain as u64);
    // Only the actual day-book scheduler can fund the threshold's extra quota.
    for _ in 0..10_000 {
        let r = crate::sim::state_recruitment::state_recruitment_report(&w, ger, i).unwrap().unwrap();
        if r.mobilized_micro == r.target_micro {
            break;
        }
        w.day += 1;
        aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    }
    assert_eq!(w.state_grid.state_recruitment[i].claims.get(&ger).copied().unwrap_or(0), gain as u64);
    assert_eq!(pool(&w, ger) - before, gain);
    assert_eq!(w.state_grid.state_recruitment[i].claims.get(&pol), Some(&pol_claim));
    assert_eq!(pool(&w, pol), pol_pool);
    schedule_occupation_thresholds(&mut w);
    assert_eq!(pool(&w, ger) - before, gain, "an unchanged threshold adds nothing");
    // resistance_75: the holder's units move slower, wear down and lose the
    // rails there; the state's own supply is halved.
    w.occupation.state_compliance[i] = 0;
    w.occupation.state_resistance[i] = 8000;
    let raw = w.buildings.local_supply.clone();
    schedule_occupation_thresholds(&mut w);
    assert_eq!(pool(&w, ger) - before, 0, "the ended compliance thresholds take their population back");
    assert_eq!(w.state_grid.state_recruitment[i].claims.get(&pol), Some(&pol_claim));
    assert_eq!(pool(&w, pol), pol_pool);
    let penalties = controller_occupation_penalties(&w);
    let p = w.st.states[i].provinces[0];
    let c = combat::controller_penalty(&penalties, p, ger).unwrap();
    assert_eq!((c.speed, c.no_rail), (-0.5, true));
    assert!((c.attrition - 0.3).abs() < 1e-6);
    assert!(combat::controller_penalty(&penalties, p, pol).is_none());
    let supply = effective_local_supply(&w);
    assert_eq!(supply[p as usize], (raw[p as usize] as f64 * 0.5).round() as i32);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn occupation_law_changes_compliance_growth_and_can_target_one_country() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let law = w.st.occupation_laws.laws.iter().position(|l| l.id == "local_police_force_garrison").unwrap() as u16;
    let i = w.st.states.iter().position(|s| w.st.orig_owner[s.capital as usize] == pol).unwrap();
    let cap = w.st.states[i].capital as usize;
    w.pools.manpower[ger as usize] = 1_000_000_000;
    w.equipment.stockpiles[ger as usize] = [1_000_000_000; crate::sim::KINDS];
    w.controller[cap] = aoww_types::CountryId(ger);
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law })],
    );
    assert_eq!(crate::sim::occupation::occupation_law_for(&w, ger, pol), law);
    crate::sim::occupation::tick_occupation(&mut w);
    for _ in 0..20 {
        crate::sim::occupation::tick_occupation(&mut w);
    }
    assert_eq!(w.occupation.state_compliance[i], 109); // 0.05 × 1.10 peace bonus, with fractional carry, less the high-compliance decay
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: u16::MAX }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: u16::MAX })],
    );
    assert_eq!(crate::sim::occupation::occupation_law_for(&w, ger, pol), law);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn claims_improve_compliance_growth_and_lower_resistance_target() {
    let Some((mut claimed, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = claimed.st.states.iter().position(|s| claimed.st.orig_owner[s.capital as usize] == pol).unwrap();
    let mut unclaimed = claimed.clone();
    let cap = claimed.st.states[state].capital as usize;
    claimed.controller[cap] = aoww_types::CountryId(ger);
    unclaimed.controller[cap] = aoww_types::CountryId(ger);
    claimed.state_grid.state_claims[state].push(ger);
    for w in [&mut claimed, &mut unclaimed] {
        w.pools.manpower[ger as usize] = 1_000_000_000;
        w.equipment.stockpiles[ger as usize] = [1_000_000_000; crate::sim::KINDS];
        crate::sim::occupation::tick_occupation(w);
    }
    for _ in 0..19 {
        crate::sim::occupation::tick_occupation(&mut claimed);
        crate::sim::occupation::tick_occupation(&mut unclaimed);
    }
    let pre_growth = [claimed.occupation.state_compliance[state], unclaimed.occupation.state_compliance[state]];
    crate::sim::occupation::tick_occupation(&mut claimed);
    crate::sim::occupation::tick_occupation(&mut unclaimed);
    assert_eq!(unclaimed.occupation.state_compliance[state], 65);
    assert_eq!(claimed.occupation.state_compliance[state], 68);
    // Both pre-compliance targets sit on the 10-point floor; the compliance term (x -0.5,
    // truncated to a hundredth) is then subtracted from it.
    assert_eq!(claimed.occupation.state_resistance_target[state], 1000 - pre_growth[0] / 2);
    assert_eq!(unclaimed.occupation.state_resistance_target[state], 1000 - pre_growth[1] / 2);
    // Move both otherwise identical states above the floor, so the claim's
    // target modifier is observable independently of its compliance bonus.
    for w in [&mut claimed, &mut unclaimed] {
        w.occupation.state_resistance_boost[state] = 2000;
        crate::sim::occupation::tick_occupation(w);
        assert!(w.occupation.state_resistance_target[state] > 1000);
    }
    assert!(claimed.occupation.state_resistance_target[state] < unclaimed.occupation.state_resistance_target[state]);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn no_garrison_law_releases_reserved_resources_and_stops_compliance() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.st.states.iter().position(|s| w.st.orig_owner[s.capital as usize] == pol).unwrap();
    let cap = w.st.states[state].capital as usize;
    w.controller[cap] = aoww_types::CountryId(ger);
    w.pools.manpower[ger as usize] = 1_000_000;
    w.equipment.stockpiles[ger as usize] = [1_000_000; crate::sim::KINDS];
    crate::sim::occupation::tick_occupation(&mut w);
    crate::sim::occupation::tick_occupation(&mut w);
    assert!(w.occupation.garrison_manpower[ger as usize] > 0);
    let total_men = w.pools.manpower[ger as usize] + w.occupation.garrison_manpower[ger as usize];
    let total_kit = w.equipment.stockpiles[ger as usize][0] + w.occupation.garrison_equipment[ger as usize][0];
    let law = w.st.occupation_laws.laws.iter().position(|l| l.id == "no_garrison").unwrap() as u16;
    let compliance = w.occupation.state_compliance[state];
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law })],
    );
    assert_eq!(crate::sim::occupation::occupation_law_for(&w, ger, pol), law);
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.garrison_manpower[ger as usize], 0);
    assert_eq!(w.occupation.garrison_equipment[ger as usize], [0; crate::sim::KINDS]);
    assert_eq!(w.pools.manpower[ger as usize], total_men);
    assert_eq!(w.equipment.stockpiles[ger as usize][0], total_kit);
    assert_eq!(w.occupation.state_garrison_coverage[state], 1000);
    assert_eq!(w.occupation.state_compliance[state], compliance);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn resistance_uses_law_and_garrison_shortage_uses_real_stock() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.st.states.iter().position(|s| w.st.orig_owner[s.capital as usize] == pol).unwrap();
    let capital = w.st.states[state].capital as usize;
    w.controller[capital] = aoww_types::CountryId(ger);
    w.pools.manpower[ger as usize] = 0;
    w.equipment.stockpiles[ger as usize] = [0; crate::sim::KINDS];
    crate::sim::occupation::tick_occupation(&mut w);
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_garrison_coverage[state], 0);
    let shortage_target = w.occupation.state_resistance_target[state];
    assert!(shortage_target > 0);

    w.pools.manpower[ger as usize] = 1_000_000;
    w.equipment.stockpiles[ger as usize] = [1_000_000; crate::sim::KINDS];
    let before = w.equipment.stockpiles[ger as usize];
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_garrison_coverage[state], 1000);
    assert!(w.equipment.stockpiles[ger as usize][0] < before[0]);
    assert!(w.occupation.state_resistance_target[state] < shortage_target);
    let available = w.equipment.stockpiles[ger as usize][0] + w.occupation.garrison_equipment[ger as usize][0];
    let manpower_total = w.pools.manpower[ger as usize] + w.occupation.garrison_manpower[ger as usize];
    let pre_growth = w.occupation.state_compliance[state];
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.equipment.stockpiles[ger as usize][0] + w.occupation.garrison_equipment[ger as usize][0], available);
    assert_eq!(w.pools.manpower[ger as usize] + w.occupation.garrison_manpower[ger as usize], manpower_total);

    let martial = w.st.occupation_laws.laws.iter().position(|l| l.id == "martial_law_occupation").unwrap() as u16;
    assert_eq!(
        w.occupation.state_resistance_target[state],
        1000 - pre_growth / 2,
        "the fully supplied civilian-law target is the floor less the compliance term"
    );
    // Keep the law comparison outside the floor plateau; preserve the real
    // law and physical garrison accounting rather than disabling the cap.
    w.occupation.state_resistance_boost[state] = 7000;
    crate::sim::occupation::tick_occupation(&mut w);
    let prior_target = w.occupation.state_resistance_target[state];
    assert!(prior_target > 1000 && prior_target < 10_000);
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: martial }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: martial })],
    );
    crate::sim::occupation::tick_occupation(&mut w);
    assert!(w.occupation.state_resistance_target[state] < prior_target);
    w.controller[capital] = aoww_types::CountryId(pol);
    crate::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_resistance[state], 0);
    assert_eq!(w.occupation.state_garrison_coverage[state], 0);
}

#[test]
fn resistance_spreads_half_the_gap_from_the_strongest_occupied_neighbor() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pair = (0..w.st.states.len())
        .find_map(|source| {
            w.st.state_neighbors[source].iter().copied().find_map(|target| {
                let source_owner = w.st.orig_owner[w.st.states[source].capital as usize];
                let target_owner = w.st.orig_owner[w.st.states[target.index()].capital as usize];
                (source_owner != NONE && source_owner != ger && target_owner != NONE && target_owner != ger)
                    .then_some((source, target.index()))
            })
        })
        .expect("map has an adjacent pair of non-German land states");
    let (source, target) = pair;
    assert!(w.st.state_neighbors[target].contains(&aoww_types::StateId(source as u32)), "land-state neighbors should be symmetric");

    w.occupation.state_compliance_owner[source] = ger;
    w.occupation.state_compliance_owner[target] = ger;
    w.occupation.state_resistance[source] = 8_000;
    w.occupation.state_resistance[target] = 2_000;
    spread_resistance(&mut w);

    assert_eq!(w.occupation.state_resistance[source], 8_000, "spreading does not consume the source state's resistance");
    assert_eq!(w.occupation.state_resistance[target], 5_000, "50% of the 60-point gap spreads");
}

#[test]
fn zero_resistance_stays_disabled_until_the_target_exceeds_the_vanilla_threshold() {
    let threshold = 10 * 100;
    assert_eq!(resistance_after_daily_change(0, threshold, 20, 10, threshold), 0);
    assert_eq!(resistance_after_daily_change(0, threshold + 1, 20, 10, threshold), 20);
    assert_eq!(resistance_after_daily_change(1, 0, 20, 10, threshold), 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn garrison_hardness_reduces_resistance_attack_losses() {
    let Some((mut soft, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let state = soft.st.states.iter().position(|s| soft.st.orig_owner[s.capital as usize] == pol).unwrap();
    let capital = soft.st.states[state].capital as usize;
    let (soft_template, soft_hardness) = soft.countries.template_combat[ger as usize]
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.map(|combat| (i, combat.profile.hardness)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    let (hard_template, hard_hardness) = soft.countries.template_combat[ger as usize]
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.map(|combat| (i, combat.profile.hardness)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    assert!(hard_hardness > soft_hardness, "fixture needs both soft and hard templates");

    let mut hard = soft.clone();
    for (w, template) in [(&mut soft, soft_template), (&mut hard, hard_template)] {
        w.controller[capital] = aoww_types::CountryId(ger);
        w.occupation.state_resistance[state] = 10_000;
        w.occupation.garrison_template[ger as usize] = template as u8;
        w.occupation.garrison_manpower[ger as usize] = 100_000;
        w.occupation.garrison_equipment[ger as usize] = [100_000; crate::sim::KINDS];
        w.pools.manpower[ger as usize] = 0;
        w.equipment.stockpiles[ger as usize] = [0; crate::sim::KINDS];
        w.day = 30;
        refresh_garrisons(w);
    }

    let remaining_manpower = |w: &World| w.occupation.garrison_manpower[ger as usize] + w.pools.manpower[ger as usize];
    assert!(
        remaining_manpower(&hard) > remaining_manpower(&soft),
        "hard template ({hard_hardness}) should retain more manpower than soft template ({soft_hardness})"
    );
    for k in 0..crate::sim::KINDS {
        let hard_total = hard.occupation.garrison_equipment[ger as usize][k] + hard.equipment.stockpiles[ger as usize][k];
        let soft_total = soft.occupation.garrison_equipment[ger as usize][k] + soft.equipment.stockpiles[ger as usize][k];
        assert!(
            hard_total > soft_total,
            "hard template ({hard_hardness}) should retain more equipment than soft template ({soft_hardness})"
        );
    }
}

#[test]
fn resistance_sabotages_and_a_garrison_stops_most_of_it() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    // Poland holds a German state with factories; it resists at full strength.
    let state = (0..w.st.states.len())
        .find(|&i| w.st.orig_owner[w.st.states[i].capital as usize] == ger && w.st.states[i].resources.iter().any(|&r| r > 0))
        .unwrap_or_else(|| (0..w.st.states.len()).find(|&i| w.st.orig_owner[w.st.states[i].capital as usize] == ger).unwrap());
    w.buildings.state_mil[state] = 6;
    w.buildings.state_civ[state] = 6;
    w.buildings.state_dock[state] = 3;
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(pol);
    crate::sim::occupation::tick_occupation(&mut w);
    // How much sabotage of every kind 600 days bring: levels lost, infrastructure damaged, resource cuts.
    let run = |w: &mut World, coverage: u16| {
        let before = (w.buildings.state_mil[state], w.buildings.state_civ[state], w.buildings.state_dock[state]);
        w.resources.state_sabotage.iter_mut().for_each(|x| *x = 0);
        w.resources.resource_sabotage.clear();
        w.buildings.infra_damage.iter_mut().for_each(|x| *x = 0);
        w.buildings.state_mil_damage[state] = 0;
        w.buildings.state_civ_damage[state] = 0;
        let mut cuts = 0;
        for day in 0..600 {
            w.day = day;
            w.occupation.state_resistance[state] = 10_000;
            w.occupation.state_garrison_coverage[state] = coverage;
            let seen = w.resources.resource_sabotage.len();
            tick_resistance_activity(w);
            cuts += w.resources.resource_sabotage.len().saturating_sub(seen);
        }
        let levels = (before.0 - w.buildings.state_mil[state])
            + (before.1 - w.buildings.state_civ[state])
            + (before.2 - w.buildings.state_dock[state]);
        let infra: i32 = w.st.states[state].provinces.iter().map(|&p| w.buildings.infra_damage[p as usize] as i32).sum();
        assert_eq!(
            w.buildings.state_mil_damage[state] + w.buildings.state_civ_damage[state],
            (before.0 - w.buildings.state_mil[state]) + (before.1 - w.buildings.state_civ[state]),
            "lost factory levels are damaged ones, queued for repair"
        );
        w.buildings.state_mil[state] = before.0;
        w.buildings.state_civ[state] = before.1;
        w.buildings.state_dock[state] = before.2;
        levels + infra + cuts as i32
    };
    let open = run(&mut w, 0);
    let guarded = run(&mut w, 1000);
    assert!(open >= 8, "an ungarrisoned, fully resisting state suffers sabotage of several kinds: {open}");
    assert!(guarded < open / 3, "a full garrison lets only the minimum through: {guarded} vs {open}");
    // No resistance, no sabotage.
    w.occupation.state_resistance[state] = 0;
    let mine = state * 5..state * 5 + 5;
    let before: Vec<u16> = w.resources.state_sabotage[mine.clone()].to_vec();
    for day in 700..800 {
        w.day = day;
        tick_resistance_activity(&mut w);
    }
    assert_eq!(w.resources.state_sabotage[mine], before[..]);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn resource_sabotage_cuts_output_until_it_expires_and_infrastructure_damage_is_rebuilt_first() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let (state, res) = (0..w.st.states.len())
        .find_map(|i| {
            let owner = w.state_owner[i];
            (owner == ger).then(|| w.st.states[i].resources.iter().position(|&r| r >= 3).map(|r| (i, r))).flatten()
        })
        .expect("a German state with a resource");
    w.day = 10;
    let quantity = |w: &World| crate::sim::trade::resource_production(w)[ger as usize][res];
    let before = quantity(&w);
    w.resources.resource_sabotage.push(ResourceSabotage { state: state as u32, res: res as u8, amount: 2, until: 190 });
    assert!(quantity(&w) < before, "an active cut lowers the country's output");
    w.day = 190;
    tick_resistance_activity(&mut w);
    assert!(w.resources.resource_sabotage.is_empty(), "the cut expires after its days");
    assert_eq!(quantity(&w), before);
    // Infrastructure: sabotaged levels lower the province's effective level; a project raises them again.
    let p = w.st.states[state]
        .provinces
        .iter()
        .copied()
        .find(|&p| w.buildings.infra_eff[p as usize] > 0)
        .expect("a province with infrastructure");
    let level = w.buildings.infra_eff[p as usize];
    w.buildings.infra_damage[p as usize] = 1;
    refresh_infra(&mut w);
    assert_eq!(w.buildings.infra_eff[p as usize], level - 1);
    let save = save_path("sabotage");
    crate::sim::save_state::save_to(&w, &save).unwrap();
    let (mut loaded, _) = world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &save).unwrap();
    std::fs::remove_file(&save).ok();
    assert_eq!(loaded.buildings.infra_damage[p as usize], 1);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn infiltration_grants_tokens_and_sabotage_uses_one_up_and_hurts_a_resisting_state() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let intel = std::sync::Arc::clone(&w.st.intel_data);
    let civilian = intel.operation_index["operation_infiltrate_civilian"];
    let sabotage = intel.operation_index["operation_targeted_sabotage_industry"];
    assert!(intel.operations[civilian].awarded_tokens.iter().any(|t| t == "token_civilian"));
    assert!(intel.operations[sabotage].consumed_tokens.iter().any(|t| t == "token_resistance_contacts"));
    let roll = |day: u32, op: usize, kind| aoww_core::sim::world_intelligence::operation_roll(day, kind, op as u16, pol, CountryId(ger));
    let run = |w: &mut World, op: usize, day: u32, tokens: &[&str]| {
        w.day = day;
        w.people.agency[ger as usize] = Some(Agency {
            created: true,
            operatives: (0..3).map(|slot| Operative { slot, days_left: 0, ready: true, ..Default::default() }).collect(),
            networks: vec![(pol, 100)],
            operations: vec![RunningOperation { def: op as u16, target: pol, days_left: 1, operatives: vec![0, 1, 2] }],
            ..Default::default()
        });
        intel_networks::completed_network_fixture(w, CountryId(ger), pol, tokens);
        aoww_core::testkit::steps::tick_intel(w);
        w.intel.network_state.tokens.iter().filter(|t| t.owner == ger && t.target == pol).map(|t| t.id.clone()).collect::<Vec<_>>()
    };
    // Infiltration: the token, and 25 political power on the bonus outcome only.
    let with_bonus = (0..4000u32)
        .flat_map(clean_day_for(&intel, civilian, pol, ger))
        .find(|&d| {
            roll(d, civilian, aoww_core::sim::world_intelligence::OperationRoll::Extra) < intel.operations[civilian].extra_chance as f64
        })
        .expect("a bonus day");
    let without = (0..4000u32)
        .flat_map(clean_day_for(&intel, civilian, pol, ger))
        .find(|&d| {
            roll(d, civilian, aoww_core::sim::world_intelligence::OperationRoll::Extra) >= intel.operations[civilian].extra_chance as f64
        })
        .expect("a plain day");
    let pp = w.politics.political_power[ger as usize];
    assert!(run(&mut w, civilian, without, &[]).contains(&"token_civilian".to_owned()));
    assert_eq!(w.politics.political_power[ger as usize], pp, "no bonus, no political power");
    run(&mut w, civilian, with_bonus, &[]);
    assert_eq!(w.politics.political_power[ger as usize], pp + 2500, "the bonus outcome pays 25");
    // Sabotage: needs a resisting state; uses the resistance-contacts token up.
    let state = (0..w.st.states.len()).find(|&i| w.st.orig_owner[w.st.states[i].capital as usize] == ger).unwrap();
    let capital = w.st.states[state].capital as usize;
    w.controller[capital] = aoww_types::CountryId(pol);
    crate::sim::occupation::tick_occupation(&mut w);
    assert!(crate::sim::world_intelligence::resisting_state(&w, pol).is_some(), "Poland now holds a resisting German state");
    w.buildings.state_mil[state] = 3;
    w.buildings.state_mil_damage[state] = 0;
    let day = clean_day_for(&intel, sabotage, pol, ger)(1000).unwrap_or(1000);
    let tokens = run(&mut w, sabotage, day, &["token_resistance_contacts"]);
    assert!(!tokens.contains(&"token_resistance_contacts".to_owned()), "the token is used up");
    let raised = w.script_vars.country_vars[pol as usize]["targeted_sabotage_industry"];
    assert!(raised == 5.0 || raised == 13.0, "the target's sabotage variable is raised as the data says: {raised}");
    // Its resistance activity now hits industry (the variable is used up as it does).
    w.buildings.state_mil[state] = 6;
    w.buildings.state_civ[state] = 6;
    for d in 0..400 {
        w.day = d;
        w.occupation.state_resistance[state] = 10_000;
        w.occupation.state_garrison_coverage[state] = 0;
        tick_resistance_activity(&mut w);
    }
    assert!(w.script_vars.country_vars[pol as usize]["targeted_sabotage_industry"] < raised, "the variable is spent on activity");
    assert!(w.buildings.state_mil_damage[state] + w.buildings.state_civ_damage[state] > 0, "and factories are damaged");
    // No resisting state, no operation.
    let (mut w2, _) = world(WarMode::None).unwrap();
    w2.people.agency[ger as usize] = Some(Agency {
        created: true,
        operatives: (0..3).map(|slot| Operative { slot, days_left: 0, ready: true, ..Default::default() }).collect(),
        networks: vec![(pol, 100)],
        tokens: vec!["token_resistance_contacts".into()],
        ..Default::default()
    });
    intel_networks::completed_network_fixture(&mut w2, CountryId(ger), pol, &["token_resistance_contacts"]);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w2,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(ger),
            operation: sabotage,
            target: pol,
            operatives: vec![0, 1, 2],
        })],
    );
    assert!(w2.people.agency[ger as usize].as_ref().unwrap().operations.is_empty(), "it cannot be prepared without a resisting state");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn sabotage_steal_tech_and_rescue_operations_do_what_the_data_says() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let intel = std::sync::Arc::clone(&w.st.intel_data);
    let clean = |op: usize| (0..4000u32).find_map(clean_day_for(&intel, op, pol, ger)).expect("a clean day");
    let run = |w: &mut World, op: usize, tokens: &[&str], operatives: Vec<Operative>| {
        let slots: Vec<u8> = (0..intel.operations[op].operatives).collect();
        w.day = clean(op);
        w.people.agency[ger as usize] = Some(Agency {
            created: true,
            operatives,
            networks: vec![(pol, 100)],
            operations: vec![RunningOperation { def: op as u16, target: pol, days_left: 1, operatives: slots }],
            ..Default::default()
        });
        intel_networks::completed_network_fixture(w, CountryId(ger), pol, tokens);
        aoww_core::testkit::steps::tick_intel(w);
    };
    let ready = |n: u8| (0..n).map(|slot| Operative { slot, days_left: 0, ready: true, ..Default::default() }).collect::<Vec<_>>();
    // Infrastructure and resource sabotage raise their own variables in a resisting state.
    let state = (0..w.st.states.len()).find(|&i| w.st.orig_owner[w.st.states[i].capital as usize] == ger).unwrap();
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(pol);
    crate::sim::occupation::tick_occupation(&mut w);
    assert!(crate::sim::world_intelligence::resisting_state(&w, pol).is_some());
    for (id, var) in [
        ("operation_targeted_sabotage_infrastructure", "targeted_sabotage_infrastructure"),
        ("operation_targeted_sabotage_resources", "targeted_sabotage_resources"),
    ] {
        let op = intel.operation_index[id];
        run(&mut w, op, &["token_resistance_contacts"], ready(3));
        let v = w.script_vars.country_vars[pol as usize][var];
        assert!(v == 5.0 || v == 13.0, "{id} raised {var} by the data's amounts: {v}");
    }
    // Stealing army technology: a triple bonus on a technology only the target has.
    let army = intel.operation_index["operation_steal_tech_army"];
    let folders = crate::intelligence::stolen_folders("operation_steal_tech_army");
    let tech = (0..w.st.tech.techs.len())
        .find(|&t| folders.contains(&w.st.tech.techs[t].folder.as_str()) && !w.research.researched[ger as usize][t])
        .expect("an army tech Germany lacks");
    w.research.researched[pol as usize][tech] = true;
    w.research.research_bonuses[ger as usize].clear();
    run(&mut w, army, &["token_army"], ready(3));
    let bonus = w.research.research_bonuses[ger as usize].last().expect("a bonus was granted");
    assert_eq!((bonus.bonus, bonus.uses), (3.0, 1));
    let stolen = w.st.tech.techs.iter().position(|t| t.id == bonus.technologies[0]).unwrap();
    assert!(
        w.research.researched[pol as usize][stolen] && !w.research.researched[ger as usize][stolen],
        "it is a technology only Poland has"
    );
    assert!(
        !crate::sim::intel_networks::has_operation_token(&w, CountryId(ger), pol, "token_army"),
        "the token is used up for the actual target"
    );
    // A captured operative is held for the game's capture days, or freed by a rescue.
    let held = |o: &mut Operative| {
        o.captured = Some(pol);
        o.ready = false;
        o.days_left = w.st.defines.operative_capture_days;
    };
    let mut ops = ready(3);
    held(&mut ops[2]);
    assert_eq!(w.st.defines.operative_capture_days, 270);
    let rescue = intel.operation_index["operation_rescue_operative"];
    run(&mut w, rescue, &[], ops.clone());
    let a = w.people.agency[ger as usize].as_ref().unwrap();
    assert!(a.operatives[2].captured.is_none() && a.operatives[2].ready, "the rescue frees the operative");
    // Nobody held: the operation cannot even be prepared.
    w.people.agency[ger as usize] = Some(Agency { created: true, operatives: ready(3), networks: vec![(pol, 100)], ..Default::default() });
    intel_networks::completed_network_fixture(&mut w, CountryId(ger), pol, &[]);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(ger),
            operation: rescue,
            target: pol,
            operatives: vec![0],
        })],
    );
    assert!(w.people.agency[ger as usize].as_ref().unwrap().operations.is_empty());
    // Left alone, the captor executes the captive when the term ends (v156); the others stay.
    w.people.agency[ger as usize] = Some(Agency { created: true, operatives: ops, ..Default::default() });
    for _ in 0..270 {
        aoww_core::testkit::steps::tick_intel(&mut w);
    }
    let a = w.people.agency[ger as usize].as_ref().unwrap();
    assert_eq!(a.operatives.iter().map(|o| o.slot).collect::<Vec<_>>(), [0, 1]);
    assert!(a.operatives.iter().all(|o| o.ready && o.captured.is_none()));
}

#[test]
fn core_occupation_modifier_follows_average_compliance_of_the_resisting_states() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (0u16, 1u16);
    {
        let st = Arc::get_mut(&mut w.st).unwrap();
        let laws = Arc::make_mut(&mut st.occupation_laws);
        laws.core_compliance.insert("compliance_40".into(), 40.0);
        laws.core_compliance.insert("compliance_60".into(), 60.0);
    }
    let script = |text: &str| crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default());
    let has = |w: &World, m: &str| {
        crate::script::conditions::trigger(
            w,
            &script(&format!("has_core_occupation_modifier = {{ occupied_country_tag = POL modifier = {m} }}")),
            ger,
        )
    };
    assert_eq!(has(&w, "compliance_40"), Some(false), "Germany holds no Polish state");
    // Germany holds two Polish states at 30% and 70% compliance: 50% on average.
    let polish: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == pol).take(2).collect();
    assert_eq!(polish.len(), 2);
    for (&i, compliance) in polish.iter().zip([30_00, 70_00]) {
        w.occupation.state_compliance_owner[i] = ger;
        w.occupation.state_compliance[i] = compliance;
    }
    assert!(
        polish.iter().all(|&i| crate::sim::value_flags::resists(&w, i, ger) && crate::sim::value_flags::resisting_country(&w, i) == pol)
    );
    assert_eq!(has(&w, "compliance_40"), Some(true));
    assert_eq!(has(&w, "compliance_60"), Some(false));
    assert_eq!(has(&w, "compliance_99"), None, "an undefined modifier stays unknown");
    assert_eq!(
        crate::script::conditions::trigger(
            &w,
            &script("has_core_occupation_modifier = { occupied_country_tag = GER modifier = compliance_40 }"),
            ger
        ),
        Some(false),
        "no state resists Germany"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_unit_leader_ids_and_core_compliance_thresholds_are_read() {
    let Some((w, data)) = world(WarMode::None) else { return };
    // `common/resistance_compliance_modifiers`: the five core compliance tiers.
    let tiers: Vec<(&str, f32)> = w.st.occupation_laws.core_compliance.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(
        tiers,
        [("compliance_15", 15.0), ("compliance_25", 25.0), ("compliance_40", 40.0), ("compliance_60", 60.0), ("compliance_80", 80.0)]
    );
    // `legacy_id` of unit leader roles; Bulgaria's focus scripts pick Asen Nikolov by `has_id = 1207`.
    let ids = w.people.character_data.characters.iter().filter(|c| c.legacy_id.is_some()).count();
    assert!(ids >= 300, "legacy ids read: {ids}");
    let nikolov = w.people.character_data.characters.iter().find(|c| c.legacy_id == Some(1207)).expect("legacy_id 1207");
    assert!(nikolov.id.starts_with("BUL_"), "{}", nikolov.id);
    let script = |text: &str| crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default());
    let bul = data.tag("BUL").unwrap();
    assert_eq!(crate::script::conditions::trigger(&w, &script("any_unit_leader = { has_id = 1207 }"), bul), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &script("any_unit_leader = { has_id = 999999 }"), bul), Some(false));
    assert_eq!(
        crate::script::conditions::trigger(&w, &script("any_unit_leader = { has_id = 1 }"), bul),
        Some(false),
        "exact match, not at least"
    );
}
