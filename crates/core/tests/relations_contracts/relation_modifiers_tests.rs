//! Bilateral license modifiers: actual effects, live relation gates and saves.
//! Duplicate identities test the engine retry contract, not native stacking.
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::{KINDS, WarMode};
use aoww_core::testkit::steps::ai_license_acceptance;
use aoww_core::testkit::steps::license_line_speed;
use aoww_core::testkit::steps::license_train_line_speed;
use aoww_core::testkit::steps::relation_license_modifier;
use aoww_core::testkit::steps::tick_license_replies;
use aoww_sim_politics::relation_modifiers::change_relation_modifier;
use std::collections::HashMap;
use std::sync::Arc;

use aoww_core::testkit::script;

fn add_definition(w: &mut World, id: &str, text: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).static_modifier_scripts.insert(id.into(), script(text));
}

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.factions.leader.fill(None);
    add_definition(
        &mut w,
        "peace",
        "valid_relation_trigger = { FROM = { NOT = { has_war_with = ROOT } } } ai_license_acceptance = 20 license_production_speed = 0.25 license_tech_difference_speed = 0.25",
    );
    add_definition(
        &mut w,
        "faction",
        "valid_relation_trigger = { FROM = { is_in_faction_with = ROOT } } ai_license_acceptance = 100 license_production_speed = 0.1",
    );
    add_definition(
        &mut w,
        "direction",
        "valid_relation_trigger = { ROOT = { original_tag = AAA } FROM = { original_tag = BBB } } ai_license_acceptance = 7",
    );
    add_definition(&mut w, "unknown_gate", "valid_relation_trigger = { unsupported_relation_probe = yes } ai_license_acceptance = 999");
    add_definition(&mut w, "unknown_value", "valid_relation_trigger = { always = yes } ai_license_acceptance = missing_relation_value");
    w
}

#[test]
fn relation_license_actual_script_effects_are_directional_and_retry_idempotent() {
    let mut w = fixture();
    let plain = ai_license_acceptance(&w, CountryId(1), CountryId(0), None);
    let reverse = ai_license_acceptance(&w, CountryId(0), CountryId(1), None);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_relation_modifier = { target = BBB modifier = peace }"), 0);
    assert_eq!(w.diplomacy.relation_modifiers, vec![(0, 1, "peace".into())]);
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "ai_license_acceptance"), Some(20.0));
    assert_eq!(ai_license_acceptance(&w, CountryId(1), CountryId(0), None), plain + 20.0);
    assert_eq!(ai_license_acceptance(&w, CountryId(0), CountryId(1), None), reverse);
    assert_eq!(relation_license_modifier(&w, CountryId(0), 2, "license_production_speed"), Some(0.0));
    assert_eq!(relation_license_modifier(&w, CountryId(1), 0, "license_production_speed"), Some(0.0));
    let once = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_relation_modifier = { target = BBB modifier = peace }"), 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), once);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_relation_modifier = { target = CCC modifier = peace }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_relation_modifier = { target = BBB modifier = peace }"), 0);
    assert_eq!(w.diplomacy.relation_modifiers, vec![(0, 2, "peace".into())]);
    assert_eq!(ai_license_acceptance(&w, CountryId(1), CountryId(0), None), plain);
    let removed = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_relation_modifier = { target = BBB modifier = peace }"), 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), removed);
}

#[test]
fn relation_license_root_from_and_war_faction_gates_recompute_without_destroying_identity() {
    let mut w = fixture();
    assert!(change_relation_modifier(&mut w, CountryId(0), 1, "direction", false));
    assert!(change_relation_modifier(&mut w, CountryId(1), 0, "direction", false));
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "ai_license_acceptance"), Some(7.0));
    assert_eq!(relation_license_modifier(&w, CountryId(1), 0, "ai_license_acceptance"), Some(0.0));
    assert!(change_relation_modifier(&mut w, CountryId(0), 1, "peace", false));
    assert!(change_relation_modifier(&mut w, CountryId(0), 1, "faction", false));
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "license_production_speed"), Some(0.25));
    w.diplomacy.factions.leader[0] = Some(1);
    w.diplomacy.factions.leader[1] = Some(1);
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "license_production_speed"), Some(0.35));
    w.diplomacy.factions.leader.fill(None);
    w.wars.declare(0, 1);
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "license_production_speed"), Some(0.0));
    assert!(
        w.diplomacy.relation_modifiers.contains(&(0, 1, "peace".into())),
        "invalidated trigger disables consumption; it does not invent a removal event"
    );
}

