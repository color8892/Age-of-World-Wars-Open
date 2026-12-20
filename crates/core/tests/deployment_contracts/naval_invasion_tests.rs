//! Naval invasions (C4c). Values come from `NNavy` defines, `lend_lease_cost` and `convoy_1` by hand.

#[cfg(test)]
use aoww_core::sim::naval_invasion::convoys_for_template;
use aoww_core::sim::{
    ArmyPlan, Command, CountryId, DivisionKind, DivisionTemplate, FULL, Landing, LandingClock, NONE, NavalInvasion, PlanKind, Sailing,
    WarMode, World,
};
use aoww_core::testkit::logistics::create_naval_invasion;
use aoww_core::testkit::logistics::execute_naval_invasion;
use aoww_core::testkit::steps::refresh_armies;
use aoww_sim_land::combat::{self, BattleView, index_divisions};
use aoww_sim_land::division_template::template_combat;
use std::collections::HashMap;
struct Fixture {
    w: World,
    ger: u16,
    divisions: Vec<u32>,
    target: u32,
    /// Where the divisions stand.
    from: Vec<u32>,
}

fn set_define(w: &mut World, f: impl FnOnce(&mut aoww_core::defines::Defines)) {
    let st = std::sync::Arc::get_mut(&mut w.st).expect("the test world owns its static data");
    f(std::sync::Arc::make_mut(&mut st.defines));
}

