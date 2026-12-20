//! Native rates reach country, commander/HQ snapshot and probability consumer.
use aoww_core::sim::DivisionKind;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
#[cfg(test)]
use aoww_core::testkit::scenarios::land_reinforcement_modifiers;
use aoww_core::testkit::scenarios::refresh_country_mods;
use aoww_sim_land::combat;
use std::sync::Arc;

use aoww_core::testkit::strict_script as script;

#[test]
fn land_reinforcement_sources_add_once_and_do_not_leak_to_unassigned_or_other_countries() {
    let (mut w, _, _, id) = aoww_core::testkit::hq::fixture();
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.idea_data).ideas.insert(
        "reinforce_idea".into(),
        aoww_core::ideas_data::IdeaDef { modifiers: [("land_reinforce_rate".into(), 0.02)].into_iter().collect(), ..Default::default() },
    );
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("land_reinforce_rate", 0.04);
    st.tech = Arc::new(aoww_core::tech::TechData {
        techs: vec![aoww_core::tech::Technology { id: "native_key_tech".into(), country_modifiers: m, ..Default::default() }],
        ..Default::default()
    });
    Arc::make_mut(&mut st.border_war_traits).traits.get_mut("actual_unlock").unwrap().modifiers.insert("land_reinforce_rate".into(), 0.03);
    w.politics.ideas[0].push("reinforce_idea".into());
    w.research.researched = vec![vec![true], vec![false]];
    refresh_country_mods(&mut w);
    assert!(aoww_core::modifiers::CountryMods::supports("land_reinforce_rate"));
    assert!((w.countries.country_mods[0].land_reinforce_rate - 0.06).abs() < 1e-6);
    let get = |w: &World, id| land_reinforcement_modifiers(w, 0).into_iter().find(|r| r.0 == id).unwrap().1.unwrap();
    assert!((get(&w, id) - 0.09).abs() < 1e-6, "idea/technology/general each apply once");
    let d = *w.divisions.iter().find(|d| d.id == id).unwrap();
    let mut loose = d;
    loose.id = 999;
    loose.army = NONE;
    w.divisions.push(loose);
    assert!((get(&w, 999) - 0.06).abs() < 1e-6, "unassigned division cannot borrow a commander's trait");
    w.army_command.armies.iter_mut().filter(|a| a.owner == 0).for_each(|a| a.divisions.retain(|v| *v != id));
    assert!((get(&w, id) - 0.06).abs() < 1e-6, "stale army ID does not establish membership");
    w.divisions.iter_mut().find(|d| d.id == 999).unwrap().owner = aoww_types::CountryId(1);
    assert_eq!(get(&w, 999), 0.0);
}

#[test]
fn reinforcement_tech_index_preserves_order_explicit_zero_and_invalid_grants() {
    use aoww_core::sim::CountryId;
    use aoww_core::tech::Technology;
    use aoww_core::testkit::scenarios::country_intel_modifier;

    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let key = "land_reinforce_rate";
    let st = Arc::make_mut(&mut w.st);
    let grants = &mut Arc::make_mut(&mut st.intel_data).visibility.technology_modifiers;
    // The two large grants must cancel before adding the small typed one.
    for (id, amount) in [("large", 1e20), ("cancel", -1e20), ("explicit_zero", 0.0)] {
        grants.insert(id.into(), [(key.into(), amount)].into());
    }
    Arc::make_mut(&mut st.tech).techs = ["large", "cancel", "legacy", "explicit_zero", "invalid"]
        .into_iter()
        .map(|id| Technology {
            id: id.into(),
            country_modifiers: aoww_core::modifiers::CountryMods {
                land_reinforce_rate: if id == "invalid" { f32::NAN } else { 0.25 },
                ..Default::default()
            },
            ..Default::default()
        })
        .collect();
    let rate = |w: &World| country_intel_modifier(w, CountryId(0), key);
    w.research.researched[0] = vec![true, true, true, true, false];
    assert_eq!(rate(&w), Some(0.25));
    w.research.researched[0][4] = true;
    assert_eq!(rate(&w), None);
    w.research.researched[0] = vec![false, false, false, true, false];
    assert_eq!(rate(&w), Some(0.0));
}

#[test]
fn land_reinforcement_unknown_source_is_not_replaced_by_cached_zero_or_an_ability() {
    let (mut w, _, _, id) = aoww_core::testkit::hq::fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("unknown_reinforcement".into(), script("land_reinforce_rate=fixture_missing_rate"));
    w.countries.country_dynamic_mods[0].insert("unknown_reinforcement".into());
    assert_eq!(land_reinforcement_modifiers(&w, 0).into_iter().find(|r| r.0 == id).unwrap().1, None);
}

#[test]
fn land_reinforcement_probability_combines_all_terms_before_one_final_clamp() {
    let d = aoww_core::defines::Defines::default();
    let speed = DivisionKind::Infantry.base_speed_m_h() as f32;
    let p = |initiative, rate| combat::reinforce_chance_with_modifiers(&d, speed, initiative, rate);
    assert!((p(0.0, 0.06) - 0.08).abs() < 1e-6);
    assert_eq!(p(0.0, -0.05), 0.0);
    assert_eq!(p(10.0, -1.0), 1.0, "negative rate is added before clipping the large initiative term");
    assert!((p(0.1, 0.06) - 0.105).abs() < 1e-6);
    assert_eq!(p(0.0, 10.0), 1.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native radio technology and actual modifier catalog")]
fn native_radio_reinforcement_modifier_reaches_research_snapshot_and_full_save_restore() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data REQUIRED");
    let c = data.tag("GER").unwrap();
    let radio = w.st.tech.index("radio").unwrap();
    assert!((w.st.tech.techs[radio as usize].country_modifiers.land_reinforce_rate - 0.02).abs() < 1e-6);
    let id = w.divisions.iter().find(|d| d.owner == c).unwrap().id;
    let rate = |w: &World| land_reinforcement_modifiers(w, 0).into_iter().find(|r| r.0 == id).unwrap().1.unwrap();
    w.research.researched[c as usize][radio as usize] = false;
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, c);
    let before = rate(&w);
    let cached = w.countries.country_mods[c as usize].land_reinforce_rate;
    w.research.researched[c as usize][radio as usize] = true;
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, c);
    assert!((rate(&w) - before - 0.02).abs() < 1e-6);
    assert!((w.countries.country_mods[c as usize].land_reinforce_rate - cached - 0.02).abs() < 1e-6);
    let path = aoww_core::testkit::TempSave::new("native-radio");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.research.researched[c as usize][radio as usize] = false;
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(rate(&restored), rate(&w));
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
}
