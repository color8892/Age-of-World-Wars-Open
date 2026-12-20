//! Transparent native effect wrapper; no tooltip UI is synthesized.
use aoww_core::sim::WarMode;
use aoww_core::{pdx::ScriptValue, sim::World};
use std::sync::Arc;

use aoww_core::testkit::strict_script as script;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0)
}

#[test]
fn custom_override_tooltip_preserves_country_root_prev_and_effect_order() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"
        set_variable = { sequence = 1 }
        BBB = {
            custom_override_tooltip = {
                tooltip = MY_TOOLTIP
                set_country_flag = wrapper_current
                PREV = { add_to_variable = { sequence = 2 } }
                ROOT = { multiply_variable = { sequence = 3 } }
                custom_override_tooltip = {
                    tooltip = { localization_key = NESTED ANSWER = "42" }
                    PREV = { add_to_variable = { sequence = 4 } }
                }
            }
            PREV = { add_to_variable = { sequence = 5 } }
        }
    "#,
        ),
        0,
    );
    assert!(w.script_vars.flags[1].contains("wrapper_current"));
    assert!(!w.script_vars.flags[0].contains("wrapper_current"));
    assert_eq!(w.script_vars.country_vars[0].get("sequence"), Some(&18.0));
    assert!(!w.script_vars.country_vars[1].contains_key("sequence"));
}

#[test]
fn custom_override_tooltip_matches_hidden_effect_in_state_scope_and_restores_trail() {
    let mut wrapped = world();
    let mut hidden = wrapped.clone();
    let body = r#"capital_scope = {
        WRAPPER = {
            ROOT = { set_country_flag = root_seen }
            PREV = { set_country_flag = previous_country_seen }
            set_state_flag = wrapper_state_seen
        }
    }
    set_country_flag = after_wrapper"#;
    aoww_core::script::effect_dispatch::run_effects(&mut wrapped, &script(&body.replace("WRAPPER", "custom_override_tooltip")), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut hidden, &script(&body.replace("WRAPPER", "hidden_effect")), 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&wrapped), aoww_core::sim::world_day::checksum(&hidden));
    let state = aoww_core::sim::world_map_state::state_of_province(&wrapped, wrapped.capital[0].raw()).unwrap();
    assert!(wrapped.script_vars.state_flags[state].contains("wrapper_state_seen"));
    for flag in ["root_seen", "previous_country_seen", "after_wrapper"] {
        assert!(wrapped.script_vars.flags[0].contains(flag), "{flag}");
    }
}

#[test]
fn custom_override_tooltip_ignores_presentation_blocks_without_skipping_effects() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"custom_override_tooltip = {
        tooltip = { localization_key = TITLE ROOT = { set_country_flag = leaked_tooltip } }
        text = { set_country_flag = leaked_text }
        localization_key = { set_country_flag = leaked_localization }
        set_variable = { sequence = 2 }
        custom_effect_tooltip = { localization_key = DISPLAY set_country_flag = leaked_custom }
        add_to_variable = { sequence = 3 }
    }
    custom_override_tooltip = EMPTY_SCALAR
    custom_override_tooltip = { tooltip = EMPTY }"#,
        ),
        0,
    );
    assert_eq!(w.script_vars.country_vars[0].get("sequence"), Some(&5.0));
    for flag in ["leaked_tooltip", "leaked_text", "leaked_localization", "leaked_custom"] {
        assert!(!w.script_vars.flags[0].contains(flag), "{flag}");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary native radar project and technologies")]
fn native_custom_override_tooltip_radar_project_executes_its_real_technology_reward() {
    let dir = aoww_core::testkit::game_dir().expect("native data required");
    let documentation = std::fs::read_to_string(dir.join("documentation/effects_documentation.md")).unwrap();
    assert!(documentation.contains("Executes the provided effects but with a custom tooltip"));
    let source = std::fs::read_to_string(dir.join("common/special_projects/projects/radar_projects.txt")).unwrap();
    let projects = script(&source);
    let effects = projects
        .get("sp_air_radar")
        .and_then(ScriptValue::as_block)
        .and_then(|b| b.get("project_output"))
        .and_then(ScriptValue::as_block)
        .and_then(|b| b.get("country_effects"))
        .and_then(ScriptValue::as_block)
        .unwrap();
    assert!(effects.get("custom_override_tooltip").is_some());
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native world required");
    let country = w.st.tags.iter().position(|tag| tag == "GER").unwrap() as u16;
    let technology = w.st.tech.techs.iter().position(|tech| tech.id == "radio_detection").unwrap();
    w.research.researched[country as usize][technology] = false;
    aoww_core::script::effect_dispatch::run_effects(&mut w, effects, country);
    assert!(w.research.researched[country as usize][technology]);
}