#[test]
fn mixed_marine_and_support_amphibious_bonus_reaches_actual_hourly_combat() {
    let (mut w, owner, id, _) = routed_fixture();
    let mut units = aoww_core::units_data::UnitData::default();
    for (name, attack, support) in [("infantry", 0.0, false), ("marine", 0.5, false), ("engineer", 0.15, true)] {
        units.sub_units.insert(
            name.into(),
            aoww_core::units_data::SubUnit {
                name: name.into(),
                is_support: support,
                marines: name == "marine",
                max_strength: 25.0,
                max_organisation: 60.0,
                combat_width: if support { 0.0 } else { 2.0 },
                need: [("infantry_equipment".into(), 100)].into(),
                terrain_attack: [("amphibious".into(), attack)].into_iter().collect(),
                ..Default::default()
            },
        );
    }
    let mut mixed = DivisionTemplate { name: "Mixed landing".into(), engineer: true, ..Default::default() };
    mixed.set_layout_cells(&[(0, 0, "marine"), (0, 1, "infantry")], &units).unwrap();
    assert!(!mixed.marines_only(&units));
    assert!((mixed.amphibious_modifiers(&units).0 - 0.4).abs() < 1e-6);
    let stats = aoww_core::equipment::Stats { soft_attack: 10.0, hard_attack: 1.0, breakthrough: 5.0, defense: 10.0, ..Default::default() };
    let tc = template_combat(&mixed, &stats, &units, |_| stats).unwrap();
    assert!((tc.amphibious_attack - 0.4).abs() < 1e-6);
    assert_eq!(tc.amphibious_defense, 0.0);
    let index = w.divisions.iter().position(|d| d.id == id).unwrap();
    let tid = w.divisions[index].template_id as usize;
    w.countries.template_combat[owner as usize][tid] = Some(tc);
    let landing = Landing::new(id, 0, false);
    let landings = [landing];
    let named = HashMap::new();
    let (mut org, mut strength) = (vec![0; w.divisions.len()], vec![0; w.divisions.len()]);
    let bt = BattleView {
        peace_credit: None,
        intel_credit: None,
        targeted_combat: &[],
        extras: Default::default(),
        active_ciphers: &[],
        paradrops: &[],
        day: 0,
        landings: &landings,
        hour: 0,
        divisions: &w.divisions,
        div_start: &[],
        div_list: &[],
        tc: &w.countries.template_combat,
        named_combat: &named,
        orders: &[],
        dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut org),
        dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut strength),
        reserve: None,
    };
    let landed = combat::Side::new(&bt, &w.st.defines, &[(index, 1.0, 1.0)], 1000.0, &[], &Default::default()).front[0].1;
    let (mut org, mut strength) = (vec![0; w.divisions.len()], vec![0; w.divisions.len()]);
    let plain_bt = BattleView {
        landings: &[],
        dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut org),
        dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut strength),
        ..bt
    };
    let plain = combat::Side::new(&plain_bt, &w.st.defines, &[(index, 1.0, 1.0)], 1000.0, &[], &Default::default()).front[0].1;
    assert!((landed.soft_attack - plain.soft_attack * 0.18).abs() < 1e-4, "0.2 progress ramp times (-0.5 landing + 0.4 actual unit bonus)");
    assert!((landed.breakthrough - plain.breakthrough * 0.18).abs() < 1e-4);
    assert!((landed.defense - plain.defense * 0.75).abs() < 1e-4, "an attack-only marine/support bonus cannot leak into defence");
    assert_eq!(
        landing.modifiers_with_unit(48, &w.st.defines, &Default::default(), tc.amphibious_attack, tc.amphibious_defense),
        (1.0, 1.0)
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_marine_and_engineer_amphibious_offsets_are_consumed_for_mixed_templates() {
    let Some(f) = fixture() else { return };
    let units = &f.w.st.unit_data;
    assert_eq!(units.get("marine").unwrap().terrain_attack["amphibious"], 0.5);
    assert_eq!(units.get("engineer").unwrap().terrain_attack["amphibious"], 0.15);
    let mut t = DivisionTemplate { name: "Mixed native".into(), engineer: true, ..Default::default() };
    t.set_layout_cells(&[(0, 0, "marine"), (0, 1, "infantry")], units).unwrap();
    let (attack, defence) = t.amphibious_modifiers(units);
    assert!((attack - 0.4).abs() < 1e-6);
    assert_eq!(defence, 0.0);
    let infantry = f.w.st.equipment.best("infantry_equipment", 1936);
    let tc = template_combat(&t, &infantry, units, |id| f.w.st.equipment.best(id, 1936)).unwrap();
    assert!((tc.amphibious_attack - attack).abs() < 1e-6);
    let landing = Landing::new(1, 0, false);
    assert!((landing.modifiers_with_unit(0, &f.w.st.defines, &Default::default(), attack, defence).0 - 0.18).abs() < 1e-6);
    t.set_layout_cells(&[(0, 1, "marine")], units).unwrap();
    let (attack, defence) = t.amphibious_modifiers(units);
    assert!((attack - 0.65).abs() < 1e-6);
    assert!(t.marines_only(units));
    assert!((Landing::new(1, 0, true).modifiers_with_unit(0, &f.w.st.defines, &Default::default(), attack, defence).0 - 0.23).abs() < 1e-6);
}

/// Three German divisions on three German coastal provinces and a fourth, German, coastal province as the target.
fn fixture() -> Option<Fixture> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let ger = data.tag("GER").unwrap();
    // This fixture tests the base defines. Actual researched German transport
    // modifiers are covered separately by naval_invasion_*.
    for (index, tech) in w.st.tech.techs.iter().enumerate() {
        if tech.country_modifiers != Default::default() {
            w.research.researched[ger as usize][index] = false;
        }
    }
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, ger);
    let coast: Vec<u32> = (0..w.controller.len())
        .filter(|&p| w.st.is_land(p) && w.st.map.defs[p].coastal && w.controller[p] == ger)
        .map(|p| p as u32)
        .collect();
    assert!(coast.len() >= 4, "Germany has a coast");
    let target = coast[0];
    let mut divisions = Vec::new();
    let mut from = Vec::new();
    for (d, &p) in w.divisions.iter_mut().filter(|d| d.owner == ger).zip(&coast[1..4]) {
        d.loc = p;
        d.strength = FULL;
        d.manual = false;
        divisions.push(d.id);
        from.push(p);
    }
    assert_eq!(divisions.len(), 3);
    w.pools.convoys[ger as usize] = 1000;
    seed_route_control(&mut w, ger, &from, target);
    Some(Fixture { w, ger, divisions, target, from })
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_division_needs_convoys_for_its_equipment_by_lend_lease_cost() {
    let Some(f) = fixture() else { return };
    // The wiki: a division needs as many convoys as its weight, the sum of its units' `weight`
    // (infantry 0.5, support companies 0.1), rounded up.
    let unit = |name: &str| f.w.st.unit_data.get(name).unwrap().weight;
    assert_eq!((unit("infantry"), unit("engineer")), (0.5, 0.1));
    let t = DivisionTemplate { name: "Test".into(), infantry_battalions: 4, engineer: true, ..Default::default() };
    assert!((t.weight_from(&f.w.st.unit_data).unwrap() - 2.1).abs() < 1e-6);
    assert_eq!(convoys_for_template(&f.w, &t), 3);
    // Never fewer than one convoy.
    assert_eq!(convoys_for_template(&f.w, &DivisionTemplate::default()), 1);
    // Artillery and tanks weigh more.
    let heavy = DivisionTemplate {
        name: "Heavy".into(),
        infantry_battalions: 4,
        artillery_battalions: 4,
        tank_battalions: 2,
        ..Default::default()
    };
    assert!(convoys_for_template(&f.w, &heavy) > convoys_for_template(&f.w, &t));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_plan_needs_coastal_divisions_a_coastal_target_and_respects_the_caps() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    let d = &f.w.st.defines;
    assert_eq!((d.naval_invasion_prepare_days, d.naval_invasion_plan_cap, d.naval_invasion_division_cap), (60, 1, 4));
    // Not coastal: a land-locked target; unknown division; empty; a division inland.
    let inland =
        (0..f.w.controller.len()).find(|&p| f.w.st.is_land(p) && !f.w.st.map.defs[p].coastal && f.w.controller[p] == ger).unwrap() as u32;
    assert!(create_naval_invasion(&mut f.w, CountryId(ger), inland, &f.divisions).is_err());
    assert!(create_naval_invasion(&mut f.w, CountryId(ger), target, &[u32::MAX]).is_err());
    assert!(create_naval_invasion(&mut f.w, CountryId(ger), target, &[]).is_err());
    let stay = f.w.divisions.iter().position(|x| x.id == f.divisions[0]).unwrap();
    let coastal_loc = f.w.divisions[stay].loc;
    f.w.divisions[stay].loc = inland;
    assert!(create_naval_invasion(&mut f.w, CountryId(ger), target, &f.divisions[..1]).is_err(), "boards on the coast only");
    f.w.divisions[stay].loc = coastal_loc;
    assert!(f.w.naval.invasions.is_empty());
    // A plan takes the 60 days; a division is in one plan only; one plan per country.
    let id = create_naval_invasion(&mut f.w, CountryId(ger), target, &[f.divisions[0], f.divisions[0]]).unwrap();
    assert_eq!(
        f.w.naval.invasions,
        vec![NavalInvasion { id, owner: ger, target, divisions: vec![f.divisions[0]], days_left: 60, preparation_work: 0 }]
    );
    assert!(create_naval_invasion(&mut f.w, CountryId(ger), target, &[f.divisions[1]]).is_err(), "plan cap 1");
    set_define(&mut f.w, |d| d.naval_invasion_plan_cap = 5);
    assert!(create_naval_invasion(&mut f.w, CountryId(ger), target, &[f.divisions[0]]).is_err(), "already in a plan");
    set_define(&mut f.w, |d| d.naval_invasion_division_cap = 1);
    assert!(create_naval_invasion(&mut f.w, CountryId(ger), target, &f.divisions[1..]).is_err(), "division cap");
    assert!(create_naval_invasion(&mut f.w, CountryId(ger), target, &f.divisions[1..2]).is_ok());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_prepared_plan_sails_with_reserved_convoys_and_lands_after_the_crossing() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    let id = create_naval_invasion(&mut f.w, CountryId(ger), target, &f.divisions).unwrap();
    for day in 0..60 {
        assert!(execute_naval_invasion(&mut f.w, CountryId(ger), id).is_err(), "day {day}: still preparing");
        f.w.day += 1;
        tick_naval_invasions(&mut f.w);
    }
    assert_eq!(f.w.naval.invasions[0].days_left, 0);
    // Too few convoys: refused and the plan stays.
    let needed: u32 = f
        .divisions
        .iter()
        .map(|&d| {
            let div = f.w.divisions.iter().find(|x| x.id == d).unwrap();
            convoys_for_template(&f.w, &f.w.training_state.templates[ger as usize][div.template_id as usize])
        })
        .sum();
    f.w.pools.convoys[ger as usize] = needed as i32 - 1;
    assert_eq!(execute_naval_invasion(&mut f.w, CountryId(ger), id).map_err(|e| e.to_string()), Err("运输船不足".to_owned()));
    assert_eq!(f.w.naval.invasions.len(), 1);
    f.w.pools.convoys[ger as usize] = needed as i32 + 10;
    let days = execute_naval_invasion(&mut f.w, CountryId(ger), id).unwrap();
    assert!(days >= 1);
    assert!(f.w.naval.invasions.is_empty());
    assert_eq!(f.w.logistics.transit.sailings.len(), 3);
    assert_eq!(aoww_core::sim::naval_invasion::free_convoys(&f.w, CountryId(ger)), 10, "the convoys are reserved while at sea");
    let loc = |w: &World, d: u32| w.divisions.iter().find(|x| x.id == d).unwrap().loc;
    // Crossing time: the longest straight line over 12 knots (533.8 km a day).
    let arrive = f.w.logistics.transit.sailings[0].arrive_day;
    assert_eq!(arrive, f.w.day + days);
    for _ in 1..days {
        f.w.day += 1;
        tick_naval_invasions(&mut f.w);
        assert_eq!(f.divisions.iter().map(|&d| loc(&f.w, d)).collect::<Vec<_>>(), f.from, "still at sea");
    }
    f.w.day += 1;
    tick_naval_invasions(&mut f.w);
    assert!(f.divisions.iter().all(|&d| loc(&f.w, d) == target), "landed");
    assert!(f.w.logistics.transit.sailings.is_empty());
    assert_eq!(aoww_core::sim::naval_invasion::free_convoys(&f.w, CountryId(ger)), needed as i64 + 10, "convoys are free again");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_landing_on_a_province_with_an_enemy_division_turns_back() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    f.w.logistics.transit.sailings.push(Sailing { division: f.divisions[0], owner: ger, target, arrive_day: f.w.day, convoys: 3 });
    // An enemy at war with Germany stands on the target.
    let enemy = (0..f.w.st.n_countries as u16).find(|&c| c != ger && f.w.alive[c as usize]).unwrap();
    f.w.wars.declare(ger, enemy);
    let e = f.w.divisions.iter().position(|d| d.owner == enemy).unwrap();
    f.w.divisions[e].loc = target;
    f.w.divisions[e].strength = FULL;
    tick_naval_invasions(&mut f.w);
    let at = f.w.divisions.iter().find(|x| x.id == f.divisions[0]).unwrap().loc;
    assert_eq!(at, f.from[0], "the division stays where it boarded");
    assert!(f.w.logistics.transit.sailings.is_empty());
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn naval_invasions_are_the_same_for_any_thread_count() {
    let _profile = aoww_core::testkit::profile_test("sim::naval_invasion_tests::naval_invasions_are_the_same_for_any_thread_count");
    let Some(_) = fixture() else { return };
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        aoww_core::testkit::profile_pool_install(&pool, || {
            let _profile = aoww_core::testkit::profile_phase(match threads {
                1 => "threads.1",
                _ => "threads.8",
            });
            let mut f = fixture().unwrap();
            let (ger, target) = (f.ger, f.target);
            let id = create_naval_invasion(&mut f.w, CountryId(ger), target, &f.divisions).unwrap();
            for _ in 0..60 {
                aoww_core::sim::world_day::step_day(&mut f.w);
            }
            // Fleet AI may redeploy during preparation; arrange coverage at launch.
            seed_route_control(&mut f.w, ger, &f.from, target);
            execute_naval_invasion(&mut f.w, CountryId(ger), id).unwrap();
            for _ in 0..10 {
                aoww_core::sim::world_day::step_day(&mut f.w);
            }
            aoww_core::sim::world_day::checksum(&f.w)
        })
    };
    // The one-worker and eight-worker runs each use their own pool.
    let [one, eight] = aoww_core::testkit::per_thread_count([1, 8], run);
    assert_eq!(one, eight);
}

