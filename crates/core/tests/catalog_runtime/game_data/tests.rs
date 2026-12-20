use super::CountryElections;
use super::find_initial_autonomy;
use super::find_puppets;
use super::initial_cosmetic_tag;
use super::initial_elections;
use super::initial_history_value;
use super::initial_special_projects;
use super::load_autonomy_states;
use super::load_wargoal_types;
use super::parse_state;
use aoww_core::game_data::test_runtime::load_countries;
use aoww_core::game_data::test_runtime::load_history;
use aoww_core::pdx;
use std::collections::HashMap;
use std::collections::HashSet;

#[test]
fn history_variables_copy_and_apply_arithmetic_in_file_order() {
    let (root, _) = crate::pdx::parse(
        r#"
set_variable = { FIN_cost = 30 }
set_variable = { FIN_cost_trigger = FIN_cost }
add_to_variable = { FIN_cost_trigger = -1 }
set_variable = { var = ratio value = 4 }
multiply_variable = { ratio = FIN_cost }
divide_variable = { ratio = 0 }
subtract_from_variable = { fresh = 2 }
set_variable = { cap = 7.6 }
clamp_variable = { var = cap min = 1 max = FIN_cost_trigger }
round_variable = cap
set_variable = { unknown_copy = NOT_A_VARIABLE }
if = { limit = { has_dlc = "X" } add_to_variable = { FIN_cost = 5 } }
"#,
    );
    let mut vars = std::collections::HashMap::new();
    super::find_variables(&root, &mut vars);
    let get = |k: &str| vars.get(k).copied();
    assert_eq!(get("FIN_cost_trigger"), Some(29.0), "copied, then reduced");
    assert_eq!(get("ratio"), Some(120.0), "division by zero is skipped");
    assert_eq!(get("fresh"), Some(-2.0), "an unset variable starts from 0");
    assert_eq!(get("cap"), Some(8.0));
    assert_eq!(get("unknown_copy"), None, "an unresolvable operand is not guessed");
    assert_eq!(get("FIN_cost"), Some(35.0));
}

#[test]
fn history_variables_follow_scripted_effect_calls() {
    let (effects_root, _) = crate::pdx::parse(
        "AUS_set_army_defaults = { set_variable = { AUS_army_mobilization_speed = 0 } nested_call = yes } nested_call = { add_to_variable = { depth = 1 } } loop_a = { loop_a = yes }",
    );
    let effects: std::collections::HashMap<String, &crate::pdx::Block> =
        effects_root.items.iter().filter_map(|i| Some((i.key?.to_ascii_lowercase(), i.value.as_block()?))).collect();
    let (root, _) =
        crate::pdx::parse("AUS_set_army_defaults = yes set_variable = { own = 2 } unknown_effect = yes loop_a = yes not_a_call = no");
    let mut vars = std::collections::HashMap::new();
    super::find_variables_following(&root, &mut vars, &effects, 0);
    assert_eq!(vars.get("AUS_army_mobilization_speed"), Some(&0.0), "a called scripted effect sets its variables");
    assert_eq!(vars.get("depth"), Some(&1.0), "nested calls are followed");
    assert_eq!(vars.get("own"), Some(&2.0));
    assert_eq!(vars.len(), 3, "unknown calls add nothing and a self-call terminates");
}

