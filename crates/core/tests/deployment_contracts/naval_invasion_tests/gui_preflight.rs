//! Naval invasion modifiers and planning-gain tests.

use super::{BattleView, Landing, NONE, combat, fixture, routed_fixture, set_define};
use aoww_core::sim::CountryId;
use aoww_core::sim::NO_HOP;
use aoww_core::testkit::logistics::create_naval_invasion;
use aoww_core::testkit::logistics::execute_naval_invasion;
use aoww_core::testkit::scenarios::division_upkeep;
use aoww_core::testkit::steps::tick_naval_invasions;
#[test]
fn naval_invasion_country_speed_and_penalty_reach_hourly_combat() {
    let (mut w, owner, id, _) = routed_fixture();
    w.countries.country_mods[owner as usize].amphibious_invasion = 0.25;
    w.countries.country_mods[owner as usize].amphibious_invasion_defence = 0.15;
    w.countries.country_mods[owner as usize].naval_invasion_penalty = -0.15;
    let landing = Landing::new(id, 0, false);
    let m = w.countries.country_mods[owner as usize];
    assert!((landing.progress_with_country(24, &w.st.defines, &m) - 0.625).abs() < 1e-6);
    let penalty = 1.0 - 0.5 * (1.0 - 0.15 - 0.15 * 3.5);
    assert!((landing.penalty_with_country(&w.st.defines, &m) - penalty).abs() < 1e-6);
    assert_eq!(landing.modifiers_with_country(39, &w.st.defines, &m), (1.0, 1.0));
    let (mut org, mut strength) = (vec![0; w.divisions.len()], vec![0; w.divisions.len()]);
    let named = aoww_core::testkit::equipment::named_division_combat(&w);
    let landings = [landing];
    let bt = BattleView {
        peace_credit: None,
        intel_credit: None,
        targeted_combat: &[],
        extras: combat::CombatExtras { country_mods: &w.countries.country_mods, ..Default::default() },
        active_ciphers: &[],
        paradrops: &[],
        day: 0,
        landings: &landings,
        hour: 24,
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
    let index = w.divisions.iter().position(|d| d.id == id).unwrap();
    let profile = combat::Side::new(&bt, &w.st.defines, &[(index, 1.0, 1.0)], 1000.0, &[], &Default::default()).front[0].1;
    let (mut org, mut strength) = (vec![0; w.divisions.len()], vec![0; w.divisions.len()]);
    let plain_bt = BattleView {
        landings: &[],
        dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut org),
        dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut strength),
        ..bt
    };
    let plain = combat::Side::new(&plain_bt, &w.st.defines, &[(index, 1.0, 1.0)], 1000.0, &[], &Default::default()).front[0].1;
    let attack_scale = (0.2 + 0.8 * 0.625) * penalty;
    assert!((profile.soft_attack - plain.soft_attack * attack_scale).abs() < 1e-4);
    assert!((profile.breakthrough - plain.breakthrough * attack_scale).abs() < 1e-4);
    assert!((profile.defense - plain.defense * (1.5 - 0.5 * 0.625) * penalty).abs() < 1e-4);
    assert_eq!(Landing { marines: true, ..landing }.penalty_with_country(&w.st.defines, &m), 1.0);
}