/// Writes the CLI evidence scenario (run with `AOWW_SCENARIO_OUT`): two German divisions on one coastal
/// province and a German coastal province far along the coast as the target. The file
/// `<out>.target` holds `target division division`.
#[test]
#[ignore]
fn naval_invasion_write_cli_scenario() {
    let Some(path) = std::env::var_os("AOWW_SCENARIO_OUT") else { return };
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let coast: Vec<usize> =
        (0..w.controller.len()).filter(|&p| w.st.is_land(p) && w.st.map.defs[p].coastal && w.controller[p] == ger).collect();
    let first = coast[0];
    let km = |a: usize, b: usize| {
        let ((x0, y0), (x1, y1)) = (w.st.map.centroid[a], w.st.map.centroid[b]);
        ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt()
    };
    let far = *coast.iter().max_by(|&&a, &&b| km(first, a).total_cmp(&km(first, b))).unwrap();
    let mut ids = Vec::new();
    for d in w.divisions.iter_mut().filter(|d| d.owner == ger).take(2) {
        d.loc = first as u32;
        d.strength = FULL;
        ids.push(d.id);
    }
    w.pools.convoys[ger as usize] = w.pools.convoys[ger as usize].max(60);
    std::fs::write(format!("{}.target", path.to_string_lossy()), format!("{far} {} {}", ids[0], ids[1])).unwrap();
    aoww_core::sim::save_state::save_to(&w, std::path::Path::new(&path)).unwrap();
}

