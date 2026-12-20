//! Technology cache refresh; coefficients are synthetic except the explicitly native case.
use super::WarMode;
use super::World;
use crate::sim::CountryId;
use aoww_core::testkit::scenarios::refresh_country_mods;
use aoww_core::testkit::steps::grant_special_project_tech;
use aoww_sim_land::combat;
use std::sync::Arc;

use crate::testkit::strict_script as script;

fn world() -> World {
    let mut data = crate::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    let defaults = crate::modifiers::CountryMods::default();
    let modifiers = crate::modifiers::CountryMods { land_reinforce_rate: 0.07, static_anti_air_hit_chance_factor: 0.3, ..defaults };
    data.tech = crate::tech::TechData {
        techs: vec![crate::tech::Technology { id: "cache_radio".into(), country_modifiers: modifiers, ..Default::default() }],
        id_to_index: [("cache_radio".into(), 0)].into(),
    };
    for history in &mut data.history {
        history.technologies.clear();
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.idea_data).ideas.insert(
        "retained_idea".into(),
        crate::ideas_data::IdeaDef {
            modifiers: [("land_reinforce_rate".into(), 0.03), ("research_speed_factor".into(), 0.11)].into(),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut st.doctrine_data).nodes.insert(
        "retained_doctrine".into(),
        crate::doctrines::DoctrineNode {
            id: "retained_doctrine".into(),
            modifiers: [("land_reinforce_rate".into(), 0.05), ("industrial_capacity_factory".into(), 0.12)].into(),
            ..Default::default()
        },
    );
    w.politics.ideas[0] = vec!["retained_idea".into()];
    w.research.doctrines.grand_doctrines[0] = vec!["retained_doctrine".into()];
    w.research.tech_manual.fill(true);
    refresh_country_mods(&mut w);
    w
}

fn assert_refreshed(w: &World) {
    let m = w.countries.country_mods[0];
    assert!((m.land_reinforce_rate - 0.15).abs() < 1e-6);
    assert!((m.static_anti_air_hit_chance_factor - 0.3).abs() < 1e-6);
    assert!((m.research_speed - 0.11).abs() < 1e-6);
    assert!((m.factory_output - 0.12).abs() < 1e-6);
    // This is the same probability helper used by the actual reserve admission caller.
    let base = combat::reinforce_chance_with_modifiers(&w.st.defines, 4000.0, 0.0, 0.0);
    let actual = combat::reinforce_chance_with_modifiers(&w.st.defines, 4000.0, 0.0, m.land_reinforce_rate);
    assert!((actual - (base + 0.15).min(1.0)).abs() < 1e-6);
    assert_eq!(w.countries.country_mods[1].static_anti_air_hit_chance_factor, 0.0);
}

#[test]
fn technology_country_modifiers_script_natural_project_and_shared_refresh_agree_without_stacking() {
    let base = world();
    let mut results = Vec::new();
    for route in 0..4 {
        let mut w = base.clone();
        match route {
            0 => crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { cache_radio = 1 popup = no }"), 0),
            1 => {
                w.research.current_research[0] = vec![Some((0, 0, 1))];
                aoww_core::testkit::scenarios::research(&mut w);
                assert!(w.research.current_research[0][0].is_none());
            }
            2 => grant_special_project_tech(&mut w, 0, 0),
            _ => {
                w.research.researched[0][0] = true;
                aoww_core::testkit::scenarios::refresh_technology_effects(&mut w, CountryId(0));
            }
        }
        assert!(w.research.researched[0][0]);
        assert_refreshed(&w);
        let expected = w.countries.country_mods[0];
        crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { cache_radio = 1 }"), 0);
        grant_special_project_tech(&mut w, 0, 0);
        aoww_core::testkit::scenarios::refresh_technology_effects(&mut w, CountryId(0));
        assert_eq!(w.countries.country_mods[0], expected, "duplicate route {route}");
        results.push(expected);
    }
    assert!(results.windows(2).all(|pair| pair[0] == pair[1]));
}

#[test]
fn technology_country_modifiers_full_header_reader_rebuilds_tech_idea_and_doctrine_sources() {
    let mut source = world();
    crate::script::effect_dispatch::run_effects(&mut source, &script("set_technology = { cache_radio = 1 }"), 0);
    assert_refreshed(&source);
    let bytes = crate::testkit::encode_world_with_header(&source).unwrap();
    let mut loaded = source.clone();
    loaded.countries.country_mods.fill(Default::default());
    crate::testkit::decode_world(&mut loaded, bytes).unwrap();
    assert_refreshed(&loaded);
    assert_eq!(loaded.countries.country_mods, source.countries.country_mods);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&source));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native technology catalog")]
fn native_technology_country_modifiers_radio_and_static_aa_reach_loaded_refresh_and_reserve_helper() {
    let dir = crate::testkit::game_dir().expect("native data REQUIRED");
    let mut data = crate::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    data.tech = crate::tech::load(&dir).unwrap();
    let radio = data.tech.index("radio").unwrap();
    let aa = data.tech.index("sp_shock_hardening_techniques").unwrap();
    assert_eq!(data.tech.techs[radio as usize].country_modifiers.land_reinforce_rate, 0.02);
    assert_eq!(data.tech.techs[aa as usize].country_modifiers.static_anti_air_hit_chance_factor, 0.3);
    for history in &mut data.history {
        history.technologies.clear();
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    let baseline = combat::reinforce_chance_with_modifiers(&w.st.defines, 4000.0, 0.0, w.countries.country_mods[0].land_reinforce_rate);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { radio = 1 sp_shock_hardening_techniques = 1 }"), 0);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.02);
    assert_eq!(w.countries.country_mods[0].static_anti_air_hit_chance_factor, 0.3);
    let updated = combat::reinforce_chance_with_modifiers(&w.st.defines, 4000.0, 0.0, w.countries.country_mods[0].land_reinforce_rate);
    assert!((updated - baseline - 0.02).abs() < 1e-6);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { radio = 1 sp_shock_hardening_techniques = 1 }"), 0);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.02);
    assert_eq!(w.countries.country_mods[0].static_anti_air_hit_chance_factor, 0.3);
}