#[test]
fn relation_license_unknown_trigger_or_value_cannot_grant_ai_access() {
    for id in ["unknown_gate", "unknown_value"] {
        let mut w = fixture();
        let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
        d.license_accept_opinion = 0.0;
        d.license_accept_tech_base = 1;
        d.license_accept_same_faction = 0;
        d.license_accept_puppet = 0;
        assert!(change_relation_modifier(&mut w, CountryId(0), 1, "peace", false));
        assert!(
            ai_license_acceptance(&w, CountryId(1), CountryId(0), None) > 0.0,
            "known baseline would approve without the unresolved relation"
        );
        assert!(change_relation_modifier(&mut w, CountryId(0), 1, id, false));
        assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "ai_license_acceptance"), None);
        assert_ne!(
            ai_license_acceptance(&w, CountryId(1), CountryId(0), None).partial_cmp(&0.0),
            Some(std::cmp::Ordering::Greater),
            "unknown score may be NaN but must fail the actual positive acceptance predicate"
        );
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(1))
            .unwrap();
        w.day += 1;
        tick_license_replies(&mut w);
        assert!(
            !aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(0), aoww_types::CountryId(1)),
            "unknown bilateral value cannot automatically approve a real request"
        );
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native static relation scripts and train license consumer")]
fn relation_license_native_static_definition_reaches_selected_train_speed_once() {
    let (mut w, data) =
        aoww_core::testkit::real_world(WarMode::None).expect("native install required (real-data-tests / AOWW_REQUIRE_DATA)");
    let (buyer, seller) = (data.tag("HUN").unwrap(), data.tag("GER").unwrap());
    let c = buyer as usize;
    w.diplomacy.relation_modifiers.clear();
    w.commerce.equipment_market.licenses.clear();
    w.diplomacy.factions.leader.fill(None);
    w.countries.country_mods[c] = Default::default();
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[c]) {
        if tech.enables.iter().any(|m| m.starts_with("train_equipment_")) {
            *done = tech.enables.iter().any(|m| m == "train_equipment_1");
        }
    }
    assert!(w.st.intel_data.static_modifier_scripts.contains_key("ROM_license_german_equipment"));
    assert!(aoww_core::testkit::steps::create_license(&mut w, seller, buyer, "train_equipment_2", 1.0));
    let before = license_train_line_speed(&w, c);
    let acceptance = ai_license_acceptance(&w, CountryId(seller), CountryId(buyer), None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_relation_modifier = { target = GER modifier = ROM_license_german_equipment }"),
        buyer,
    );
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), seller, "ai_license_acceptance"), Some(20.0));
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), seller, "license_production_speed"), Some(0.25));
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), seller, "license_tech_difference_speed"), Some(0.25));
    assert_eq!(ai_license_acceptance(&w, CountryId(seller), CountryId(buyer), None), acceptance + 20.0);
    let d = &w.st.defines;
    let expected_delta = 0.25 - 4.0 * d.license_speed_per_year as f64 * 0.25;
    assert!(
        (license_train_line_speed(&w, c) - before - expected_delta).abs() < 1e-8,
        "real selected train consumes both relation speed terms once"
    );
    assert_eq!(license_line_speed(&w, c), [1.0; KINDS]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("remove_relation_modifier = { target = GER modifier = ROM_license_german_equipment }"),
        buyer,
    );
    assert!((license_train_line_speed(&w, c) - before).abs() < 1e-9);
}