fn marines(w: &World, extra: impl FnOnce(&mut DivisionTemplate)) -> DivisionTemplate {
    let mut t = DivisionTemplate { name: "Marines".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "marine"), (0, 1, "marine"), (0, 2, "marine")], &w.st.unit_data).unwrap();
    extra(&mut t);
    t
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn landings_are_weak_at_first_and_marines_lose_only_the_attack_ramp() {
    let Some(f) = fixture() else { return };
    let d = &f.w.st.defines;
    assert_eq!(
        (
            d.amphibious_landing_penalty,
            d.amphibious_invade_speed,
            d.amphibious_invade_cost,
            d.amphibious_invade_attack_low,
            d.amphibious_invade_attack_high
        ),
        (-0.5, 0.5, 24.0, 0.2, 1.0)
    );
    let plain = Landing::new(1, 100, false);
    let marine = Landing { marines: true, ..plain };
    // 0.5 a hour towards 24: 48 hours. Attack scale 0.2 -> 1.0 with the progress; the -50% cuts everything else too.
    for (hour, progress, a, g) in [
        (100, 0.0, 0.1, 0.75),
        (112, 0.25, 0.5 * 0.4, 0.6875),
        (124, 0.5, 0.5 * 0.6, 0.625),
        (136, 0.75, 0.5 * 0.8, 0.5625),
        (148, 1.0, 1.0, 1.0),
        (500, 1.0, 1.0, 1.0),
    ] {
        assert!((plain.progress(hour, d) - progress).abs() < 1e-6, "hour {hour}");
        let (attack, defence) = plain.modifiers(hour, d);
        assert!((attack - a).abs() < 1e-6 && (defence - g).abs() < 1e-6, "hour {hour}: {attack} {defence}");
    }
    let (a0, g0) = marine.modifiers(100, d);
    let (a24, g24) = marine.modifiers(124, d);
    assert!((a0 - 0.2).abs() < 1e-6 && g0 == 1.5, "marines retain the defined attack/defence progress ramps");
    assert!((a24 - 0.6).abs() < 1e-6 && g24 == 1.25);
}

#[test]
fn naval_invasion_accumulated_clock_never_reprices_previous_hours() {
    let d = aoww_core::defines::Defines::default();
    let mut l = Landing::new(1, 0, false);
    let defaults = aoww_core::modifiers::CountryMods::default();
    let mut m = aoww_core::modifiers::CountryMods { amphibious_invasion: 0.25, ..defaults };
    l.advance_to(24, &d, &m);
    assert_eq!(l.clock.work, 15_000_000);
    m.amphibious_invasion = -1.0;
    assert_eq!(l.progress_with_country(24, &d, &m), 0.625);
    l.advance_to(48, &d, &m);
    assert_eq!(l.clock.work, 15_000_000, "zero-speed hours preserve completed movement");
    m.amphibious_invasion = -0.5;
    l.advance_to(60, &d, &m);
    assert_eq!(l.clock.work, 18_000_000);
    assert_eq!(l.progress_with_country(60, &d, &m), 0.75);
    assert_eq!(l.modifiers_with_country(60, &d, &m), (0.4, 0.5625));
    let settled = l.clock;
    l.advance_to(60, &d, &m);
    assert_eq!(l.clock, settled, "a repeated hour must not count movement twice");
    l.advance_to(36, &d, &m);
    assert_eq!(l.clock, settled, "an earlier observation cannot rewind completed work");
    l.advance_to(84, &d, &m);
    assert_eq!(l.progress_with_country(84, &d, &m), 1.0);
    assert_eq!(l.modifiers_with_country(84, &d, &m), (1.0, 1.0));
}

fn naval_clock_effect(w: &mut World, owner: u16, text: &str) {
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(w, &script, owner);
}

