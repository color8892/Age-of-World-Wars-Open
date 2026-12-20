//! History selection/constructor witnesses; native acquisition is separate from synthetic scope tests.
use aoww_core::sim::WarMode;
use aoww_core::{game_data::initial_array_effects, pdx::Block};
use std::collections::HashSet;
use std::sync::Arc;

fn history_array_test_source(source: &str) -> Block<'_> {
    let (root, warnings) = aoww_core::pdx::parse(source);
    assert!(warnings.is_empty(), "history fixture must parse: {warnings:?}");
    root
}

#[test]
fn history_array_selection_preserves_date_dlc_state_scope_and_order() {
    let data = aoww_core::testkit::grid_data(8, 4, &["GER", "POL"], 0, 0);
    let source = r#"
        add_to_array = { array = ROOT.locations value = 11 index = 0 }
        1 = { add_to_array = { array = ROOT.locations value = THIS index = 1 } add_political_power = 999 }
        if = { limit = { has_dlc = "Pack" }
            2 = { add_to_array = { array = ROOT.locations value = THIS index = 2 } }
            else = { add_to_array = { array = ROOT.locations value = 22 index = 2 } }
        }
        if = { limit = { unknown_history_gate = yes } add_to_array = { array = ROOT.locations value = 999 } }
        1935.12.1 = { add_to_array = { array = ROOT.locations value = 31 } }
        1935.1.1 = { add_to_array = { array = ROOT.locations value = 30 } }
        1939.1.1 = { add_to_array = { array = ROOT.locations value = 39 } }
        add_to_temp_array = { array = excluded_temp value = 42 }
        set_variable = { unrelated = 100 }
    "#;
    let root = history_array_test_source(source);
    let (none, pending) = initial_array_effects(&root, &data.countries, &HashSet::new(), (1936, 1, 1));
    assert!(pending.iter().any(|n| n.contains("unknown history condition")));
    let (pack, pending) = initial_array_effects(&root, &data.countries, &HashSet::from(["Pack".into()]), (1936, 1, 1));
    assert!(pending.iter().any(|n| n.contains("unknown history condition")));
    assert_eq!((none.len(), pack.len()), (1, 1));
    fn values(script: &aoww_core::pdx::Script) -> Vec<String> {
        let mut out = Vec::new();
        for item in &script.items {
            if item.key.as_deref() == Some("add_to_array") {
                let block = item.value.as_block().expect("array source is a block");
                let value = block
                    .get("value")
                    .or_else(|| {
                        block.items.iter().find(|entry| !matches!(entry.key.as_deref(), Some("array" | "index"))).map(|entry| &entry.value)
                    })
                    .expect("long-form or shorthand array value");
                out.push(
                    value
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| value.as_f64().map(|n| n.to_string()))
                        .expect("selected initializer keeps its actual scalar or typed numeric value"),
                );
            } else if let Some(child) = item.value.as_block() {
                out.extend(values(child));
            }
        }
        out
    }
    assert_eq!(values(&none[0]), ["11", "THIS", "22", "30", "31"]);
    assert_eq!(values(&pack[0]), ["11", "THIS", "THIS", "30", "31"]);
    assert_eq!(pack[0].items[1].key.as_deref(), Some("1"));
    assert_eq!(pack[0].items[2].key.as_deref(), Some("2"));
    let state = pack[0].items[1].value.as_block().unwrap();
    assert_eq!(state.items.len(), 1, "nonarray state effects must not replay");
    assert_eq!(state.items[0].value.as_block().unwrap().get_str("array"), Some("ROOT.locations"));
    assert_eq!(state.items[0].value.as_block().unwrap().get("index").and_then(|v| v.as_f64()), Some(1.0));
    let (before_dates, pending) = initial_array_effects(&root, &data.countries, &HashSet::new(), (1934, 1, 1));
    assert!(pending.iter().any(|n| n.contains("unknown history condition")));
    assert_eq!(values(&before_dates[0]), ["11", "THIS", "22"]);
    let excluded = history_array_test_source(
        r#"
        if = { limit = { has_dlc = "Absent" } if = { limit = { unknown = yes } add_to_array = { hidden = 1 } } }
        1939.1.1 = { if = { limit = { unknown = yes } add_to_array = { future = 1 } } }
        unsupported_wrapper = { 1939.1.1 = { add_to_array = { future_scope = 1 } } }
        unsupported_wrapper = { if = { limit = { has_dlc = "Absent" } add_to_array = { false_scope = 1 } } }
    "#,
    );
    let (effects, pending) = initial_array_effects(&excluded, &data.countries, &HashSet::new(), (1936, 1, 1));
    assert!(effects.is_empty() && pending.is_empty(), "false DLC and future date do not report active unknowns");
    let unknown_chain = history_array_test_source("if={limit={unknown=yes} add_to_array={a=1}} else={add_to_array={a=2}}");
    let (effects, pending) = initial_array_effects(&unknown_chain, &data.countries, &HashSet::new(), (1936, 1, 1));
    assert!(effects.is_empty() && !pending.is_empty(), "unknown chain must neither choose else nor masquerade as known empty");
    let known = history_array_test_source(r#"if={limit={has_dlc="Pack"} add_to_array={a=1} else={add_to_array={a=2}}}"#);
    let (effects, pending) = initial_array_effects(&known, &data.countries, &HashSet::from(["Pack".into()]), (1936, 1, 1));
    assert!(pending.is_empty(), "excluded inline else is not an active unknown");
    assert_eq!(values(&effects[0]), ["1"]);
}