#[test]
fn army_history_selects_owned_dlc_branch_and_only_start_date() {
    let (root, warnings) = crate::pdx::parse(
        r#"
            if = { limit = { NOT = { has_dlc = "No Step Back" } } set_oob = GER_1936 }
            if = { limit = { has_dlc = "No Step Back" } set_oob = GER_1936_nsb }
            if = { limit = { unknown_gate = yes } set_oob = UNKNOWN }
            else = { set_oob = UNKNOWN_ELSE }
            create_dynamic_country = { set_oob = FOREIGN }
            1939.1.1 = { set_oob = GER_1939 }
        "#,
    );
    assert!(warnings.is_empty());
    assert_eq!(initial_history_value(&root, &HashSet::new(), (1936, 1, 1), "set_oob").as_deref(), Some("GER_1936"));
    assert_eq!(
        initial_history_value(&root, &HashSet::from(["No Step Back".into()]), (1936, 1, 1), "set_oob").as_deref(),
        Some("GER_1936_nsb")
    );
    assert_eq!(initial_history_value(&root, &HashSet::new(), (1939, 1, 1), "set_oob").as_deref(), Some("GER_1939"));
    let (alias, _) = crate::pdx::parse("oob = LEGACY\n1939.1.1 = { oob = FUTURE }");
    assert_eq!(
        initial_history_value(&alias, &HashSet::new(), (1936, 1, 1), "set_oob")
            .or_else(|| initial_history_value(&alias, &HashSet::new(), (1936, 1, 1), "oob"))
            .as_deref(),
        Some("LEGACY")
    );
}
#[test]
fn naval_history_selects_owned_dlc_branch_and_only_start_date() {
    let (root, _) = crate::pdx::parse(
        r#"
            IF = { limit = { not = { has_dlc = "Man the Guns" } }
                set_naval_oob = GER_1936
                else = { set_naval_oob = GER_1936_mtg }
            }
            1939.1.1 = { set_naval_oob = GER_1939 }
        "#,
    );
    assert_eq!(initial_history_value(&root, &HashSet::new(), (1936, 1, 1), "set_naval_oob").as_deref(), Some("GER_1936"));
    assert_eq!(
        initial_history_value(&root, &HashSet::from(["Man the Guns".into()]), (1936, 1, 1), "set_naval_oob").as_deref(),
        Some("GER_1936_mtg")
    );
    assert_eq!(initial_history_value(&root, &HashSet::new(), (1939, 1, 1), "set_naval_oob").as_deref(), Some("GER_1939"));
}