#[test]
fn naval_invasion_spirit_changes_hourly_work_save_and_threads() {
    let (mut w, owner, id, target) = routed_fixture();
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    let ideas = std::sync::Arc::make_mut(&mut st.idea_data);
    for (name, speed) in [("clock_fast", 0.25), ("clock_stop", -1.0), ("clock_slow", -0.5)] {
        ideas.ideas.insert(
            name.into(),
            aoww_core::ideas_data::IdeaDef {
                modifiers: std::collections::BTreeMap::from([("amphibious_invasion".into(), speed)]),
                ..Default::default()
            },
        );
    }
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().loc = target;
    w.logistics.transit.landings.push(Landing::new(id, 0, false));
    naval_clock_effect(&mut w, owner, "add_ideas=clock_fast");
    assert_eq!(w.countries.country_mods[owner as usize].amphibious_invasion, 0.25);
    aoww_core::testkit::steps::hours(&mut w);
    w.day += 1;
    assert_eq!(w.logistics.transit.landings[0].clock, LandingClock { last_hour: 24, work: 15_000_000 });
    naval_clock_effect(&mut w, owner, "remove_ideas=clock_fast add_ideas=clock_stop");
    aoww_core::testkit::steps::hours(&mut w);
    w.day += 1;
    assert_eq!(w.logistics.transit.landings[0].clock, LandingClock { last_hour: 48, work: 15_000_000 });
    let mut restored = w.clone();
    let path = aoww_core::testkit::TempSave::new("current_landing_spirit");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(restored.countries.country_mods[owner as usize].amphibious_invasion, -1.0, "saved spirits rebuild actual speed");
    for world in [&mut w, &mut restored] {
        naval_clock_effect(world, owner, "remove_ideas=clock_stop add_ideas=clock_slow");
    }
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut w));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut restored));
    w.day += 1;
    restored.day += 1;
    assert_eq!(w.logistics.transit.landings[0].clock, LandingClock { last_hour: 72, work: 21_000_000 });
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_invasion_original_general_traits_and_defence_define_overrides() {
    let Some(mut f) = fixture() else { return };
    assert_eq!((f.w.st.defines.amphibious_invade_defend_low, f.w.st.defines.amphibious_invade_defend_high), (1.5, 1.0));
    let original = &f.w.st.border_war_traits.traits["naval_invader"];
    assert_eq!(original.modifiers["amphibious_invasion"], 0.3);
    assert_eq!(original.modifiers["invasion_preparation"], -0.3);
    let ch =
        f.w.people
            .character_data
            .characters
            .iter()
            .position(|c| c.leader.is_some() && f.w.people.characters[f.ger as usize].contains(&c.id))
            .unwrap() as u32;
    let character = f.w.people.character_data.characters[ch as usize].id.clone();
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(f.ger), name: "Landing traits".into() }),
    );
    let army = f.w.army_command.armies.iter().find(|a| a.name == "Landing traits").unwrap().id;
    let id = f.divisions[0];
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Army(aoww_core::sim::ArmyCommand::AddToArmy { owner: CountryId(f.ger), army_id: army, divisions: vec![id] }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(f.ger), army_id: army, general: Some(ch) }),
    );
    assert_eq!(f.w.army_command.armies.iter().find(|a| a.id == army).unwrap().general, Some(ch));
    naval_clock_effect(&mut f.w, f.ger, &format!("{character}={{add_unit_leader_trait=naval_invader}}"));
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&f.w, ch, "naval_invader"));
    let d = f.w.divisions.iter().find(|d| d.id == id).unwrap();
    let m = aoww_core::sim::naval_invasion::naval_landing_modifiers(&f.w, d);
    assert!((m.amphibious_invasion - f.w.countries.country_mods[f.ger as usize].amphibious_invasion - 0.3).abs() < 1e-6);
    assert!((m.invasion_preparation - f.w.countries.country_mods[f.ger as usize].invasion_preparation + 0.3).abs() < 1e-6);
    assert_eq!(aoww_core::sim::naval_invasion::naval_invasion_prepare_days_for(&f.w, CountryId(f.ger), &[id]), 42);
    let plan = create_naval_invasion(&mut f.w, CountryId(f.ger), f.target, &[id]).unwrap();
    assert_eq!(f.w.naval.invasions.iter().find(|p| p.id == plan).unwrap().days_left, 42);
    tick_naval_invasions(&mut f.w);
    assert_eq!(
        aoww_core::sim::naval_invasion::naval_invasion_plan_days_left(&f.w, f.w.naval.invasions.iter().find(|p| p.id == plan).unwrap()),
        41
    );
    let l = Landing::new(id, 0, false);
    assert!((l.progress_with_country(24, &f.w.st.defines, &m) - 0.65).abs() < 1e-6);
    let marshal =
        f.w.people
            .character_data
            .characters
            .iter()
            .enumerate()
            .find(|(index, c)| {
                *index as u32 != ch
                    && c.leader.as_ref().is_some_and(|l| l.is_field_marshal())
                    && f.w.people.characters[f.ger as usize].contains(&c.id)
            })
            .unwrap()
            .0 as u32;
    let marshal_id = f.w.people.character_data.characters[marshal as usize].id.clone();
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(f.ger), name: "Landing marshal".into() }),
    );
    let group = f.w.army_command.army_groups.iter().find(|g| g.name == "Landing marshal").unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetGroupMarshal { owner: CountryId(f.ger), group_id: group, marshal: Some(marshal) }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Army(aoww_core::sim::ArmyCommand::AddArmiesToGroup { owner: CountryId(f.ger), group_id: group, armies: vec![army] }),
    );
    naval_clock_effect(&mut f.w, f.ger, &format!("{marshal_id}={{add_unit_leader_trait=naval_invader}}"));
    let d = f.w.divisions.iter().find(|d| d.id == id).unwrap();
    let combined = aoww_core::sim::naval_invasion::naval_landing_modifiers(&f.w, d);
    assert!((combined.amphibious_invasion - m.amphibious_invasion - 0.15).abs() < 1e-6);
    assert!((combined.invasion_preparation - m.invasion_preparation + 0.15).abs() < 1e-6);
    assert_eq!(aoww_core::sim::naval_invasion::naval_invasion_prepare_days_for(&f.w, CountryId(f.ger), &[id]), 33);
    let preserved = f.w.naval.invasions.iter().find(|p| p.id == plan).unwrap();
    assert_eq!(preserved.preparation_work, 1_000);
    assert_eq!(aoww_core::sim::naval_invasion::naval_invasion_plan_days_left(&f.w, preserved), 32);
    naval_clock_effect(&mut f.w, f.ger, &format!("{marshal_id}={{remove_unit_leader_trait=naval_invader}}"));
    assert_eq!(
        aoww_core::sim::naval_invasion::naval_invasion_plan_days_left(&f.w, f.w.naval.invasions.iter().find(|p| p.id == plan).unwrap()),
        41
    );
    let directory = std::env::temp_dir().join(format!("aoww_landing_defines_{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("landing.lua");
    std::fs::write(&file, "NDefines.NNavy.AMPHIBIOUS_INVADE_DEFEND_LOW=2.0\nNDefines.NNavy.AMPHIBIOUS_INVADE_DEFEND_HIGH=0.8\n").unwrap();
    let definitions = aoww_core::defines::load(&directory).unwrap();
    assert_eq!((definitions.amphibious_invade_defend_low, definitions.amphibious_invade_defend_high), (2.0, 0.8));
    let (a, g) = l.modifiers(24, &definitions);
    assert!((a - 0.3).abs() < 1e-6 && (g - 0.7).abs() < 1e-6, "both defence endpoint overrides reach actual interpolation");
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn marine_divisions_are_those_whose_battalions_are_all_marines() {
    let Some(f) = fixture() else { return };
    let units = &f.w.st.unit_data;
    assert!(units.get("marine").is_some_and(|u| u.marines) && units.get("marine_commando").is_some_and(|u| u.marines));
    assert!(!units.get("infantry").is_some_and(|u| u.marines) && !units.get("paratrooper").is_some_and(|u| u.marines));
    assert!(marines(&f.w, |_| {}).marines_only(units));
    assert!(marines(&f.w, |t| t.engineer = true).marines_only(units), "support companies do not count");
    assert!(!marines(&f.w, |t| t.infantry_battalions = 1).marines_only(units));
    let mut paras = DivisionTemplate { name: "Paras".into(), ..Default::default() };
    paras.set_layout_cells(&[(0, 0, "paratrooper")], units).unwrap();
    assert!(!paras.marines_only(units));
    assert!(!DivisionTemplate::default().marines_only(units));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_landing_leaves_a_record_that_ends_with_the_invasion() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    // The second division is a marine one.
    let m = marines(&f.w, |_| {});
    f.w.training_state.templates[ger as usize].push(m);
    let index = (f.w.training_state.templates[ger as usize].len() - 1) as u8;
    f.w.divisions.iter_mut().find(|d| d.id == f.divisions[1]).unwrap().template_id = index;
    for &d in &f.divisions[..2] {
        f.w.logistics.transit.sailings.push(Sailing { division: d, owner: ger, target, arrive_day: f.w.day, convoys: 1 });
    }
    tick_naval_invasions(&mut f.w);
    assert_eq!(
        f.w.logistics.transit.landings,
        vec![Landing::new(f.divisions[0], f.w.day * 24, false), Landing::new(f.divisions[1], f.w.day * 24, true)]
    );
    // The invasion is over after 48 hours: the record goes on the second day.
    f.w.day += 1;
    tick_naval_invasions(&mut f.w);
    assert_eq!(f.w.logistics.transit.landings.len(), 2);
    f.w.day += 1;
    tick_naval_invasions(&mut f.w);
    assert!(f.w.logistics.transit.landings.is_empty());
    // A paradrop is not an amphibious landing.
    assert!(f.w.logistics.transit.paradrops.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn landed_divisions_fight_with_the_landing_modifiers_through_the_battle_code() {
    let Some(f) = fixture() else { return };
    let w = f.w;
    let n = w.st.map.num_provinces();
    let (mut start, mut list, mut fill) = (vec![0u32; n + 1], vec![0u32; w.divisions.len()], vec![0u32; n + 1]);
    index_divisions(&w.divisions, &mut start, &mut list, &mut fill);
    let named = aoww_core::testkit::equipment::named_division_combat(&w);
    let (mut dmg_org, mut dmg_str) = (vec![0i32; w.divisions.len()], vec![0i32; w.divisions.len()]);
    let id = w.divisions[0].id;
    let mut profile = |landings: &[Landing], hour: u32| {
        let bt = BattleView {
            peace_credit: None,
            intel_credit: None,
            targeted_combat: &[],
            extras: Default::default(),
            active_ciphers: &[],
            paradrops: &[],
            day: 0,
            landings,
            hour,
            divisions: &w.divisions,
            div_start: &start,
            div_list: &list,
            tc: &w.countries.template_combat,
            named_combat: &named,
            orders: &w.combat.order_fields,
            dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut dmg_org),
            dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut dmg_str),
            reserve: None,
        };
        combat::Side::new(&bt, &w.st.defines, &[(0, 1.0, 1.0)], 1000.0, &[], &Default::default()).front[0].1
    };
    let plain = profile(&[], 0);
    let landing = [Landing::new(id, 0, false)];
    let fresh = profile(&landing, 0);
    let day_one = profile(&landing, 24);
    let over = profile(&landing, 48);
    assert!(plain.soft_attack > 0.0 && plain.defense > 0.0 && plain.breakthrough > 0.0);
    // Native bare factors (no unit amphibious bonus): 0.1/0.75 on landing, 0.3/0.625 a day later.
    let bare = Landing::new(id, 0, false);
    let d0 = &w.divisions[0];
    let (ba, bd) = bare.modifiers_with_unit(0, &w.st.defines, &Default::default(), 0.0, 0.0);
    assert!((ba - 0.1).abs() < 1e-5 && (bd - 0.75).abs() < 1e-5, "{ba} {bd}");
    // The battle code adds the template's actual battalion amphibious bonuses (e.g. engineers).
    let combat = w.countries.template_combat[d0.owner.index()][d0.template_id as usize].as_ref().unwrap();
    let (unit_attack, unit_defense) = (combat.amphibious_attack, combat.amphibious_defense);
    let (a0, d0k) = bare.modifiers_with_unit(0, &w.st.defines, &Default::default(), unit_attack, unit_defense);
    let (a1, d1k) = bare.modifiers_with_unit(24, &w.st.defines, &Default::default(), unit_attack, unit_defense);
    for (got, was, k) in [
        (fresh.soft_attack, plain.soft_attack, a0),
        (fresh.hard_attack, plain.hard_attack, a0),
        (fresh.breakthrough, plain.breakthrough, a0),
        (fresh.defense, plain.defense, d0k),
        (day_one.soft_attack, plain.soft_attack, a1),
        (day_one.defense, plain.defense, d1k),
    ] {
        assert!((got - k * was).abs() <= 1e-4 * was.abs().max(1.0), "{got} vs {k} * {was}");
    }
    assert_eq!((over.soft_attack, over.defense), (plain.soft_attack, plain.defense));
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn landing_fights_are_the_same_for_any_thread_count() {
    let Some(_) = fixture() else { return };
    let run = |threads: usize| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut f = fixture().unwrap();
            let (ger, target) = (f.ger, f.target);
            f.w.logistics.transit.sailings.push(Sailing { division: f.divisions[0], owner: ger, target, arrive_day: f.w.day, convoys: 1 });
            for _ in 0..6 {
                aoww_core::sim::world_day::step_day(&mut f.w);
            }
            aoww_core::sim::world_day::checksum(&f.w)
        })
    };
    // The one-worker and eight-worker runs each use their own pool.
    let [one, eight] = aoww_core::testkit::per_thread_count([1, 8], run);
    assert_eq!(one, eight);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_division_arriving_at_a_free_friendly_target_lands_even_when_its_organisation_is_low() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    f.w.logistics.transit.sailings.push(Sailing { division: f.divisions[0], owner: ger, target, arrive_day: f.w.day, convoys: 3 });
    // It won the beach in the hourly fight and was left below the attack threshold.
    f.w.divisions.iter_mut().find(|d| d.id == f.divisions[0]).unwrap().org = 0;
    tick_naval_invasions(&mut f.w);
    let d = f.w.divisions.iter().find(|x| x.id == f.divisions[0]).unwrap();
    assert_eq!(d.loc, target, "it lands on the province that is already ours");
    assert!(f.w.logistics.transit.sailings.is_empty());
    assert_eq!(aoww_core::sim::naval_invasion::free_convoys(&f.w, CountryId(ger)), 1000, "its convoys are free again");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_voyage_with_no_friendly_port_to_return_to_is_lost_without_giving_the_enemy_its_equipment() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    let enemy = (0..f.w.st.n_countries as u16).find(|&c| c != ger && f.w.alive[c as usize]).unwrap();
    f.w.wars.declare(ger, enemy);
    // The target is an enemy province and the port the division left has fallen; no naval base is left.
    f.w.controller[target as usize] = aoww_types::CountryId(enemy);
    f.w.controller[f.from[0] as usize] = aoww_types::CountryId(enemy);
    std::sync::Arc::get_mut(&mut f.w.st).expect("owned").naval_bases.fill(0);
    let id = f.divisions[0];
    f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().org = 0;
    f.w.logistics.transit.sailings.push(Sailing { division: id, owner: ger, target, arrive_day: f.w.day, convoys: 3 });
    let captured = f.w.equipment.captured[enemy as usize];
    tick_naval_invasions(&mut f.w);
    assert!(f.w.logistics.transit.sailings.is_empty());
    assert!(f.w.divisions.iter().all(|d| d.id != id), "the lost division is gone");
    assert_eq!(f.w.equipment.captured[enemy as usize], captured, "nothing is captured from a voyage that was lost");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn orders_skip_the_divisions_at_sea_and_move_the_rest() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    f.w.logistics.transit.sailings.push(Sailing { division: f.divisions[0], owner: ger, target, arrive_day: f.w.day + 3, convoys: 3 });
    let ashore = f.divisions[1];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut f.w,
        &[Command::Army(aoww_core::sim::ArmyCommand::Move { owner: CountryId(ger), divisions: vec![f.divisions[0], ashore], target })],
    );
    let get = |w: &World, id: u32| *w.divisions.iter().find(|x| x.id == id).unwrap();
    assert_eq!(get(&f.w, ashore).order, target, "the division on land took the order");
    assert_ne!(get(&f.w, f.divisions[0]).order, target, "the division at sea did not");
}