#[test]
fn naval_invasion_planning_gain_survives_launch_and_landing() {
    let (mut w, owner, id, target) = routed_fixture();
    set_define(&mut w, |d| {
        d.planning_gain = 0.005;
        d.naval_invasion_planning_gain = 0.02;
        d.naval_invasion_planning_malus = 0.25;
    });
    w.countries.country_mods[owner as usize].naval_invasion_planning_bonus_speed = 0.5;
    let index = w.divisions.iter().position(|d| d.id == id).unwrap();
    w.divisions[index].army = NONE;
    w.divisions[index].front = aoww_types::CountryId(NONE);
    w.divisions[index].next = NO_HOP;
    w.divisions[index].order = NO_HOP;
    w.divisions[index].planning = 0;
    let plan = create_naval_invasion(&mut w, CountryId(owner), target, &[id]).unwrap();
    division_upkeep(&mut w);
    assert_eq!(w.divisions[index].planning, 23, "round(0.02*1000*1.5*(1-0.25)); general planning define differs");
    w.naval.invasions[0].days_left = 0;
    execute_naval_invasion(&mut w, CountryId(owner), plan).unwrap();
    assert_eq!(w.divisions[index].planning, 23, "starting a crossing retains its prepared bonus");
    w.day = w.logistics.transit.sailings[0].arrive_day;
    tick_naval_invasions(&mut w);
    assert!(w.logistics.transit.sailings.is_empty());
    assert_eq!(w.divisions[index].planning, 23, "daily landing does not erase the actual planning bonus");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_invasion_real_transport_trees_and_spirit_modifiers() {
    let Some(mut f) = fixture() else { return };
    assert_eq!(f.w.st.defines.amphibious_landing_penalty_decrease, 3.5);
    assert_eq!(f.w.st.defines.naval_invasion_planning_gain, 0.02);
    assert_eq!(f.w.st.defines.naval_invasion_planning_malus, 0.0);
    // Assert the independent values from common/technologies/naval.txt and MTG_naval_Support.txt.
    for (id, prepare, divisions, plans) in [
        ("transport", -30.0, 2.0, 2.0),
        ("landing_craft", -30.0, 2.0, 2.0),
        ("tank_landing_craft", -15.0, 8.0, 4.0),
        ("mtg_transport", -10.0, 2.0, 1.0),
        ("mtg_landing_craft", -10.0, 4.0, 3.0),
        ("mtg_tank_landing_craft", -10.0, 5.0, 4.0),
    ] {
        let ti = f.w.st.tech.index(id).expect("the installed naval tech exists");
        let m = f.w.st.tech.get(ti).unwrap().country_modifiers;
        assert_eq!(
            (m.naval_invasion_prep_days, m.naval_invasion_division_cap, m.naval_invasion_plan_cap),
            (prepare, divisions, plans),
            "{id}"
        );
    }
    let owner = f.ger;
    let mtg = f.w.st.tech.index("mtg_transport").unwrap();
    f.w.research.researched[owner as usize][mtg as usize] = true;
    aoww_core::testkit::steps::refresh_country_mods_of(&mut f.w, owner);
    assert_eq!(
        (
            aoww_core::sim::naval_invasion::naval_invasion_prepare_days(&f.w, CountryId(owner)),
            aoww_core::sim::naval_invasion::naval_invasion_plan_cap(&f.w, CountryId(owner)),
            aoww_core::sim::naval_invasion::naval_invasion_division_cap(&f.w, CountryId(owner))
        ),
        (50, 2, 6)
    );
    assert_eq!(f.w.countries.country_mods[owner as usize].transport_capacity, -0.33);
    f.w.politics.ideas[owner as usize].push("DEN_fromandskorpset_ns".into());
    aoww_core::testkit::steps::refresh_country_mods_of(&mut f.w, owner);
    let m = f.w.countries.country_mods[owner as usize];
    assert_eq!(
        (m.naval_invasion_prep_speed, m.naval_invasion_capacity, m.naval_invasion_penalty, m.amphibious_invasion, m.invasion_preparation),
        (0.15, 5.0, -0.15, 0.15, -0.15)
    );
    assert_eq!(
        aoww_core::sim::naval_invasion::naval_invasion_prepare_days_for(&f.w, CountryId(owner), &f.divisions),
        37,
        "ceil(50 * 0.85 / 1.15)"
    );
    let plan = create_naval_invasion(&mut f.w, CountryId(owner), f.target, &f.divisions).unwrap();
    for _ in 0..37 {
        f.w.day += 1;
        tick_naval_invasions(&mut f.w);
    }
    assert_eq!(
        aoww_core::sim::naval_invasion::naval_invasion_plan_days_left(&f.w, f.w.naval.invasions.iter().find(|p| p.id == plan).unwrap()),
        0
    );
    // Remove the spirit through the same authoritative modifier rebuild.
    f.w.politics.ideas[owner as usize].retain(|id| id != "DEN_fromandskorpset_ns");
    aoww_core::testkit::steps::refresh_country_mods_of(&mut f.w, owner);
    assert_eq!(aoww_core::sim::naval_invasion::naval_invasion_prepare_days(&f.w, CountryId(owner)), 50);
    assert_eq!(
        aoww_core::sim::naval_invasion::naval_invasion_plan_days_left(&f.w, f.w.naval.invasions.iter().find(|p| p.id == plan).unwrap()),
        0
    );
}