#[test]
fn history_arrays_constructor_replays_only_subset_once_before_mio_admission() {
    let mut data = aoww_core::testkit::grid_data(8, 4, &["GER", "POL"], 1, 1);
    let state = data.states.iter().find(|s| s.owner == Some(0)).unwrap().id;
    let source = format!(
        r#"
        set_political_power = 99999 add_political_power = 99999
        set_variable = {{ untouched = 999 }} set_country_flag = unrelated_history_effect
        {state} = {{ add_to_array = {{ array = ROOT.start_locations value = THIS index = 0 }} }}
        {state} = {{ add_to_array = {{ array = ROOT.start_locations value = THIS index = 1 }} }}
        set_technology = {{ nonexistent_history_tech = 1 }}
        add_to_array = {{ array = portraits value = 0 index = 0 }}
        set_temp_variable = {{ i = 0 }}
        while_loop_effect = {{
            limit = {{ check_variable = {{ i = 12 compare = less_than }} }}
            add_to_array = {{ portraits = 1 }}
            add_to_temp_variable = {{ i = 1 }}
        }}
    "#
    );
    let root = history_array_test_source(&source);
    data.history[0].variables.insert("untouched".into(), 17.0);
    (data.history[0].initial_arrays, data.history[0].initial_array_pending) =
        initial_array_effects(&root, &data.countries, &data.installed_dlcs, (1936, 1, 1));
    assert!(data.history[0].initial_array_pending.is_empty());
    data.mio = Arc::new(aoww_core::mio::from_texts(
        &[],
        &[r#"history_scope_mio = {
        allowed = { original_tag = GER controls_state = GER.start_locations^1 }
        equipment_type = { infantry_equipment }
    }"#
        .into()],
    ));
    let map = Arc::new(aoww_core::testkit::grid_map(8, 4, 0));
    let selected = aoww_core::sim::new_world(map.clone(), &data, WarMode::None, 1.0);
    let mut empty = data;
    empty.history[0].initial_arrays.clear();
    let baseline = aoww_core::sim::new_world(map, &empty, WarMode::None, 1.0);
    assert_eq!(
        selected.script_vars.country_arrays[0]["start_locations"],
        vec![state.to_string(), state.to_string()],
        "scope ID and duplicates, exactly once"
    );
    assert!(baseline.script_vars.country_arrays[0].is_empty());
    let portraits = std::iter::once("0".to_owned()).chain(std::iter::repeat_n("1".to_owned(), 12)).collect::<Vec<_>>();
    assert_eq!(
        selected.script_vars.country_arrays[0]["portraits"], portraits,
        "native-shaped original while AST must append all12 duplicates"
    );
    assert!(!selected.script_vars.country_vars[0].contains_key("i"));
    let fresh = history_array_test_source("check_variable = { i == 0 }");
    assert_eq!(
        aoww_core::script::conditions::trigger(&selected, &aoww_core::pdx::Script::from_block(&fresh, &Default::default()), 0),
        Some(true),
        "temp frame does not leak into later evaluation"
    );
    assert_eq!(selected.politics.political_power, baseline.politics.political_power, "must not replay unrelated PP effects");
    assert_eq!(
        selected.script_vars.country_vars, baseline.script_vars.country_vars,
        "typed history variables must not be replayed or overwritten"
    );
    assert_eq!(selected.script_vars.country_vars[0]["untouched"], 17.0);
    assert_eq!(selected.script_vars.flags, baseline.script_vars.flags, "unrelated flags were not selected");
    assert_eq!(selected.research.researched, baseline.research.researched, "unrelated technology effects were not selected");
    let m = aoww_core::sim::mio::mio_of(&selected, aoww_types::CountryId(0), "history_scope_mio")
        .expect("array must exist before init_mios allowed admission");
    assert!(aoww_core::sim::mio::mio_enabled(&selected, m));
    assert!(aoww_core::sim::mio::mio_of(&baseline, aoww_types::CountryId(0), "history_scope_mio").is_none());
}