#[test]
fn historical_special_projects_keep_order_dlc_branch_and_start_date_only() {
    let (root, warnings) = crate::pdx::parse(
        r#"
            complete_special_project = sp:sp_base
            if = { limit = { has_dlc = "Man the Guns" }
                complete_special_project = { project = sp:sp_mtg scientist = FRA_scientist }
                else = { complete_special_project = sp:sp_legacy }
            }
            if = { limit = { has_dlc = "Gotterdammerung" }
                complete_special_project = sp:sp_dlc
            }
            if = { limit = { unknown_gate = yes }
                complete_special_project = sp:sp_unknown
                else = { complete_special_project = sp:sp_unknown_else }
            }
            1939.1.1 = { complete_special_project = sp:sp_future }
            1935.1.1 = { complete_special_project = sp:sp_past }
        "#,
    );
    assert!(warnings.is_empty());

    let project_ids = |scripts: &[crate::pdx::Script]| -> Vec<String> {
        scripts
            .iter()
            .filter_map(|script| {
                let effect = script.items.first()?;
                match &effect.value {
                    crate::pdx::ScriptValue::Scalar(value) | crate::pdx::ScriptValue::OriginalScalar(value) => Some(value.clone()),
                    crate::pdx::ScriptValue::Block(block) => block.get_str("project").map(str::to_owned),
                }
            })
            .collect()
    };
    let no_mtg = initial_special_projects(&root, &HashSet::new(), (1936, 1, 1));
    assert_eq!(project_ids(&no_mtg), vec!["sp:sp_base", "sp:sp_legacy", "sp:sp_past"]);
    let mtg = initial_special_projects(&root, &HashSet::from(["Man the Guns".into()]), (1936, 1, 1));
    assert_eq!(project_ids(&mtg), vec!["sp:sp_base", "sp:sp_mtg", "sp:sp_past"]);
    assert!(
        mtg[1].items[0].value.as_block().is_some_and(|block| block.get_str("scientist") == Some("FRA_scientist")),
        "retain the original completion payload"
    );
    let both = initial_special_projects(&root, &HashSet::from(["Man the Guns".into(), "Gotterdammerung".into()]), (1936, 1, 1));
    assert_eq!(project_ids(&both), vec!["sp:sp_base", "sp:sp_mtg", "sp:sp_dlc", "sp:sp_past"]);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn cosmetic_history_selects_dlc_chains_and_past_dates_without_leaking_scopes() {
    let source = r#"set_cosmetic_tag = BASE
            IF = { limit = { has_dlc = "Pack" } set_cosmetic_tag = DLC }
            else_if = { limit = { always = yes } set_cosmetic_tag = NO_DLC }
            else = { set_cosmetic_tag = WRONG }
            if = { limit = { unknown_gate = yes } set_cosmetic_tag = UNKNOWN }
            else = { set_cosmetic_tag = UNKNOWN_ELSE }
            create_dynamic_country = { set_cosmetic_tag = FOREIGN }
            1939.1.1 = { set_cosmetic_tag = FUTURE }
            1935.1.1 = { if = { limit = { has_dlc = "Pack" } set_cosmetic_tag = PAST } }
        "#;
    let (root, _) = pdx::parse(source);
    assert_eq!(initial_cosmetic_tag(&root, &HashSet::new(), (1936, 1, 1)).as_deref(), Some("NO_DLC"));
    assert_eq!(initial_cosmetic_tag(&root, &HashSet::from(["Pack".into()]), (1936, 1, 1)).as_deref(), Some("PAST"));
    assert_eq!(initial_cosmetic_tag(&root, &HashSet::new(), (1939, 1, 1)).as_deref(), Some("FUTURE"));
    let Some(dir) = crate::testkit::game_dir() else {
        return;
    };
    let text = pdx::read_text(&dir.join("history/countries/CAN - Canada.txt")).unwrap();
    let (root, _) = pdx::parse(&text);
    assert_eq!(initial_cosmetic_tag(&root, &HashSet::new(), (1936, 1, 1)).as_deref(), Some("CAN_ALY"));
    assert_eq!(initial_cosmetic_tag(&root, &HashSet::from(["Together for Victory".into()]), (1936, 1, 1)).as_deref(), Some("CAN_UK"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_history_state_impassable_flag_is_loaded() {
    let Some(game_dir) = crate::testkit::game_dir() else {
        return;
    };
    let path = game_dir.join("history/states/1022 - Interior Borneo.txt");
    let text = pdx::read_text(&path).expect("vanilla state 1022 history file");
    let (root, warnings) = pdx::parse(&text);
    assert!(warnings.is_empty(), "state 1022 parse warnings: {warnings:?}");
    let state = parse_state(&root, &HashMap::new()).expect("state 1022 parses").expect("state 1022");
    assert_eq!(state.id, 1022);
    assert!(state.impassable, "state-level history flag must reach StateDef");
}

#[test]
fn autonomy_history_skips_later_start_dates_and_resolves_free_subjects() {
    let (root, _) = pdx::parse(
        r#"
            set_autonomy = { target = CAN autonomous_state = autonomy_dominion freedom_level = 0.4 }
            1939.1.1 = { set_autonomy = { target = CAN autonomous_state = autonomy_free } }
            set_autonomy = { target = COG autonomous_state = autonomy_free }
        "#,
    );
    let mut autonomy = std::collections::BTreeMap::new();
    find_initial_autonomy(&root, &mut autonomy);
    assert_eq!(autonomy["CAN"].state, "autonomy_dominion");
    assert_eq!(autonomy["CAN"].freedom_level, Some(0.4));
    assert_eq!(autonomy["COG"].state, "autonomy_free");
    let mut puppets = Vec::new();
    find_puppets(&root, &mut puppets);
    assert!(!puppets.contains(&"COG".to_owned()));
    assert!(puppets.contains(&"CAN".to_owned()));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_autonomy_definitions_load_in_threshold_order() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let levels = load_autonomy_states(&dir).unwrap();
    let rank = |id: &str| levels.iter().find(|level| level.id == id).map(|level| level.min_freedom_level);
    assert!(rank("autonomy_integrated_puppet").is_some());
    assert_eq!(rank("autonomy_free"), Some(1.0));
    assert!(levels.windows(2).all(|pair| pair[0].min_freedom_level <= pair[1].min_freedom_level));
    let dominion = levels.iter().find(|level| level.id == "autonomy_dominion").unwrap();
    assert_eq!(dominion.peace_score_ratio_transferred_to_overlord, 0.05);
    assert_eq!(levels.iter().find(|level| level.id == "autonomy_puppet").unwrap().peace_score_ratio_transferred_to_overlord, 0.1);
    assert!(dominion.allowed.is_some(), "DLC and country gates are retained");
    assert!(dominion.can_take_level.is_some(), "focus-based promotion gates are retained");
    assert!(dominion.can_lose_level.is_some(), "demotion gates are retained");
    assert_eq!(levels.iter().find(|level| level.id == "autonomy_reichskommissariat").unwrap().autonomy_gain_global_factor, -0.3);
    assert!(
        levels.iter().find(|level| level.id == "autonomy_puppet").unwrap().can_master_build_for_us,
        "puppets let their master build for them"
    );
    assert!(!levels.iter().find(|level| level.id == "autonomy_dominion").unwrap().can_master_build_for_us, "dominions do not");
    let defines = crate::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(defines.autonomy_level_change_sanctuary, 30);
    assert_eq!(defines.autonomy_level_change_pp_cost_base, 50.0);
    assert_eq!(defines.autonomy_level_change_pp_free, 300);
    assert_eq!(defines.max_score_diff_to_change_autonomy, 10.0);
    assert_eq!(defines.resource_sent_autonomy_daily_factor, 0.005);
    assert_eq!(defines.master_build_autonomy_factor, -0.7);
    assert_eq!(defines.autonomous_total_score, 5000);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn loads_installed_dlcs_and_leaders() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    // The DLCs are merged into the base data; `builtin_dlc.txt` names them, so has_dlc holds.
    let dlcs: HashSet<String> = crate::data_mount::inventory(&dir).unwrap().into_iter().map(|p| p.name).collect();
    for name in [
        "Together for Victory",
        "Death or Dishonor",
        "Waking the Tiger",
        "Man the Guns",
        "No Step Back",
        "By Blood Alone",
        "Gotterdammerung",
    ] {
        assert!(dlcs.contains(name), "{name}");
    }

    let (countries, _) = load_countries(&dir);
    let start_tables = crate::start_tables::StartTables::load(&dir).unwrap();
    let history = load_history(&dir, &countries, &dlcs, &start_tables);
    let ger_idx = countries.iter().position(|c| c.tag == "GER").unwrap();
    let ger_leader = history[ger_idx].leader.as_ref().unwrap();
    assert!(ger_leader.traits.iter().any(|t| t == "GER_der_fuhrer"));

    let usa_idx = countries.iter().position(|c| c.tag == "USA").unwrap();
    assert!(history[usa_idx].variables.contains_key("senators_support"));
}

#[test]
fn set_politics_election_fields_parse_first_undated_block() {
    let (root, _) = pdx::parse(
        r#"
            set_politics = {
                ruling_party = democratic
                last_election = "1932.11.8"
                election_frequency = 48
                elections_allowed = yes
            }
            1939.1.1 = { set_politics = { last_election = "1936.11.3" election_frequency = 48 elections_allowed = yes } }
        "#,
    );
    assert_eq!(
        initial_elections(&root),
        Some(CountryElections { allowed: true, frequency_months: Some(48), last_election: Some((1932, 11, 8)) }),
        "the dated 1939 block sets up a later start date, not 1936"
    );

    let (root, _) = pdx::parse(
        r#"
            set_politics = {
                ruling_party = neutrality
                last_election = "1936.1.1"
                elections_allowed = no
            }
        "#,
    );
    assert_eq!(
        initial_elections(&root),
        Some(CountryElections { allowed: false, frequency_months: None, last_election: Some((1936, 1, 1)) }),
        "HAW's shape: allowed `no` without a frequency still keeps the anchor"
    );

    let (root, _) = pdx::parse("set_politics = { ruling_party = fascism }");
    assert_eq!(initial_elections(&root), None, "no election fields, no elections");

    let (root, _) = pdx::parse("set_politics = { election_frequency = 48 elections_allowed = yes }");
    assert_eq!(
        initial_elections(&root),
        Some(CountryElections { allowed: true, frequency_months: Some(48), last_election: None }),
        "a missing last_election still yields a usable cadence"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_wargoal_data_carries_the_native_expire_column() {
    let dir = crate::testkit::game_dir().expect("native wargoal expiry sources");
    let types = load_wargoal_types(&dir).unwrap();
    let expire = |id: &str| types.iter().find(|t| t.id == id).map(|t| t.expire_days);
    assert_eq!(types.len(), 10, "the vanilla file defines ten goal types");
    assert_eq!(expire("take_state"), Some(Some(60)));
    assert_eq!(expire("take_state_focus"), Some(Some(730)));
    assert_eq!(expire("puppet_wargoal_focus"), Some(Some(730)));
    assert_eq!(expire("liberate_wargoal"), Some(Some(730)));
    for id in ["take_claimed_state", "take_core_state", "annex_everything", "civil_war", "topple_government", "independence_wargoal"] {
        assert_eq!(expire(id), Some(None), "{id} sets no expire and never lapses");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_country_histories_parse_their_election_settings() {
    let Some(dir) = crate::testkit::game_dir() else {
        return;
    };
    let elections_of = |file: &str| {
        let text = pdx::read_text(&dir.join("history/countries").join(file)).unwrap();
        let (root, _) = pdx::parse(&text);
        initial_elections(&root)
    };
    assert_eq!(
        elections_of("USA - USA.txt"),
        Some(CountryElections { allowed: true, frequency_months: Some(48), last_election: Some((1932, 11, 8)) })
    );
    assert_eq!(
        elections_of("FRA - France.txt"),
        Some(CountryElections { allowed: true, frequency_months: Some(48), last_election: Some((1932, 5, 1)) })
    );
    assert_eq!(
        elections_of("HUN - Hungary.txt").as_ref().map(|e| (e.allowed, e.frequency_months)),
        Some((true, Some(48))),
        "a non-democratic country may still allow elections"
    );
    assert_eq!(elections_of("GER - Germany.txt").as_ref().map(|e| e.allowed), Some(false));
    assert_eq!(
        elections_of("LIT - Lithuania.txt").as_ref().map(|e| e.last_election),
        Some(Some((1926, 5, 8))),
        "anchors before the 1936 campaign start exist and must not be clamped away"
    );
    assert_eq!(elections_of("HAW - Hawaii.txt").as_ref().map(|e| (e.allowed, e.frequency_months)), Some((false, None)));
    assert_eq!(
        elections_of("TUR - Turkey.txt"),
        Some(CountryElections { allowed: true, frequency_months: None, last_election: Some((1935, 2, 8)) }),
        "TUR's frequency sits in the dated 1939 block, so the 1936 book has none"
    );

    // Vanilla invariant: countries that allow elections write a frequency,
    // except TUR — its only `election_frequency` sits in the dated 1939
    // block, so the 1936 book allows elections without a cadence. The
    // world layer treats a missing cadence as unscheduled (no invented
    // default); see docs/country.md#elections.
    let mut allowing = 0;
    let mut without_frequency = Vec::new();
    for entry in std::fs::read_dir(dir.join("history/countries")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "txt") {
            continue;
        }
        let text = pdx::read_text(&path).unwrap();
        let (root, _) = pdx::parse(&text);
        if let Some(e) = initial_elections(&root)
            && e.allowed
        {
            allowing += 1;
            if e.frequency_months.is_none() {
                without_frequency.push(path.file_name().unwrap().to_string_lossy().into_owned());
            }
        }
    }
    assert_eq!(allowing, 195, "the vanilla 1936 start allows elections in 195 countries");
    assert_eq!(without_frequency, vec!["TUR - Turkey.txt".to_owned()]);
}