/// Germany at war with another country that holds the (German-coast) target with a full division;
/// three German divisions are at sea towards it and arrive today.
fn defended_beach() -> Option<(Fixture, u16, u32)> {
    let mut f = fixture()?;
    let (ger, target) = (f.ger, f.target);
    let enemy =
        (0..f.w.st.n_countries as u16).find(|&c| c != ger && f.w.alive[c as usize] && f.w.divisions.iter().any(|d| d.owner == c)).unwrap();
    f.w.wars.declare(ger, enemy);
    f.w.controller[target as usize] = aoww_types::CountryId(enemy);
    let e = f.w.divisions.iter().position(|d| d.owner == enemy).unwrap();
    let defender = f.w.divisions[e].id;
    f.w.divisions[e].loc = target;
    f.w.divisions[e].strength = FULL;
    f.w.divisions[e].org = FULL;
    for &id in &f.divisions {
        f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().org = FULL;
        f.w.logistics.transit.sailings.push(Sailing { division: id, owner: ger, target, arrive_day: f.w.day, convoys: 4 });
    }
    f.w.logistics.transit.sailings.sort_by_key(|s| s.division);
    aoww_core::testkit::steps::rebuild_front(&mut f.w);
    Some((f, enemy, defender))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_defended_beach_is_fought_for_from_the_sea_and_the_voyages_stay_off_their_home_province() {
    let Some((mut f, enemy, defender)) = defended_beach() else { return };
    let (ger, target) = (f.ger, f.target);
    let strength = |w: &World, id: u32| w.divisions.iter().find(|d| d.id == id).map(|d| d.strength);
    let mut fought = false;
    for _ in 0..4 {
        aoww_core::sim::world_day::step_day(&mut f.w);
        let hurt =
            strength(&f.w, defender).is_none_or(|s| s < FULL) || f.divisions.iter().any(|&id| strength(&f.w, id).is_none_or(|s| s < FULL));
        fought |= hurt;
        for &id in &f.divisions {
            if f.w.logistics.transit.sailings.iter().any(|s| s.division == id) {
                let loc = f.w.divisions.iter().find(|d| d.id == id).unwrap().loc;
                assert!(f.from.contains(&loc), "a division still at sea keeps its home province as a reference only");
                assert_ne!(loc, target, "and never stands on the defended target before winning it");
            }
        }
    }
    assert!(fought, "the defender and the landing force really trade damage");
    // The outcome is one of three: still fighting, won (target ours, those who landed no longer sail), or turned back.
    if f.w.controller[target as usize] == ger {
        for d in f.w.divisions.iter().filter(|d| f.divisions.contains(&d.id) && d.loc == target) {
            assert!(!f.w.logistics.transit.sailings.iter().any(|s| s.division == d.id), "a division that landed is no longer sailing");
        }
    } else {
        assert!(f.w.controller[target as usize] == enemy);
    }
    // Convoys: the stock never drops below what the remaining voyages hold.
    assert!(aoww_core::sim::naval_invasion::free_convoys(&f.w, CountryId(ger)) >= 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn sunk_convoys_are_taken_once_and_shared_among_the_voyages() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    f.w.pools.convoys[ger as usize] = 20;
    for (&id, n) in f.divisions.iter().zip([3u32, 4, 5]) {
        f.w.logistics.transit.sailings.push(Sailing { division: id, owner: ger, target, arrive_day: f.w.day + 5, convoys: n });
    }
    f.w.logistics.transit.sailings.sort_by_key(|s| s.division);
    assert_eq!(aoww_core::sim::naval_invasion::free_convoys(&f.w, CountryId(ger)), 8);
    let reserved = |w: &World| w.logistics.transit.sailings.iter().map(|s| s.convoys as i64).sum::<i64>();
    let before: Vec<i32> = f.divisions.iter().map(|&id| f.w.divisions.iter().find(|d| d.id == id).unwrap().strength).collect();
    let sunk = sink_convoys(&mut f.w, CountryId(ger), 6, None);
    assert_eq!(sunk, 6);
    assert_eq!(f.w.pools.convoys[ger as usize], 14, "the national stock pays once");
    assert!(aoww_core::sim::naval_invasion::free_convoys(&f.w, CountryId(ger)) >= 0, "never more reserved than there are ships");
    assert!(reserved(&f.w) <= 12 && reserved(&f.w) >= 12 - 6, "a voyage only loses what was sunk, at most {sunk}");
    // A voyage that lost ships lost men in proportion; one that did not is untouched.
    for ((&id, n), s0) in f.divisions.iter().zip([3u32, 4, 5]).zip(before) {
        let now = f.w.logistics.transit.sailings.iter().find(|s| s.division == id).unwrap().convoys;
        let s1 = f.w.divisions.iter().find(|d| d.id == id).unwrap().strength;
        if now == n { assert_eq!(s1, s0) } else { assert_eq!(s1 as i64, s0 as i64 * now as i64 / n as i64) }
    }
    // More than the stock cannot be sunk.
    let sunk = sink_convoys(&mut f.w, CountryId(ger), 1000, None);
    assert_eq!(sunk, 6); // Only the remaining voyage hulls were deployed.
    assert_eq!(f.w.pools.convoys[ger as usize], 8); // Idle stock was never exposed.
    assert!(aoww_core::sim::naval_invasion::free_convoys(&f.w, CountryId(ger)) >= 0);
    // A raid in a sea zone no voyage crosses cannot reach any idle or reserved ships.
    f.w.pools.convoys[ger as usize] = 20;
    f.w.logistics.transit.sailings.iter_mut().for_each(|s| s.convoys = 4);
    let zones = f.w.st.num_sea_zones as u16;
    let z = (0..zones).find(|&z| raidable_convoys(&f.w, CountryId(ger), Some(z)) == 0).expect("some sea zone is on no voyage");
    {
        assert_eq!(sink_convoys(&mut f.w, CountryId(ger), 100, Some(z)), 0, "the 12 reserved ships are out of reach");
        assert!(f.w.logistics.transit.sailings.iter().all(|s| s.convoys == 4));
    }
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn a_fought_beach_is_the_same_for_any_thread_count_and_after_a_save() {
    let Some(_) = defended_beach() else { return };
    let run = |threads: usize| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let (mut f, _, _) = defended_beach().unwrap();
            for _ in 0..5 {
                aoww_core::sim::world_day::step_day(&mut f.w);
            }
            aoww_core::sim::world_day::checksum(&f.w)
        })
    };
    // The one-worker and eight-worker runs each use their own pool.
    let [one, eight] = aoww_core::testkit::per_thread_count([1, 8], run);
    assert_eq!(one, eight);
    // Save in the middle of the fight, load and carry on: the same end.
    let (mut f, _, _) = defended_beach().unwrap();
    aoww_core::sim::world_day::step_day(&mut f.w);
    aoww_core::sim::world_day::step_day(&mut f.w);
    let path = aoww_core::testkit::TempSave::new("save");
    aoww_core::sim::save_state::save_to(&f.w, &path).unwrap();
    let (mut loaded, _) = aoww_core::testkit::real_world(WarMode::None).unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&f.w));
    for _ in 0..3 {
        aoww_core::sim::world_day::step_day(&mut f.w);
        aoww_core::sim::world_day::step_day(&mut loaded);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&f.w));
    assert_eq!(loaded.logistics.transit.sailings, f.w.logistics.transit.sailings);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn an_executing_army_plan_gives_no_orders_to_a_division_at_sea() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    let (at_sea, ashore) = (f.divisions[0], f.divisions[1]);
    f.w.logistics.transit.sailings.push(Sailing { division: at_sea, owner: ger, target, arrive_day: f.w.day + 5, convoys: 3 });
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut f.w,
        &[Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Test army".into() })],
    );
    let army = f.w.army_command.armies.iter().find(|a| a.owner == ger && a.name == "Test army").unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut f.w,
        &[Command::Army(aoww_core::sim::ArmyCommand::AddToArmy { owner: CountryId(ger), army_id: army, divisions: vec![at_sea, ashore] })],
    );
    let other = f.from[1];
    f.w.army_command.armies.iter_mut().find(|a| a.id == army).unwrap().plan =
        Some(ArmyPlan { kind: PlanKind::Move, target: other, enemy: NONE, executing: true });
    refresh_armies(&mut f.w);
    let get = |w: &World, id: u32| *w.divisions.iter().find(|x| x.id == id).unwrap();
    assert_eq!(get(&f.w, ashore).order, other, "the division on land follows the plan");
    assert_ne!(get(&f.w, at_sea).order, other, "the one at sea does not");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn hospital_casualties_during_an_actual_seaborne_landing_are_thread_invariant() {
    let Some(f) = fixture() else { return };
    let (ger, target, id) = (f.ger, f.target, f.divisions[0]);
    let mut base = f.w;
    let pol = base.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
    declare_war(&mut base, CountryId(ger), CountryId(pol));
    base.controller[target as usize] = aoww_types::CountryId(pol);
    base.divisions.retain(|d| d.id == id);
    let mut template = DivisionTemplate::standard_infantry();
    template.support_extra |= 1 << 2;
    let manpower = template.manpower_cost_from(&base.st.unit_data);
    base.training_state.templates[ger as usize].push(template);
    let template_id = (base.training_state.templates[ger as usize].len() - 1) as u8;
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut base, CountryId(ger));
    base.divisions[0].template_id = template_id;
    base.divisions[0].exp = 8000;
    base.divisions[0].org = FULL;
    base.divisions[0].strength = FULL;
    for _ in 0..4 {
        let mut defender = aoww_core::testkit::equipment::new_division(&mut base, CountryId(pol), target, DivisionKind::Infantry, 0);
        defender.org = FULL;
        base.divisions.push(defender);
    }
    base.logistics.transit.sailings.push(Sailing { division: id, owner: ger, target, arrive_day: base.day, convoys: 1 });
    aoww_core::testkit::steps::rebuild_front(&mut base);
    let mut checksums = Vec::new();
    for threads in [1, 8] {
        let mut world = base.clone();
        let before = world.pools.manpower[ger as usize] * 1_000_000 + world.countries.trickle_carry[ger as usize];
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut world));
        let d = world.divisions.iter().find(|d| d.id == id).unwrap();
        let lost = FULL - d.strength;
        let returned = world.pools.manpower[ger as usize] * 1_000_000 + world.countries.trickle_carry[ger as usize] - before;
        assert!(lost > 0, "the arriving division suffers real combat casualties at sea");
        assert!(world.logistics.transit.sailings.iter().any(|s| s.division == id), "the defended province prevented a landing");
        assert!(d.exp < 8000, "casualties at sea reduce experience");
        assert_eq!(returned, lost as i64 * manpower * 200);
        println!("threads={threads} lost_strength={lost} returned_millionths={returned} exp={}", d.exp);
        checksums.push(aoww_core::sim::world_day::checksum(&world));
    }
    assert_eq!(checksums[0], checksums[1]);
}

#[path = "naval_invasion_tests/routes_and_trade.rs"]
mod routes_and_trade;
use self::routes_and_trade::routed_fixture;
use aoww_core::testkit::route::seed_route_control;
use aoww_core::testkit::scenarios::raidable_convoys;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::tick_naval_invasions;

#[path = "naval_invasion_tests/gui_preflight.rs"]
mod gui_preflight;