#[test]
fn relation_license_unknown_or_recursive_gate_and_malformed_effect_stay_atomic() {
    let mut w = fixture();
    add_definition(
        &mut w,
        "cycle",
        "valid_relation_trigger = { has_relation_modifier = { target = BBB modifier = cycle } } ai_license_acceptance = 200",
    );
    assert!(change_relation_modifier(&mut w, CountryId(0), 1, "cycle", false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_relation_modifier = { target = BBB modifier = cycle }"), 0), None);
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "ai_license_acceptance"), None);
    assert_eq!(
        relation_license_modifier(&w, CountryId(0), 1, "ai_license_acceptance"),
        None,
        "guard is restored after each unresolved evaluation"
    );
    change_relation_modifier(&mut w, CountryId(0), 1, "cycle", true);
    let before = aoww_core::sim::world_day::checksum(&w);
    for text in [
        "add_relation_modifier = { target = missing modifier = peace }",
        "add_relation_modifier = { target = BBB modifier = unknown }",
        "add_relation_modifier = { target = BBB modifier = peace days = 2 }",
        "add_relation_modifier = { target = BBB target = CCC }",
        "add_relation_modifier = { target = ROOT modifier = peace }",
    ] {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(text), 0);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_relation_modifier = { target = BBB modifier = peace }"), 0);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_relation_modifier = { target = BBB modifier = peace }"), 0),
        Some(true)
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_relation_modifier = { target = CCC modifier = peace }"), 0),
        Some(false)
    );
}

#[test]
fn relation_license_actual_ai_reply_obeys_positive_and_negative_bilateral_scores() {
    let mut w = fixture();
    add_definition(&mut w, "negative", "ai_license_acceptance = -100");
    add_definition(&mut w, "positive", "ai_license_acceptance = 200");
    change_relation_modifier(&mut w, CountryId(0), 1, "negative", false);
    assert!(ai_license_acceptance(&w, CountryId(1), CountryId(0), None) < 0.0);
    aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(1)).unwrap();
    w.day = 1;
    tick_license_replies(&mut w);
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(0), aoww_types::CountryId(1)));
    assert!(w.commerce.equipment_market.production_licensing.requests.is_empty());
    change_relation_modifier(&mut w, CountryId(0), 1, "positive", false);
    assert!(ai_license_acceptance(&w, CountryId(1), CountryId(0), None) > 0.0);
    let once = aoww_core::sim::world_day::checksum(&w);
    change_relation_modifier(&mut w, CountryId(0), 1, "positive", false);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), once);
    aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(1)).unwrap();
    w.day = 2;
    tick_license_replies(&mut w);
    assert!(aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(0), aoww_types::CountryId(1)));
    assert!(w.commerce.equipment_market.production_licensing.requests.is_empty());
    let approved = aoww_core::sim::world_day::checksum(&w);
    tick_license_replies(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), approved);
}

#[test]
fn relation_license_numeric_payload_uses_original_fixed_precision_and_source_last_value() {
    let mut w = fixture();
    add_definition(
        &mut w,
        "precise",
        "ai_license_acceptance = 20.000019 license_production_speed = 0.1 license_production_speed = 0.200019",
    );
    assert!(change_relation_modifier(&mut w, CountryId(0), 1, "precise", false));
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "ai_license_acceptance"), Some(20.00001));
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "license_production_speed"), Some(0.20001));
    let constants = HashMap::from([("@exact".into(), "0.100019".into())]);
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    data.static_modifier_scripts.insert("file_constant".into(), script("license_production_speed = @exact"));
    data.static_modifier_constants.insert("file_constant".into(), constants);
    assert!(change_relation_modifier(&mut w, CountryId(0), 1, "file_constant", false));
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "license_production_speed"), Some(0.30002));
}

#[test]
fn relation_keys_outside_the_numeric_layer_do_not_block_its_keys() {
    let mut w = fixture();
    add_definition(&mut w, "needs_runtime_id", "license_production_speed = 0.25 fascism_drift = 0.1");
    assert!(change_relation_modifier(&mut w, CountryId(0), 1, "needs_runtime_id", false));
    assert_eq!(
        relation_license_modifier(&w, CountryId(0), 1, "license_production_speed"),
        Some(0.25),
        "an ideology key outside the engine's key list is ignored by the numeric layer"
    );
    assert_eq!(relation_license_modifier(&w, CountryId(0), 1, "fascism_drift"), None, "and cannot be read through it");
    add_definition(
        &mut w,
        "needs_runtime_id",
        "valid_relation_trigger = { always = no } license_production_speed = 0.25 fascism_drift = 0.1",
    );
    assert_eq!(
        relation_license_modifier(&w, CountryId(0), 1, "license_production_speed"),
        Some(0.0),
        "an ineligible source contributes nothing"
    );
}
